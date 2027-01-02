mod files;
mod library;
mod ports;
use crate::{
    Model, Workbench,
    components::{icons::*, *},
    terminal::state::InspectedFrame,
    theme::*,
};
pub(crate) use files::log_exports;
pub(crate) use library::form_menu;
pub(crate) use ports::{param_menu, port_picker_menu, timeout_menu};
use rune::{El, FileDialogOptions, FileDialogResult, Tx, col};
use serialidea_core::codec::Packet;
use std::sync::Arc;

pub(crate) fn export(tx: &mut Tx, s: &mut Workbench, binary: bool) {
    let task = if binary {
        crate::FileTask::Binary
    } else {
        crate::FileTask::Text
    };
    task.choose(s, tx);
}

pub fn left(m: &Model, width: f32, height: f32) -> El {
    let p = m.layout.left_panel.as_deref().unwrap_or("ports");
    let (title, content) = match p {
        "commands" => ("指令库", library::commands(m)),
        "autoreply" => ("自动应答", library::replies(m)),
        "sequence" => ("指令序列", library::sequences(m)),
        "transfer" => ("文件与抓包", files::panel(m)),
        _ => ("串口与参数", ports::view(m, height)),
    };
    let mut header = heading(title).child(spacer());
    if p == "ports" {
        header = header.child(tool_action(
            "refresh",
            "刷新设备",
            &REFRESH,
            false,
            crate::Action::Refresh,
        ));
    }
    header = header.child(tool("collapse-left", "收起侧栏", &MINUS, false).on_press(
        |s: &mut Workbench| {
            s.model.layout.left_panel = None;
            s.model.group_rename = None;
            if s.model
                .editor
                .as_ref()
                .is_some_and(|e| e.owner != "highlights")
            {
                s.model.editor = None;
            }
        },
    ));
    let content = content.key(format!(
        "panel-{p}-{}",
        if library::editing(m, p) {
            "edit"
        } else {
            "view"
        }
    ));
    let mut panel = col()
        .key("left-panel")
        .w(width)
        .h_full()
        .fill(c(SURFACE))
        .clip_rounded(8.)
        .child(header);
    if p == "ports" && m.tab().cfg.port == "SIM:REPLAY" {
        let name = m.replay_name.as_deref().unwrap_or("内置抓包");
        let mut file_row = line()
            .px(10.)
            .h(34.)
            .gap(6.)
            .child(small(name, MUTED).min_w(0.).grow(1.).help(name));
        if m.replay_loading {
            file_row = file_row.child(small("正在读取…", ACCENT));
        } else if m.tab().status == crate::Status::Closed {
            file_row = file_row.child(
                pill("replay-open", "载入回放", true)
                    .help("选择最多 8 MiB 的 RX 原始字节文件，连接后回放一次")
                    .on_press(|s: &mut Workbench, tx: &mut Tx| {
                        let id = s.model.tab().id.clone();
                        let device = s.model.tab().device_revision;
                        let mut opts = FileDialogOptions::new().filter("RX 原始字节", &["bin"]);
                        opts.title = "选择抓包文件".into();
                        tx.open_file(
                            opts,
                            move |s: &mut Workbench, result: FileDialogResult, _: &mut Tx| {
                                match result {
                                    Ok(Some(path)) => {
                                        if device == s.model.tab().device_revision {
                                            s.dispatch(crate::Action::LoadReplay(id, path, false))
                                        } else {
                                            s.model.note = "会话已改变，请重新选择抓包文件".into();
                                        }
                                    }
                                    Ok(None) => {}
                                    Err(e) => s.model.note = format!("文件对话框错误 {e:?}"),
                                }
                            },
                        );
                    }),
            );
        } else {
            file_row = file_row.child(small("断开后可换文件", SOFT));
        }
        panel = panel.child(file_row);
    }
    panel.child(content)
}

