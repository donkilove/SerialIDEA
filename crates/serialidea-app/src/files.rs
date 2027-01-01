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

pub fn run(
    manager: &SessionManager,
    sender: &Sender,
    m: &mut Model,
    task: FileTask,
    id: String,
    generation: u64,
    path: PathBuf,
) -> Result<(), String> {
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
                if t.capture {
                    return Err("请先停止当前抓包".into());
                }
                manager.start_capture(&id, path)?;
            }
        }
        FileTask::Load => {
            let sender = sender.clone();
            background(move || {
                // The wire limit applies after decoding, not to the source text.
                let result = fs::read_to_string(path);
                let _ = sender.update(move |q| match result {
                    Ok(text) => q.loaded.push((id, generation, text)),
                    Err(e) => q
                        .messages
                        .push(Err(format!("无法载入 UTF-8 文本文件，{e}"))),
                });
            })?;
        }
        FileTask::Text
        | FileTask::RxText
        | FileTask::Binary
        | FileTask::ViewText
        | FileTask::Csv => {
            let manager = manager.clone();
            let sender = sender.clone();
            let epoch = t.epoch;
            let format = LogFormat {
                mode: t.cfg.view_mode,
                encoding: t.encoding(),
                time: t.cfg.show_time,
                raw: t.cfg.frame_mode == 'R',
            };
            // Only the explicit view export uses the terminal's copy semantics.
            let view = (task == FileTask::ViewText).then(|| t.copy_log());
            let paused = (task == FileTask::Csv)
                .then(|| t.trace.frozen.clone())
                .flatten();
            background(move || {
                let result = (|| -> Result<u64, String> {
                    if let Some(view) = view {
                        return export(&path, |out| out.write_all(view.as_bytes()));
                    }
                    if task == FileTask::Csv {
                        let csv = match paused {
                            Some(series) => series.to_csv(),
                            None => manager.plotter_csv(&id)?,
                        };
                        return export(&path, |out| out.write_all(csv.as_bytes()));
                    }
                    // Clone only Arc handles while holding the session and log locks.
                    // The frozen/filtered UI and its display queue may omit packets.
                    let snapshot = manager
                        .with_log(&id, |log| {
                            // The UI resets generation to zero on a remote
                            // close while the core retains the last log.
                            ((generation == 0 || log.connection_generation() == generation)
                                && log.clear_epoch() == epoch)
                                .then(|| log.clone())
                        })?
                        .ok_or(STALE)?;
                    export(&path, |out| write_log(out, &snapshot, task, format))
                })();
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

fn background(job: impl FnOnce() + Send + 'static) -> Result<(), String> {
    thread::Builder::new()
        .name("serialidea-file".into())
        .spawn(job)
        .map(|_| ())
        .map_err(|e| format!("无法启动文件任务，{e}"))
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
