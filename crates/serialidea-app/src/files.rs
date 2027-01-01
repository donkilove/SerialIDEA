use crate::events::Sender;
use serialidea_core::session::SessionManager;
use serialidea_ui::{FileTask, Model};
use std::{
    io::{self, Read},
    path::PathBuf,
    thread,
};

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
        return Err("会话已改变，请重新选择文件".into());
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
                m.tab_mut().file = Some((0, 0));
            } else {
                manager.start_capture(&id, path)?;
            }
        }
        FileTask::Load => {
            let sender = sender.clone();
            thread::spawn(move || {
                let mut buf = Vec::new();
                let result = std::fs::File::open(path)
                    .and_then(|file| file.take(65537).read_to_end(&mut buf))
                    .and_then(|size| {
                        if size > 65536 {
                            Err(io::Error::other("载入文本最多 64 KiB"))
                        } else {
                            String::from_utf8(buf).map_err(io::Error::other)
                        }
                    });
                let _ = sender.update(move |q| match result {
                    Ok(text) => q.loaded.push((id, generation, text)),
                    Err(e) => q.messages.push(Err(format!("读取文本失败 {e}"))),
                });
            });
        }
        FileTask::Binary | FileTask::Text | FileTask::Csv => {
            let sender = sender.clone();
            let series = (task == FileTask::Csv).then(|| t.trace.visible().clone());
            let rows = if task == FileTask::Text {
                t.visible().clone()
            } else {
                t.rows().clone()
            };
            let (mode, encoding, time) = (t.cfg.view_mode, t.encoding(), t.cfg.show_time);
            thread::spawn(move || {
                use serialidea_core::highlight::format_bytes_text;
                use std::io::Write;
                let result = (|| -> io::Result<()> {
                    let mut out = io::BufWriter::new(std::fs::File::create(&path)?);
                    if let Some(series) = series {
                        out.write_all(series.to_csv().as_bytes())?;
                    } else {
                        for p in rows {
                            if task == FileTask::Binary {
                                if !p.tx {
                                    out.write_all(&p.bytes)?;
                                }
                            } else {
                                if time {
                                    write!(out, "[{}] ", p.time)?;
                                }
                                writeln!(
                                    out,
                                    "{}  {}",
                                    p.direction(),
                                    format_bytes_text(&p.bytes, mode, encoding)
                                )?;
                            }
                        }
                    }
                    out.flush()
                })();
                let _ = sender.update(move |q| {
                    q.messages.push(
                        result
                            .map(|_| format!("已导出 {}", path.display()))
                            .map_err(|e| format!("导出失败 {e}")),
                    )
                });
            });
        }
    }
    Ok(())
}
