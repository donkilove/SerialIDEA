use crate::core::codec::{Log, Packet};
use crate::core::link::{self, Config, Event, LineStates, LinkHandle};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, RecvTimeoutError},
};
use std::thread;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;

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

struct ActiveConnection {
    link: LinkHandle,
    stop_pump: Arc<AtomicBool>,
}

struct SessionRecord {
    log: Arc<Mutex<Log>>,
    active: Option<ActiveConnection>,
}

type PendingPacket = (u64, Packet);

#[derive(Default)]
pub struct SessionManager {
    sessions: Mutex<HashMap<String, SessionRecord>>,
}

impl SessionManager {
    pub fn connect(
        &self,
        session_id: String,
        generation: u64,
        config: Config,
        preserve_log: bool,
        channel: Channel<SessionBatch>,
    ) -> Result<(), String> {
        let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        let record = sessions
            .entry(session_id.clone())
            .or_insert_with(|| SessionRecord {
                log: Arc::new(Mutex::new(Log::default())),
                active: None,
            });

        record
            .log
            .lock()
            .map_err(|_| "日志锁异常")?
            .set_connection_generation(generation);

        // Tear down any prior connection on this session ID before opening a new one.
        if let Some(prev) = record.active.take() {
            prev.stop_pump.store(true, Ordering::Release);
            prev.link.close();
        }

        let (handle, events) = link::open(config).split();
        let stop_pump = Arc::new(AtomicBool::new(false));
        let log = record.log.clone();

        record.active = Some(ActiveConnection {
            link: handle,
            stop_pump: stop_pump.clone(),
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
                    log,
                    preserve_log,
                    pump_stop,
                    channel,
                );
            })
            .map_err(|err| format!("无法启动事件推送线程：{err}"))?;

        Ok(())
    }

    pub fn disconnect(&self, session_id: &str) -> Result<(), String> {
        let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        if let Some(record) = sessions.get_mut(session_id)
            && let Some(active) = record.active.take()
        {
            active.stop_pump.store(true, Ordering::Release);
            active.link.close();
        }
        Ok(())
    }

    pub fn remove_session(&self, session_id: &str) -> Result<(), String> {
        let mut sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        if let Some(mut record) = sessions.remove(session_id)
            && let Some(active) = record.active.take()
        {
            active.stop_pump.store(true, Ordering::Release);
            active.link.close();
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
        self.get_link(session_id)?.send_file(path)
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

fn pump_events(
    session_id: String,
    generation: u64,
    events_rx: Receiver<Event>,
    log: Arc<Mutex<Log>>,
    preserve_log: bool,
    stop: Arc<AtomicBool>,
    channel: Channel<SessionBatch>,
) {
    const FLUSH_INTERVAL: Duration = Duration::from_millis(20);
    let mut pending_packets: Vec<PendingPacket> = Vec::with_capacity(64);
    let mut pending_events: Vec<SessionEvent> = Vec::with_capacity(8);
    let mut last_flush = Instant::now();

    let flush = |packets: &mut Vec<PendingPacket>,
                 events: &mut Vec<SessionEvent>,
                 log: &Arc<Mutex<Log>>,
                 force_stats: bool| {
        let mut clear_epoch = 0;
        let mut batch_event = None;
        if let Ok(guard) = log.lock() {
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
        if let Some(event) = batch_event {
            events.push(event);
        }
        if !events.is_empty() {
            let batch = SessionBatch {
                session_id: session_id.clone(),
                generation,
                clear_epoch,
                events: std::mem::take(events),
            };
            let _ = channel.send(batch);
        }
    };

    let mut had_loss_update = false;

    while !stop.load(Ordering::Acquire) {
        match events_rx.recv_timeout(FLUSH_INTERVAL) {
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
                        if current {
                            pending_packets.clear();
                            pending_events.push(SessionEvent::Opened);
                            urgent = true;
                        }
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
                        if let Some(packet) = pending {
                            pending_packets.push(packet);
                        }
                        if pending_packets.len() >= 128 {
                            urgent = true;
                        }
                    }
                    Event::Lost(n) => {
                        if let Ok(mut guard) = log.lock()
                            && guard.connection_generation() == generation
                        {
                            guard.lost = guard.lost.saturating_add(n as u64);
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
                        pending_events.push(SessionEvent::FileFinished { cancelled, error });
                        urgent = true;
                    }
                    Event::CaptureState { active, error } => {
                        pending_events.push(SessionEvent::CaptureState { active, error });
                        urgent = true;
                    }
                    Event::Error(message) => {
                        pending_events.push(SessionEvent::Error { message });
                        flush(
                            &mut pending_packets,
                            &mut pending_events,
                            &log,
                            had_loss_update,
                        );
                        return;
                    }
                }
                if urgent || last_flush.elapsed() >= FLUSH_INTERVAL {
                    flush(
                        &mut pending_packets,
                        &mut pending_events,
                        &log,
                        had_loss_update,
                    );
                    had_loss_update = false;
                    last_flush = Instant::now();
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if !pending_packets.is_empty() || !pending_events.is_empty() || had_loss_update {
                    flush(
                        &mut pending_packets,
                        &mut pending_events,
                        &log,
                        had_loss_update,
                    );
                    had_loss_update = false;
                    last_flush = Instant::now();
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                flush(
                    &mut pending_packets,
                    &mut pending_events,
                    &log,
                    had_loss_update,
                );
                let _ = channel.send(SessionBatch {
                    session_id: session_id.clone(),
                    generation,
                    clear_epoch: log.lock().map(|guard| guard.clear_epoch()).unwrap_or(0),
                    events: vec![SessionEvent::Closed],
                });
                return;
            }
        }
    }

    flush(
        &mut pending_packets,
        &mut pending_events,
        &log,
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
}