pub fn right(m: &Model, width: f32) -> El {
    if m.layout.right_panel.as_deref() == Some("highlights") {
        let header = heading("终端高亮").child(spacer()).child(
            tool("collapse-right", "收起侧栏", &CLOSE, false).on_press(|s: &mut Workbench| {
                s.model.layout.right_panel = None;
                s.model.highlight_filter = None;
                if s.model
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.owner == "highlights")
                {
                    s.model.editor = None;
                }
            }),
        );
        let content = library::highlights(m).key(format!(
            "panel-highlights-{}",
            if library::editing(m, "highlights") {
                "edit"
            } else {
                "view"
            }
        ));
        return col()
            .key("right-panel")
            .w(width)
            .h_full()
            .fill(c(SURFACE))
            .clip_rounded(8.)
            .child(header)
            .child(content);
    }
    inspector(m, width)
}

pub fn inspector(m: &Model, width: f32) -> El {
    let t = m.tab();
    let inspected = t.inspected_frame();
    let mut header = heading("帧检查器").child(spacer());
    if inspected.is_some() {
        let source = if t.selected.is_some() {
            "已选帧"
        } else {
            "可见末帧"
        };
        header = header.child(small(source, MUTED));
    }
    let root = col()
        .key("inspector-pane")
        .w(width)
        .h_full()
        .fill(c(SURFACE))
        .clip_rounded(8.)
        .child(
            header.child(
                tool("collapse-right", "收起检查器", &CLOSE, false)
                    .on_press(|s: &mut Workbench| s.model.layout.right_panel = None),
            ),
        );
    let Some((p, inspected)) = inspected else {
        let message = if !t.rows().is_empty() {
            "当前筛选没有匹配帧"
        } else if t.frozen.is_some() {
            "冻结时没有数据帧"
        } else {
            "收到数据后将显示末帧"
        };
        return root.child(
            col()
                .key("inspector-empty")
                .w_full()
                .grow(1.)
                .center()
                .gap(9.)
                .child(glyph(&FRAME, 26., MUTED))
                .child(small(message, MUTED)),
        );
    };
    let frame = inspected.key;
    let pages = if m.inspection.frame == frame {
        m.inspection.pages
    } else {
        [0; 4]
    };
    root.child(rune::memo(
        "inspection-data",
        (frame, pages, m.shell.light),
        || inspect_frame(p, &inspected, pages),
    ))
}

fn frame_value(frame: &InspectedFrame, column: usize) -> &str {
    let info = &frame.info;
    [&info.hex, &info.dec, &info.utf8, &info.gb18030][column]
}

fn page_value(value: &str, index: usize, bytes: Option<usize>) -> (String, usize) {
    if let Some(len) = bytes {
        // The byte count already tells us how many tokens there are, even
        // for variable-width decimals. Don't scan the full frame to count.
        const BYTES: usize = 96;
        let pages = len.div_ceil(BYTES).max(1);
        if pages == 1 {
            return (value.to_owned(), 1);
        }
        let text = value
            .split(' ')
            .skip(index * BYTES)
            .take(BYTES)
            .collect::<Vec<_>>()
            .join(" ");
        (text, pages)
    } else {
        // Decode the entire frame first, then page Unicode characters so a
        // Chinese character split across two byte chunks is never corrupted.
        const CHARS: usize = 192;
        let pages = value.chars().count().div_ceil(CHARS).max(1);
        let text = value.chars().skip(index * CHARS).take(CHARS).collect();
        (text, pages)
    }
}

