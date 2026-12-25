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

#[derive(Default)]
pub struct SessionManager {
    sessions: Mutex<HashMap<String, SessionRecord>>,
}

impl SessionManager {
    pub fn connect(
        &self,
        session_id: String,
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

    pub fn clear_log(&self, session_id: &str) -> Result<(), String> {
        let sessions = self.sessions.lock().map_err(|_| "会话状态锁异常")?;
        if let Some(record) = sessions.get(session_id)
            && let Ok(mut log) = record.log.lock()
        {
            log.clear();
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

fn pump_events(
    session_id: String,
    events_rx: Receiver<Event>,
    log: Arc<Mutex<Log>>,
    preserve_log: bool,
    stop: Arc<AtomicBool>,
    channel: Channel<SessionBatch>,
) {
    const FLUSH_INTERVAL: Duration = Duration::from_millis(20);
    let mut pending_packets: Vec<Packet> = Vec::with_capacity(64);
    let mut pending_events: Vec<SessionEvent> = Vec::with_capacity(8);
    let mut last_flush = Instant::now();

    let flush = |packets: &mut Vec<Packet>,
                 events: &mut Vec<SessionEvent>,
                 log: &Arc<Mutex<Log>>,
                 force_stats: bool| {
        if !packets.is_empty() || force_stats {
            if let Ok(guard) = log.lock() {
                events.push(SessionEvent::Packets {
                    packets: std::mem::take(packets),
                    rx: guard.rx,
                    tx: guard.tx,
                    lost: guard.lost,
                    expired: guard.expired,
                });
            }
        }
        if !events.is_empty() {
            let batch = SessionBatch {
                session_id: session_id.clone(),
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
                        if !preserve_log && let Ok(mut guard) = log.lock() {
                            guard.clear();
                        }
                        pending_packets.clear();
                        pending_events.push(SessionEvent::Opened);
                        urgent = true;
                    }
                    Event::Data(tx, time, bytes) => {
                        if let Ok(mut guard) = log.lock() {
                            let pkt =
                                guard.push(time.format("%H:%M:%S%.3f").to_string(), tx, bytes);
                            pending_packets.push((*pkt).clone());
                        }
                        if pending_packets.len() >= 128 {
                            urgent = true;
                        }
                    }
                    Event::Lost(n) => {
                        if let Ok(mut guard) = log.lock() {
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
