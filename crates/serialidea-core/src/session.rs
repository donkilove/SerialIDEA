use crate::automation::{ReadyAutoReply, RxAutomationEngine, SequenceRunState, run_sequence_loop};
use crate::codec::{Log, Packet};
use crate::highlight::{self, CompiledHighlightRule, OwnedHighlightedLine};
use crate::link::{self, Config, Event, LineStates, LinkHandle, PortInfo};
use crate::plotter::{MAX_PLOT_SAMPLES, PlotProtocol, PlotSample, PlotterSnapshot, PlotterState};
use crate::rx_stream::TextEncoding;
use crate::settings::{self, AutoReplyRule, CommandSequence, HighlightRule};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, RecvTimeoutError, Sender},
};
use std::thread;
use std::time::{Duration, Instant};

/// UI-agnostic output sink for batched session events.
///
/// Frontends (Rune desktop event loop, `mpsc::Sender`, CLI/test closures)
/// implement this trait to receive `SessionBatch` updates without coupling
/// `serialidea-core` to any UI framework.
pub trait BatchSink: Send + 'static {
    fn send(&self, batch: SessionBatch) -> Result<(), String>;
}

impl<F> BatchSink for F
where
    F: Fn(SessionBatch) -> Result<(), String> + Send + 'static,
{
    fn send(&self, batch: SessionBatch) -> Result<(), String> {
        self(batch)
    }
}

impl BatchSink for Sender<SessionBatch> {
    fn send(&self, batch: SessionBatch) -> Result<(), String> {
        Sender::send(self, batch).map_err(|err| format!("发送会话批次失败：{err}"))
    }
}

/// UI-agnostic output sink for serial port list updates.
pub trait PortSink: Send + 'static {
    fn send(&self, ports: Vec<PortInfo>) -> Result<(), String>;
}

impl<F> PortSink for F
where
    F: Fn(Vec<PortInfo>) -> Result<(), String> + Send + 'static,
{
    fn send(&self, ports: Vec<PortInfo>) -> Result<(), String> {
        self(ports)
    }
}