fn inspect_frame(p: &Packet, inspected: &Arc<InspectedFrame>, pages: [usize; 4]) -> El {
    let frame = inspected.key;
    let info = &inspected.info;
    let mut body = scroll_panel()
        .child(
            line()
                .child(code(
                    format!("#{}  {}", p.id, p.direction()),
                    if p.tx { YELLOW } else { GREEN },
                ))
                .child(spacer())
                .child(code(&p.time, MUTED)),
        )
        .child(bold(format!("{} 字节", info.length)));
    for (i, name) in ["HEX", "DEC", "UTF-8", "GB18030"].into_iter().enumerate() {
        let index = pages[i];
        let (text, count) = page_value(
            frame_value(inspected, i),
            index,
            (i < 2).then_some(info.length),
        );
        let mut header = line().child(small(name, SOFT)).child(spacer());
        if count > 1 {
            let change = move |next: usize| {
                move |s: &mut Workbench| {
                    let mut pages = pages;
                    pages[i] = next;
                    s.model.inspection = crate::Inspection { frame, pages };
                }
            };
            header = header
                .child(
                    pill(format!("prev-{name}"), "‹", false)
                        .w(22.)
                        .px(0.)
                        .help("上一页")
                        .on_press(change((index + count - 1) % count)),
                )
                .child(code(format!("{}/{}", index + 1, count), MUTED))
                .child(
                    pill(format!("next-{name}"), "›", false)
                        .w(22.)
                        .px(0.)
                        .help("下一页")
                        .on_press(change((index + 1) % count)),
                );
        }
        // Capture the rendered frame, even if another packet arrives before
        // the press is handled. Only clone its full string on actual copy.
        let inspected = inspected.clone();
        let copy = tool(
            &format!("copy-{name}"),
            &format!("复制整帧 {name}"),
            &COPY,
            false,
        )
        .on_press(move |s: &mut Workbench, tx: &mut Tx| {
            tx.copy(frame_value(&inspected, i));
            s.model.note = "已复制".into();
        });
        body = body.child(header.child(copy)).child(
            col()
                .w_full()
                .padding(8.)
                .radius(6.)
                .fill(c(INPUT))
                .border(1., c(BORDER))
                .child(
                    rune::text(text)
                        .key(format!("bytes-{name}"))
                        .font(CODE)
                        .color(c(TEXT))
                        .w_full()
                        .wrap()
                        .wrap_anywhere()
                        .selectable(true),
                ),
        );
    }
    body = body.child(hline()).child(bold("校验值与首字节解码"));
    fn show<T: std::fmt::Display>(v: Option<T>) -> String {
        v.map(|n| n.to_string()).unwrap_or_else(|| "—".into())
    }
    fn show_f32(v: Option<f32>) -> String {
        match v {
            Some(0.0) => "0".into(),
            Some(n) if n.abs() >= 1e6 || n.abs() < 1e-4 => format!("{n:.5e}"),
            Some(n) => {
                let s = format!("{n:.6}");
                s.trim_end_matches('0').trim_end_matches('.').to_owned()
            }
            None => "—".into(),
        }
    }
    for (name, value) in [
        ("XOR-8", info.xor8.clone()),
        ("SUM-8", info.sum8.clone()),
        ("LRC", info.lrc.clone()),
        ("CRC-8/MAXIM", info.crc8_maxim.clone()),
        ("Modbus LE", info.crc16_le.clone()),
        ("CRC-16 CCITT", info.crc16_ccitt.clone()),
        ("CRC-32", info.crc32.clone()),
        ("u16 LE", show(info.u16_le)),
        ("u16 BE", show(info.u16_be)),
        ("i16 LE", show(info.i16_le)),
        ("u32 LE", show(info.u32_le)),
        ("u32 BE", show(info.u32_be)),
        ("f32 LE", show_f32(info.f32_le)),
        ("f32 BE", show_f32(info.f32_be)),
    ] {
        let mut row = line().child(small(name, MUTED)).child(spacer()).child(
            rune::text(value.clone())
                .font(CODE)
                .color(c(SOFT))
                .selectable(true)
                .shrink()
                .wrap()
                .wrap_anywhere(),
        );
        if value != "—" {
            row = row.child(
                copy_button(
                    &format!("inspect-copy-{}", name.replace([' ', '/'], "-")),
                    value,
                )
                .help(format!("复制 {name}")),
            );
        }
        body = body.child(row);
    }
    body
}

#[cfg(test)]
mod tests {
    use super::page_value;

    #[test]
    fn inspector_pages_round_trip_byte_tokens_and_unicode() {
        let decimal = (0..=255)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let chinese = "温度🌡️=25\r\n".repeat(256);
        for (text, bytes, separator) in [(&decimal, Some(256), " "), (&chinese, None, "")] {
            let (_, count) = page_value(text, 0, bytes);
            assert!(count > 1);
            let combined = (0..count)
                .map(|i| page_value(text, i, bytes).0)
                .collect::<Vec<_>>()
                .join(separator);
            assert_eq!(&combined, text);
        }
    }
}
