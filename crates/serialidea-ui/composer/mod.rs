pub(crate) mod files;
pub(crate) mod state;
#[cfg(test)]
mod tests;
use crate::{
    Action, Model, Tab, Workbench,
    components::{icons::*, *},
    theme::*,
    workbench::shell::Popup,
};
use rune::{Align, El, PopupMenu, ScrollSpec, Side, TextStyle, Tx, col, row, text_input};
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

pub const INTERVALS: [u64; 6] = [10, 50, 100, 200, 500, 1000];

pub(crate) fn interval_menu(m: &Model) -> El {
    let current = m.tab().interval.text.trim();
    let mut menu = popover("interval-menu", "常用定时间隔")
        .anchored("interval-presets", Side::Top, Align::End, 5.)
        .w(136.)
        .modal(true, |s: &mut Workbench| s.model.shell.popup = None)
        .child(line().h(26.).px(8.).child(bold("常用定时间隔")))
        .child(hline());
    for ms in INTERVALS {
        let value = ms.to_string();
        let active = current == value;
        let text = format!("{ms} ms");
        let mut item = button(format!("interval-{ms}"), &text, active)
            .w_full()
            .h(28.)
            .child(code(&text, if active { TEXT } else { SOFT }))
            .child(spacer());
        if active {
            item = item.child(glyph(&CHECK, 14., ACCENT));
        }
        menu = menu.child(item.on_press(move |s: &mut Workbench| {
            let tab = s.model.tab_mut();
            if !tab.auto_send {
                tab.interval.replace_text_recorded(&value);
            }
            s.model.shell.popup = None;
        }));
    }
    menu
}

pub(crate) fn ending_menu(m: &Model) -> El {
    let current = m.tab().cfg.ending;
    let mut menu = popover("ending-menu", "行结束符")
        .anchored("ending", Side::Top, Align::Start, 5.)
        .w(156.)
        .modal(true, |s: &mut Workbench| s.model.shell.popup = None)
        .child(line().h(26.).px(8.).child(bold("行结束符")))
        .child(hline());
    for (i, &name) in ENDINGS.iter().enumerate() {
        let active = current == i;
        let mut item = button(format!("ending-{i}"), name, active)
            .w_full()
            .h(29.)
            .child(small(name, if active { TEXT } else { SOFT }))
            .child(spacer());
        if active {
            item = item.child(glyph(&CHECK, 14., ACCENT));
        }
        menu = menu.child(item.on_press(move |s: &mut Workbench| {
            s.model.tab_mut().cfg.ending = i;
            s.model.shell.popup = None;
        }));
    }
    menu
}

pub(crate) fn checksum_menu(m: &Model) -> El {
    let current = m.tab().cfg.checksum;
    let mut list = col()
        .key("checksum-list")
        .w_full()
        .max_h(260.)
        .gap(2.)
        .scroll(ScrollSpec::default());
    for (id, _) in CHECKSUMS {
        let active = current == id;
        let name = checksum_label(id);
        let mut item = button(format!("checksum-{id}"), name, active)
            .w_full()
            .h(29.)
            .child(
                small(name, if active { TEXT } else { SOFT })
                    .min_w(0.)
                    .grow(1.),
            )
            .child(spacer());
        if active {
            item = item.child(glyph(&CHECK, 14., ACCENT));
        }
        list = list.child(item.on_press(move |s: &mut Workbench| {
            s.model.tab_mut().cfg.checksum = id;
            s.model.shell.popup = None;
        }));
    }
    popover("checksum-menu", "自动校验")
        .anchored("checksum", Side::Top, Align::Start, 5.)
        .w(232.)
        .modal(true, |s: &mut Workbench| s.model.shell.popup = None)
        .child(line().h(26.).px(8.).child(bold("自动校验")))
        .child(hline())
        .child(list)
}

