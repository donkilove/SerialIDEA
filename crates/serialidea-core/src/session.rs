use crate::automation::{ReadyAutoReply, RxAutomationEngine, SequenceRunState, run_sequence_loop};
use crate::codec::{Log, Packet};
use crate::highlight::{self, CompiledHighlightRule, OwnedHighlightedLine};
use crate::link::{self, Config, Event, LineStates, LinkHandle, PortInfo};
use crate::plotter::{PlotProtocol, PlotSample, PlotterSnapshot, PlotterState};
use crate::rx_stream::TextEncoding;
use crate::settings::{self, AutoReplyRule, CommandSequence, HighlightRule};
use serde::Serialize;
use std::collections::HashMap;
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
/// Frontends (Tauri `Channel`, `iced` subscription channel, `mpsc::Sender`,
/// CLI/test closures) implement this trait to receive `SessionBatch` updates
/// without coupling `serialidea-core` to any UI framework.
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
    },
    AutoReplyHits {
        hits: HashMap<String, u64>,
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
const RATE_INTERVAL: Duration = Duration::from_millis(1000);
pub const DEFAULT_PORT_POLL_INTERVAL: Duration = Duration::from_millis(2000);

type SharedSink = Arc<Mutex<Box<dyn BatchSink>>>;
type AutoSendStopSignal = Arc<(Mutex<bool>, Condvar)>;
type AutoSendSlot = Arc<Mutex<Option<AutoSendStopSignal>>>;
type PortProvider = Arc<dyn Fn() -> Vec<PortInfo> + Send + Sync>;

fn send_to_sink(sink: &SharedSink, batch: SessionBatch) {
    if let Ok(guard) = sink.lock() {
        let _ = guard.send(batch);
    }
}

fn cancel_auto_send_slot(slot: &AutoSendSlot) -> bool {
    let signal = slot.lock().ok().and_then(|mut guard| guard.take());
    if let Some(stop) = signal {
        if let Ok(mut stopped) = stop.0.lock() {
            *stopped = true;
        }
        stop.1.notify_all();
        true
    } else {
        false
    }
}

struct ActiveConnection {
    generation: u64,
    link: LinkHandle,
    stop_pump: Arc<AtomicBool>,
    auto_send: AutoSendSlot,
    sink: SharedSink,
}

impl ActiveConnection {
    fn stop_and_wait(self) {
        cancel_auto_send_slot(&self.auto_send);
        self.stop_pump.store(true, Ordering::Release);
        self.link.close_and_wait(CLOSE_WAIT_TIMEOUT);
    }
}

#[derive(Clone)]
struct ReconnectRequest {
    session_id: String,
    generation: u64,
    config: Config,
    sink: SharedSink,
}

struct PortMonitorHandle {
    state: Arc<(Mutex<PortMonitorState>, Condvar)>,
}

struct PortMonitorState {
    stopped: bool,
    wake_seq: u64,
}

impl PortMonitorHandle {
    fn stop(&self) {
        if let Ok(mut guard) = self.state.0.lock() {
            guard.stopped = true;
        }
        self.state.1.notify_all();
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
    auto_reconnect: Arc<AtomicBool>,
    // The pump captures the original open parameters, while framing can change
    // at runtime. Keep the live override with the session until a manual open.
    framing: Option<(char, u64)>,
    active: Option<ActiveConnection>,
}

type PendingPacket = (u64, Packet);
type PendingPlotSample = (u64, PlotSample);

/// Lock hierarchy (always acquire in this order to prevent deadlock):
/// `sessions` -> `log` -> `plotter` -> `automation` -> `auto_send` -> `waiting_reconnect` -> `port_monitor` -> `sink`.
struct SessionManagerInner {
    sessions: Mutex<HashMap<String, SessionRecord>>,
    auto_reply_rules: Mutex<Vec<AutoReplyRule>>,
    compiled_highlights: Mutex<Vec<CompiledHighlightRule>>,
    waiting_reconnect: Arc<Mutex<HashMap<String, ReconnectRequest>>>,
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
            waiting_reconnect: Arc::new(Mutex::new(HashMap::new())),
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
            auto_reconnect: Arc::new(AtomicBool::new(true)),
            framing: None,
            active: None,
        }
    }

    fn spawn_connection(
        &self,
        session_id: String,
        generation: u64,
        mut config: Config,
        preserve_log: bool,
        was_reconnecting: bool,
        shared_sink: SharedSink,
    ) -> Result<(), String> {
        let (prev_active, log, plotter, automation, auto_reconnect) = {
            let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
            // A manual connect creates its record before entering this function.
            // A monitor may have dequeued a reconnect just before the user closed
            // the tab. Neither case should resurrect an already removed session.
            let Some(record) = sessions.get_mut(&session_id) else {
                return Ok(());
            };
            if was_reconnecting {
                let valid = record
                    .log
                    .lock()
                    .map(|g| g.connection_generation() == generation)
                    .unwrap_or(false)
                    && record.auto_reconnect.load(Ordering::Acquire);
                if !valid {
                    return Ok(());
                }
            } else {
                record.framing = None;
                record
                    .log
                    .lock()
                    .map_err(|_| "日志锁异常")?
                    .set_connection_generation(generation);
            }
            if let Ok(mut auto) = record.automation.0.lock() {
                auto.cancel_sequence();
            }
            record.automation.1.notify_all();
            if let Ok(mut waiting) = self.waiting_reconnect.lock() {
                waiting.remove(&session_id);
            }
            (
                record.active.take(),
                record.log.clone(),
                record.plotter.clone(),
                record.automation.clone(),
                record.auto_reconnect.clone(),
            )
        };

        // Wait for any prior serial-io thread to drop its exclusive OS COM port handle
        // outside the sessions lock so rapid disconnect/reconnect cannot race with ERROR_ACCESS_DENIED.
        if let Some(prev) = prev_active {
            prev.stop_and_wait();
        }

        // Re-check that no disconnect or newer connect superseded this generation
        // while we were waiting for the prior port handle to close.
        let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let Some(record) = sessions.get_mut(&session_id) else {
            return Ok(());
        };
        let still_current = record
            .log
            .lock()
            .map_err(|_| "日志锁异常")?
            .connection_generation()
            == generation;
        if !still_current || (was_reconnecting && !record.auto_reconnect.load(Ordering::Acquire)) {
            return Ok(());
        }

        if let Some((mode, timeout)) = record.framing {
            config.frame_mode = mode;
            config.frame_timeout_ms = timeout;
        }
        let (handle, events) = link::open_on(config.clone(), self.simulator.clone()).split();
        let stop_pump = Arc::new(AtomicBool::new(false));
        let auto_send: AutoSendSlot = Arc::new(Mutex::new(None));

        record.active = Some(ActiveConnection {
            generation,
            link: handle.clone(),
            stop_pump: stop_pump.clone(),
            auto_send: auto_send.clone(),
            sink: shared_sink.clone(),
        });

        let pump_session_id = session_id.clone();
        let waiting_reconnect = self.waiting_reconnect.clone();

        thread::Builder::new()
            .name(format!("serial-pump-{session_id}"))
            .spawn(move || {
                pump_events(PumpContext {
                    session_id: pump_session_id,
                    generation,
                    config,
                    events_rx: events,
                    link: handle,
                    log,
                    plotter,
                    automation,
                    auto_send,
                    auto_reconnect,
                    waiting_reconnect,
                    preserve_log,
                    was_reconnecting,
                    stop: stop_pump,
                    sink: shared_sink,
                });
            })
            .map_err(|err| format!("无法启动事件推送线程：{err}"))?;

        Ok(())
    }

    fn process_reconnects_for_ports(&self, ports: &[PortInfo]) {
        let ready: Vec<ReconnectRequest> = {
            let Ok(mut waiting) = self.waiting_reconnect.lock() else {
                return;
            };
            let matching_ids: Vec<String> = waiting
                .iter()
                .filter(|(_, req)| ports.iter().any(|p| p.name == req.config.port))
                .map(|(id, _)| id.clone())
                .collect();
            matching_ids
                .into_iter()
                .filter_map(|id| waiting.remove(&id))
                .collect()
        };

        for req in ready {
            let _ = self.spawn_connection(
                req.session_id,
                req.generation,
                req.config,
                true,
                true,
                req.sink,
            );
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
        if let Ok(mut slot) = self.inner.port_monitor.lock()
            && let Some(handle) = slot.take()
        {
            handle.stop();
        }
    }

    #[cfg(test)]
    fn with_port_provider<F>(provider: F) -> Self
    where
        F: Fn() -> Vec<PortInfo> + Send + Sync + 'static,
    {
        Self {
            inner: Arc::new(SessionManagerInner::new(Arc::new(provider), None)),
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
        {
            let mut slot = self
                .inner
                .port_monitor
                .lock()
                .map_err(|_| "串口监控锁异常")?;
            if let Some(prev) = slot.take() {
                prev.stop();
            }
            *slot = Some(PortMonitorHandle {
                state: state.clone(),
            });
        }

        let inner = self.inner.clone();
        thread::Builder::new()
            .name("serial-port-monitor".into())
            .spawn(move || {
                let mut last_ports: Option<Vec<PortInfo>> = None;
                let mut seen_wake_seq = 0u64;
                loop {
                    let ports = (inner.port_provider)();
                    if last_ports.as_ref() != Some(&ports) {
                        if sink.send(ports.clone()).is_err() {
                            return;
                        }
                        last_ports = Some(ports.clone());
                    }
                    inner.process_reconnects_for_ports(&ports);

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
        {
            let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let record = sessions
                .entry(session_id.clone())
                .or_insert_with(|| self.inner.new_record());
            record
                .auto_reconnect
                .store(auto_reconnect, Ordering::Release);
        }
        let shared_sink: SharedSink = Arc::new(Mutex::new(Box::new(sink)));
        self.inner.spawn_connection(
            session_id,
            generation,
            config,
            preserve_log,
            false,
            shared_sink,
        )
    }

    pub fn set_session_auto_reconnect(
        &self,
        session_id: &str,
        enabled: bool,
    ) -> Result<(), String> {
        let cancelled = {
            let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let record = sessions
                .entry(session_id.to_string())
                .or_insert_with(|| self.inner.new_record());
            record.auto_reconnect.store(enabled, Ordering::Release);
            if !enabled {
                let req = self
                    .inner
                    .waiting_reconnect
                    .lock()
                    .ok()
                    .and_then(|mut waiting| waiting.remove(session_id));
                if req.is_some() {
                    let clear_epoch = record
                        .log
                        .lock()
                        .map(|mut log| {
                            log.set_connection_generation(0);
                            log.clear_epoch()
                        })
                        .unwrap_or(0);
                    req.map(|r| (r, clear_epoch))
                } else {
                    None
                }
            } else {
                None
            }
        };

        if let Some((req, clear_epoch)) = cancelled {
            send_to_sink(
                &req.sink,
                SessionBatch {
                    session_id: req.session_id,
                    generation: req.generation,
                    clear_epoch,
                    events: vec![SessionEvent::Closed],
                },
            );
        }
        Ok(())
    }

    pub fn disconnect(&self, session_id: &str) -> Result<(), String> {
        let (prev, automation) = {
            let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            if let Ok(mut waiting) = self.inner.waiting_reconnect.lock() {
                waiting.remove(session_id);
            }
            if let Some(record) = sessions.get_mut(session_id) {
                if let Ok(mut log) = record.log.lock() {
                    log.set_connection_generation(0);
                }
                (record.active.take(), Some(record.automation.clone()))
            } else {
                (None, None)
            }
        };
        if let Some(auto) = automation {
            if let Ok(mut guard) = auto.0.lock() {
                guard.on_disconnect();
            }
            auto.1.notify_all();
        }
        if let Some(active) = prev {
            active.stop_and_wait();
        }
        Ok(())
    }

    pub fn remove_session(&self, session_id: &str) -> Result<(), String> {
        let (prev, automation) = {
            let mut sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            if let Ok(mut waiting) = self.inner.waiting_reconnect.lock() {
                waiting.remove(session_id);
            }
            sessions
                .remove(session_id)
                .map_or((None, None), |mut record| {
                    if let Ok(mut log) = record.log.lock() {
                        log.set_connection_generation(0);
                    }
                    (record.active.take(), Some(record.automation))
                })
        };
        if let Some(auto) = automation {
            if let Ok(mut guard) = auto.0.lock() {
                guard.on_disconnect();
            }
            auto.1.notify_all();
        }
        if let Some(active) = prev {
            active.stop_and_wait();
        }
        Ok(())
    }

    fn get_link(&self, session_id: &str) -> Result<LinkHandle, String> {
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        sessions
            .get(session_id)
            .and_then(|record| record.active.as_ref())
            .map(|active| active.link.clone())
            .ok_or_else(|| "请先连接串口".into())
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
        let (generation, link, sink, log, auto_send_slot) = {
            let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let record = sessions
                .get(session_id)
                .ok_or_else(|| "请先连接串口".to_string())?;
            let active = record
                .active
                .as_ref()
                .ok_or_else(|| "请先连接串口".to_string())?;
            let file_sending = record
                .automation
                .0
                .lock()
                .map(|g| g.file_sending())
                .unwrap_or(false);
            if file_sending {
                return Err("文件发送进行中，请等待完成或先停止文件发送".into());
            }
            (
                active.generation,
                active.link.clone(),
                active.sink.clone(),
                record.log.clone(),
                active.auto_send.clone(),
            )
        };

        // Cancel any previous timer on this session before starting the new one.
        let stop_signal: AutoSendStopSignal = Arc::new((Mutex::new(false), Condvar::new()));
        {
            let mut guard = auto_send_slot.lock().map_err(|_| "定时发送状态锁异常")?;
            if let Some(prev) = guard.replace(stop_signal.clone()) {
                if let Ok(mut stopped) = prev.0.lock() {
                    *stopped = true;
                }
                prev.1.notify_all();
            }
        }

        let clear_epoch = log.lock().map(|g| g.clear_epoch()).unwrap_or(0);
        send_to_sink(
            &sink,
            SessionBatch {
                session_id: session_id.to_string(),
                generation,
                clear_epoch,
                events: vec![SessionEvent::AutoSendState {
                    active: true,
                    error: None,
                }],
            },
        );

        let interval = Duration::from_millis(interval_ms);
        let loop_session_id = session_id.to_string();
        let slot_for_thread = auto_send_slot;
        thread::Builder::new()
            .name(format!("serial-autosend-{session_id}"))
            .spawn(move || {
                let mut next_tick = Instant::now() + interval;
                loop {
                    let now = Instant::now();
                    let wait = next_tick.saturating_duration_since(now);
                    let stopped = {
                        let Ok(guard) = stop_signal.0.lock() else {
                            break;
                        };
                        if *guard {
                            true
                        } else if !wait.is_zero() {
                            match stop_signal.1.wait_timeout(guard, wait) {
                                Ok((g, _)) => *g,
                                Err(_) => true,
                            }
                        } else {
                            false
                        }
                    };
                    if stopped {
                        break;
                    }

                    let (still_current, cur_epoch) = log
                        .lock()
                        .map(|g| (g.connection_generation() == generation, g.clear_epoch()))
                        .unwrap_or((false, 0));
                    if !still_current {
                        break;
                    }

                    if let Err(err) = link.send(wire_bytes.clone()) {
                        if let Ok(mut slot) = slot_for_thread.lock()
                            && slot
                                .as_ref()
                                .is_some_and(|cur| Arc::ptr_eq(cur, &stop_signal))
                        {
                            slot.take();
                        }
                        send_to_sink(
                            &sink,
                            SessionBatch {
                                session_id: loop_session_id,
                                generation,
                                clear_epoch: cur_epoch,
                                events: vec![SessionEvent::AutoSendState {
                                    active: false,
                                    error: Some(err),
                                }],
                            },
                        );
                        break;
                    }

                    let after_send = Instant::now();
                    next_tick += interval;
                    if next_tick < after_send {
                        next_tick = after_send + interval;
                    }
                }
            })
            .map_err(|err| format!("无法启动定时发送线程：{err}"))?;

        Ok(())
    }

    pub fn stop_auto_send(&self, session_id: &str) -> Result<(), String> {
        let emit_target = {
            let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            if let Some(record) = sessions.get(session_id)
                && let Some(active) = record.active.as_ref()
                && cancel_auto_send_slot(&active.auto_send)
            {
                let clear_epoch = record.log.lock().map(|g| g.clear_epoch()).unwrap_or(0);
                Some((active.generation, clear_epoch, active.sink.clone()))
            } else {
                None
            }
        };
        if let Some((generation, clear_epoch, sink)) = emit_target {
            send_to_sink(
                &sink,
                SessionBatch {
                    session_id: session_id.to_string(),
                    generation,
                    clear_epoch,
                    events: vec![SessionEvent::AutoSendState {
                        active: false,
                        error: None,
                    }],
                },
            );
        }
        Ok(())
    }

    pub fn send_file(&self, session_id: &str, path: PathBuf) -> Result<(), String> {
        let (link, automation, stopped_auto_send) = {
            let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let record = sessions
                .get(session_id)
                .ok_or_else(|| "请先连接串口".to_string())?;
            let active = record
                .active
                .as_ref()
                .ok_or_else(|| "请先连接串口".to_string())?;
            let emit = if cancel_auto_send_slot(&active.auto_send) {
                let clear_epoch = record.log.lock().map(|g| g.clear_epoch()).unwrap_or(0);
                Some((active.generation, clear_epoch, active.sink.clone()))
            } else {
                None
            };
            (active.link.clone(), record.automation.clone(), emit)
        };
        if let Some((generation, clear_epoch, sink)) = stopped_auto_send {
            send_to_sink(
                &sink,
                SessionBatch {
                    session_id: session_id.to_string(),
                    generation,
                    clear_epoch,
                    events: vec![SessionEvent::AutoSendState {
                        active: false,
                        error: None,
                    }],
                },
            );
        }
        if let Ok(mut guard) = automation.0.lock() {
            guard.set_file_sending(true);
            guard.cancel_sequence();
        }
        automation.1.notify_all();
        if let Err(err) = link.send_file(path) {
            if let Ok(mut guard) = automation.0.lock() {
                guard.set_file_sending(false);
            }
            return Err(err);
        }
        Ok(())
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
        if let Some(active) = &record.active
            && !self
                .inner
                .waiting_reconnect
                .lock()
                .map_err(|_| "重连状态锁异常")?
                .contains_key(session_id)
        {
            active.link.set_framing(mode, timeout_ms)?;
        }
        record.framing = Some((mode, timeout_ms));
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
                if !packet.tx {
                    plotter.push_rx(&packet.time, &packet.bytes);
                }
            }
        }
        Ok(plotter.snapshot())
    }

    pub fn clear_plotter(&self, session_id: &str) -> Result<u64, String> {
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let Some(record) = sessions.get(session_id) else {
            return Ok(0);
        };
        let mut plotter = record.plotter.lock().map_err(|_| "波形状态锁异常")?;
        plotter.clear();
        Ok(plotter.epoch())
    }

    pub fn plotter_csv(&self, session_id: &str) -> Result<String, String> {
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        if let Some(record) = sessions.get(session_id) {
            let plotter = record.plotter.lock().map_err(|_| "波形状态锁异常")?;
            Ok(plotter.series().to_csv())
        } else {
            Ok("seq,time\n".into())
        }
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
        let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
        if let Some(record) = sessions.get(session_id)
            && let Ok(mut guard) = record.automation.0.lock()
        {
            let _ = guard.reset_hits();
        }
        Ok(())
    }

    pub fn start_sequence(
        &self,
        session_id: &str,
        sequence: CommandSequence,
    ) -> Result<(), String> {
        if !sequence.steps.iter().any(|s| s.enabled) {
            return Err("该序列没有已启用的步骤".into());
        }
        let (generation, link, sink, log, automation, stopped_auto_send) = {
            let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let record = sessions
                .get(session_id)
                .ok_or_else(|| "请先连接串口后再运行序列".to_string())?;
            let active = record
                .active
                .as_ref()
                .ok_or_else(|| "请先连接串口后再运行序列".to_string())?;
            let file_sending = record
                .automation
                .0
                .lock()
                .map(|g| g.file_sending())
                .unwrap_or(false);
            if file_sending {
                return Err("文件发送期间无法运行序列".into());
            }
            let emit = if cancel_auto_send_slot(&active.auto_send) {
                let clear_epoch = record.log.lock().map(|g| g.clear_epoch()).unwrap_or(0);
                Some((active.generation, clear_epoch, active.sink.clone()))
            } else {
                None
            };
            (
                active.generation,
                active.link.clone(),
                active.sink.clone(),
                record.log.clone(),
                record.automation.clone(),
                emit,
            )
        };
        if let Some((gen_id, clear_epoch, target_sink)) = stopped_auto_send {
            send_to_sink(
                &target_sink,
                SessionBatch {
                    session_id: session_id.to_string(),
                    generation: gen_id,
                    clear_epoch,
                    events: vec![SessionEvent::AutoSendState {
                        active: false,
                        error: None,
                    }],
                },
            );
        }

        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut guard = automation.0.lock().map_err(|_| "自动化状态锁异常")?;
            guard.register_sequence_cancel(cancel.clone());
        }
        automation.1.notify_all();

        let seq_session_id = session_id.to_string();
        thread::Builder::new()
            .name(format!("serial-seq-{session_id}"))
            .spawn(move || {
                run_sequence_loop(
                    sequence,
                    automation,
                    cancel,
                    move |bytes| link.send(bytes),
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
            .map_err(|err| format!("无法启动序列线程：{err}"))?;

        Ok(())
    }

    pub fn stop_sequence(&self, session_id: &str) -> Result<(), String> {
        let automation = {
            let sessions = self.inner.sessions.lock().map_err(|_| "会话状态锁异常")?;
            sessions
                .get(session_id)
                .map(|record| record.automation.clone())
        };
        if let Some(auto) = automation {
            if let Ok(mut guard) = auto.0.lock() {
                guard.cancel_sequence();
            }
            auto.1.notify_all();
        }
        Ok(())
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
            pending_events.push(SessionEvent::AutoReplyHits { hits });
            dispatched = true;
        }
    }
    dispatched
}

struct RateTracker {
    interval: Duration,
    last_ts: Instant,
    last_rx: u64,
    last_tx: u64,
    last_clear_epoch: u64,
    emitted_rx: u64,
    emitted_tx: u64,
}

impl RateTracker {
    fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_ts: Instant::now(),
            last_rx: 0,
            last_tx: 0,
            last_clear_epoch: 0,
            emitted_rx: 0,
            emitted_tx: 0,
        }
    }

    fn reset(&mut self, rx: u64, tx: u64, clear_epoch: u64, now: Instant) {
        self.last_ts = now;
        self.last_rx = rx;
        self.last_tx = tx;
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
        let elapsed = now.duration_since(self.last_ts);
        if elapsed < self.interval {
            return None;
        }
        let dt = elapsed.as_secs_f64().max(0.001);
        let rx_rate = ((rx.saturating_sub(self.last_rx)) as f64 / dt).round() as u64;
        let tx_rate = ((tx.saturating_sub(self.last_tx)) as f64 / dt).round() as u64;
        self.last_ts = now;
        self.last_rx = rx;
        self.last_tx = tx;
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
    config: Config,
    events_rx: Receiver<Event>,
    link: LinkHandle,
    log: Arc<Mutex<Log>>,
    plotter: Arc<Mutex<PlotterState>>,
    automation: Arc<(Mutex<RxAutomationEngine>, Condvar)>,
    auto_send: AutoSendSlot,
    auto_reconnect: Arc<AtomicBool>,
    waiting_reconnect: Arc<Mutex<HashMap<String, ReconnectRequest>>>,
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
        config,
        events_rx,
        link,
        log,
        plotter,
        automation,
        auto_send,
        auto_reconnect,
        waiting_reconnect,
        preserve_log,
        was_reconnecting,
        stop,
        sink,
    } = ctx;

    let mut pending_packets: Vec<PendingPacket> = Vec::with_capacity(64);
    let mut pending_plot_samples: Vec<PendingPlotSample> = Vec::with_capacity(64);
    let mut pending_events: Vec<SessionEvent> = Vec::with_capacity(8);
    let mut last_flush = Instant::now();
    let mut had_opened = was_reconnecting;
    let mut rate_tracker = RateTracker::new(RATE_INTERVAL);
    if let Ok(guard) = log.lock() {
        rate_tracker.reset(guard.rx, guard.tx, guard.clear_epoch(), Instant::now());
    }

    let flush = |packets: &mut Vec<PendingPacket>,
                 plot_samples: &mut Vec<PendingPlotSample>,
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
            let filtered: Vec<PlotSample> = std::mem::take(plot_samples)
                .into_iter()
                .filter_map(|(sample_epoch, sample)| {
                    (sample_epoch == current_epoch).then_some(sample)
                })
                .collect();
            if !filtered.is_empty() {
                events.push(SessionEvent::PlotSamples {
                    channels: p_guard.series().channels.clone(),
                    samples: filtered,
                    plot_epoch: current_epoch,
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

    while !stop.load(Ordering::Acquire) {
        let wait_timeout = automation
            .0
            .lock()
            .map(|guard| guard.next_reply_wait(Instant::now(), FLUSH_INTERVAL))
            .unwrap_or(FLUSH_INTERVAL);

        match events_rx.recv_timeout(wait_timeout) {
            Ok(event) => {
                let mut urgent = false;
                match event {
                    Event::Opened => {
                        let opened_snapshot = log.lock().ok().and_then(|mut guard| {
                            if guard.connection_generation() != generation {
                                return None;
                            }
                            if !preserve_log {
                                guard.clear();
                            }
                            Some((guard.rx, guard.tx, guard.clear_epoch()))
                        });
                        let Some((rx, tx, epoch)) = opened_snapshot else {
                            return;
                        };
                        had_opened = true;
                        rate_tracker.reset(rx, tx, epoch, Instant::now());
                        if !preserve_log && let Ok(mut p_guard) = plotter.lock() {
                            p_guard.clear();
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
                            push_for_generation(
                                &mut guard,
                                generation,
                                tx,
                                time.format("%H:%M:%S%.3f").to_string(),
                                bytes,
                            )
                        });
                        if let Some(packet_entry) = pending {
                            if !tx {
                                if let Ok(mut p_guard) = plotter.lock()
                                    && p_guard.enabled()
                                {
                                    let plot_epoch = p_guard.epoch();
                                    for sample in
                                        p_guard.push_rx(&packet_entry.1.time, &packet_entry.1.bytes)
                                    {
                                        pending_plot_samples.push((plot_epoch, sample));
                                    }
                                }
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
                        pending_events.push(SessionEvent::CaptureState { active, error });
                        urgent = true;
                    }
                    Event::Error(message) => {
                        cancel_auto_send_slot(&auto_send);
                        if let Ok(mut a_guard) = automation.0.lock() {
                            a_guard.on_disconnect();
                        }
                        automation.1.notify_all();
                        let still_current = log
                            .lock()
                            .map(|g| g.connection_generation() == generation)
                            .unwrap_or(false);
                        if still_current
                            && !stop.load(Ordering::Acquire)
                            && had_opened
                            && auto_reconnect.load(Ordering::Acquire)
                        {
                            if let Ok(mut waiting) = waiting_reconnect.lock() {
                                waiting.insert(
                                    session_id.clone(),
                                    ReconnectRequest {
                                        session_id: session_id.clone(),
                                        generation,
                                        config,
                                        sink: sink.clone(),
                                    },
                                );
                            }
                            pending_events.push(SessionEvent::Reconnecting {
                                message: Some(message),
                            });
                        } else {
                            pending_events.push(SessionEvent::Error { message });
                        }
                        let _ = flush(
                            &mut pending_packets,
                            &mut pending_plot_samples,
                            &mut pending_events,
                            &log,
                            &plotter,
                            had_loss_update,
                        );
                        return;
                    }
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
            Err(RecvTimeoutError::Disconnected) => {
                cancel_auto_send_slot(&auto_send);
                if let Ok(mut a_guard) = automation.0.lock() {
                    a_guard.on_disconnect();
                }
                automation.1.notify_all();
                let still_current = flush(
                    &mut pending_packets,
                    &mut pending_plot_samples,
                    &mut pending_events,
                    &log,
                    &plotter,
                    had_loss_update,
                );
                if still_current && !stop.load(Ordering::Acquire) {
                    let clear_epoch = log.lock().map(|guard| guard.clear_epoch()).unwrap_or(0);
                    if had_opened && auto_reconnect.load(Ordering::Acquire) {
                        if let Ok(mut waiting) = waiting_reconnect.lock() {
                            waiting.insert(
                                session_id.clone(),
                                ReconnectRequest {
                                    session_id: session_id.clone(),
                                    generation,
                                    config,
                                    sink: sink.clone(),
                                },
                            );
                        }
                        send_to_sink(
                            &sink,
                            SessionBatch {
                                session_id: session_id.clone(),
                                generation,
                                clear_epoch,
                                events: vec![SessionEvent::Reconnecting { message: None }],
                            },
                        );
                    } else {
                        send_to_sink(
                            &sink,
                            SessionBatch {
                                session_id: session_id.clone(),
                                generation,
                                clear_epoch,
                                events: vec![SessionEvent::Closed],
                            },
                        );
                    }
                }
                return;
            }
        }
    }

    cancel_auto_send_slot(&auto_send);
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
                config: dummy_config("COM1"),
                events_rx: ev_rx,
                link: mock_link,
                log: pump_log,
                plotter: pump_plotter,
                automation: pump_auto,
                auto_send: Arc::new(Mutex::new(None)),
                auto_reconnect: Arc::new(AtomicBool::new(false)),
                waiting_reconnect: Arc::new(Mutex::new(HashMap::new())),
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
                config: dummy_config("COM1"),
                events_rx: ev_rx,
                link: mock_link,
                log: pump_log,
                plotter: pump_plotter,
                automation: pump_auto,
                auto_send: Arc::new(Mutex::new(None)),
                auto_reconnect: Arc::new(AtomicBool::new(false)),
                waiting_reconnect: Arc::new(Mutex::new(HashMap::new())),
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
                config: dummy_config("COM1"),
                events_rx: ev_rx,
                link: mock_link,
                log: pump_log,
                plotter: pump_plotter,
                automation: pump_auto,
                auto_send: Arc::new(Mutex::new(None)),
                auto_reconnect: Arc::new(AtomicBool::new(false)),
                waiting_reconnect: Arc::new(Mutex::new(HashMap::new())),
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
                config: dummy_config("COM1"),
                events_rx: ev_rx,
                link: mock_link,
                log: pump_log,
                plotter: pump_plotter,
                automation: pump_auto,
                auto_send: Arc::new(Mutex::new(None)),
                auto_reconnect: Arc::new(AtomicBool::new(false)),
                waiting_reconnect: Arc::new(Mutex::new(HashMap::new())),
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

        let mgr = SessionManager::default();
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
                config: dummy_config("COM1"),
                events_rx: ev_rx,
                link: mock_link,
                log: pump_log,
                plotter,
                automation: auto,
                auto_send: Arc::new(Mutex::new(None)),
                auto_reconnect: Arc::new(AtomicBool::new(false)),
                waiting_reconnect: Arc::new(Mutex::new(HashMap::new())),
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
            |ev| matches!(ev, SessionEvent::AutoReplyHits { hits } if hits.get("ar-1") == Some(&1)),
        );
        assert!(saw_hit);
    }

    #[test]
    fn auto_send_dispatches_periodically_and_stops_immediately() {
        use std::sync::mpsc;

        let mgr = SessionManager::default();
        let (batch_tx, batch_rx) = mpsc::channel();
        let (mock_link, sent_rx) = LinkHandle::mock_for_test();
        {
            let mut sessions = mgr.inner.sessions.lock().unwrap();
            let mut rec = mgr.inner.new_record();
            rec.log.lock().unwrap().set_connection_generation(42);
            rec.active = Some(ActiveConnection {
                generation: 42,
                link: mock_link,
                stop_pump: Arc::new(AtomicBool::new(false)),
                auto_send: Arc::new(Mutex::new(None)),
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
        let (tx, rx) = std::sync::mpsc::channel();
        mgr.set_session_auto_reconnect("gone", true).unwrap();
        mgr.remove_session("gone").unwrap();
        mgr.inner
            .spawn_connection(
                "gone".into(),
                99,
                dummy_config("SIM:LOOP"),
                true,
                true,
                test_sink(tx),
            )
            .unwrap();
        assert!(!mgr.inner.sessions.lock().unwrap().contains_key("gone"));
        assert!(rx.try_recv().is_err());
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
            let rec = mgr.inner.new_record();
            rec.log.lock().unwrap().set_connection_generation(99);
            sessions.insert("s-reconn".into(), rec);
        }
        mgr.inner.waiting_reconnect.lock().unwrap().insert(
            "s-reconn".into(),
            ReconnectRequest {
                session_id: "s-reconn".into(),
                generation: 99,
                config: dummy_config("COM99"),
                sink: test_sink(batch_tx),
            },
        );

        mgr.set_session_auto_reconnect("s-reconn", false).unwrap();
        assert!(
            !mgr.inner
                .waiting_reconnect
                .lock()
                .unwrap()
                .contains_key("s-reconn")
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
