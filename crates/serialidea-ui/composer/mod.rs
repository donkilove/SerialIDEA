pub(crate) mod files;
pub(crate) mod state;
#[cfg(test)]
mod tests;
use crate::{
    Action, Model, Tab, Workbench,
    components::{icons::*, *},
    theme::*,
};
use rune::{El, PopupMenu, TextStyle, Tx, col, row, text_input};
use serialidea_core::settings::parse_interval;

pub const CHECKSUMS: [(char, &str); 11] = [
    ('N', "无校验"),
    ('X', "XOR-8"),
    ('S', "SUM-8"),
    ('L', "LRC"),
    ('8', "CRC-8"),
    ('C', "Modbus LE"),
    ('M', "Modbus BE"),
    ('K', "XMODEM BE"),
    ('k', "XMODEM LE"),
    ('3', "CRC32 LE"),
    ('4', "CRC32 BE"),
];
pub const ENDINGS: [&str; 4] = ["无结束符", "CRLF", "LF", "CR"];

fn checksum_label(value: char) -> &'static str {
    match value {
        '8' => "CRC-8/MAXIM",
        'C' => "CRC-16/MODBUS (LE)",
        'M' => "CRC-16/MODBUS (BE)",
        'K' => "CRC-16/CCITT XMODEM (BE)",
        'k' => "CRC-16/CCITT XMODEM (LE)",
        '3' => "CRC-32 (LE)",
        '4' => "CRC-32 (BE)",
        _ => CHECKSUMS
            .iter()
            .find(|x| x.0 == value)
            .map_or("未知校验", |x| x.1),
    }
}

fn toolbar(m: &Model, width: f32) -> El {
    let t = m.tab();
    let narrow = width < 490.;
    let padding = if narrow { 3. } else { 7. };
    let mut bar = line()
        .key("send-options")
        .h(28.)
        .gap(if narrow { 2. } else { 3. });
    for (mode, name) in [('T', "文本"), ('H', "HEX"), ('D', "DEC")] {
        bar = bar.child(
            pill(format!("send-{mode}"), name, t.cfg.send_mode == mode)
                .px(padding)
                .on_press(move |s: &mut Workbench| s.model.tab_mut().select_send_mode(mode)),
        );
    }
    let ending = match ENDINGS.get(t.cfg.ending) {
        Some(_) if narrow && t.cfg.ending == 0 => "无",
        Some(name) => name,
        None => "无效",
    };
    let index = CHECKSUMS.iter().position(|x| x.0 == t.cfg.checksum);
    let checksum = index.map_or("无效", |i| CHECKSUMS[i].1);
    bar = bar
        .child(vline().key("send-mode-divider"))
        .child(
            pill("ending", ending, false)
                .px(padding)
                .label(format!("行结束符 {ending}"))
                .help("左键切换结束符，右键选择")
                .on_press(|s: &mut Workbench| {
                    let cfg = &mut s.model.tab_mut().cfg;
                    cfg.ending = cfg.ending.wrapping_add(1) % ENDINGS.len();
                })
                .on_secondary_press(|s: &mut Workbench, at, tx| {
                    let cfg = &s.model.tab().cfg;
                    let items = ENDINGS
                        .iter()
                        .enumerate()
                        .map(|(i, &name)| (i.to_string(), name));
                    let menu = PopupMenu::picker(items, &cfg.ending.to_string());
                    tx.popup_menu(menu, at, |s: &mut Workbench, pick, _| {
                        if let Some(i) = pick
                            .and_then(|v| v.parse::<usize>().ok())
                            .filter(|&i| i < ENDINGS.len())
                        {
                            s.model.tab_mut().cfg.ending = i;
                        }
                    });
                }),
        )
        .child(
            pill("checksum", checksum, t.cfg.checksum != 'N')
                .px(padding)
                .help(format!(
                    "{} · 左键切换校验，右键选择",
                    checksum_label(t.cfg.checksum)
                ))
                .on_press(move |s: &mut Workbench| {
                    let next = index.map_or(0, |i| (i + 1) % CHECKSUMS.len());
                    s.model.tab_mut().cfg.checksum = CHECKSUMS[next].0;
                })
                .on_secondary_press(|s: &mut Workbench, at, tx| {
                    let cfg = &s.model.tab().cfg;
                    let items = CHECKSUMS.map(|(id, _)| (id.to_string(), checksum_label(id)));
                    let menu = PopupMenu::picker(items, &cfg.checksum.to_string());
                    tx.popup_menu(menu, at, |s: &mut Workbench, pick, _| {
                        if let Some(id) = pick.and_then(|v| v.parse::<char>().ok()) {
                            s.model.tab_mut().cfg.checksum = id;
                        }
                    });
                }),
        )
        .child(
            tool(
                "advanced",
                if t.has_wrap() {
                    "已启用封装或转义"
                } else {
                    "帧头、帧尾和转义"
                },
                &MORE,
                m.advanced || t.has_wrap(),
            )
            .on_press(|s: &mut Workbench| s.model.advanced = !s.model.advanced),
        )
        .child(spacer().key("send-options-space"))
        .child(timer(t, narrow).key("send-timer"));
    if width >= 680. {
        bar = bar
            .child(vline().key("send-file-divider"))
            .child(files::shortcuts(t, false));
    }
    bar
}

