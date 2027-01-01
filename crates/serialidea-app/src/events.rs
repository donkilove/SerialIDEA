//! The UI only needs one wake for an entire burst. No serial worker waits on
//! the renderer and an inactive/minimized window cannot accumulate an unbounded
//! list of 128-frame payloads.
use rune::Waker;
use serialidea_core::{
    link::PortInfo,
    plotter::MAX_PLOT_SAMPLES,
    session::{SessionBatch, SessionEvent},
};
use serialidea_ui::{Model, Status, Tab};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
};

const MAX_BATCHES: usize = 256;

// Classify a mixed batch by its most important event. A burst of hit counts or
// sequence updates must not evict Opened and leave a tab permanently "opening".
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Display,
    Progress,
    Control,
    Connection,
}

fn priority(batch: &SessionBatch) -> Priority {
    batch
        .events
        .iter()
        .map(|event| match event {
            SessionEvent::Packets { .. }
            | SessionEvent::PlotSamples { .. }
            | SessionEvent::Rates { .. }
            | SessionEvent::Lines { .. }
            | SessionEvent::FileProgress { .. } => Priority::Display,
            SessionEvent::AutoReplyHits { .. }
            | SessionEvent::SequenceStatus { running: true, .. } => Priority::Progress,
            SessionEvent::FileFinished { .. }
            | SessionEvent::CaptureState { .. }
            | SessionEvent::AutoSendState { .. }
            | SessionEvent::SequenceStatus { running: false, .. } => Priority::Control,
            SessionEvent::Opened { .. }
            | SessionEvent::Reconnecting { .. }
            | SessionEvent::Closed
            | SessionEvent::Error { .. } => Priority::Connection,
        })
        .max()
        .unwrap_or(Priority::Display)
}

#[derive(Default)]
pub struct Inbox {
    batches: VecDeque<SessionBatch>,
    ports: Option<Vec<PortInfo>>,
    skipped: u64,
    pub messages: Vec<Result<String, String>>,
    pub loaded: Vec<crate::files::Loaded>,
}

#[derive(Clone, Default)]
pub struct Sender {
    queue: Arc<Mutex<Inbox>>,
    // --simulate and live scenes can open a session before Rune calls setup.
    // Workers have already cloned this sender by the time the waker exists.
    wake: Arc<OnceLock<Waker>>,
}

impl Sender {
    pub fn notify(&self) {
        if let Some(wake) = self.wake.get() {
            wake();
        }
    }

    pub fn attach(&self, wake: Waker) {
        if self.wake.set(wake.clone()).is_ok() {
            // Flush anything enqueued before the host was ready.
            wake();
        }
    }
    pub fn update(&self, f: impl FnOnce(&mut Inbox)) -> Result<(), String> {
        let mut q = self.queue.lock().map_err(|_| "界面队列异常")?;
        let notify = q.batches.is_empty()
            && q.ports.is_none()
            && q.messages.is_empty()
            && q.loaded.is_empty();
        f(&mut q);
        drop(q);
        if notify {
            self.notify();
        }
        Ok(())
    }
    pub fn push(&self, batch: SessionBatch) -> Result<(), String> {
        self.update(|q| {
            if q.batches.len() >= MAX_BATCHES {
                q.skipped += 1;
                // At equal priority keep the newest sample. Including the new
                // batch as a candidate protects a queue full of control events.
                let pos = q
                    .batches
                    .iter()
                    .chain([&batch])
                    .enumerate()
                    .min_by_key(|(_, b)| priority(b))
                    .unwrap()
                    .0;
                if pos == q.batches.len() {
                    return;
                }
                q.batches.remove(pos);
            }
            q.batches.push_back(batch);
        })
    }
    pub fn ports(&self, ports: Vec<PortInfo>) -> Result<(), String> {
        self.update(move |q| q.ports = Some(ports))
    }
    pub fn drain(&self, m: &mut Model) -> bool {
        let Ok(mut guard) = self.queue.lock() else {
            return false;
        };
        let q = std::mem::take(&mut *guard);
        drop(guard);
        let mut dirty = false;
        if let Some(ports) = q.ports {
            update_ports(m, ports);
            dirty = true;
        }
        for b in q.batches {
            dirty |= apply(m, b);
        }
        if q.skipped > 0 {
            m.skipped_batches = m.skipped_batches.saturating_add(q.skipped);
            m.note = format!("界面繁忙，跳过 {} 个显示批次", q.skipped);
            dirty = true;
        }
        for result in q.messages {
            m.note = result.unwrap_or_else(|err| err);
            dirty = true;
        }
        for load in q.loaded {
            dirty |= load.apply(m);
        }
        dirty
    }
}

