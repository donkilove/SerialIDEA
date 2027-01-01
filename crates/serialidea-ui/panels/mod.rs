mod files;
mod library;
mod ports;
use crate::{
    Model, Workbench,
    components::{icons::*, *},
    theme::*,
};
use rune::{El, col};
use serialidea_core::highlight::inspect_bytes;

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
    col()
        .key("left-panel")
        .w(width)
        .h_full()
        .fill(c(SURFACE))
        .radius(8.)
        .child(header)
        .child(content)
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
    let info = inspect_bytes(&p.bytes);
    let mut body = scroll_panel()
        .child(
            line()
                .child(code(format!("#{}  {}", p.id, p.direction()), GREEN))
                .child(spacer())
                .child(code(&p.time, MUTED)),
        )
        .child(bold(format!("{} 字节", info.length)));
    for (name, value) in [
        ("HEX", info.hex),
        ("DEC", info.dec),
        ("UTF-8", info.utf8),
        ("GB18030", info.gb18030),
    ] {
        body = body
            .child(
                line()
                    .child(small(name, SOFT))
                    .child(spacer())
                    .child(copy_button(&format!("copy-{name}"), value.clone())),
            )
            .child(
                rune::text(value.chars().take(1024).collect::<String>())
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
        ("CRC-8", info.crc8_maxim),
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
        body = body.child(
            line()
                .child(small(name, MUTED))
                .child(spacer())
                .child(code(value, SOFT).selectable(true).shrink()),
        );
    }
    root.child(body)
}
