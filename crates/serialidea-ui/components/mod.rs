pub mod icons;
use crate::{Action, Status, Workbench, theme::*};
use rune::{Align, Cursor, El, Icon, TextEdit, Tx, el, icon, row, text, text_input};

pub fn label(value: impl Into<String>, color: u32) -> El {
    text(value.into()).font(BODY).color(c(color)).truncate()
}
pub fn small(value: impl Into<String>, color: u32) -> El {
    label(value, color).font(SMALL)
}
pub fn code(value: impl Into<String>, color: u32) -> El {
    label(value, color).font(CODE)
}
pub fn bold(value: impl Into<String>) -> El {
    label(value, TEXT).font(TITLE)
}
pub fn spacer() -> El {
    el().grow(1.)
}
pub fn dot(color: u32) -> El {
    el().size(7., 7.).radius(4.).fill(c(color))
}
pub fn hline() -> El {
    el().h(1.).w_full().fill(c(BORDER))
}
pub fn vline() -> El {
    el().w(1.).h(16.).fill(c(BORDER))
}
pub fn glyph(g: &'static Icon, size: f32, color: u32) -> El {
    icon(g, size).color(c(color))
}
pub fn status(s: Status) -> u32 {
    match s {
        Status::Open => GREEN,
        Status::Closed => MUTED,
        _ => YELLOW,
    }
}

pub fn button(key: impl Into<String>, name: impl Into<String>, active: bool) -> El {
    let name = name.into();
    row()
        .key(key.into())
        .role("button")
        .label(name)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .center()
        .h(27.)
        .gap(6.)
        .px(8.)
        .radius(5.)
        .fill(if active { c(ACTIVE) } else { c(BG).alpha(0.) })
        .hover(c(if active { 0x385986 } else { HOVER }))
        .press(c(ACTIVE))
}
pub fn pill(key: impl Into<String>, name: impl Into<String>, active: bool) -> El {
    let name = name.into();
    button(key, name.clone(), active).child(small(name, if active { TEXT } else { SOFT }))
}
pub fn act(key: &str, name: &str, active: bool, a: Action) -> El {
    pill(key, name, active).on_press(move |s: &mut Workbench| s.dispatch(a.clone()))
}
pub fn tool(key: &str, name: &str, ic: &'static Icon, active: bool) -> El {
    button(key, name, active)
        .size(28., 28.)
        .px(0.)
        .help(name)
        .child(glyph(ic, 16., if active { ACCENT } else { SOFT }))
}
pub fn tool_action(key: &str, name: &str, ic: &'static Icon, active: bool, a: Action) -> El {
    tool(key, name, ic, active).on_press(move |s: &mut Workbench| s.dispatch(a.clone()))
}
pub fn primary(key: &str, name: &str, ic: &'static Icon, a: Action, enabled: bool) -> El {
    let base = row()
        .key(key.to_owned())
        .role("button")
        .label(name.to_owned())
        .h(33.)
        .radius(6.)
        .center()
        .gap(6.)
        .px(12.)
        .fill(c(if enabled { 0x3e78e8 } else { HOVER }))
        .child(glyph(ic, 16., if enabled { TEXT } else { MUTED }))
        .child(label(name, if enabled { TEXT } else { MUTED }).font(TITLE));
    if enabled {
        base.focusable(true)
            .cursor(Cursor::Pointer)
            .hover(c(BLUE))
            .press(c(ACTIVE))
            .on_press(move |s: &mut Workbench| s.dispatch(a.clone()))
    } else {
        base
    }
}
pub fn field(key: impl Into<String>, edit: &TextEdit, hint: &str) -> El {
    text_input(edit, BODY)
        .key(key.into())
        .single_line()
        .align_y(Align::Center)
        .indent_with_tab(false)
        .h(30.)
        .px(9.)
        .radius(5.)
        .color(c(TEXT))
        .fill(c(INPUT))
        .border(1., c(BORDER))
        .placeholder(hint, c(MUTED))
}
pub fn check(key: &str, name: &str, on: bool) -> El {
    let mut rect = el()
        .size(14., 14.)
        .center()
        .radius(4.)
        .border(1., c(if on { BLUE } else { 0x657184 }));
    if on {
        rect = rect.fill(c(BLUE)).child(glyph(&icons::CHECK, 12., TEXT));
    }
    row()
        .key(key.to_owned())
        .role("checkbox")
        .label(name.to_owned())
        .checked(on)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .center_y()
        .h(26.)
        .gap(7.)
        .child(rect)
        .child(small(name, SOFT))
}
pub fn line() -> El {
    row().w_full().center_y().gap(6.)
}
pub fn scroll_panel() -> El {
    rune::col()
        .grow(1.)
        .min_h(0.)
        .w_full()
        .padding(12.)
        .gap(9.)
        .scroll(rune::ScrollSpec::default())
}
pub fn heading(name: &str) -> El {
    line().h(37.).px(12.).fill(c(HEADER)).child(bold(name))
}
pub fn copy_button(key: &str, content: String) -> El {
    tool(key, "复制", &icons::COPY, false).on_press(move |s: &mut Workbench, tx: &mut Tx| {
        tx.copy(content.clone());
        s.model.note = "已复制".into();
    })
}
pub fn bytes(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1048575 => format!("{:.1} KiB", n as f64 / 1024.),
        _ => format!("{:.2} MiB", n as f64 / 1048576.),
    }
}