fn update_ports(m: &mut Model, ports: Vec<PortInfo>) {
    // Complete a fresh, unassigned form after the first async enumeration.
    // Never redirect a remembered device, an explicit simulator selection,
    // or a waiting session when a different USB adapter arrives.
    if !m.isolated {
        let mut free = ports
            .iter()
            .filter(|p| !p.name.starts_with("SIM:"))
            .filter(|p| !m.tabs.iter().any(|t| t.cfg.port == p.name))
            .map(|p| p.name.clone())
            .collect::<Vec<_>>()
            .into_iter();
        for tab in &mut m.tabs {
            if tab.status == Status::Closed
                && tab.cfg.port.is_empty()
                && let Some(name) = free.next()
            {
                tab.change_device();
                tab.cfg.port = name;
            }
        }
    }
    m.ports = ports;
}

pub fn offline(tab: &mut Tab) {
    tab.status = Status::Closed;
    tab.auto_send = false;
    tab.capture = false;
    tab.capture_path = None;
    tab.pending_text = None;
    tab.file = None;
    tab.running = false;
    tab.dtr = false;
    tab.rts = false;
    tab.lines = Default::default();
    tab.counter.rx_rate = 0;
    tab.counter.tx_rate = 0;
}

pub fn apply(m: &mut Model, batch: SessionBatch) -> bool {
    let Some(tab) = m.tabs.iter_mut().find(|tab| {
        tab.id == batch.session_id && tab.generation == batch.generation && tab.generation != 0
    }) else {
        return false;
    };
    for ev in batch.events {
        match ev {
            SessionEvent::Opened { reconnected } => {
                tab.status = Status::Open;
                tab.error.clear();
                if reconnected {
                    tab.reconnect_count += 1;
                    m.shell.reconnected(&tab.id, tab.generation, &tab.cfg.port);
                } else {
                    if batch.clear_epoch >= tab.epoch {
                        tab.clear(batch.clear_epoch);
                    }
                    tab.trace.series = Default::default();
                    tab.trace.limited = false;
                    tab.trace.reset_plot_view();
                    tab.reconnect_count = 0;
                }
            }
            SessionEvent::Packets {
                packets,
                rx,
                tx,
                lost,
                expired,
                ..
            } => {
                if batch.clear_epoch < tab.epoch {
                    continue;
                }
                tab.epoch = batch.clear_epoch;
                #[cfg(test)]
                crate::tests::observe_packets(tab, &packets, rx);
                for p in packets {
                    tab.push(p);
                }
                tab.counter.rx = rx;
                tab.counter.tx = tx;
                tab.counter.lost = lost;
                tab.counter.expired = expired;
            }
            SessionEvent::PlotSamples {
                channels,
                mut samples,
                plot_epoch,
                limited,
            } => {
                let trace = &mut tab.trace;
                if plot_epoch < trace.epoch {
                    continue;
                }
                if plot_epoch != trace.epoch {
                    trace.epoch = plot_epoch;
                    trace.series.samples.clear();
                }
                trace.series.channels = channels;
                trace.limited = limited;
                let last = trace.series.samples.last().map(|s| s.seq);
                if let Some(last) = last {
                    samples.retain(|p| p.seq > last);
                }
                trace.series.samples.append(&mut samples);
                let excess = trace.series.samples.len().saturating_sub(MAX_PLOT_SAMPLES);
                trace.series.samples.drain(..excess);
            }
            SessionEvent::Lines { lines } => tab.lines = lines,
            SessionEvent::Rates { rx_rate, tx_rate } => {
                if batch.clear_epoch >= tab.epoch {
                    tab.counter.rx_rate = rx_rate;
                    tab.counter.tx_rate = tx_rate;
                }
            }
            SessionEvent::AutoReplyHits {
                mut hits,
                hit_epoch,
            } => {
                if hit_epoch >= tab.hit_epoch {
                    // The snapshot may predate a rule deletion, even in the
                    // current reset epoch. Only count rules still in the UI.
                    hits.retain(|id, _| m.rules.iter().any(|rule| &rule.id == id));
                    tab.hit_epoch = hit_epoch;
                    tab.hits = hits;
                }
            }
            SessionEvent::FileProgress { sent, total } => tab.file = Some((sent, total)),
            SessionEvent::FileFinished { cancelled, error } => {
                tab.file = None;
                tab.error = error.unwrap_or_default();
                if tab.error.is_empty() {
                    m.note = if cancelled {
                        "文件发送已取消"
                    } else {
                        "文件发送完成"
                    }
                    .into();
                }
            }
            SessionEvent::CaptureState { active, error } => {
                tab.capture = active;
                if !active {
                    tab.capture_path = None;
                }
                if let Some(error) = error {
                    tab.error = error;
                }
            }
            SessionEvent::AutoSendState { active, error } => {
                tab.auto_send = active;
                tab.error = error.unwrap_or_default();
            }
            SessionEvent::SequenceStatus { running, state } => {
                tab.running = running;
                tab.sequence = state;
            }
            SessionEvent::Reconnecting { message } => {
                offline(tab);
                tab.status = Status::Waiting;
                tab.error = message.unwrap_or_else(|| "等待设备回归".into());
            }
            SessionEvent::Closed => {
                offline(tab);
                tab.generation = 0;
                tab.error.clear();
            }
            SessionEvent::Error { message } => {
                offline(tab);
                tab.generation = 0;
                tab.error = message;
            }
        }
    }
    true
}
