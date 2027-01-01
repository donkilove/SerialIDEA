//! Keep window movement and splitter drags off the UI thread. Only changes
//! enter the writer. Explicit save and shutdown are ordered after queued work.
use crate::events::Sender;
use serialidea_core::{
    codec,
    settings::{self, NativePreferences, Settings, WorkbenchLayout},
};
use serialidea_ui::{Model, Tab};
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    thread::{self, JoinHandle},
    time::Duration,
};

const QUIET: Duration = Duration::from_millis(350);

// Track edits instead of treating every tab selection as an edit. In
// particular, looking at another tab on exit must not undo the last edit.
pub struct DeviceDraft {
    cfg: Settings,
    baud: String,
    interval: String,
    timeout: String,
    header: String,
    footer: String,
}

impl DeviceDraft {
    pub fn read(t: &Tab) -> Option<Self> {
        (!t.virtual_port() && !t.cfg.port.is_empty()).then(|| Self {
            cfg: t.cfg.clone(),
            baud: t.baud.text.to_string(),
            interval: t.interval.text.to_string(),
            timeout: t.timeout.text.to_string(),
            header: t.header.text.to_string(),
            footer: t.footer.text.to_string(),
        })
    }

    pub fn matches(&self, t: &Tab) -> bool {
        t.baud.text == self.baud
            && t.interval.text == self.interval
            && t.timeout.text == self.timeout
            && t.header.text == self.header
            && t.footer.text == self.footer
            && t.cfg == self.cfg
    }

    // A partially typed timeout, baud rate or HEX byte should only defer that
    // field. Other valid changes still belong in the next atomic INI write.
    pub fn settings(&self, previous: &Settings) -> (Settings, Vec<&'static str>) {
        let mut next = self.cfg.clone();
        let mut invalid = Vec::new();
        let baud = self.baud.trim();
        next.baud = if baud.parse::<u32>().is_ok_and(|n| n > 0) {
            baud.into()
        } else {
            invalid.push("波特率");
            previous.baud.clone()
        };
        next.interval_ms = settings::parse_interval(self.interval.trim()).unwrap_or_else(|| {
            invalid.push("发送间隔");
            previous.interval_ms
        });
        next.frame_timeout_ms = self
            .timeout
            .trim()
            .parse()
            .ok()
            .filter(|n| *n <= 5000)
            .unwrap_or_else(|| {
                invalid.push("分帧超时");
                previous.frame_timeout_ms
            });
        for (key, raw, field, prior) in [
            (
                "帧头",
                &self.header,
                &mut next.frame_header,
                &previous.frame_header,
            ),
            (
                "帧尾",
                &self.footer,
                &mut next.frame_footer,
                &previous.frame_footer,
            ),
        ] {
            if codec::parse_hex_bytes(raw, "").is_ok() {
                field.clone_from(raw);
            } else {
                invalid.push(key);
                field.clone_from(prior);
            }
        }
        next.presets.clone_from(&previous.presets);
        (next.normalized(), invalid)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Snapshot {
    layout: WorkbenchLayout,
    prefs: NativePreferences,
}

impl Snapshot {
    fn prefs(m: &Model) -> NativePreferences {
        NativePreferences {
            light: m.shell.light,
            highlighting: m.highlight_defaults.enabled,
            advanced: m.advanced,
        }
    }

    fn read(m: &Model) -> Self {
        Self {
            layout: m.layout.clone(),
            prefs: Self::prefs(m),
        }
    }

    fn write(&self, previous: &mut Option<Self>) -> Result<(), String> {
        if previous.as_ref().is_none_or(|p| p.layout != self.layout) {
            // Highlight editing is a temporary overlay in the legacy client.
            // Never store an unknown panel ID in its shared layout file.
            settings::save_layout(&self.layout.clone().clamped())
                .map_err(|e| format!("保存布局失败 {e}"))?;
        }
        if previous.as_ref().is_none_or(|p| p.prefs != self.prefs) {
            self.prefs.save().map_err(|e| format!("保存外观失败 {e}"))?;
        }
        *previous = Some(self.clone());
        Ok(())
    }
}

enum Request {
    Change(Snapshot),
    Device(Box<Settings>),
    Flush(SyncSender<Result<(), String>>),
}

fn persist(
    current: &Snapshot,
    saved: &mut Option<Snapshot>,
    device: &mut Option<Box<Settings>>,
) -> Result<(), String> {
    // Write independently so a broken file cannot block the other settings.
    let layout = current.write(saved);
    if let Some(next) = device.as_ref() {
        next.save().map_err(|e| format!("保存串口设置失败 {e}"))?;
        *device = None;
    }
    layout
}

fn worker(rx: Receiver<Request>, notify: Sender, mut current: Snapshot) {
    let mut saved = None;
    let mut device = None;
    let mut dirty = false;
    loop {
        let request = if dirty {
            rx.recv_timeout(QUIET)
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match request {
            Ok(Request::Change(next)) => {
                current = next;
                dirty = true;
            }
            Ok(Request::Device(next)) => {
                device = Some(next);
                dirty = true;
            }
            Ok(Request::Flush(reply)) => {
                let _ = reply.send(persist(&current, &mut saved, &mut device));
                dirty = false;
            }
            Err(e) => {
                if dirty && let Err(error) = persist(&current, &mut saved, &mut device) {
                    let _ = notify.update(|q| q.messages.push(Err(error)));
                }
                dirty = false;
                if e == RecvTimeoutError::Disconnected {
                    break;
                }
            }
        }
    }
}

pub struct Store {
    last: Snapshot,
    tx: Option<mpsc::Sender<Request>>,
    handle: Option<JoinHandle<()>>,
}

impl Store {
    pub fn new(m: &Model, notify: Sender) -> Result<Self, String> {
        let last = Snapshot::read(m);
        let initial = last.clone();
        let (tx, rx) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("workspace-settings".into())
            .spawn(move || worker(rx, notify, initial))
            .map_err(|e| format!("创建配置写入线程失败 {e}"))?;
        Ok(Self {
            last,
            tx: Some(tx),
            handle: Some(handle),
        })
    }

    fn queue(&self, request: Request) -> Result<(), String> {
        self.tx
            .as_ref()
            .ok_or("配置写入已结束")?
            .send(request)
            .map_err(|_| "配置写入线程已退出".into())
    }

    pub fn observe(&mut self, m: &Model) -> Result<(), String> {
        if self.last.layout != m.layout || self.last.prefs != Snapshot::prefs(m) {
            let next = Snapshot::read(m);
            self.queue(Request::Change(next.clone()))?;
            self.last = next;
        }
        Ok(())
    }

    pub fn device(&self, next: &Settings) -> Result<(), String> {
        self.queue(Request::Device(Box::new(next.clone())))
    }

    pub fn flush(&mut self, m: &Model) -> Result<(), String> {
        self.observe(m)?;
        let (tx, rx) = mpsc::sync_channel(1);
        self.queue(Request::Flush(tx))?;
        rx.recv().map_err(|_| "配置写入线程已退出")?
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
