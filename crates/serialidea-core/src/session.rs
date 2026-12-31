use crate::automation::{ReadyAutoReply, RxAutomationEngine, SequenceRunState, run_sequence_loop};
use crate::codec::{Log, Packet};
use crate::link::{self, Config, Event, LineStates, LinkHandle};
use crate::plotter::{PlotProtocol, PlotSample, PlotterSnapshot, PlotterState};
use crate::rx_stream::TextEncoding;
use crate::settings::{self, AutoReplyRule, CommandSequence};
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

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SessionEvent {
    Opened,
    Packets {
        packets: Vec<Packet>,
        analysis_packets: Vec<Packet>,
        rx: u64,
        tx: u64,
        lost: u64,
        expired: u64,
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
    SequenceStatus {
        running: bool,
        state: Option<SequenceRunState>,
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

type SharedSink = Arc<Mutex<Box<dyn BatchSink>>>;

fn send_to_sink(sink: &SharedSink, batch: SessionBatch) {
    if let Ok(guard) = sink.lock() {
        let _ = guard.send(batch);
    }
}

struct ActiveConnection {
    generation: u64,
    link: LinkHandle,
    stop_pump: Arc<AtomicBool>,
    sink: SharedSink,
}

impl ActiveConnection {
    fn stop_and_wait(self) {
        self.stop_pump.store(true, Ordering::Release);
        self.link.close_and_wait(CLOSE_WAIT_TIMEOUT);
    }
}

struct SessionRecord {
    log: Arc<Mutex<Log>>,
    plotter: Arc<Mutex<PlotterState>>,
    automation: Arc<(Mutex<RxAutomationEngine>, Condvar)>,
    active: Option<ActiveConnection>,
}

type PendingPacket = (u64, Packet);
type PendingPlotSample = (u64, PlotSample);

pub struct SessionManager {
    sessions: Mutex<HashMap<String, SessionRecord>>,
    auto_reply_rules: Mutex<Vec<AutoReplyRule>>,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            auto_reply_rules: Mutex::new(settings::load_auto_replies()),
        }
    }
}

impl SessionManager {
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

    pub fn connect(
        &self,
        session_id: String,
        generation: u64,
        config: Config,
        preserve_log: bool,
        sink: impl BatchSink,
    ) -> Result<(), String> {
        // Step 1: Mark the new generation and detach any prior connection while holding the lock.
        let (prev_active, log, plotter, automation) = {
            let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let record = sessions
                .entry(session_id.clone())
                .or_insert_with(|| self.new_record());
            record
                .log
                .lock()
                .map_err(|_| "日志锁异常")?
                .set_connection_generation(generation);
            if let Ok(mut auto) = record.automation.0.lock() {
                auto.cancel_sequence();
            }
            record.automation.1.notify_all();
            (
                record.active.take(),
                record.log.clone(),
                record.plotter.clone(),
                record.automation.clone(),
            )
        };

        // Step 2: Wait for the old serial-io thread to drop its exclusive OS COM port handle
        // outside the sessions lock so rapid disconnect/reconnect cannot race with ERROR_ACCESS_DENIED.
        if let Some(prev) = prev_active {
            prev.stop_and_wait();
        }

        // Step 3: Re-check that no disconnect or newer connect superseded this generation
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
        if !still_current {
            return Ok(());
        }

        let (handle, events) = link::open(config).split();
        let stop_pump = Arc::new(AtomicBool::new(false));
        let shared_sink: SharedSink = Arc::new(Mutex::new(Box::new(sink)));

        record.active = Some(ActiveConnection {
            generation,
            link: handle.clone(),
            stop_pump: stop_pump.clone(),
            sink: shared_sink.clone(),
        });

        let pump_stop = stop_pump;
        let pump_session_id = session_id.clone();

        thread::Builder::new()
            .name(format!("serial-pump-{session_id}"))
            .spawn(move || {
                pump_events(
                    pump_session_id,
                    generation,
                    events,
                    handle,
                    log,
                    plotter,
                    automation,
                    preserve_log,
                    pump_stop,
                    shared_sink,
                );
            })
            .map_err(|err| format!("无法启动事件推送线程：{err}"))?;

        Ok(())
    }

    pub fn disconnect(&self, session_id: &str) -> Result<(), String> {
        let (prev, automation) = {
            let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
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
            let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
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
        let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        sessions
            .get(session_id)
            .and_then(|record| record.active.as_ref())
            .map(|active| active.link.clone())
            .ok_or_else(|| "请先连接串口".into())
    }

    pub fn send(&self, session_id: &str, data: Vec<u8>) -> Result<(), String> {
        self.get_link(session_id)?.send(data)
    }

    pub fn send_file(&self, session_id: &str, path: PathBuf) -> Result<(), String> {
        let (link, automation) = {
            let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
            let record = sessions
                .get(session_id)
                .ok_or_else(|| "请先连接串口".to_string())?;
            let active = record
                .active
                .as_ref()
                .ok_or_else(|| "请先连接串口".to_string())?;
            (active.link.clone(), record.automation.clone())
        };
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
        if let Ok(link) = self.get_link(session_id) {
            link.set_framing(mode, timeout_ms)?;
        }
        Ok(())
    }

    pub fn clear_log(&self, session_id: &str) -> Result<u64, String> {
        let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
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
        let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let record = sessions
            .entry(session_id.to_string())
            .or_insert_with(|| self.new_record());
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
        let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let Some(record) = sessions.get(session_id) else {
            return Ok(0);
        };
        let mut plotter = record.plotter.lock().map_err(|_| "波形状态锁异常")?;
        plotter.clear();
        Ok(plotter.epoch())
    }

    pub fn plotter_csv(&self, session_id: &str) -> Result<String, String> {
        let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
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
        let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let record = sessions
            .entry(session_id.to_string())
            .or_insert_with(|| self.new_record());
        let mut guard = record.automation.0.lock().map_err(|_| "自动化状态锁异常")?;
        guard.set_encoding(encoding);
        Ok(())
    }

    pub fn set_session_auto_reply(&self, session_id: &str, enabled: bool) -> Result<(), String> {
        let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let record = sessions
            .entry(session_id.to_string())
            .or_insert_with(|| self.new_record());
        let mut guard = record.automation.0.lock().map_err(|_| "自动化状态锁异常")?;
        guard.set_auto_reply_enabled(enabled);
        Ok(())
    }

    pub fn set_auto_reply_rules(&self, rules: Vec<AutoReplyRule>) -> Result<(), String> {
        {
            let mut global = self
                .auto_reply_rules
                .lock()
                .map_err(|_| "自动应答规则锁异常")?;
            *global = rules.clone();
        }
        let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        for record in sessions.values() {
            if let Ok(mut guard) = record.automation.0.lock() {
                guard.set_auto_reply_rules(rules.clone());
            }
        }
        Ok(())
    }

    pub fn reset_auto_reply_hits(&self, session_id: &str) -> Result<(), String> {
        let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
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
        let (generation, link, sink, log, automation) = {
            let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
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
            (
                active.generation,
                active.link.clone(),
                active.sink.clone(),
                record.log.clone(),
                record.automation.clone(),
            )
        };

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
            let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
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
        let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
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

#[allow(clippy::too_many_arguments)]
fn pump_events(
    session_id: String,
    generation: u64,
    events_rx: Receiver<Event>,
    link: LinkHandle,
    log: Arc<Mutex<Log>>,
    plotter: Arc<Mutex<PlotterState>>,
    automation: Arc<(Mutex<RxAutomationEngine>, Condvar)>,
    preserve_log: bool,
    stop: Arc<AtomicBool>,
    sink: SharedSink,
) {
    const FLUSH_INTERVAL: Duration = Duration::from_millis(20);
    let mut pending_packets: Vec<PendingPacket> = Vec::with_capacity(64);
    let mut pending_plot_samples: Vec<PendingPlotSample> = Vec::with_capacity(64);
    let mut pending_events: Vec<SessionEvent> = Vec::with_capacity(8);
    let mut last_flush = Instant::now();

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
                        let current = log
                            .lock()
                            .map(|mut guard| {
                                if guard.connection_generation() != generation {
                                    return false;
                                }
                                if !preserve_log {
                                    guard.clear();
                                }
                                true
                            })
                            .unwrap_or(false);
                        if !current {
                            return;
                        }
                        if !preserve_log && let Ok(mut p_guard) = plotter.lock() {
                            p_guard.clear();
                        }
                        if let Ok(mut a_guard) = automation.0.lock() {
                            a_guard.on_connect_opened(generation, preserve_log);
                        }
                        automation.1.notify_all();
                        pending_packets.clear();
                        pending_plot_samples.clear();
                        pending_events.push(SessionEvent::Opened);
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
                        if let Ok(mut a_guard) = automation.0.lock() {
                            a_guard.on_disconnect();
                        }
                        automation.1.notify_all();
                        pending_events.push(SessionEvent::Error { message });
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
                if still_current {
                    send_to_sink(
                        &sink,
                        SessionBatch {
                            session_id: session_id.clone(),
                            generation,
                            clear_epoch: log.lock().map(|guard| guard.clear_epoch()).unwrap_or(0),
                            events: vec![SessionEvent::Closed],
                        },
                    );
                }
                return;
            }
        }
    }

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
            pump_events(
                "session-1".into(),
                7,
                ev_rx,
                mock_link,
                pump_log,
                pump_plotter,
                pump_auto,
                false,
                pump_stop,
                test_sink(batch_tx),
            );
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
                .any(|e| matches!(e, SessionEvent::Opened))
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
            pump_events(
                "session-stale".into(),
                1,
                ev_rx,
                mock_link,
                pump_log,
                pump_plotter,
                pump_auto,
                true,
                stop,
                test_sink(batch_tx),
            );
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
            pump_events(
                "session-clear".into(),
                3,
                ev_rx,
                mock_link,
                pump_log,
                pump_plotter,
                pump_auto,
                true,
                stop,
                test_sink(batch_tx),
            );
        });

        ev_tx
            .send(Event::Data(false, Local::now(), b"BEFORE".to_vec()))
            .unwrap();
        // Wait briefly until pump_events records BEFORE in the log, then clear before the 20ms flush.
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

        // 1) Live streaming emits PlotSamples in SessionBatch when plotter is enabled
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
            pump_events(
                "session-plot".into(),
                4,
                ev_rx,
                mock_link,
                pump_log,
                pump_plotter,
                pump_auto,
                true,
                stop,
                test_sink(batch_tx),
            );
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

        // 2) configure_plotter replays existing RX log rows when enabled late
        let mgr = SessionManager::default();
        mgr.configure_plotter("late", false, PlotProtocol::Auto)
            .unwrap();
        {
            let sessions = mgr.sessions.lock().unwrap();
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
            pump_events(
                "session-ar".into(),
                9,
                ev_rx,
                mock_link,
                pump_log,
                plotter,
                auto,
                true,
                stop,
                test_sink(batch_tx),
            );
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
}
