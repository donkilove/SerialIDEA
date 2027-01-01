pub(crate) mod state;
use crate::{
    Action, Model, Workbench,
    components::{icons::*, *},
    theme::*,
};
use rune::{El, Key, TextStyle, col, row, text_input};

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

pub fn view(m: &Model, height: f32, width: f32) -> El {
    let t = m.tab();
    let mut bar = line().h(30.).gap(3.);
    for (mode, name) in [('T', "文本"), ('H', "HEX"), ('D', "DEC")] {
        bar = bar.child(
            pill(format!("send-{mode}"), name, t.cfg.send_mode == mode)
                .on_press(move |s: &mut Workbench| s.model.tab_mut().cfg.send_mode = mode),
        );
    }
    let index = CHECKSUMS
        .iter()
        .position(|x| x.0 == t.cfg.checksum)
        .unwrap_or(0);
    bar = bar
        .child(vline())
        .child(
            pill("ending", ENDINGS[t.cfg.ending], false)
                .help("切换结束符")
                .on_press(|s: &mut Workbench| {
                    let t = s.model.tab_mut();
                    t.cfg.ending = (t.cfg.ending + 1) % 4;
                }),
        )
        .child(
            pill("checksum", CHECKSUMS[index].1, t.cfg.checksum != 'N')
                .help("切换校验方式")
                .on_press(move |s: &mut Workbench| {
                    s.model.tab_mut().cfg.checksum = CHECKSUMS[(index + 1) % CHECKSUMS.len()].0;
                }),
        )
        .child(
            tool("advanced", "帧头、帧尾和转义", &MORE, m.advanced)
                .on_press(|s: &mut Workbench| s.model.advanced = !s.model.advanced),
        )
        .child(spacer());
    let timer = check("auto-send", "定时", t.auto_send)
        .on_press(|s: &mut Workbench| s.dispatch(Action::AutoSend));
    if width >= 495. {
        bar = bar
            .child(timer)
            .child(
                field("interval", &t.interval, "ms")
                    .w(65.)
                    .h(26.)
                    .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().interval),
            )
            .child(small("ms", MUTED));
    } else {
        bar = bar.child(tool_action(
            "auto-send",
            "定时发送",
            &CLOCK,
            t.auto_send,
            Action::AutoSend,
        ));
    }
    let mut root = col()
        .key("composer")
        .w_full()
        .h(height)
        .px(11.)
        .py(7.)
        .gap(6.)
        .radius(8.)
        .fill(c(SURFACE))
        .child(bar);
    if m.advanced {
        root = root.child(
            line()
                .key("frame-options")
                .h(26.)
                .child(small("帧头", SOFT))
                .child(
                    field("header", &t.header, "AA 55")
                        .h(26.)
                        .min_w(0.)
                        .grow(1.)
                        .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().header),
                )
                .child(small("帧尾", SOFT))
                .child(
                    field("footer", &t.footer, "0D 0A")
                        .h(26.)
                        .min_w(0.)
                        .grow(1.)
                        .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().footer),
                )
                .child(check("escape", "文本转义", t.cfg.escape_text).on_press(
                    |s: &mut Workbench| {
                        let t = s.model.tab_mut();
                        t.cfg.escape_text = !t.cfg.escape_text;
                    },
                )),
        );
    }
    let input = text_input(&t.input, TextStyle::new(14., 450.).mono())
        .key("payload")
        .label("发送内容")
        .grow(1.)
        .min_w(0.)
        .h_full()
        .padding(9.)
        .radius(6.)
        .border(1., c(BORDER))
        .fill(c(INPUT))
        .color(c(TEXT))
        .indent_with_tab(false)
        .placeholder(
            match t.cfg.send_mode {
                'H' => "输入 HEX 字节，如 01 03 00 00 00 0A",
                'D' => "输入十进制字节，如 1, 3, 0, 10",
                _ => "输入要发送的文本，例如 AT",
            },
            c(MUTED),
        )
        .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().input)
        .on_key_preview(|s: &mut Workbench, e, _| {
            let t = s.model.tab_mut();
            if t.input.is_composing() || e.mods.shift || e.mods.ctrl || e.mods.alt {
                return false;
            }
            let cursor = t.input.focus;
            match e.key {
                Key::Up if !t.input.text[..cursor].contains('\n') => t.recall(true),
                Key::Down if !t.input.text[cursor..].contains('\n') => t.recall(false),
                _ => false,
            }
        })
        .on_submit(|s: &mut Workbench, _| s.dispatch(Action::Send));
    let send = primary(
        "send",
        "发送",
        &SEND,
        Action::Send,
        t.connected() && !t.running && t.file.is_none(),
    )
    .w(91.)
    .h_full();
    let mut footer = line()
        .h(16.)
        .child(small("Enter 发送    Shift+Enter 换行", MUTED));
    if width > 530. {
        footer = footer.child(small("   ↑ ↓ 历史", MUTED));
    }
    footer = footer.child(spacer());
    if !t.input.text.is_empty() {
        footer = footer.child(match t.encode() {
            Ok(bytes) => code(format!("帧长 {} B", bytes.len()), ACCENT),
            Err(e) => small(e, RED).shrink(),
        });
    }
    root.child(
        row()
            .key(format!("send-input-{}", t.id))
            .w_full()
            .min_h(0.)
            .grow(1.)
            .gap(9.)
            .child(input)
            .child(send),
    )
    .child(footer)
}
