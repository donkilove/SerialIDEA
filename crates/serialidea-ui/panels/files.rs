use crate::{
    Action, FileTask, Model, Tab,
    components::{icons::*, *},
    composer::files::progress,
    theme::*,
};
use rune::El;
use serialidea_core::codec::LIMIT;

fn operation(t: &Tab, key: impl Into<String>, name: &'static str, task: FileTask) -> El {
    let item = button(key, name, false)
        .w_full()
        .h(32.)
        .fill(c(HEADER))
        .child(glyph(
            match task {
                FileTask::Load => &FOLDER,
                FileTask::Send => &FILE,
                _ => &SAVE,
            },
            15.,
            ACCENT,
        ))
        .child(label(name, TEXT).shrink())
        .child(spacer());
    task.bind(item, t)
}

pub fn panel(m: &Model) -> El {
    let t = m.tab();
    let mut body = scroll_panel().child(bold("文件发送")).child(operation(
        t,
        "load-file",
        "载入 UTF-8 文本到发送区",
        FileTask::Load,
    ));
    if let Some((sent, total)) = t.file {
        body = body
            .child(progress(sent, total))
            .child(act("stop-file", "停止发送", true, Action::CancelFile).w_full());
    } else {
        body = body.child(
            operation(t, "send-file", "发送二进制文件", FileTask::Send)
                .help("按原始字节分块发送，跳过帧头、校验、帧尾和结束符"),
        );
    }
    let mut capture = line().child(bold("RX 持续抓包"));
    if t.capture {
        capture = capture
            .child(spacer())
            .child(dot(YELLOW))
            .child(small("记录中", YELLOW));
    }
    body = body
        .child(hline())
        .child(capture)
        .child(small("原始字节持续写盘，独立于内存日志", MUTED));
    if t.capture
        && let Some(path) = &t.capture_path
    {
        let full = path.display().to_string();
        body = body.child(small(&full, SOFT).key("capture-path").w_full().help(full));
    }
    body = body
        .child(if t.capture {
            act(
                "stop-capture",
                "停止记录并写入文件",
                true,
                Action::StopCapture,
            )
            .w_full()
        } else {
            operation(t, "capture", "记录原始 RX 到文件", FileTask::Capture)
        })
        .child(hline())
        .child(bold("导出会话日志"))
        .child(small(format!("最近 {LIMIT} 帧，忽略筛选和冻结"), MUTED));
    log_exports(body, t, "").child(operation(t, "export-csv", "波形采样 · CSV", FileTask::Csv))
}

// The panel and terminal popover can be visible together. Keep their keys distinct.
pub(crate) fn log_exports(mut body: El, t: &Tab, prefix: &str) -> El {
    for (key, name, task) in [
        ("export-text", "完整 TX/RX 记录 · TXT", FileTask::Text),
        ("export-rx-text", "仅 RX 文本 · TXT", FileTask::RxText),
        ("export-binary", "仅 RX 原始字节 · BIN", FileTask::Binary),
    ] {
        body = body.child(
            operation(t, format!("{prefix}{key}"), name, task).help("导出会话日志，忽略筛选和冻结"),
        );
    }
    body.child(hline()).child(
        operation(
            t,
            format!("{prefix}export-view"),
            "当前视图 · TXT",
            FileTask::ViewText,
        )
        .help("与终端复制一致，保留当前筛选和冻结范围"),
    )
}
