use crate::{
    Action, FileTask, Tab, Workbench,
    components::{icons::*, *},
    theme::*,
};
use rune::{El, FileDialogOptions, FileDialogResult, Tx, el, row};
use serialidea_core::codec;

impl FileTask {
    pub fn choose(self, s: &Workbench, tx: &mut Tx) {
        let t = s.model.tab();
        let (id, generation) = (t.id.clone(), t.generation);
        let device = (t.device_revision, t.reconnect_count);
        let draft = (self == Self::Load).then(|| t.input.text.clone());
        let done = move |s: &mut Workbench, r: FileDialogResult, _: &mut Tx| match r {
            Ok(Some(path)) => {
                let current = s.model.tab();
                if device != (current.device_revision, current.reconnect_count) {
                    s.model.note = "会话已改变，请重新选择文件".into();
                } else if draft.as_ref().is_some_and(|before| {
                    current.input.is_composing() || *before != current.input.text
                }) {
                    s.model.note = "发送草稿已修改，已取消载入".into();
                } else {
                    s.dispatch(Action::File(self, id, generation, path));
                }
            }
            Ok(None) => {}
            Err(e) => s.model.note = format!("文件对话框错误 {e:?}"),
        };
        let mut opts = FileDialogOptions::new();
        let (title, base, ext) = match self {
            Self::Load => ("选择要载入的 UTF-8 文本文件", "", ""),
            Self::Send => ("选择要发送的文件", "", ""),
            Self::Capture => ("选择 RX 持续写入目标文件", "serialidea-rx", "bin"),
            Self::Text => ("保存完整 TX/RX 记录", "serialidea-log", "txt"),
            Self::RxText => ("保存 RX 文本记录", "serialidea-rx", "txt"),
            Self::Binary => ("保存 RX 原始字节", "serialidea-rx", "bin"),
            Self::ViewText => ("保存当前视图", "serialidea-view", "txt"),
            Self::Csv => ("保存波形采样", "serialidea-wave", "csv"),
        };
        opts.title = title.into();
        if matches!(self, Self::Load | Self::Send) {
            tx.open_file(opts, done);
        } else {
            opts.file_name = Some(format!("{base}-{}.{ext}", codec::export_timestamp()));
            tx.save_file(opts.filter(title, &[ext]), done);
        }
    }

    pub(crate) fn enabled(self, t: &Tab) -> bool {
        match self {
            Self::Load => !t.input.is_composing(),
            Self::Send => t.connected() && t.file.is_none() && !t.running,
            Self::Capture => t.connected() && !t.capture,
            Self::Csv => !t.trace.visible().samples.is_empty(),
            Self::ViewText => !t.visible().is_empty(),
            // Display filters, freeze and skipped UI batches cannot tell us
            // whether the core has data for these exports.
            Self::Text | Self::RxText | Self::Binary => true,
        }
    }

    pub(crate) fn bind(self, item: El, t: &Tab) -> El {
        if self.enabled(t) {
            item.on_press(move |s: &mut Workbench, tx: &mut Tx| self.choose(s, tx))
        } else {
            item.disabled(true).focusable(false).opacity(0.5)
        }
    }
}

pub(super) fn shortcuts(t: &Tab, compact: bool) -> El {
    let item = |key, name, hint, icon| {
        if compact {
            tool(key, hint, icon, false).size(23., 23.)
        } else {
            button(key, name, false)
                .help(hint)
                .child(glyph(icon, 15., SOFT))
                .child(small(name, SOFT))
        }
    };
    let load = item(
        "composer-load-file",
        "载入文本",
        "载入 UTF-8 文本到发送区",
        &FOLDER,
    );
    let file = if t.file.is_some() {
        item("composer-stop-file", "停止", "停止文件发送", &STOP)
            .fill(c(ACTIVE))
            .on_press(|s: &mut Workbench| s.dispatch(Action::CancelFile))
    } else {
        FileTask::Send.bind(
            item(
                "composer-send-file",
                "发文件",
                "按原始字节分块发送文件",
                &FILE,
            ),
            t,
        )
    };
    row()
        .key("composer-files")
        .gap(3.)
        .center_y()
        .child(FileTask::Load.bind(load, t))
        .child(file)
}

pub(crate) fn progress(sent: u64, total: u64) -> El {
    let fraction = if total == 0 {
        0.
    } else {
        sent.min(total) as f32 / total as f32
    };
    let label = if total == 0 {
        "准备发送…".to_string()
    } else {
        format!(
            "{:.0}%   {} / {}",
            fraction * 100.,
            bytes(sent),
            bytes(total)
        )
    };
    line()
        .key("file-progress")
        .role("progressbar")
        .label(label.clone())
        .help(format!("已发送 {sent} / {total} 字节"))
        .child(code(label, ACCENT).shrink())
        .child(
            row()
                .min_w(24.)
                .grow(1.)
                .h(5.)
                .radius(3.)
                .fill(c(BORDER))
                .child(el().grow(fraction).h_full().radius(3.).fill(c(BLUE)))
                .child(el().grow(1. - fraction)),
        )
}
