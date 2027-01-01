//! Native file operations. The serial worker owns the transfer and capture
//! handles. Text loads and exports run independently of the Rune frame loop.
use crate::events::Sender;
use serialidea_core::{codec::Log, rx_stream::TextEncoding, session::SessionManager};
use serialidea_ui::{FileTask, Model};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread,
};

#[cfg(test)]
mod tests;

const STALE: &str = "会话已改变，请重新选择文件";

pub struct Request {
    pub task: FileTask,
    pub id: String,
    pub generation: u64,
    pub path: PathBuf,
}

pub struct Loaded {
    pub id: String,
    pub generation: u64,
    pub ticket: u64,
    pub original: String,
    pub result: Result<String, String>,
}

impl Loaded {
    pub fn apply(self, m: &mut Model) -> bool {
        let Some(index) = m.tabs.iter().position(|t| {
            t.id == self.id
                && t.generation == self.generation
                && t.pending_text == Some(self.ticket)
        }) else {
            return false;
        };
        let t = &mut m.tabs[index];
        t.pending_text = None;
        if t.input.is_composing() || t.input.text != self.original {
            m.note = format!("{} 的发送草稿已修改，已取消载入", t.cfg.port);
        } else {
            match self.result {
                Ok(text) => {
                    t.replace_payload(text);
                    if index == m.active {
                        m.layout.composer_open = true;
                    }
                }
                Err(message) => m.note = format!("{} · {message}", t.cfg.port),
            }
        }
        true
    }
}

#[derive(Default)]
pub struct Jobs {
    workers: Vec<thread::JoinHandle<()>>,
    ticket: u64,
}

impl Drop for Jobs {
    fn drop(&mut self) {
        // All exports own a complete snapshot. Closing a tab or quitting
        // immediately after confirming a path cannot abandon a partial file.
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

impl Jobs {
    fn background(&mut self, job: impl FnOnce() + Send + 'static) -> Result<(), String> {
        self.workers.retain(|h| !h.is_finished());
        let handle = thread::Builder::new()
            .name("serialidea-file".into())
            .spawn(job)
            .map_err(|e| format!("无法启动文件任务，{e}"))?;
        self.workers.push(handle);
        Ok(())
    }

    pub fn run(
        &mut self,
        manager: &SessionManager,
        sender: &Sender,
        m: &mut Model,
        request: Request,
    ) -> Result<(), String> {
        let Request {
            task,
            id,
            generation,
            path,
        } = request;
        let t = m.tab();
        if t.id != id || t.generation != generation {
            return Err(STALE.into());
        }
        if path.as_os_str().is_empty() {
            return Err("请选择文件".into());
        }
        match task {
            FileTask::Send | FileTask::Capture => {
                if !t.connected() {
                    return Err("串口已断开".into());
                }
                if task == FileTask::Send {
                    if t.file.is_some() || t.running {
                        return Err("请等待当前任务结束".into());
                    }
                    manager.send_file(&id, path)?;
                    let t = m.tab_mut();
                    t.file = Some((0, 0));
                    t.auto_send = false;
                } else {
                    if t.capture || t.capture_path.is_some() {
                        return Err("请先停止当前抓包".into());
                    }
                    manager.start_capture(&id, path.clone())?;
                    m.tab_mut().capture_path = Some(path);
                }
            }
            FileTask::Load => {
                if t.input.is_composing() {
                    return Err("请先完成输入法组合".into());
                }
                self.ticket = self.ticket.wrapping_add(1);
                let ticket = self.ticket;
                let original = t.input.text.clone();
                let sender = sender.clone();
                self.background(move || {
                    let result = fs::read_to_string(path)
                        .map_err(|e| format!("无法载入 UTF-8 文本文件，{e}"));
                    let _ = sender.update(move |q| {
                        q.loaded.push(Loaded {
                            id,
                            generation,
                            ticket,
                            original,
                            result,
                        })
                    });
                })?;
                m.tab_mut().pending_text = Some(ticket);
            }
            FileTask::Text
            | FileTask::RxText
            | FileTask::Binary
            | FileTask::ViewText
            | FileTask::Csv => {
                let sender = sender.clone();
                let format = LogFormat {
                    mode: t.cfg.view_mode,
                    encoding: t.encoding(),
                    time: t.cfg.show_time,
                    raw: t.cfg.frame_mode == 'R',
                };
                // Snapshot at selection time, before a user can clear the
                // log, close the tab, or reuse its id for a different device.
                let snapshot = match task {
                    FileTask::ViewText => Export::View(t.view_snapshot()),
                    FileTask::Csv => Export::Plot(match &t.trace.frozen {
                        Some(paused) => paused.clone(),
                        None => manager.plot_series(&id)?,
                    }),
                    _ => Export::History(
                        manager
                            .with_log(&id, |log| {
                                ((generation == 0 || log.connection_generation() == generation)
                                    && log.clear_epoch() == t.epoch)
                                    .then(|| log.clone())
                            })?
                            .ok_or(STALE)?,
                    ),
                };
                self.background(move || {
                    let result = export(&path, |out| match snapshot {
                        Export::View(view) => {
                            for line in view.lines() {
                                out.write_all(line.as_bytes())?;
                            }
                            Ok(())
                        }
                        Export::Plot(series) => out.write_all(series.to_csv().as_bytes()),
                        Export::History(log) => write_log(out, &log, task, format),
                    });
                    let _ = sender.update(move |q| {
                        q.messages.push(
                            result.map(|size| format!("已导出 {size} 字节 · {}", path.display())),
                        );
                    });
                })?;
            }
        }
        Ok(())
    }
}

enum Export {
    View(serialidea_ui::ViewSnapshot),
    Plot(serialidea_core::plotter::PlotSeries),
    History(Log),
}

#[derive(Clone, Copy, Default)]
struct LogFormat {
    mode: char,
    time: bool,
    encoding: TextEncoding,
    raw: bool,
}

fn write_log(out: &mut impl Write, log: &Log, task: FileTask, format: LogFormat) -> io::Result<()> {
    if task == FileTask::Binary {
        for p in log.rows.iter().filter(|p| !p.tx) {
            out.write_all(&p.bytes)?;
        }
    } else {
        for line in log.text_lines(
            format.mode,
            format.time,
            format.encoding,
            format.raw,
            task == FileTask::RxText,
        ) {
            out.write_all(line.as_bytes())?;
        }
    }
    Ok(())
}

// Publish only a fully flushed file. A write error must leave an existing
// destination intact, including when the target disk runs out of space.
fn export(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> Result<u64, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let result = (|| -> io::Result<u64> {
        let (temp, file) = loop {
            let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!(".serialidea-{}-{suffix}.tmp", std::process::id());
            let temp = path.with_file_name(name);
            match File::create_new(&temp) {
                Ok(file) => break (temp, file),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let result = (|| {
            let mut out = BufWriter::new(file);
            write(&mut out)?;
            out.flush()?;
            let size = out.get_ref().metadata()?.len();
            drop(out);
            fs::rename(&temp, path)?;
            Ok(size)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    })();
    result.map_err(|e| format!("导出失败，{e}"))
}
