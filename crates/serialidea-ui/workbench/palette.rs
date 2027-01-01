use super::*;
use rune::{ScrollSpec, TextEdit};

pub(super) fn toggle(s: &mut Workbench, tx: &mut Tx) {
    if s.model.palette.take().is_none() {
        s.model.palette = Some(TextEdit::default());
        tx.focus("palette-input", false);
    } else {
        tx.blur();
    }
}
const MENU: [(&str, &str); 10] = [
    ("连接 / 断开串口", "F5"),
    ("新建会话", "Ctrl+T"),
    ("串口与参数", "Alt+1"),
    ("指令库", "Alt+2"),
    ("文件与抓包", "Alt+3"),
    ("发送器", "Alt+4"),
    ("帧检查器", "Alt+5"),
    ("实时波形", "Alt+6"),
    ("自动应答", "Alt+7"),
    ("指令序列", "Alt+8"),
];
fn matches(m: &Model) -> Vec<(usize, String, String)> {
    let query = m.palette.as_ref().unwrap().text.to_lowercase();
    MENU.iter()
        .enumerate()
        .map(|(i, (n, k))| (i, n.to_string(), k.to_string()))
        .chain(
            m.commands
                .iter()
                .enumerate()
                .map(|(i, c)| (i + MENU.len(), c.name.clone(), c.payload.clone())),
        )
        .filter(|(_, n, k)| n.to_lowercase().contains(&query) || k.to_lowercase().contains(&query))
        .take(80)
        .collect()
}
fn pick(s: &mut Workbench, i: usize, tx: &mut Tx) {
    toggle(s, tx);
    match i {
        0 => s.dispatch(Action::Connect),
        1 => s.dispatch(Action::New),
        2 => s.model.toggle_panel("ports"),
        3 => s.model.toggle_panel("commands"),
        4 => s.model.toggle_panel("transfer"),
        5 => s.model.layout.composer_open = !s.model.layout.composer_open,
        6 => toggle_right(&mut s.model),
        7 => s.dispatch(Action::SetPlot(!s.model.layout.plotter_open)),
        8 => s.model.toggle_panel("autoreply"),
        9 => s.model.toggle_panel("sequence"),
        _ => s.model.use_command(i - MENU.len()),
    }
}
pub(super) fn view(m: &Model, w: f32, h: f32) -> El {
    let mut list = col()
        .gap(3.)
        .w_full()
        .min_h(0.)
        .grow(1.)
        .scroll(ScrollSpec::default());
    let items = matches(m);
    let first = items.first().map(|r| r.0);
    if items.is_empty() {
        list = list.child(small("没有匹配命令", MUTED));
    }
    for (i, name, k) in items {
        list = list.child(
            button(format!("result-{i}"), &name, first == Some(i))
                .w_full()
                .h(34.)
                .child(label(name, TEXT))
                .child(spacer())
                .child(code(k, MUTED).max_w(242.))
                .on_press(move |s: &mut Workbench, tx: &mut Tx| pick(s, i, tx)),
        );
    }
    let field = field(
        "palette-input",
        m.palette.as_ref().unwrap(),
        "搜索命令、快捷键或指令",
    )
    .w_full()
    .h(40.)
    .on_edit(|s: &mut Workbench| s.model.palette.as_mut().unwrap())
    .on_submit(move |s: &mut Workbench, tx| {
        if let Some(i) = first {
            pick(s, i, tx);
        }
    });
    col()
        .size(w, h)
        .absolute(0., 0.)
        .fill(c(0x05070c).alpha(0.64))
        .on_background_press(toggle)
        .child(
            col()
                .size(536., 405.)
                .absolute((w - 536.) / 2., h * 0.14)
                .fill(c(SURFACE))
                .radius(11.)
                .border(1., c(BORDER))
                .padding(10.)
                .gap(9.)
                .child(field)
                .child(list),
        )
}
