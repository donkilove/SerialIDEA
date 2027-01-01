//! Keep window movement and splitter drags off the UI thread. Only changes
//! enter the writer. Explicit save and shutdown are ordered after queued work.
use crate::events::Sender;
use serialidea_core::settings::{self, NativePreferences, WorkbenchLayout};
use serialidea_ui::Model;
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    thread::{self, JoinHandle},
    time::Duration,
};

const QUIET: Duration = Duration::from_millis(350);

#[derive(Clone, PartialEq, Eq)]
struct Snapshot {
    layout: WorkbenchLayout,
    prefs: NativePreferences,
}

impl Snapshot {
    fn prefs(m: &Model) -> NativePreferences {
        NativePreferences {
            light: m.shell.light,
            highlighting: m.highlighting,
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
    Flush(SyncSender<Result<(), String>>),
}

fn worker(rx: Receiver<Request>, notify: Sender, mut current: Snapshot) {
    let mut saved = None;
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
            Ok(Request::Flush(reply)) => {
                let _ = reply.send(current.write(&mut saved));
                dirty = false;
            }
            Err(e) => {
                if dirty && let Err(error) = current.write(&mut saved) {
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