impl PortSink for Sender<Vec<PortInfo>> {
    fn send(&self, ports: Vec<PortInfo>) -> Result<(), String> {
        Sender::send(self, ports).map_err(|err| format!("发送串口列表失败：{err}"))
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SessionEvent {
    Opened {
        reconnected: bool,
    },
    Packets {
        packets: Vec<Packet>,
        analysis_packets: Vec<Packet>,
        rx: u64,
        tx: u64,
        lost: u64,
        expired: u64,
    },
    Rates {
        rx_rate: u64,
        tx_rate: u64,
    },
    Lines {
        lines: LineStates,
    },
    FileProgress {
        sent: u64,
        total: u64,
    },
    FileFinished {
        cancelled: bool,
        error: Option<String>,
    },
    CaptureState {
        active: bool,
        error: Option<String>,
    },
    PlotSamples {
        channels: Vec<String>,
        samples: Vec<PlotSample>,
        plot_epoch: u64,
        #[serde(skip)]
        limited: bool,
    },
    AutoReplyHits {
        hits: HashMap<String, u64>,
        #[serde(skip)]
        hit_epoch: u64,
    },
    AutoSendState {
        active: bool,
        error: Option<String>,
    },
    SequenceStatus {
        running: bool,
        state: Option<SequenceRunState>,
    },
    Reconnecting {
        message: Option<String>,
    },
    Error {
        message: String,
    },
    Closed,
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionBatch {
    pub session_id: String,
    pub generation: u64,
    pub clear_epoch: u64,
    pub events: Vec<SessionEvent>,
}

const CLOSE_WAIT_TIMEOUT: Duration = Duration::from_millis(2000);
// A one-second tumbling window can display stale activity for nearly two
// seconds. Leave time for a pump tick and UI delivery after the last byte.
const RATE_INTERVAL: Duration = Duration::from_millis(160);
const RATE_WINDOW: Duration = Duration::from_millis(750);
pub const DEFAULT_PORT_POLL_INTERVAL: Duration = Duration::from_millis(2000);

type SharedSink = Arc<Mutex<Box<dyn BatchSink>>>;
type PortProvider = Arc<dyn Fn() -> Vec<PortInfo> + Send + Sync>;

fn send_to_sink(sink: &SharedSink, batch: SessionBatch) {
    if let Ok(guard) = sink.lock() {
        let _ = guard.send(batch);
    }
}

struct Timer {
    cancel: Arc<AtomicBool>,
    worker: thread::JoinHandle<()>,
}

impl Timer {
    fn stop(self) -> thread::JoinHandle<()> {
        self.cancel.store(true, Ordering::Release);
        self.worker.thread().unpark();
        self.worker
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Opening,
    Open,
    Waiting,
    Reopening,
    Closed,
}

type SharedState = Arc<Mutex<ConnectionState>>;

struct ConnectionState {
    phase: Phase,
    auto_reconnect: bool,
    timer: Option<Timer>,
    timer_ended: Arc<AtomicBool>,
    sequence: Option<thread::JoinHandle<()>>,
}

impl ConnectionState {
    fn new(auto_reconnect: bool) -> SharedState {
        Arc::new(Mutex::new(Self {
            phase: Phase::Opening,
            auto_reconnect,
            timer: None,
            timer_ended: Arc::new(AtomicBool::new(false)),
            sequence: None,
        }))
    }
}

fn join_worker(worker: thread::JoinHandle<()>) -> Result<(), String> {
    // A user-supplied sink can close its own session from the worker.
    if worker.thread().id() == thread::current().id() {
        return Ok(());
    }
    let name = worker.thread().name().unwrap_or("串口").to_owned();
    worker.join().map_err(|_| format!("{name} 线程异常退出"))
}

struct Workers {
    link: LinkHandle,
    stop_pump: Arc<AtomicBool>,
    pump: thread::JoinHandle<()>,
}

impl Workers {
    fn stop_and_wait(self) -> Result<(), String> {
        self.stop_pump.store(true, Ordering::Release);
        self.link.close();
        let io = self.link.shutdown(CLOSE_WAIT_TIMEOUT);
        let pump = join_worker(self.pump);
        io.and(pump)
    }
}

// A connection remains attached while retrying, including the gap between
// retiring the old workers and launching their replacements. The state Arc
// identifies a manual open even if a caller reuses the same id and generation.
struct ActiveConnection {
    generation: u64,
    config: Config,
    state: SharedState,
    sink: SharedSink,
    workers: Option<Workers>,
}

impl ActiveConnection {
    fn open_workers(
        &self,
    ) -> Result<(&Workers, std::sync::MutexGuard<'_, ConnectionState>), String> {
        let state = self.state.lock().map_err(|_| "连接状态锁异常")?;
        if state.phase != Phase::Open {
            return Err("请先连接串口".into());
        }
        Ok((self.workers.as_ref().ok_or("请先连接串口")?, state))
    }

    fn stop_and_wait(mut self) -> Result<(), String> {
        let (timer, sequence) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.phase = Phase::Closed;
            (state.timer.take().map(Timer::stop), state.sequence.take())
        };
        let mut result = self.workers.take().map_or(Ok(()), Workers::stop_and_wait);
        for worker in [timer, sequence].into_iter().flatten() {
            result = result.and(join_worker(worker));
        }
        result
    }
}

struct PortMonitorHandle {
    state: Arc<(Mutex<PortMonitorState>, Condvar)>,
    worker: thread::JoinHandle<()>,
}

struct PortMonitorState {
    stopped: bool,
    wake_seq: u64,
}

impl PortMonitorHandle {
    fn stop(self) {
        if let Ok(mut guard) = self.state.0.lock() {
            guard.stopped = true;
        }
        self.state.1.notify_all();
        let _ = join_worker(self.worker);
    }

    fn wake(&self) {
        if let Ok(mut guard) = self.state.0.lock() {
            guard.wake_seq = guard.wake_seq.wrapping_add(1);
        }
        self.state.1.notify_all();
    }
}

struct SessionRecord {
    log: Arc<Mutex<Log>>,
    plotter: Arc<Mutex<PlotterState>>,
    automation: Arc<(Mutex<RxAutomationEngine>, Condvar)>,
    active: Option<ActiveConnection>,
}

impl SessionRecord {
    fn detach(&mut self) -> Option<ActiveConnection> {
        let active = self.active.take()?;
        if let Some(workers) = &active.workers {
            workers.stop_pump.store(true, Ordering::Release);
            workers.link.close();
        }
        if let Ok(mut log) = self.log.lock() {
            log.set_connection_generation(0);
        }
        if let Ok(mut automation) = self.automation.0.lock() {
            automation.on_disconnect();
        }
        self.automation.1.notify_all();
        Some(active)
    }
}

type PendingPacket = (u64, Packet);
type PendingPlotSample = (u64, PlotSample);

// A single packet may already contain an entire graph. A burst of 128
// packets should never enqueue 128 copies of the full display history.
fn queue_plot_samples(
    queue: &mut VecDeque<PendingPlotSample>,
    epoch: u64,
    samples: Vec<PlotSample>,
) {
    for sample in samples {
        if queue.len() == MAX_PLOT_SAMPLES {
            queue.pop_front();
        }
        queue.push_back((epoch, sample));
    }
}

/// Lock order: sessions -> connection state -> log -> plotter -> automation.
/// Never join a worker or call a sink while holding the sessions lock.
struct SessionManagerInner {
    sessions: Mutex<HashMap<String, SessionRecord>>,
    auto_reply_rules: Mutex<Vec<AutoReplyRule>>,
    compiled_highlights: Mutex<Vec<CompiledHighlightRule>>,
    port_monitor: Mutex<Option<PortMonitorHandle>>,
    port_provider: PortProvider,
    simulator: Option<crate::simulator::Simulator>,
}

impl SessionManagerInner {
    fn new(port_provider: PortProvider, simulator: Option<crate::simulator::Simulator>) -> Self {
        let isolated = simulator
            .as_ref()
            .is_some_and(crate::simulator::Simulator::isolated);
        let (replies, initial_highlights) = if isolated {
            (
                settings::default_auto_replies(),
                settings::default_highlights(),
            )
        } else {
            (settings::load_auto_replies(), settings::load_highlights())
        };
        Self {
            sessions: Mutex::new(HashMap::new()),
            auto_reply_rules: Mutex::new(replies),
            compiled_highlights: Mutex::new(highlight::compile_highlight_rules(
                &initial_highlights,
            )),
            port_monitor: Mutex::new(None),
            port_provider,
            simulator,
        }
    }

    fn new_record(&self) -> SessionRecord {
        let rules = self
            .auto_reply_rules
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        SessionRecord {
            log: Arc::new(Mutex::new(Log::default())),
            plotter: Arc::new(Mutex::new(PlotterState::default())),
            automation: Arc::new((
                Mutex::new(RxAutomationEngine::new(TextEncoding::Utf8, rules)),
                Condvar::new(),
            )),
            active: None,
        }
    }

    fn spawn_connection(
        &self,
        session_id: &str,
        state: &SharedState,
        preserve_log: bool,
        was_reconnecting: bool,
        retired: Result<(), String>,
    ) -> Result<(), String> {
        let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let Some(record) = sessions.get_mut(session_id) else {
            return Ok(());
        };
        let Some(active) = record
            .active
            .as_mut()
            .filter(|a| Arc::ptr_eq(&a.state, state))
        else {
            return Ok(());
        };
        // Only a matching reservation may report a failed shutdown or adopt
        // this generation. An intervening close or replacement wins.
        if let Err(error) = retired {
            record.detach();
            return Err(error);
        }
        record
            .log
            .lock()
            .map_err(|_| "日志锁异常")?
            .set_connection_generation(active.generation);
        let (link, events_rx) =
            link::open_on(active.config.clone(), self.simulator.clone()).split();
        let ctx = PumpContext {
            session_id: session_id.to_owned(),
            generation: active.generation,
            events_rx,
            link: link.clone(),
            log: record.log.clone(),
            plotter: record.plotter.clone(),
            automation: record.automation.clone(),
            state: state.clone(),
            preserve_log,
            was_reconnecting,
            stop: Arc::new(AtomicBool::new(false)),
            sink: active.sink.clone(),
        };
        let stop_pump = ctx.stop.clone();
        let pump = thread::Builder::new()
            .name(format!("serial-pump-{session_id}"))
            .spawn(move || pump_events(ctx));
        match pump {
            Ok(pump) => {
                active.workers = Some(Workers {
                    link,
                    stop_pump,
                    pump,
                });
                Ok(())
            }
            Err(err) => {
                record.detach();
                drop(sessions);
                link.shutdown(CLOSE_WAIT_TIMEOUT)?;
                Err(format!("无法启动事件推送线程：{err}"))
            }
        }
    }

    fn process_reconnects_for_ports(&self, ports: &[PortInfo]) {
        let ready: Vec<_> = {
            let Ok(mut sessions) = self.sessions.lock() else {
                return;
            };
            sessions
                .iter_mut()
                .filter_map(|(id, record)| {
                    let active = record.active.as_mut()?;
                    let mut state = active.state.lock().ok()?;
                    if state.phase != Phase::Waiting
                        || !ports.iter().any(|p| p.name == active.config.port)
                    {
                        return None;
                    }
                    // Claim exactly once across concurrent monitor and manual refreshes.
                    state.phase = Phase::Reopening;
                    Some((
                        id.clone(),
                        active.state.clone(),
                        active.workers.take(),
                        active.generation,
                        active.sink.clone(),
                        record.log.clone(),
                    ))
                })
                .collect()
        };
        for (id, state, previous, generation, sink, log) in ready {
            let retired = previous.map_or(Ok(()), Workers::stop_and_wait);
            if let Err(message) = self.spawn_connection(&id, &state, true, true, retired) {
                let clear_epoch = log.lock().map(|l| l.clear_epoch()).unwrap_or(0);
                send_to_sink(
                    &sink,
                    SessionBatch {
                        session_id: id,
                        generation,
                        clear_epoch,
                        events: vec![SessionEvent::Error { message }],
                    },
                );
            }
        }
    }
}

impl Drop for SessionManagerInner {
    fn drop(&mut self) {
        if let Ok(slot) = self.port_monitor.get_mut()
            && let Some(handle) = slot.take()
        {
            handle.stop();
        }
        if let Ok(sessions) = self.sessions.get_mut() {
            for record in sessions.values_mut() {
                if let Some(active) = record.detach() {
                    let _ = active.stop_and_wait();
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct SessionManager {
    inner: Arc<SessionManagerInner>,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self {
            inner: Arc::new(SessionManagerInner::new(Arc::new(link::list_ports), None)),
        }
    }
}

impl SessionManager {
    /// Use an isolated virtual bus or offer it alongside the system serial ports.
    pub fn with_simulator(simulator: crate::simulator::Simulator) -> Self {
        let ports = simulator.clone();
        let inner = SessionManagerInner::new(Arc::new(move || ports.ports()), Some(simulator));
        Self {
            inner: Arc::new(inner),
        }
    }

    pub fn stop_port_monitor(&self) {
        let monitor = self
            .inner
            .port_monitor
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        if let Some(handle) = monitor {
            handle.stop();
        }
    }

    #[cfg(test)]
    fn with_port_provider<F>(provider: F) -> Self
    where
        F: Fn() -> Vec<PortInfo> + Send + Sync + 'static,
    {
        Self {
            inner: Arc::new(SessionManagerInner::new(
                Arc::new(provider),
                Some(crate::simulator::Simulator::default()),
            )),
        }
    }

    pub fn start_port_monitor(
        &self,
        interval: Duration,
        sink: impl PortSink,
    ) -> Result<(), String> {
        let interval = interval.max(Duration::from_millis(50));
        let state = Arc::new((
            Mutex::new(PortMonitorState {
                stopped: false,
                wake_seq: 0,
            }),
            Condvar::new(),
        ));
        let handle_state = state.clone();
        let mut slot = self
            .inner
            .port_monitor
            .lock()
            .map_err(|_| "串口监控锁异常")?;
        let provider = self.inner.port_provider.clone();
        let manager = Arc::downgrade(&self.inner);
        let worker = thread::Builder::new()
            .name("serial-port-monitor".into())
            .spawn(move || {
                let mut last_ports: Option<Vec<PortInfo>> = None;
                let mut seen_wake_seq = 0u64;
                loop {
                    let ports = provider();
                    if state.0.lock().map_or(true, |guard| guard.stopped) {
                        return;
                    }
                    if last_ports.as_ref() != Some(&ports) {
                        if sink.send(ports.clone()).is_err() {
                            return;
                        }
                        last_ports = Some(ports.clone());
                    }
                    let Some(inner) = manager.upgrade() else {
                        return;
                    };
                    inner.process_reconnects_for_ports(&ports);
                    drop(inner);

                    let Ok(mut guard) = state.0.lock() else {
                        return;
                    };
                    if guard.stopped {
                        return;
                    }
                    if guard.wake_seq != seen_wake_seq {
                        seen_wake_seq = guard.wake_seq;
                        continue;
                    }
                    let (next_guard, _) = match state.1.wait_timeout(guard, interval) {
                        Ok(res) => res,
                        Err(_) => return,
                    };
                    guard = next_guard;
                    if guard.stopped {
                        return;
                    }
                    seen_wake_seq = guard.wake_seq;
                }
            })
            .map_err(|err| format!("无法启动串口监控线程：{err}"))?;
        let previous = slot.replace(PortMonitorHandle {
            state: handle_state,
            worker,
        });
        drop(slot);
        if let Some(previous) = previous {
            previous.stop();
        }

        Ok(())
    }

    pub fn refresh_ports_now(&self) -> Vec<PortInfo> {
        let ports = (self.inner.port_provider)();
        self.inner.process_reconnects_for_ports(&ports);
        if let Ok(slot) = self.inner.port_monitor.lock()
            && let Some(monitor) = slot.as_ref()
        {
            monitor.wake();
        }
        ports
    }

    pub fn connect(
        &self,
        session_id: String,
        generation: u64,
        config: Config,
        preserve_log: bool,
        auto_reconnect: bool,
        sink: impl BatchSink,
    ) -> Result<(), String> {
        let state = ConnectionState::new(auto_reconnect);
        let previous = {
            let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let record = sessions
                .entry(session_id.clone())
                .or_insert_with(|| self.inner.new_record());
            let previous = record.detach();
            record.active = Some(ActiveConnection {
                generation,
                config,
                state: state.clone(),
                sink: Arc::new(Mutex::new(Box::new(sink))),
                workers: None,
            });
            previous
        };
        let retired = previous.map_or(Ok(()), ActiveConnection::stop_and_wait);
        self.inner
            .spawn_connection(&session_id, &state, preserve_log, false, retired)
    }

    pub fn set_session_auto_reconnect(
        &self,
        session_id: &str,
        enabled: bool,
    ) -> Result<(), String> {
        let (active, clear_epoch) = {
            let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let Some(record) = sessions.get_mut(session_id) else {
                return Ok(());
            };
            let Some(active) = &record.active else {
                return Ok(());
            };
            let mut state = active.state.lock().map_err(|_| "连接状态锁异常")?;
            state.auto_reconnect = enabled;
            if enabled || !matches!(state.phase, Phase::Waiting | Phase::Reopening) {
                return Ok(());
            }
            state.phase = Phase::Closed;
            drop(state);
            let clear_epoch = record.log.lock().map_err(|_| "日志锁异常")?.clear_epoch();
            (
                record.detach().expect("active connection checked above"),
                clear_epoch,
            )
        };
        let sink = active.sink.clone();
        let generation = active.generation;
        let result = active.stop_and_wait();
        send_to_sink(
            &sink,
            SessionBatch {
                session_id: session_id.to_owned(),
                generation,
                clear_epoch,
                events: vec![SessionEvent::Closed],
            },
        );
        result
    }

    pub fn disconnect(&self, session_id: &str) -> Result<(), String> {
        self.close_session(session_id, false)
    }

    pub fn remove_session(&self, session_id: &str) -> Result<(), String> {
        self.close_session(session_id, true)
    }

    fn close_session(&self, session_id: &str, remove: bool) -> Result<(), String> {
        let active = {
            let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let active = sessions.get_mut(session_id).and_then(SessionRecord::detach);
            if remove {
                sessions.remove(session_id);
            }
            active
        };
        active.map_or(Ok(()), ActiveConnection::stop_and_wait)
    }

    fn get_link(&self, session_id: &str) -> Result<LinkHandle, String> {
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let active = sessions
            .get(session_id)
            .and_then(|r| r.active.as_ref())
            .ok_or("请先连接串口")?;
        Ok(active.open_workers()?.0.link.clone())
    }

    pub fn send(&self, session_id: &str, data: Vec<u8>) -> Result<(), String> {
        self.get_link(session_id)?.send(data)
    }

    pub fn start_auto_send(
        &self,
        session_id: &str,
        wire_bytes: Vec<u8>,
        interval_ms: u64,
    ) -> Result<(), String> {
        if !(1..=3_600_000).contains(&interval_ms) {
            return Err("间隔需为 1–3600000 毫秒的正整数".into());
        }
        if wire_bytes.is_empty() {
            return Err("请输入发送内容".into());
        }
        self.stop_auto_send(session_id)?;
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let record = sessions.get(session_id).ok_or("请先连接串口")?;
        let active = record.active.as_ref().ok_or("请先连接串口")?;
        let (workers, mut state) = active.open_workers()?;
        if record
            .automation
            .0
            .lock()
            .map_err(|_| "自动化状态锁异常")?
            .file_sending()
        {
            return Err("文件发送进行中，请等待完成或先停止文件发送".into());
        }
        if state
            .sequence
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
        {
            return Err("序列执行期间无法定时发送".into());
        }
        if state.timer.is_some() {
            return Err("定时发送已启动".into());
        }
        let generation = active.generation;
        let link = workers.link.clone();
        let sink = active.sink.clone();
        let log = record.log.clone();
        let interval = Duration::from_millis(interval_ms);
        let timer_ended = state.timer_ended.clone();
        let id = session_id.to_owned();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let worker = thread::Builder::new()
            .name(format!("serial-autosend-{session_id}"))
            .spawn(move || {
                let report = |active: bool, error| {
                    timer_ended.store(!active, Ordering::Release);
                    let Some(clear_epoch) = log.lock().ok().and_then(|log| {
                        (log.connection_generation() == generation).then(|| log.clear_epoch())
                    }) else {
                        return;
                    };
                    send_to_sink(
                        &sink,
                        SessionBatch {
                            session_id: id.clone(),
                            generation,
                            clear_epoch,
                            events: vec![SessionEvent::AutoSendState { active, error }],
                        },
                    );
                };
                let mut next_tick = Instant::now() + interval;
                report(true, None);
                while !stop.load(Ordering::Acquire) {
                    let remaining = next_tick.saturating_duration_since(Instant::now());
                    if !remaining.is_zero() {
                        thread::park_timeout(remaining);
                        continue;
                    }
                    if let Err(err) = link.send_if_active(wire_bytes.clone(), Some(stop.clone())) {
                        report(false, Some(err));
                        return;
                    }
                    next_tick += interval;
                    let now = Instant::now();
                    if next_tick < now {
                        next_tick = now + interval;
                    }
                }
                report(false, None);
            })
            .map_err(|err| format!("无法启动定时发送线程：{err}"))?;
        state.timer = Some(Timer { cancel, worker });
        Ok(())
    }

    pub fn stop_auto_send(&self, session_id: &str) -> Result<(), String> {
        let timer = {
            let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let Some(active) = sessions
                .get(session_id)
                .and_then(|record| record.active.as_ref())
            else {
                return Ok(());
            };
            active
                .state
                .lock()
                .map_err(|_| "连接状态锁异常")?
                .timer
                .take()
                .map(Timer::stop)
        };
        timer.map_or(Ok(()), join_worker)
    }

    pub fn send_file(&self, session_id: &str, path: PathBuf) -> Result<(), String> {
        let (timer, result) = {
            let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let record = sessions.get(session_id).ok_or("请先连接串口")?;
            let active = record.active.as_ref().ok_or("请先连接串口")?;
            let (workers, mut state) = active.open_workers()?;
            let mut automation = record.automation.0.lock().map_err(|_| "自动化状态锁异常")?;
            if automation.file_sending() {
                return Err("已有文件正在发送".into());
            }
            // Invalidate queued automation frames before publishing the file
            // command. Otherwise an old tick may land between its chunks.
            let timer = state.timer.take().map(Timer::stop);
            automation.cancel_sequence();
            record.automation.1.notify_all();
            let result = workers.link.send_file(path);
            if result.is_ok() {
                automation.set_file_sending(true);
            }
            (timer, result)
        };
        if let Some(timer) = timer {
            join_worker(timer)?;
        }
        result
    }

    pub fn cancel_file(&self, session_id: &str) -> Result<(), String> {
        if let Ok(link) = self.get_link(session_id) {
            link.cancel_file();
        }
        Ok(())
    }

    pub fn start_capture(&self, session_id: &str, path: PathBuf) -> Result<(), String> {
        self.get_link(session_id)?.start_capture(path)
    }

    pub fn stop_capture(&self, session_id: &str) -> Result<(), String> {
        if let Ok(link) = self.get_link(session_id) {
            link.stop_capture()?;
        }
        Ok(())
    }

    pub fn set_line(&self, session_id: &str, dtr: bool, enabled: bool) -> Result<(), String> {
        let link = self.get_link(session_id)?;
        if dtr {
            link.set_dtr(enabled)
        } else {
            link.set_rts(enabled)
        }
    }

    pub fn set_framing(&self, session_id: &str, mode: char, timeout_ms: u64) -> Result<(), String> {
        if !matches!(mode, 'I' | 'N' | 'R') {
            return Err("不支持的分帧模式".into());
        }
        let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let Some(record) = sessions.get_mut(session_id) else {
            return Ok(());
        };
        let timeout_ms = timeout_ms.min(link::MAX_FRAME_TIMEOUT_MS);
        if let Some(active) = record.active.as_mut() {
            if let Some(workers) = &active.workers {
                let state = active.state.lock().map_err(|_| "连接状态锁异常")?;
                if matches!(state.phase, Phase::Opening | Phase::Open | Phase::Reopening) {
                    workers.link.set_framing(mode, timeout_ms)?;
                }
            }
            // Preserve live changes, including edits while the device is absent.
            active.config.frame_mode = mode;
            active.config.frame_timeout_ms = timeout_ms;
        }
        Ok(())
    }

    pub fn set_baud_rate(&self, session_id: &str, baud: u32) -> Result<(), String> {
        if baud == 0 {
            return Err("波特率必须大于零".into());
        }
        let pending = {
            let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let Some(active) = sessions
                .get(session_id)
                .and_then(|record| record.active.as_ref())
            else {
                return Ok(());
            };
            let live_link = if let Some(workers) = &active.workers {
                let state = active.state.lock().map_err(|_| "连接状态锁异常")?;
                if matches!(state.phase, Phase::Opening | Phase::Open | Phase::Reopening) {
                    Some(workers.link.clone())
                } else {
                    None
                }
            } else {
                None
            };
            Some((active.generation, live_link))
        };
        let Some((generation, live_link)) = pending else {
            return Ok(());
        };
        if let Some(link) = live_link {
            link.set_baud_rate(baud)?;
        }
        let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        if let Some(active) = sessions
            .get_mut(session_id)
            .and_then(|record| record.active.as_mut())
            && active.generation == generation
        {
            // Preserve live baud changes across subsequent automatic reconnects.
            active.config.baud = baud;
        }
        Ok(())
    }

    pub fn clear_log(&self, session_id: &str) -> Result<u64, String> {
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let Some(record) = sessions.get(session_id) else {
            return Ok(0);
        };
        let mut log = record.log.lock().map_err(|_| "日志锁异常")?;
        log.clear();
        Ok(log.clear_epoch())
    }

    pub fn configure_plotter(
        &self,
        session_id: &str,
        enabled: bool,
        protocol: PlotProtocol,
    ) -> Result<PlotterSnapshot, String> {
        let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let record = sessions
            .entry(session_id.to_string())
            .or_insert_with(|| self.inner.new_record());
        let log = record.log.lock().map_err(|_| "日志锁异常")?;
        let mut plotter = record.plotter.lock().map_err(|_| "波形状态锁异常")?;
        if !enabled {
            plotter.set_enabled(false);
            return Ok(plotter.snapshot());
        }
        let needs_rebuild = !plotter.enabled() || plotter.protocol() != protocol;
        if needs_rebuild {
            plotter.reset(protocol);
            plotter.set_enabled(true);
            for packet in &log.rows {
                plotter.push_packet(packet, log.starts_new_stream(packet.id));
            }
        }
        Ok(plotter.snapshot())
    }

    pub fn clear_plotter(&self, session_id: &str) -> Result<u64, String> {
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let Some(record) = sessions.get(session_id) else {
            return Ok(0);
        };
        // Match configure_plotter's lock order. The current packet may
        // already be in the log and still waiting to enter the decoder.
        let log = record.log.lock().map_err(|_| "日志锁异常")?;
        let mut plotter = record.plotter.lock().map_err(|_| "波形状态锁异常")?;
        plotter.clear_through(log.last_packet_id());
        Ok(plotter.epoch())
    }

    pub fn plot_series(&self, session_id: &str) -> Result<crate::plotter::PlotSeries, String> {
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        if let Some(record) = sessions.get(session_id) {
            let plotter = record.plotter.lock().map_err(|_| "波形状态锁异常")?;
            Ok(plotter.series().clone())
        } else {
            Ok(Default::default())
        }
    }

    pub fn plotter_csv(&self, session_id: &str) -> Result<String, String> {
        Ok(self.plot_series(session_id)?.to_csv())
    }

    pub fn set_session_encoding(
        &self,
        session_id: &str,
        encoding: TextEncoding,
    ) -> Result<(), String> {
        let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let record = sessions
            .entry(session_id.to_string())
            .or_insert_with(|| self.inner.new_record());
        let mut guard = record.automation.0.lock().map_err(|_| "自动化状态锁异常")?;
        guard.set_encoding(encoding);
        Ok(())
    }

    pub fn set_session_auto_reply(&self, session_id: &str, enabled: bool) -> Result<(), String> {
        let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let record = sessions
            .entry(session_id.to_string())
            .or_insert_with(|| self.inner.new_record());
        let mut guard = record.automation.0.lock().map_err(|_| "自动化状态锁异常")?;
        guard.set_auto_reply_enabled(enabled);
        Ok(())
    }

    pub fn set_highlight_rules(&self, rules: &[HighlightRule]) -> Result<(), String> {
        let compiled = highlight::compile_highlight_rules(rules);
        let mut guard = self
            .inner
            .compiled_highlights
            .lock()
            .map_err(|_| "高亮规则锁异常")?;
        *guard = compiled;
        Ok(())
    }

    pub fn highlight_texts(&self, texts: &[String]) -> Result<Vec<OwnedHighlightedLine>, String> {
        let guard = self
            .inner
            .compiled_highlights
            .lock()
            .map_err(|_| "高亮规则锁异常")?;
        Ok(highlight::highlight_lines(texts, &guard))
    }

    pub fn set_auto_reply_rules(&self, rules: Vec<AutoReplyRule>) -> Result<(), String> {
        {
            let mut global = self
                .inner
                .auto_reply_rules
                .lock()
                .map_err(|_| "自动应答规则锁异常")?;
            *global = rules.clone();
        }
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        for record in sessions.values() {
            if let Ok(mut guard) = record.automation.0.lock() {
                guard.set_auto_reply_rules(rules.clone());
            }
        }
        Ok(())
    }

    pub fn reset_auto_reply_hits(&self, session_id: &str) -> Result<(), String> {
        self.reset_auto_reply_hits_epoch(session_id).map(|_| ())
    }

    /// A hit can already be queued on the UI thread, or pending in the
    /// serial pump. Stamp both sides under the same automation lock.
    pub fn reset_auto_reply_hits_epoch(&self, session_id: &str) -> Result<u64, String> {
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        if let Some(record) = sessions.get(session_id) {
            let mut guard = record.automation.0.lock().map_err(|_| "自动化状态锁异常")?;
            let _ = guard.reset_hits();
            return Ok(guard.hit_epoch());
        }
        Ok(0)
    }

    pub fn start_sequence(
        &self,
        session_id: &str,
        sequence: CommandSequence,
    ) -> Result<(), String> {
        if !sequence.steps.iter().any(|s| s.enabled) {
            return Err("该序列没有已启用的步骤".into());
        }
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let record = sessions.get(session_id).ok_or("请先连接串口后再运行序列")?;
        let active = record.active.as_ref().ok_or("请先连接串口后再运行序列")?;
        let (workers, mut state) = active.open_workers()?;
        if state
            .sequence
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
        {
            return Err("已有序列正在执行".into());
        }
        let generation = active.generation;
        let link = workers.link.clone();
        let sink = active.sink.clone();
        let log = record.log.clone();
        let automation = record.automation.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let send_cancel = cancel.clone();
        let mut guard = record.automation.0.lock().map_err(|_| "自动化状态锁异常")?;
        if guard.file_sending() {
            return Err("文件发送期间无法运行序列".into());
        }
        guard.register_sequence_cancel(cancel.clone());
        let timer = state.timer.take().map(Timer::stop);
        let seq_session_id = session_id.to_string();
        let worker = thread::Builder::new()
            .name(format!("serial-seq-{session_id}"))
            .spawn(move || {
                run_sequence_loop(
                    sequence,
                    automation,
                    cancel,
                    move |bytes| link.send_if_active(bytes, Some(send_cancel.clone())),
                    move |running, state| {
                        let (still_current, clear_epoch) = log
                            .lock()
                            .map(|g| (g.connection_generation() == generation, g.clear_epoch()))
                            .unwrap_or((false, 0));
                        if !still_current {
                            return;
                        }
                        send_to_sink(
                            &sink,
                            SessionBatch {
                                session_id: seq_session_id.clone(),
                                generation,
                                clear_epoch,
                                events: vec![SessionEvent::SequenceStatus {
                                    running,
                                    state: Some(state),
                                }],
                            },
                        );
                    },
                );
            })
            .map_err(|err| {
                guard.cancel_sequence();
                format!("无法启动序列线程：{err}")
            });
        let result = worker.map(|worker| state.sequence = Some(worker));
        drop(guard);
        drop(state);
        drop(sessions);
        if let Some(timer) = timer {
            join_worker(timer)?;
        }

        result
    }

    pub fn stop_sequence(&self, session_id: &str) -> Result<(), String> {
        let worker = {
            let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let Some(record) = sessions.get(session_id) else {
                return Ok(());
            };
            let Some(active) = &record.active else {
                return Ok(());
            };
            let mut state = active.state.lock().map_err(|_| "连接状态锁异常")?;
            record
                .automation
                .0
                .lock()
                .map_err(|_| "自动化状态锁异常")?
                .cancel_sequence();
            record.automation.1.notify_all();
            state.sequence.take()
        };
        worker.map_or(Ok(()), join_worker)
    }

    pub fn with_log<F, R>(&self, session_id: &str, f: F) -> Result<R, String>
    where
        F: FnOnce(&Log) -> R,
    {
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        if let Some(record) = sessions.get(session_id) {
            let log = record.log.lock().map_err(|_| "日志锁异常")?;
            Ok(f(&log))
        } else {
            let empty = Log::default();
            Ok(f(&empty))
        }
    }
}

fn dispatch_ready_replies(
    replies: Vec<ReadyAutoReply>,
    link: &LinkHandle,
    automation: &(Mutex<RxAutomationEngine>, Condvar),
    pending_events: &mut Vec<SessionEvent>,
) -> bool {
    let mut dispatched = false;
    for reply in replies {
        if link.send(reply.wire_bytes).is_ok()
            && let Ok(mut guard) = automation.0.lock()
        {
            let hits = guard.record_hit(&reply.rule_id);
            pending_events.push(SessionEvent::AutoReplyHits {
                hits,
                hit_epoch: guard.hit_epoch(),
            });
            dispatched = true;
        }
    }
    dispatched
}

struct RateTracker {
    interval: Duration,
    timer_ended: Arc<AtomicBool>,
    settling: u8,
    samples: VecDeque<(Instant, u64, u64)>,
    last_clear_epoch: u64,
    emitted_rx: u64,
    emitted_tx: u64,
}

impl RateTracker {
    fn new(interval: Duration) -> Self {
        Self {
            interval,
            timer_ended: Arc::default(),
            settling: 0,
            samples: VecDeque::from([(Instant::now(), 0, 0)]),
            last_clear_epoch: 0,
            emitted_rx: 0,
            emitted_tx: 0,
        }
    }

    fn reset(&mut self, rx: u64, tx: u64, clear_epoch: u64, now: Instant) {
        self.samples.clear();
        self.samples.push_back((now, rx, tx));
        self.settling = 0;
        self.last_clear_epoch = clear_epoch;
        self.emitted_rx = 0;
        self.emitted_tx = 0;
    }

    fn sample(&mut self, rx: u64, tx: u64, clear_epoch: u64, now: Instant) -> Option<(u64, u64)> {
        if clear_epoch != self.last_clear_epoch {
            let had_non_zero = self.emitted_rx != 0 || self.emitted_tx != 0;
            self.reset(rx, tx, clear_epoch, now);
            return had_non_zero.then_some((0, 0));
        }
        // After the timer stops, measure two short intervals to let the
        // final write/echo drain. The first idle interval should show zero
        // without hiding ongoing traffic in either direction.
        if self.timer_ended.swap(false, Ordering::AcqRel) {
            self.samples.clear();
            self.samples.push_back((now, rx, tx));
            self.settling = 2;
            return None;
        }
        if now.duration_since(self.samples.back()?.0) < self.interval {
            return None;
        }
        if self.settling > 0 {
            self.settling -= 1;
            self.samples.drain(..self.samples.len() - 1);
        }
        // Keep the last baseline even after a long scheduling gap. RX and TX
        // share time stamps, but neither direction keeps the other active.
        while self.samples.len() > 1 && now.duration_since(self.samples[0].0) > RATE_WINDOW {
            self.samples.pop_front();
        }
        let (start, rx_base, tx_base) = self.samples[0];
        let dt = now.duration_since(start).as_secs_f64().max(0.001);
        let rx_rate = (rx.saturating_sub(rx_base) as f64 / dt).round() as u64;
        let tx_rate = (tx.saturating_sub(tx_base) as f64 / dt).round() as u64;
        self.samples.push_back((now, rx, tx));
        if rx_rate == self.emitted_rx && tx_rate == self.emitted_tx {
            return None;
        }
        self.emitted_rx = rx_rate;
        self.emitted_tx = tx_rate;
        Some((rx_rate, tx_rate))
    }
}

struct PumpContext {
    session_id: String,
    generation: u64,
    events_rx: Receiver<Event>,
    link: LinkHandle,
    log: Arc<Mutex<Log>>,
    plotter: Arc<Mutex<PlotterState>>,
    automation: Arc<(Mutex<RxAutomationEngine>, Condvar)>,
    state: SharedState,
    preserve_log: bool,
    was_reconnecting: bool,
    stop: Arc<AtomicBool>,
    sink: SharedSink,
}

fn pump_events(ctx: PumpContext) {
    const FLUSH_INTERVAL: Duration = Duration::from_millis(20);
    let PumpContext {
        session_id,
        generation,
        events_rx,
        link,
        log,
        plotter,
        automation,
        state,
        preserve_log,
        was_reconnecting,
        stop,
        sink,
    } = ctx;

    let mut pending_packets: Vec<PendingPacket> = Vec::with_capacity(64);
    let mut pending_plot_samples = VecDeque::with_capacity(64);
    let mut pending_events: Vec<SessionEvent> = Vec::with_capacity(8);
    let mut last_flush = Instant::now();
    let mut had_opened = was_reconnecting;
    let mut rate_tracker = RateTracker::new(RATE_INTERVAL);
    if let Ok(connection) = state.lock() {
        rate_tracker.timer_ended = connection.timer_ended.clone();
    }
    if let Ok(guard) = log.lock() {
        rate_tracker.reset(guard.rx, guard.tx, guard.clear_epoch(), Instant::now());
    }

    let flush = |packets: &mut Vec<PendingPacket>,
                 plot_samples: &mut VecDeque<PendingPlotSample>,
                 events: &mut Vec<SessionEvent>,
                 log: &Arc<Mutex<Log>>,
                 plotter: &Arc<Mutex<PlotterState>>,
                 force_stats: bool|
     -> bool {
        let mut clear_epoch = 0;
        let mut batch_event = None;
        let mut still_current = false;
        if let Ok(guard) = log.lock() {
            still_current = guard.connection_generation() == generation;
            if still_current {
                clear_epoch = guard.clear_epoch();
                if !packets.is_empty() || force_stats {
                    let (display_packets, analysis_packets) =
                        packets_for_clear_epoch(packets, clear_epoch);
                    batch_event = Some(SessionEvent::Packets {
                        packets: display_packets,
                        analysis_packets,
                        rx: guard.rx,
                        tx: guard.tx,
                        lost: guard.lost,
                        expired: guard.expired,
                    });
                }
            }
        }
        if !still_current {
            packets.clear();
            plot_samples.clear();
            events.clear();
            return false;
        }
        if let Some(event) = batch_event {
            events.push(event);
        }
        if !plot_samples.is_empty()
            && let Ok(p_guard) = plotter.lock()
        {
            let current_epoch = p_guard.epoch();
            let filtered: Vec<PlotSample> = plot_samples
                .drain(..)
                .filter_map(|(sample_epoch, sample)| {
                    (sample_epoch == current_epoch).then_some(sample)
                })
                .collect();
            if !filtered.is_empty() {
                events.push(SessionEvent::PlotSamples {
                    channels: p_guard.series().channels.clone(),
                    samples: filtered,
                    plot_epoch: current_epoch,
                    limited: p_guard.limited(),
                });
            }
        }
        if !events.is_empty() {
            let batch = SessionBatch {
                session_id: session_id.clone(),
                generation,
                clear_epoch,
                events: std::mem::take(events),
            };
            send_to_sink(&sink, batch);
        }
        true
    };

    let mut had_loss_update = false;

    let mut capturing = false;
    let failure = loop {
        let wait_timeout = automation
            .0
            .lock()
            .map(|guard| guard.next_reply_wait(Instant::now(), FLUSH_INTERVAL))
            .unwrap_or(FLUSH_INTERVAL);

        let event = events_rx.recv_timeout(wait_timeout);
        if stop.load(Ordering::Acquire) {
            return;
        }
        match event {
            Ok(event) => {
                let mut urgent = false;
                match event {
                    Event::Opened => {
                        let Ok(mut state) = state.lock() else { return };
                        if state.phase == Phase::Closed || stop.load(Ordering::Acquire) {
                            return;
                        }
                        let opened_snapshot = log.lock().ok().and_then(|mut guard| {
                            if guard.connection_generation() != generation {
                                return None;
                            }
                            if !preserve_log {
                                guard.clear();
                            } else if was_reconnecting {
                                guard.mark_stream_boundary();
                            }
                            Some((guard.rx, guard.tx, guard.clear_epoch()))
                        });
                        let Some((rx, tx, epoch)) = opened_snapshot else {
                            return;
                        };
                        had_opened = true;
                        state.phase = Phase::Open;
                        rate_tracker.reset(rx, tx, epoch, Instant::now());
                        if let Ok(mut p_guard) = plotter.lock() {
                            if !preserve_log {
                                p_guard.clear();
                            } else if was_reconnecting {
                                p_guard.restart_stream();
                            }
                        }
                        if let Ok(mut a_guard) = automation.0.lock() {
                            a_guard.on_connect_opened(generation, preserve_log);
                        }
                        automation.1.notify_all();
                        pending_packets.clear();
                        pending_plot_samples.clear();
                        pending_events.push(SessionEvent::Opened {
                            reconnected: was_reconnecting,
                        });
                        urgent = true;
                    }
                    Event::Data(tx, time, bytes) => {
                        let pending = log.lock().ok().and_then(|mut guard| {
                            let entry = push_for_generation(
                                &mut guard,
                                generation,
                                tx,
                                time.format("%H:%M:%S%.3f").to_string(),
                                bytes,
                            )?;
                            let boundary = guard.starts_new_stream(entry.1.id);
                            Some((entry, boundary))
                        });
                        if let Some((packet_entry, boundary)) = pending {
                            if (!tx || boundary)
                                && let Ok(mut p_guard) = plotter.lock()
                                && p_guard.enabled()
                            {
                                let plot_epoch = p_guard.epoch();
                                let limited = p_guard.limited();
                                let samples = p_guard.push_packet(&packet_entry.1, boundary);
                                if samples.is_empty() && !limited && p_guard.limited() {
                                    pending_events.push(SessionEvent::PlotSamples {
                                        channels: p_guard.series().channels.clone(),
                                        samples: Vec::new(),
                                        plot_epoch,
                                        limited: true,
                                    });
                                }
                                queue_plot_samples(&mut pending_plot_samples, plot_epoch, samples);
                            }
                            if !tx {
                                let (immediate, seq_matched) = automation
                                    .0
                                    .lock()
                                    .map(|mut a_guard| {
                                        a_guard.ingest_rx(
                                            generation,
                                            &packet_entry.1.bytes,
                                            Instant::now(),
                                        )
                                    })
                                    .unwrap_or_default();
                                if seq_matched {
                                    automation.1.notify_all();
                                }
                                if !immediate.is_empty()
                                    && dispatch_ready_replies(
                                        immediate,
                                        &link,
                                        &automation,
                                        &mut pending_events,
                                    )
                                {
                                    urgent = true;
                                }
                            }
                            pending_packets.push(packet_entry);
                        } else {
                            return;
                        }
                        if pending_packets.len() >= 128 {
                            urgent = true;
                        }
                    }
                    Event::Lost(n) => {
                        let accepted = log
                            .lock()
                            .map(|mut guard| {
                                if guard.connection_generation() != generation {
                                    return false;
                                }
                                guard.lost = guard.lost.saturating_add(n as u64);
                                true
                            })
                            .unwrap_or(false);
                        if !accepted {
                            return;
                        }
                        had_loss_update = true;
                    }
                    Event::Lines(lines) => {
                        pending_events.push(SessionEvent::Lines { lines });
                        urgent = true;
                    }
                    Event::FileProgress { sent, total } => {
                        pending_events.push(SessionEvent::FileProgress { sent, total });
                        urgent = true;
                    }
                    Event::FileFinished { cancelled, error } => {
                        if let Ok(mut a_guard) = automation.0.lock() {
                            a_guard.set_file_sending(false);
                        }
                        pending_events.push(SessionEvent::FileFinished { cancelled, error });
                        urgent = true;
                    }
                    Event::CaptureState { active, error } => {
                        capturing = active;
                        pending_events.push(SessionEvent::CaptureState { active, error });
                        urgent = true;
                    }
                    Event::Error(message) => break Some(message),
                }

                let due = automation
                    .0
                    .lock()
                    .map(|mut a_guard| a_guard.take_due_replies(generation, Instant::now()))
                    .unwrap_or_default();
                if !due.is_empty()
                    && dispatch_ready_replies(due, &link, &automation, &mut pending_events)
                {
                    urgent = true;
                }

                if had_opened
                    && let Ok(guard) = log.lock()
                    && guard.connection_generation() == generation
                    && let Some((rx_rate, tx_rate)) =
                        rate_tracker.sample(guard.rx, guard.tx, guard.clear_epoch(), Instant::now())
                {
                    pending_events.push(SessionEvent::Rates { rx_rate, tx_rate });
                    urgent = true;
                }

                if urgent || last_flush.elapsed() >= FLUSH_INTERVAL {
                    if !flush(
                        &mut pending_packets,
                        &mut pending_plot_samples,
                        &mut pending_events,
                        &log,
                        &plotter,
                        had_loss_update,
                    ) {
                        return;
                    }
                    had_loss_update = false;
                    last_flush = Instant::now();
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let due = automation
                    .0
                    .lock()
                    .map(|mut a_guard| a_guard.take_due_replies(generation, Instant::now()))
                    .unwrap_or_default();
                let dispatched = !due.is_empty()
                    && dispatch_ready_replies(due, &link, &automation, &mut pending_events);

                if had_opened
                    && let Ok(guard) = log.lock()
                    && guard.connection_generation() == generation
                    && let Some((rx_rate, tx_rate)) =
                        rate_tracker.sample(guard.rx, guard.tx, guard.clear_epoch(), Instant::now())
                {
                    pending_events.push(SessionEvent::Rates { rx_rate, tx_rate });
                }

                if dispatched
                    || !pending_packets.is_empty()
                    || !pending_plot_samples.is_empty()
                    || !pending_events.is_empty()
                    || had_loss_update
                {
                    if !flush(
                        &mut pending_packets,
                        &mut pending_plot_samples,
                        &mut pending_events,
                        &log,
                        &plotter,
                        had_loss_update,
                    ) {
                        return;
                    }
                    had_loss_update = false;
                    last_flush = Instant::now();
                }
            }
            Err(RecvTimeoutError::Disconnected) => break None,
        }
    };

    // Publish one ordered terminal batch. A manual first-open failure never
    // retries. A failed retry remains eligible because this device was open.
    let (reconnect, timer, sequence, sending_file) = {
        let Ok(mut state) = state.lock() else { return };
        if stop.load(Ordering::Acquire)
            || state.phase == Phase::Closed
            || !log
                .lock()
                .is_ok_and(|log| log.connection_generation() == generation)
        {
            return;
        }
        let reconnect = had_opened && state.auto_reconnect;
        state.phase = if reconnect {
            Phase::Waiting
        } else {
            Phase::Closed
        };
        let sending_file = automation.0.lock().is_ok_and(|mut engine| {
            let sending = engine.file_sending();
            engine.on_disconnect();
            sending
        });
        automation.1.notify_all();
        (
            reconnect,
            state.timer.take().map(Timer::stop),
            state.sequence.take(),
            sending_file,
        )
    };
    for worker in [timer, sequence].into_iter().flatten() {
        let _ = join_worker(worker);
    }
    if sending_file {
        pending_events.push(SessionEvent::FileFinished {
            cancelled: true,
            error: None,
        });
    }
    if capturing {
        pending_events.push(SessionEvent::CaptureState {
            active: false,
            error: None,
        });
    }
    if had_opened {
        pending_events.push(SessionEvent::Rates {
            rx_rate: 0,
            tx_rate: 0,
        });
        pending_events.push(SessionEvent::Lines {
            lines: LineStates::default(),
        });
    }
    pending_events.push(if reconnect {
        SessionEvent::Reconnecting { message: failure }
    } else if let Some(message) = failure {
        SessionEvent::Error { message }
    } else {
        SessionEvent::Closed
    });
    let _ = flush(
        &mut pending_packets,
        &mut pending_plot_samples,
        &mut pending_events,
        &log,
        &plotter,
        had_loss_update,
    );
}

fn push_for_generation(
    log: &mut Log,
    generation: u64,
    tx: bool,
    time: String,
    bytes: Vec<u8>,
) -> Option<PendingPacket> {
    if log.connection_generation() != generation {
        return None;
    }
    let clear_epoch = log.clear_epoch();
    let packet = log.push(time, tx, bytes);
    Some((clear_epoch, (*packet).clone()))
}

fn packets_for_clear_epoch(
    packets: &mut Vec<PendingPacket>,
    clear_epoch: u64,
) -> (Vec<Packet>, Vec<Packet>) {
    let pending = std::mem::take(packets);
    let has_stale_packets = pending
        .iter()
        .any(|(packet_clear_epoch, _)| *packet_clear_epoch != clear_epoch);
    let analysis = if has_stale_packets {
        pending
            .iter()
            .filter(|(_, packet)| !packet.tx)
            .map(|(_, packet)| packet.clone())
            .collect()
    } else {
        Vec::new()
    };
    let display = pending
        .into_iter()
        .filter_map(|(packet_clear_epoch, packet)| {
            (packet_clear_epoch == clear_epoch).then_some(packet)
        })
        .collect();
    (display, analysis)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(id: u64) -> Packet {
        Packet {
            id,
            time: "00:00:00.000".into(),
            tx: false,
            bytes: vec![id as u8],
        }
    }

    fn dummy_config(port: &str) -> Config {
        Config {
            port: port.into(),
            baud: 115200,
            bits: 8,
            stop: 1,
            parity: 'N',
            flow: 'N',
            frame_mode: 'I',
            frame_timeout_ms: 20,
        }
    }

    fn test_sink(tx: Sender<SessionBatch>) -> SharedSink {
        Arc::new(Mutex::new(Box::new(tx)))
    }

    fn test_automation(rules: Vec<AutoReplyRule>) -> Arc<(Mutex<RxAutomationEngine>, Condvar)> {
        Arc::new((
            Mutex::new(RxAutomationEngine::new(TextEncoding::Utf8, rules)),
            Condvar::new(),
        ))
    }

    #[test]
    fn stale_connection_cannot_mutate_log() {
        let mut log = Log::default();
        log.set_connection_generation(10);

        let accepted = push_for_generation(&mut log, 10, false, "first".into(), vec![1]);
        assert!(accepted.is_some());
        assert_eq!(log.rows.len(), 1);

        log.set_connection_generation(11);
        let rejected = push_for_generation(&mut log, 10, false, "stale".into(), vec![2]);
        assert!(rejected.is_none());
        assert_eq!(log.rows.len(), 1);
        assert_eq!(log.rx, 1);
    }

    #[test]
    fn pending_packets_from_before_clear_are_discarded() {
        let mut log = Log::default();
        let old_clear_epoch = log.clear_epoch();
        log.push("old".into(), false, vec![1]);
        log.clear();
        let new_clear_epoch = log.clear_epoch();
        log.push("new".into(), false, vec![2]);

        let mut pending = vec![(old_clear_epoch, packet(1)), (new_clear_epoch, packet(2))];
        let (display, analysis) = packets_for_clear_epoch(&mut pending, new_clear_epoch);

        assert_eq!(display.len(), 1);
        assert_eq!(display[0].bytes, [2]);
        assert_eq!(analysis.len(), 2);
        assert_eq!(analysis[0].bytes, [1]);
        assert!(pending.is_empty());
    }

    #[test]
    fn analysis_is_empty_when_display_packets_are_current() {
        let log = Log::default();
        let epoch = log.clear_epoch();
        let mut pending = vec![(epoch, packet(1)), (epoch, packet(2))];
        pending[1].1.tx = true;

        let (display, analysis) = packets_for_clear_epoch(&mut pending, epoch);

        assert_eq!(display.len(), 2);
        assert!(analysis.is_empty());
    }

    #[test]
    fn analysis_replays_only_rx_packets_when_clear_crosses_pending_batch() {
        let log = Log::default();
        let epoch = log.clear_epoch();
        let stale_epoch = epoch.wrapping_sub(1);
        let mut pending = vec![(stale_epoch, packet(1)), (stale_epoch, packet(2))];
        pending[1].1.tx = true;

        let (display, analysis) = packets_for_clear_epoch(&mut pending, epoch);

        assert!(display.is_empty());
        assert_eq!(analysis.len(), 1);
        assert!(!analysis[0].tx);
    }

    #[test]
    fn timer_stop_accounts_for_the_last_inflight_echo_without_a_rate_rebound() {
        let start = Instant::now();
        let mut rates = RateTracker::new(RATE_INTERVAL);
        rates.reset(0, 0, 1, start);
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(rates.sample(16, 16, 1, at(160)), Some((100, 100)));
        rates.timer_ended.store(true, Ordering::Release);
        assert_eq!(rates.sample(20, 20, 1, at(200)), None);
        assert_eq!(rates.sample(21, 21, 1, at(360)), Some((6, 6)));
        assert_eq!(rates.sample(21, 21, 1, at(520)), Some((0, 0)));
        assert_eq!(rates.sample(21, 21, 1, at(680)), None);
        rates.timer_ended.store(true, Ordering::Release);
        assert_eq!(rates.sample(21, 21, 1, at(700)), None);
        assert_eq!(rates.sample(37, 21, 1, at(860)), Some((100, 0)));
        assert_eq!(rates.sample(53, 21, 1, at(1020)), None);
    }

    #[test]
    fn rate_tracker_expires_stopped_tx_while_rx_remains_busy_for_every_stop_phase() {
        for stop_ms in (1100u64..=2100).step_by(10) {
            let start = Instant::now();
            let mut tracker = RateTracker::new(RATE_INTERVAL);
            tracker.reset(0, 0, 1, start);
            let mut shown = (0, 0);
            let mut zero_at = None;
            for ms in (10u64..=stop_ms + 1500).step_by(10) {
                let tx = ms.min(stop_ms) / 50 * 4;
                if let Some(update) = tracker.sample(ms, tx, 1, start + Duration::from_millis(ms)) {
                    shown = update;
                }
                if ms == stop_ms {
                    assert!(shown.1 > 0);
                }
                if ms > stop_ms && shown.1 == 0 {
                    zero_at.get_or_insert(ms);
                }
                if zero_at.is_some() {
                    assert_eq!(shown, (1000, 0), "stop={stop_ms}ms t={ms}ms");
                }
            }
            assert!(
                zero_at.is_some_and(|t| t <= stop_ms + 1000),
                "stop={stop_ms}ms zero={zero_at:?}"
            );
        }
    }

    #[test]
    fn rate_tracker_computes_throughput_and_zeroes_on_idle_or_clear() {
        let start = Instant::now();
        let mut tracker = RateTracker::new(Duration::from_secs(1));
        tracker.reset(0, 0, 1, start);

        assert_eq!(
            tracker.sample(500, 100, 1, start + Duration::from_millis(500)),
            None
        );
        assert_eq!(
            tracker.sample(1000, 250, 1, start + Duration::from_secs(1)),
            Some((1000, 250))
        );
        // Idle for another second emits (0, 0) once, then stays silent.
        assert_eq!(
            tracker.sample(1000, 250, 1, start + Duration::from_secs(2)),
            Some((0, 0))
        );
        assert_eq!(
            tracker.sample(1000, 250, 1, start + Duration::from_secs(3)),
            None
        );
        // Active again, then clear_epoch advances -> immediate zeroing.
        assert_eq!(
            tracker.sample(1500, 250, 1, start + Duration::from_secs(4)),
            Some((500, 0))
        );
        assert_eq!(
            tracker.sample(0, 0, 2, start + Duration::from_millis(4100)),
            Some((0, 0))
        );
    }

    #[test]
    fn pump_events_batches_opened_data_and_closed_via_mpsc_sink() {
        use chrono::Local;
        use std::sync::mpsc;

        let (ev_tx, ev_rx) = mpsc::channel();
        let (batch_tx, batch_rx) = mpsc::channel();
        let (mock_link, _sent_rx) = LinkHandle::mock_for_test();
        let log = Arc::new(Mutex::new(Log::default()));
        {
            let mut guard = log.lock().unwrap();
            guard.set_connection_generation(7);
            guard.push("stale".into(), false, vec![0xFF]);
        }
        let stop = Arc::new(AtomicBool::new(false));

        let pump_log = log.clone();
        let pump_plotter = Arc::new(Mutex::new(PlotterState::new(true, PlotProtocol::Auto)));
        let pump_auto = test_automation(Vec::new());
        let pump_stop = stop.clone();
        let handle = thread::spawn(move || {
            pump_events(PumpContext {
                session_id: "session-1".into(),
                generation: 7,
                events_rx: ev_rx,
                link: mock_link,
                log: pump_log,
                plotter: pump_plotter,
                automation: pump_auto,
                state: ConnectionState::new(false),
                preserve_log: false,
                was_reconnecting: false,
                stop: pump_stop,
                sink: test_sink(batch_tx),
            });
        });

        ev_tx.send(Event::Opened).unwrap();
        ev_tx
            .send(Event::Data(false, Local::now(), b"HELLO".to_vec()))
            .unwrap();
        ev_tx
            .send(Event::Data(true, Local::now(), b"OK".to_vec()))
            .unwrap();
        drop(ev_tx);
        handle.join().unwrap();

        let batches: Vec<SessionBatch> = batch_rx.try_iter().collect();
        assert!(
            batches
                .iter()
                .all(|b| b.session_id == "session-1" && b.generation == 7)
        );
        assert!(
            batches
                .iter()
                .flat_map(|b| b.events.iter())
                .any(|e| matches!(e, SessionEvent::Opened { reconnected: false }))
        );

        let packets: Vec<&Packet> = batches
            .iter()
            .flat_map(|b| b.events.iter())
            .filter_map(|e| match e {
                SessionEvent::Packets { packets, .. } => Some(packets.iter()),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0].bytes, b"HELLO");
        assert!(!packets[0].tx);
        assert_eq!(packets[1].bytes, b"OK");
        assert!(packets[1].tx);

        assert!(
            batches
                .iter()
                .flat_map(|b| b.events.iter())
                .any(|e| matches!(e, SessionEvent::Closed))
        );
    }

    #[test]
    fn pump_events_exits_without_flushing_when_generation_is_superseded() {
        use chrono::Local;
        use std::sync::mpsc;

        let (ev_tx, ev_rx) = mpsc::channel();
        let (batch_tx, batch_rx) = mpsc::channel();
        let (mock_link, _sent_rx) = LinkHandle::mock_for_test();
        let log = Arc::new(Mutex::new(Log::default()));
        log.lock().unwrap().set_connection_generation(2);
        let stop = Arc::new(AtomicBool::new(false));

        let pump_log = log.clone();
        let pump_plotter = Arc::new(Mutex::new(PlotterState::default()));
        let pump_auto = test_automation(Vec::new());
        let handle = thread::spawn(move || {
            pump_events(PumpContext {
                session_id: "session-stale".into(),
                generation: 1,
                events_rx: ev_rx,
                link: mock_link,
                log: pump_log,
                plotter: pump_plotter,
                automation: pump_auto,
                state: ConnectionState::new(false),
                preserve_log: true,
                was_reconnecting: false,
                stop,
                sink: test_sink(batch_tx),
            });
        });

        ev_tx
            .send(Event::Data(false, Local::now(), b"OLD".to_vec()))
            .unwrap();
        ev_tx.send(Event::Lost(5)).unwrap();
        drop(ev_tx);
        handle.join().unwrap();

        assert!(batch_rx.try_iter().next().is_none());
        let guard = log.lock().unwrap();
        assert!(guard.rows.is_empty());
        assert_eq!(guard.rx, 0);
        assert_eq!(guard.lost, 0);
    }

    #[test]
    fn pump_events_preserves_rx_analysis_across_clear_epoch() {
        use chrono::Local;
        use std::sync::mpsc;

        let (ev_tx, ev_rx) = mpsc::channel();
        let (batch_tx, batch_rx) = mpsc::channel();
        let (mock_link, _sent_rx) = LinkHandle::mock_for_test();
        let log = Arc::new(Mutex::new(Log::default()));
        log.lock().unwrap().set_connection_generation(3);
        let stop = Arc::new(AtomicBool::new(false));

        let pump_log = log.clone();
        let pump_plotter = Arc::new(Mutex::new(PlotterState::default()));
        let pump_auto = test_automation(Vec::new());
        let handle = thread::spawn(move || {
            pump_events(PumpContext {
                session_id: "session-clear".into(),
                generation: 3,
                events_rx: ev_rx,
                link: mock_link,
                log: pump_log,
                plotter: pump_plotter,
                automation: pump_auto,
                state: ConnectionState::new(false),
                preserve_log: true,
                was_reconnecting: false,
                stop,
                sink: test_sink(batch_tx),
            });
        });

        ev_tx
            .send(Event::Data(false, Local::now(), b"BEFORE".to_vec()))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        while log.lock().unwrap().rows.is_empty() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        log.lock().unwrap().clear();
        ev_tx
            .send(Event::Data(false, Local::now(), b"AFTER".to_vec()))
            .unwrap();
        drop(ev_tx);
        handle.join().unwrap();

        let mut saw_after_display = false;
        let mut saw_before_analysis = false;
        for batch in batch_rx.try_iter() {
            for event in batch.events {
                if let SessionEvent::Packets {
                    packets,
                    analysis_packets,
                    ..
                } = event
                {
                    if packets.iter().any(|p| p.bytes == b"AFTER") {
                        saw_after_display = true;
                    }
                    if analysis_packets.iter().any(|p| p.bytes == b"BEFORE")
                        || packets.iter().any(|p| p.bytes == b"BEFORE")
                    {
                        saw_before_analysis = true;
                    }
                }
            }
        }
        assert!(saw_after_display);
        assert!(saw_before_analysis);
    }

    #[test]
    fn clearing_the_plot_does_not_replay_old_log_rows_when_toggling_or_changing_protocol() {
        let manager = SessionManager::with_simulator(crate::simulator::Simulator::default());
        let id = "chart-clear";
        manager
            .configure_plotter(id, false, PlotProtocol::Text)
            .unwrap();
        let log = manager.inner.sessions.lock().unwrap()[id].log.clone();
        let old = log
            .lock()
            .unwrap()
            .push("first".into(), false, b"A=7\nA=99".to_vec());
        let open = |protocol| manager.configure_plotter(id, true, protocol).unwrap();
        assert_eq!(open(PlotProtocol::Text).series.samples.len(), 1);
        manager.clear_plotter(id).unwrap();
        // This packet arrived just before Clear. Its decoder was still
        // waiting on the plotter lock when the button was clicked.
        let plotter = manager.inner.sessions.lock().unwrap()[id].plotter.clone();
        assert!(plotter.lock().unwrap().push_packet(&old, false).is_empty());
        manager
            .configure_plotter(id, false, PlotProtocol::Text)
            .unwrap();
        assert!(open(PlotProtocol::Text).series.samples.is_empty());
        assert!(open(PlotProtocol::Auto).series.samples.is_empty());
        log.lock()
            .unwrap()
            .push("second".into(), false, b"A=3\n".to_vec());
        let fresh = open(PlotProtocol::Text);
        assert_eq!(fresh.series.samples.len(), 1);
        assert_eq!(fresh.series.samples[0].values, [Some(3.)]);
        assert_eq!(log.lock().unwrap().rows.len(), 2);
    }

    #[test]
    fn plot_bursts_queue_only_the_latest_visible_history() {
        let mut queue = VecDeque::new();
        let count = MAX_PLOT_SAMPLES as u64;
        let frames = |start: u64, end: u64| {
            (start..end)
                .map(|seq| PlotSample {
                    seq,
                    time: String::new(),
                    values: vec![Some(seq as f64)],
                })
                .collect()
        };
        queue_plot_samples(&mut queue, 4, frames(0, count));
        queue_plot_samples(&mut queue, 4, frames(count, 2 * count));
        queue_plot_samples(&mut queue, 5, frames(1, 4));
        assert_eq!(queue.len(), MAX_PLOT_SAMPLES);
        assert_eq!(queue.front().unwrap().1.seq, count + 3);
        let current: Vec<_> = queue
            .drain(..)
            .filter(|(epoch, _)| *epoch == 5)
            .map(|(_, sample)| sample.seq)
            .collect();
        assert_eq!(current, vec![1, 2, 3]);
    }

    #[test]
    fn pump_events_emits_plot_samples_and_configure_replays_history() {
        use chrono::Local;
        use std::sync::mpsc;

        let (ev_tx, ev_rx) = mpsc::channel();
        let (batch_tx, batch_rx) = mpsc::channel();
        let (mock_link, _sent_rx) = LinkHandle::mock_for_test();
        let log = Arc::new(Mutex::new(Log::default()));
        log.lock().unwrap().set_connection_generation(4);
        let plotter = Arc::new(Mutex::new(PlotterState::new(true, PlotProtocol::Text)));
        let pump_auto = test_automation(Vec::new());
        let stop = Arc::new(AtomicBool::new(false));

        let pump_log = log.clone();
        let pump_plotter = plotter.clone();
        let handle = thread::spawn(move || {
            pump_events(PumpContext {
                session_id: "session-plot".into(),
                generation: 4,
                events_rx: ev_rx,
                link: mock_link,
                log: pump_log,
                plotter: pump_plotter,
                automation: pump_auto,
                state: ConnectionState::new(false),
                preserve_log: true,
                was_reconnecting: false,
                stop,
                sink: test_sink(batch_tx),
            });
        });

        ev_tx
            .send(Event::Data(false, Local::now(), b"temp:25.5,".to_vec()))
            .unwrap();
        ev_tx
            .send(Event::Data(false, Local::now(), b"hum=60.0\n".to_vec()))
            .unwrap();
        drop(ev_tx);
        handle.join().unwrap();

        let mut plot_channels = Vec::new();
        let mut plot_samples = Vec::new();
        for batch in batch_rx.try_iter() {
            for ev in batch.events {
                if let SessionEvent::PlotSamples {
                    channels, samples, ..
                } = ev
                {
                    plot_channels = channels;
                    plot_samples.extend(samples);
                }
            }
        }
        assert_eq!(plot_channels, vec!["temp", "hum"]);
        assert_eq!(plot_samples.len(), 1);
        assert_eq!(plot_samples[0].values, vec![Some(25.5), Some(60.0)]);

        let mgr = SessionManager::with_simulator(crate::simulator::Simulator::default());
        mgr.configure_plotter("late", false, PlotProtocol::Auto)
            .unwrap();
        {
            let sessions = mgr.inner.sessions.lock().unwrap();
            let rec = sessions.get("late").unwrap();
            let mut l = rec.log.lock().unwrap();
            l.push("10:00:00.001".into(), false, b"1.5, 2.5\n".to_vec());
            l.push("10:00:00.002".into(), true, b"99, 99\n".to_vec());
        }
        let snapshot = mgr
            .configure_plotter("late", true, PlotProtocol::Text)
            .unwrap();
        assert_eq!(snapshot.series.channels, vec!["CH1", "CH2"]);
        assert_eq!(snapshot.series.samples.len(), 1);
        assert_eq!(
            snapshot.series.samples[0].values,
            vec![Some(1.5), Some(2.5)]
        );
        assert_eq!(
            mgr.plotter_csv("late").unwrap(),
            "seq,time,CH1,CH2\n1,10:00:00.001,1.5,2.5\n"
        );
    }

    #[test]
    fn pump_events_dispatches_auto_reply_and_reports_hits() {
        use chrono::Local;
        use std::sync::mpsc;

        let (ev_tx, ev_rx) = mpsc::channel();
        let (batch_tx, batch_rx) = mpsc::channel();
        let (mock_link, sent_rx) = LinkHandle::mock_for_test();
        let log = Arc::new(Mutex::new(Log::default()));
        log.lock().unwrap().set_connection_generation(9);
        let plotter = Arc::new(Mutex::new(PlotterState::default()));
        let rule = AutoReplyRule {
            id: "ar-1".into(),
            group: "默认规则集".into(),
            group_enabled: true,
            name: "ping".into(),
            enabled: true,
            match_mode: "text".into(),
            match_pattern: "PING".into(),
            reply_payload: "PONG".into(),
            reply_mode: 'T',
            reply_checksum: 'N',
            reply_ending: 1,
            delay_ms: 0,
        };
        let auto = test_automation(vec![rule]);
        {
            let mut guard = auto.0.lock().unwrap();
            guard.on_connect_opened(9, false);
            guard.set_auto_reply_enabled(true);
        }
        let stop = Arc::new(AtomicBool::new(false));

        let pump_log = log.clone();
        let handle = thread::spawn(move || {
            pump_events(PumpContext {
                session_id: "session-ar".into(),
                generation: 9,
                events_rx: ev_rx,
                link: mock_link,
                log: pump_log,
                plotter,
                automation: auto,
                state: ConnectionState::new(false),
                preserve_log: true,
                was_reconnecting: false,
                stop,
                sink: test_sink(batch_tx),
            });
        });

        ev_tx
            .send(Event::Data(false, Local::now(), b"PI".to_vec()))
            .unwrap();
        ev_tx
            .send(Event::Data(false, Local::now(), b"NG".to_vec()))
            .unwrap();
        let reply = sent_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(reply, b"PONG\r\n");

        drop(ev_tx);
        handle.join().unwrap();

        let saw_hit = batch_rx.try_iter().flat_map(|b| b.events.into_iter()).any(
            |ev| matches!(ev, SessionEvent::AutoReplyHits { hits, .. } if hits.get("ar-1") == Some(&1)),
        );
        assert!(saw_hit);
    }

    #[test]
    fn auto_send_dispatches_periodically_and_stops_immediately() {
        use std::sync::mpsc;

        let mgr = SessionManager::with_simulator(crate::simulator::Simulator::default());
        let (batch_tx, batch_rx) = mpsc::channel();
        let (mock_link, sent_rx) = LinkHandle::mock_for_test();
        {
            let mut sessions = mgr.inner.sessions.lock().unwrap();
            let mut rec = mgr.inner.new_record();
            rec.log.lock().unwrap().set_connection_generation(42);
            let state = ConnectionState::new(false);
            state.lock().unwrap().phase = Phase::Open;
            rec.active = Some(ActiveConnection {
                generation: 42,
                config: dummy_config("SIM:LOOP"),
                state,
                workers: Some(Workers {
                    link: mock_link,
                    stop_pump: Arc::new(AtomicBool::new(false)),
                    pump: thread::spawn(|| {}),
                }),
                sink: test_sink(batch_tx),
            });
            sessions.insert("s-auto".into(), rec);
        }

        mgr.start_auto_send("s-auto", b"AT\r\n".to_vec(), 15)
            .unwrap();
        let first = sent_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        let second = sent_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(first, b"AT\r\n");
        assert_eq!(second, b"AT\r\n");

        mgr.stop_auto_send("s-auto").unwrap();
        // Verify active/inactive state events were emitted cleanly.
        let events: Vec<SessionEvent> = batch_rx
            .try_iter()
            .flat_map(|b| b.events.into_iter())
            .collect();
        assert!(events.iter().any(|e| matches!(
            e,
            SessionEvent::AutoSendState {
                active: true,
                error: None
            }
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            SessionEvent::AutoSendState {
                active: false,
                error: None
            }
        )));
    }

    #[test]
    fn dequeued_reconnect_does_not_recreate_a_removed_session() {
        let mgr = SessionManager::with_simulator(crate::simulator::Simulator::default());
        let stale = ConnectionState::new(true);
        stale.lock().unwrap().phase = Phase::Reopening;
        mgr.set_session_auto_reply("gone", false).unwrap();
        mgr.remove_session("gone").unwrap();
        mgr.inner
            .spawn_connection("gone", &stale, true, true, Ok(()))
            .unwrap();
        assert!(!mgr.inner.sessions.lock().unwrap().contains_key("gone"));
    }

    #[test]
    fn failed_retirement_only_releases_its_own_pending_open() {
        let mgr = SessionManager::with_simulator(crate::simulator::Simulator::default());
        let current = ConnectionState::new(true);
        let stale = ConnectionState::new(true);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut record = mgr.inner.new_record();
        record.active = Some(ActiveConnection {
            generation: 7,
            config: dummy_config("SIM:LOOP"),
            state: current.clone(),
            workers: None,
            sink: test_sink(tx),
        });
        mgr.inner
            .sessions
            .lock()
            .unwrap()
            .insert("reused".into(), record);
        mgr.inner
            .spawn_connection("reused", &stale, true, true, Err("stale".into()))
            .unwrap();
        assert!(
            mgr.inner.sessions.lock().unwrap()["reused"]
                .active
                .is_some()
        );
        assert_eq!(
            mgr.inner
                .spawn_connection("reused", &current, false, false, Err("timeout".into())),
            Err("timeout".into())
        );
        assert!(
            mgr.inner.sessions.lock().unwrap()["reused"]
                .active
                .is_none()
        );
        assert!(matches!(
            rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn port_monitor_notifies_on_change_and_cancels_reconnect_when_disabled() {
        use std::sync::mpsc;

        let current_ports = Arc::new(Mutex::new(vec![PortInfo {
            name: "COM3".into(),
            description: "USB Serial".into(),
        }]));
        let provider_ports = current_ports.clone();
        let mgr =
            SessionManager::with_port_provider(move || provider_ports.lock().unwrap().clone());

        let (port_tx, port_rx) = mpsc::channel();
        mgr.start_port_monitor(Duration::from_millis(50), port_tx)
            .unwrap();

        let first = port_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].name, "COM3");

        // No change -> no duplicate push within 120ms.
        assert!(port_rx.recv_timeout(Duration::from_millis(120)).is_err());

        // Hardware change -> pushed immediately on next cycle / wake.
        current_ports.lock().unwrap().push(PortInfo {
            name: "COM8".into(),
            description: "USB Serial 2".into(),
        });
        let _ = mgr.refresh_ports_now();
        let second = port_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(second.len(), 2);

        // Simulate a session waiting to reconnect, then disabling auto_reconnect cancels it with Closed.
        let (batch_tx, batch_rx) = mpsc::channel();
        {
            let mut sessions = mgr.inner.sessions.lock().unwrap();
            let mut rec = mgr.inner.new_record();
            rec.log.lock().unwrap().set_connection_generation(99);
            let state = ConnectionState::new(true);
            state.lock().unwrap().phase = Phase::Reopening;
            rec.active = Some(ActiveConnection {
                generation: 99,
                state,
                config: dummy_config("SIM:LOOP"),
                workers: None,
                sink: test_sink(batch_tx),
            });
            sessions.insert("s-reconn".into(), rec);
        }

        mgr.set_session_auto_reconnect("s-reconn", false).unwrap();
        assert!(
            mgr.inner.sessions.lock().unwrap()["s-reconn"]
                .active
                .is_none()
        );
        let closed_batch = batch_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(
            closed_batch
                .events
                .iter()
                .any(|e| matches!(e, SessionEvent::Closed))
        );
    }
}
