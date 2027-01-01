use crate::{
    Action, FileTask, Model, Workbench,
    components::{icons::*, *},
    theme::*,
};
use rune::{El, FileDialogOptions, FileDialogResult, Tx};

fn operation(key: &str, name: &'static str, task: FileTask, enabled: bool) -> El {
    let item = button(key, name, false)
        .w_full()
        .h(32.)
        .fill(c(HEADER))
        .child(glyph(&FOLDER, 15., if enabled { ACCENT } else { MUTED }))
        .child(label(name, if enabled { TEXT } else { MUTED }))
        .child(spacer());
    if !enabled {
        return item;
    }
    item.on_press(move |s: &mut Workbench, tx: &mut Tx| {
        let t = s.model.tab();
        let (id, generation) = (t.id.clone(), t.generation);
        let done = move |s: &mut Workbench, r: FileDialogResult, _: &mut Tx| match r {
            Ok(Some(path)) => s.dispatch(Action::File(task, id, generation, path)),
            Ok(None) => {}
            Err(e) => s.model.note = format!("文件对话框错误 {e:?}"),
        };
        let mut opts = FileDialogOptions::new();
        opts.title = name.into();
        match task {
            FileTask::Load | FileTask::Send => tx.open_file(opts, done),
            _ => {
                let (base, ext) = match task {
                    FileTask::Capture => ("capture", "bin"),
                    FileTask::Binary => ("rx", "bin"),
                    FileTask::Csv => ("wave", "csv"),
                    _ => ("log", "txt"),
                };
                opts.file_name = Some(format!("{base}.{ext}"));
                tx.save_file(opts.filter(name, &[ext]), done);
            }
        }
    })
}

pub fn panel(m: &Model) -> El {
    let t = m.tab();
    let mut body = scroll_panel().child(bold("发送")).child(operation(
        "load-file",
        "载入文本到发送区",
        FileTask::Load,
        true,
    ));
    if let Some((sent, total)) = t.file {
        body = body
            .child(code(format!("{} / {}", bytes(sent), bytes(total)), ACCENT))
            .child(act("stop-file", "停止发送", true, Action::CancelFile));
    } else {
        body = body.child(operation(
            "send-file",
            "发送二进制文件",
            FileTask::Send,
            t.connected() && !t.running,
        ));
    }
    body = body
        .child(hline())
        .child(bold("持续抓包"))
        .child(if t.capture {
            act("stop-capture", "停止记录", true, Action::StopCapture)
        } else {
            operation(
                "capture",
                "记录原始 RX 到文件",
                FileTask::Capture,
                t.connected(),
            )
        })
        .child(hline())
        .child(bold("导出"))
        .child(operation(
            "export-text",
            "当前视图 · TXT",
            FileTask::Text,
            !t.visible().is_empty(),
        ))
        .child(operation(
            "export-binary",
            "接收数据 · BIN",
            FileTask::Binary,
            t.rows().iter().any(|p| !p.tx),
        ))
        .child(operation(
            "export-csv",
            "波形采样 · CSV",
            FileTask::Csv,
            !t.trace.visible().samples.is_empty(),
        ));
    body
}
