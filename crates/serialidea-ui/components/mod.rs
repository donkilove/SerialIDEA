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
        .hover(c(if active { ACTIVE_HOVER } else { HOVER }))
        .press(c(ACTIVE_HOVER))
}
pub fn pill(key: impl Into<String>, name: impl Into<String>, active: bool) -> El {
    let name = name.into();
    button(key, name.clone(), active).child(small(name, if active { TEXT } else { SOFT }))
}
pub fn segmented(key: impl Into<String>) -> El {
    row()
        .key(key.into())
        .center_y()
        .h(28.)
        .px(2.)
        .gap(1.)
        .radius(6.)
        .fill(c(INPUT))
        .border(1., c(BORDER))
}
pub fn dropdown(
    key: impl Into<String>,
    label: impl Into<String>,
    text: impl Into<String>,
    active: bool,
) -> El {
    button(key, label, active)
        .h(26.)
        .px(7.)
        .gap(4.)
        .fill(c(if active { ACTIVE } else { INPUT }))
        .border(1., c(if active { BLUE } else { BORDER }))
        .child(small(text, if active { TEXT } else { SOFT }))
        .child(glyph(
            &icons::CHEVRON_DOWN,
            12.,
            if active { ACCENT } else { MUTED },
        ))
}
pub fn act(key: &str, name: &str, active: bool, a: Action) -> El {
    pill(key, name, active).on_press(move |s: &mut Workbench| s.dispatch(a.clone()))
}
/// Existing callers separate a description from a shortcut with two spaces.
pub fn tip(control: El, name: &str) -> El {
    if let Some((description, keys)) = name.split_once("  ") {
        control.help(description).help_keys(keys.trim().split('+'))
    } else {
        control.help(name)
    }
}

pub fn unavailable(control: El, reason: &str) -> El {
    control
        .disabled(true)
        .focusable(false)
        .cursor(Cursor::Default)
        .help(reason)
}

pub fn popover(key: &str, name: &str) -> El {
    rune::col()
        .key(key.to_owned())
        .role("dialog")
        .label(name.to_owned())
        .radius(10.)
        .fill(c(SURFACE))
        .border(1., c(BORDER))
        .shadow(8., 24., c(0x080f1b).alpha(0.26))
        .padding(7.)
        .gap(3.)
}

pub fn tool(key: &str, name: &str, ic: &'static Icon, active: bool) -> El {
    tip(button(key, name, active), name)
        .size(28., 28.)
        .px(0.)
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
        .fill(c(if enabled { PRIMARY } else { HOVER }))
        .child(glyph(ic, 16., if enabled { ON_PRIMARY } else { MUTED }))
        .child(label(name, if enabled { ON_PRIMARY } else { MUTED }).font(TITLE));
    if enabled {
        base.focusable(true)
            .cursor(Cursor::Pointer)
            .hover(c(PRIMARY_HOVER))
            .press(c(PRIMARY_PRESS))
            .on_press(move |s: &mut Workbench| s.dispatch(a.clone()))
    } else {
        let reason = match a {
            Action::Connect => "请先选择串口",
            Action::Send => "请先连接串口并结束正在执行的文件或序列任务",
            _ => "当前操作不可用",
        };
        unavailable(base, reason)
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
        .focus_ring(1.5, 0., c(BLUE))
        .focus_ring_always()
        .placeholder(hint, c(MUTED))
}
pub fn check(key: &str, name: &str, on: bool) -> El {
    let mut rect = el()
        .size(14., 14.)
        .center()
        .radius(4.)
        .border(1., c(if on { BLUE } else { 0x657184 }));
    if on {
        rect = rect
            .fill(c(PRIMARY))
            .child(glyph(&icons::CHECK, 12., ON_PRIMARY));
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
        .radius(4.)
        .hover(c(HOVER))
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