fn timer(t: &Tab, narrow: bool) -> El {
    let invalid = parse_interval(t.interval.text.trim()).is_none();
    let label = if t.auto_send {
        "停止定时"
    } else {
        "定时发送"
    };
    let timer = if narrow {
        tool(
            "auto-send",
            label,
            if t.auto_send { &STOP } else { &CLOCK },
            t.auto_send,
        )
    } else {
        check(
            "auto-send",
            if t.auto_send {
                "停止定时"
            } else {
                "定时"
            },
            t.auto_send,
        )
    };
    let timer = if t.auto_send || (t.connected() && t.file.is_none() && !t.running) {
        timer.on_press(|s: &mut Workbench| s.dispatch(Action::AutoSend))
    } else {
        timer.disabled(true).focusable(false).opacity(0.5)
    };
    row()
        .center_y()
        .gap(4.)
        .child(
            field("interval", &t.interval, "ms")
                .label("定时发送间隔（毫秒）")
                .help("1–3600000 毫秒，停止定时后可修改")
                .w(if narrow { 60. } else { 71. })
                .px(4.)
                .h(26.)
                .border(1., c(if invalid { RED } else { BORDER }))
                .color(c(if t.auto_send { GREEN } else { TEXT }))
                .read_only(t.auto_send)
                .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().interval),
        )
        .child(small("ms", MUTED))
        .child(timer)
}

fn wrap_options(t: &Tab, width: f32) -> El {
    let (head, tail, escape) = if width < 545. {
        ("帧头", "帧尾", "转义")
    } else {
        ("帧头 HEX", "帧尾 HEX", "文本转义")
    };
    line()
        .key("frame-options")
        .h(26.)
        .child(small(head, SOFT))
        .child(
            field("header", &t.header, "AA 55")
                .label("帧头 HEX")
                .h(26.)
                .min_w(0.)
                .grow(1.)
                .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().header),
        )
        .child(small(tail, SOFT))
        .child(
            field("footer", &t.footer, "0D 0A")
                .label("帧尾 HEX")
                .h(26.)
                .min_w(0.)
                .grow(1.)
                .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().footer),
        )
        .child(
            check("escape", escape, t.cfg.escape_text)
                .help(r"文本模式支持 \r \n \t \0 \\ \xHH，校验仅覆盖负载")
                .on_press(|s: &mut Workbench| {
                    let t = s.model.tab_mut();
                    t.cfg.escape_text = !t.cfg.escape_text;
                }),
        )
}

