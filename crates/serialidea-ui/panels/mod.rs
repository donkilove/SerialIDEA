mod files;
mod library;
mod ports;
use crate::{
    Model, Workbench,
    components::{icons::*, *},
    theme::*,
};
use rune::{El, FileDialogOptions, FileDialogResult, Tx, col};
use serialidea_core::highlight::inspect_bytes;

pub(crate) fn export(tx: &mut Tx, s: &mut Workbench, binary: bool) {
    let t = s.model.tab();
    let (id, generation) = (t.id.clone(), t.generation);
    let (task, name, ext) = if binary {
        (crate::FileTask::Binary, "RX 原始字节", "bin")
    } else {
        (crate::FileTask::Text, "TX/RX 记录", "txt")
    };
    let mut opts = FileDialogOptions::new().filter(name, &[ext]);
    opts.file_name = Some(format!("serialidea-log.{ext}"));
    tx.save_file(
        opts,
        move |s: &mut Workbench, result: FileDialogResult, _: &mut Tx| match result {
            Ok(Some(path)) => s.dispatch(crate::Action::File(task, id, generation, path)),
            Ok(None) => {}
            Err(e) => s.model.note = format!("文件对话框错误 {e:?}"),
        },
    );
}

pub fn left(m: &Model, width: f32) -> El {
    let p = m.layout.left_panel.as_deref().unwrap_or("ports");
    let (title, content) = match p {
        "commands" => ("指令库", library::commands(m)),
        "autoreply" => ("自动应答", library::replies(m)),
        "sequence" => ("指令序列", library::sequences(m)),
        "highlights" => ("终端高亮", library::highlights(m)),
        "transfer" => ("文件与抓包", files::panel(m)),
        _ => ("串口与参数", ports::view(m)),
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
            s.model.editor = None;
        },
    ));
    let content = content.key(format!(
        "panel-{p}-{}",
        if m.editor.is_some() { "edit" } else { "view" }
    ));
    let mut panel = col()
        .key("left-panel")
        .w(width)
        .h_full()
        .fill(c(SURFACE))
        .radius(8.)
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
                        let mut opts = FileDialogOptions::new().filter("RX 原始字节", &["bin"]);
                        opts.title = "选择抓包文件".into();
                        tx.open_file(
                            opts,
                            move |s: &mut Workbench, result: FileDialogResult, _: &mut Tx| {
                                match result {
                                    Ok(Some(path)) => {
                                        s.dispatch(crate::Action::LoadReplay(id, path, false))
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

pub fn inspector(m: &Model, width: f32) -> El {
    let root = col()
        .key("inspector-pane")
        .w(width)
        .h_full()
        .fill(c(SURFACE))
        .radius(8.)
        .child(
            heading("帧检查器").child(spacer()).child(
                tool("collapse-right", "收起检查器", &CLOSE, false)
                    .on_press(|s: &mut Workbench| s.model.layout.right_panel = None),
            ),
        );
    let Some(p) = &m.tab().selected else {
        return root.child(
            col()
                .w_full()
                .grow(1.)
                .center()
                .gap(9.)
                .child(glyph(&FRAME, 26., MUTED))
                .child(small("点击终端中的数据帧", MUTED)),
        );
    };
    // A live stream may append thousands of packets per second. Checksums,
    // decoded strings and clipboard data depend only on the selected frame.
    let frame = (m.tab().stream_id, p.id);
    let pages = if m.inspection.frame == frame {
        m.inspection.pages
    } else {
        [0; 4]
    };
    root.child(rune::memo(
        "inspection-data",
        (frame, pages, m.shell.light),
        || inspect_frame(p, frame, pages),
    ))
}

fn page_value(value: &str, index: usize, numeric: bool) -> (String, usize) {
    if numeric {
        // Keep complete byte tokens, including three-digit decimal numbers.
        const BYTES: usize = 96;
        let tokens = value.split_whitespace();
        let pages = tokens.clone().count().div_ceil(BYTES).max(1);
        let text = tokens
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

fn inspect_frame(p: &serialidea_core::codec::Packet, frame: (u64, u64), pages: [usize; 4]) -> El {
    let info = inspect_bytes(&p.bytes);
    let mut body = scroll_panel()
        .child(
            line()
                .child(code(format!("#{}  {}", p.id, p.direction()), GREEN))
                .child(spacer())
                .child(code(&p.time, MUTED)),
        )
        .child(bold(format!("{} 字节", info.length)));
    for (i, (name, value)) in [
        ("HEX", info.hex),
        ("DEC", info.dec),
        ("UTF-8", info.utf8),
        ("GB18030", info.gb18030),
    ]
    .into_iter()
    .enumerate()
    {
        let index = pages[i];
        let (text, count) = page_value(&value, index, i < 2);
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
        body = body
            .child(header.child(
                copy_button(&format!("copy-{name}"), value).help(format!("复制整帧 {name}")),
            ))
            .child(
                rune::text(text)
                    .key(format!("bytes-{name}"))
                    .font(CODE)
                    .color(c(TEXT))
                    .w_full()
                    .wrap()
                    .wrap_anywhere()
                    .selectable(true),
            );
    }
    body = body.child(hline()).child(bold("校验值与首字节解码"));
    fn show<T: std::fmt::Display>(v: Option<T>) -> String {
        v.map(|n| n.to_string()).unwrap_or_else(|| "—".into())
    }
    for (name, value) in [
        ("XOR-8", info.xor8),
        ("SUM-8", info.sum8),
        ("LRC", info.lrc),
        ("CRC-8/MAXIM", info.crc8_maxim),
        ("Modbus LE", info.crc16_le),
        ("CRC-16 CCITT", info.crc16_ccitt),
        ("CRC-32", info.crc32),
        ("u16 LE", show(info.u16_le)),
        ("u16 BE", show(info.u16_be)),
        ("i16 LE", show(info.i16_le)),
        ("u32 LE", show(info.u32_le)),
        ("u32 BE", show(info.u32_be)),
        ("f32 LE", show(info.f32_le)),
        ("f32 BE", show(info.f32_be)),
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
        for (text, numeric, separator) in [(&decimal, true, " "), (&chinese, false, "")] {
            let (_, count) = page_value(text, 0, numeric);
            assert!(count > 1);
            let combined = (0..count)
                .map(|i| page_value(text, i, numeric).0)
                .collect::<Vec<_>>()
                .join(separator);
            assert_eq!(&combined, text);
        }
    }
}