fn toolbar(m: &Model, width: f32) -> El {
    let t = m.tab();
    let narrow = width < 540.;
    let padding = if narrow { 4. } else { 7. };
    let mut modes = segmented("send-modes");
    for (mode, name) in [('T', "文本"), ('H', "HEX"), ('D', "DEC")] {
        modes = modes.child(
            pill(format!("send-{mode}"), name, t.cfg.send_mode == mode)
                .h(22.)
                .px(if narrow { 4. } else { 7. })
                .radius(4.)
                .on_press(move |s: &mut Workbench| s.model.tab_mut().select_send_mode(mode)),
        );
    }
    let ending_full = ENDINGS.get(t.cfg.ending).copied().unwrap_or("无效");
    let ending = if narrow && t.cfg.ending == 0 {
        "无"
    } else {
        ending_full
    };
    let index = CHECKSUMS.iter().position(|x| x.0 == t.cfg.checksum);
    let checksum = index.map_or("无效", |i| CHECKSUMS[i].1);
    let ending_open = matches!(m.shell.popup, Some(Popup::Ending));
    let checksum_open = matches!(m.shell.popup, Some(Popup::Checksum));
    let wrap_active = m.advanced || t.has_wrap();
    let wrap_tip = if t.has_wrap() {
        "已启用帧头/帧尾封装或文本转义"
    } else {
        "帧头、帧尾 HEX 封装与文本转义"
    };
    let advanced = if width >= 590. {
        button("advanced", "帧头、帧尾和转义", wrap_active)
            .h(26.)
            .px(7.)
            .gap(4.)
            .fill(c(if wrap_active { ACTIVE } else { INPUT }))
            .border(1., c(if wrap_active { BLUE } else { BORDER }))
            .help(wrap_tip)
            .child(glyph(&MORE, 14., if wrap_active { ACCENT } else { SOFT }))
            .child(small(
                if t.has_wrap() {
                    "封装 · 启"
                } else {
                    "封装"
                },
                if wrap_active { TEXT } else { SOFT },
            ))
            .on_press(|s: &mut Workbench| s.model.advanced = !s.model.advanced)
    } else {
        tool("advanced", wrap_tip, &MORE, wrap_active)
            .on_press(|s: &mut Workbench| s.model.advanced = !s.model.advanced)
    };
    let mut bar = line()
        .key("send-options")
        .h(28.)
        .gap(if narrow { 3. } else { 4. })
        .child(modes)
        .child(
            dropdown(
                "ending",
                format!("行结束符 {ending_full}"),
                ending,
                ending_open,
            )
            .px(padding)
            .help("点击选择行结束符（CRLF / LF / CR / 无）")
            .on_press(|s: &mut Workbench| {
                s.model.shell.popup = if matches!(s.model.shell.popup, Some(Popup::Ending)) {
                    None
                } else {
                    Some(Popup::Ending)
                };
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
            dropdown(
                "checksum",
                checksum_label(t.cfg.checksum),
                checksum,
                checksum_open || t.cfg.checksum != 'N',
            )
            .px(padding)
            .help(format!(
                "{} · 点击选择自动校验算法",
                checksum_label(t.cfg.checksum)
            ))
            .on_press(|s: &mut Workbench| {
                s.model.shell.popup = if matches!(s.model.shell.popup, Some(Popup::Checksum)) {
                    None
                } else {
                    Some(Popup::Checksum)
                };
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
        .child(advanced)
        .child(spacer().key("send-options-space"))
        .child(timer(t, narrow, matches!(m.shell.popup, Some(Popup::Interval))).key("send-timer"));
    if width >= 720. {
        bar = bar
            .child(vline().key("send-file-divider"))
            .child(files::shortcuts(t, false));
    }
    bar
}

fn timer(t: &Tab, narrow: bool, interval_open: bool) -> El {
    let invalid = parse_interval(t.interval.text.trim()).is_none();
    let label = if t.auto_send {
        "停止定时"
    } else {
        "定时发送"
    };
    let timer = if narrow {
        let mut b = tip(button("auto-send", label, t.auto_send), label)
            .size(28., 28.)
            .px(0.)
            .child(glyph(
                if t.auto_send { &STOP } else { &CLOCK },
                16.,
                if t.auto_send { GREEN } else { SOFT },
            ));
        if t.auto_send {
            b = b
                .fill(c(GREEN).alpha(0.18))
                .hover(c(GREEN).alpha(0.26))
                .border(1., c(GREEN).alpha(0.55));
        }
        b
    } else {
        let mut b = button("auto-send", label, t.auto_send)
            .h(26.)
            .px(8.)
            .gap(5.)
            .checked(t.auto_send)
            .border(1., c(if t.auto_send { GREEN } else { BORDER }))
            .child(glyph(
                if t.auto_send { &STOP } else { &CLOCK },
                14.,
                if t.auto_send { GREEN } else { SOFT },
            ))
            .child(small(
                if t.auto_send {
                    "停止定时"
                } else {
                    "定时"
                },
                if t.auto_send { GREEN } else { SOFT },
            ));
        if t.auto_send {
            b = b.fill(c(GREEN).alpha(0.16)).hover(c(GREEN).alpha(0.24));
        } else {
            b = b.fill(c(INPUT));
        }
        b
    };
    let timer = if t.auto_send || (t.connected() && t.file.is_none() && !t.running) {
        timer.on_press(|s: &mut Workbench| s.dispatch(Action::AutoSend))
    } else {
        timer.disabled(true).focusable(false).opacity(0.5)
    };
    let mut group = row().center_y().gap(4.).child(
        field("interval", &t.interval, "ms")
            .label("定时发送间隔（毫秒）")
            .help("1–3600000 毫秒，停止定时后可修改")
            .w(if narrow { 56. } else { 58. })
            .px(4.)
            .h(26.)
            .border(1., c(if invalid { RED } else { BORDER }))
            .color(c(if t.auto_send { GREEN } else { TEXT }))
            .read_only(t.auto_send)
            .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().interval),
    );
    if !narrow {
        let presets = button("interval-presets", "常用定时间隔", interval_open)
            .size(22., 26.)
            .px(0.)
            .radius(5.)
            .fill(c(INPUT))
            .border(1., c(if interval_open { ACCENT } else { BORDER }))
            .help("选择常用定时间隔")
            .child(glyph(
                &CHEVRON_DOWN,
                12.,
                if interval_open { ACCENT } else { MUTED },
            ));
        let presets = if t.auto_send {
            presets.disabled(true).focusable(false).opacity(0.5)
        } else {
            presets.on_press(|s: &mut Workbench| {
                s.model.shell.popup = if matches!(s.model.shell.popup, Some(Popup::Interval)) {
                    None
                } else {
                    Some(Popup::Interval)
                };
            })
        };
        group = group.child(presets);
    }
    group.child(small("ms", MUTED)).child(timer)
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
        .h(if width < 720. { 23. } else { 18. });
    if let Some((sent, total)) = t.file {
        bar = bar.child(
            files::progress(sent, total)
                .key("composer-file-progress")
                .min_w(0.)
                .shrink(),
        );
    } else {
        let show_hint = width >= 660. || t.input.text.is_empty();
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
    if width < 720. {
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
        .clip_rounded(8.)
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