fn editor(t: &Tab) -> El {
    text_input(&t.input, TextStyle::new(14., 450.).mono())
        .key("payload")
        .label("发送内容")
        .grow(1.)
        .min_w(0.)
        .h_full()
        .padding(8.)
        .radius(6.)
        .border(1., c(BORDER))
        .fill(c(INPUT))
        .color(c(TEXT))
        .indent_with_tab(false)
        .return_inserts_newline(false)
        .placeholder(
            match t.cfg.send_mode {
                'H' => "输入 HEX 字节，如 01 03 00 00 00 0A",
                'D' => "输入十进制字节，如 1, 3, 0, 10",
                _ => "输入 UTF-8 文本，例如 AT",
            },
            c(MUTED),
        )
        .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().input)
        .on_input_change(|s: &mut Workbench, _| {
            let t = s.model.tab_mut();
            t.reset_recall();
            t.error.clear();
        })
        .on_input_key(|s: &mut Workbench, e, _| {
            let mods = e.mods;
            if mods.shift || mods.ctrl || mods.cmd || mods.alt || mods.logo {
                return false;
            }
            s.model.tab_mut().history_key(&e.key)
        })
        .on_submit(|s: &mut Workbench, _: &mut Tx| {
            if !s.model.tab().input.is_composing() {
                s.dispatch(Action::Send);
            }
        })
}

fn preview(t: &Tab) -> El {
    // Serial events redraw the terminal even if the send buffer is unchanged.
    // Include the actual text so replacing an editor (e.g. a slot) invalidates
    // the preview even when the old and new models have the same revision.
    let version = (
        t.input.text.as_str(),
        t.header.text.as_str(),
        t.footer.text.as_str(),
        t.cfg.send_mode,
        t.cfg.checksum,
        t.cfg.ending,
        t.cfg.escape_text,
    );
    rune::memo("frame-preview", version, || {
        let info = match t.wire_preview() {
            Ok(text) => code(text.clone(), ACCENT).help(text),
            Err(e) => small(e.clone(), RED).help(e),
        };
        info.min_w(0.).shrink()
    })
}

fn footer(t: &Tab, width: f32) -> El {
    let mut bar = line()
        .key("send-status")
        .h(if width < 680. { 23. } else { 18. });
    if let Some((sent, total)) = t.file {
        bar = bar.child(
            files::progress(sent, total)
                .key("composer-file-progress")
                .min_w(0.)
                .shrink(),
        );
    } else {
        let show_hint = width >= 630. || t.input.text.is_empty();
        if !t.input.text.is_empty() {
            bar = bar.child(preview(t));
        }
        bar = bar.child(spacer().key("send-status-space"));
        if show_hint {
            let hint = format!(
                "↑↓ 历史 ({})   Enter 发送   Shift+Enter 换行",
                t.history.len()
            );
            bar = bar.child(small(hint, MUTED).key("send-hint").shrink());
        }
    }
    if width < 680. {
        bar = bar.child(files::shortcuts(t, true));
    }
    bar
}

pub fn view(m: &Model, height: f32, width: f32) -> El {
    let t = m.tab();
    let mut root = col()
        .key("composer")
        .w_full()
        .h(height)
        .px(if width < 490. { 7. } else { 11. })
        .py(6.)
        .gap(5.)
        .radius(8.)
        .fill(c(SURFACE))
        .child(toolbar(m, width));
    if m.advanced {
        root = root.child(wrap_options(t, width));
    }
    let send = primary(
        "send",
        "发送",
        &SEND,
        Action::Send,
        t.connected() && !t.running && t.file.is_none() && !t.input.is_composing(),
    )
    .w(if width < 490. { 76. } else { 91. })
    .h_full();
    root.child(
        row()
            .key(format!("send-input-{}", t.id))
            .w_full()
            .min_h(0.)
            .grow(1.)
            .gap(9.)
            .child(editor(t))
            .child(send),
    )
    .child(footer(t, width))
}
