pub mod model;
mod palette;
pub mod shell;

use crate::{
    components::{icons::*, *},
    composer, panels, plotter, terminal,
    theme::*,
};
use model::{Action, Model, Status, Workbench};
use rune::{Cursor, Cx, El, Icon, Key, KeyEvent, Phase, Tx, col, el, row};

fn title(m: &Model) -> El {
    let t = m.tab();
    let badge = row()
        .size(25., 25.)
        .radius(7.)
        .center()
        .fill(c(0x396fd1))
        .child(glyph(&WAVE, 18., TEXT));
    let mut top = line()
        .h(44.)
        .px(12.)
        .gap(10.)
        .window_drag()
        .child(badge)
        .child(bold("SerialIDEA"))
        .child(vline())
        .child(
            code(
                format!(
                    "{}   {}{}{}",
                    t.baud.text, t.cfg.bits, t.cfg.parity, t.cfg.stop
                ),
                SOFT,
            )
            .max_w(190.),
        );
    if m.isolated {
        top = top.child(small("模拟环境", GREEN));
    }
    top.child(spacer())
        .child(
            button("palette", "搜索命令", false)
                .w(232.)
                .h(28.)
                .gap(8.)
                .fill(c(SURFACE))
                .border(1., c(BORDER))
                .child(glyph(&SEARCH, 14., MUTED))
                .child(small("搜索命令", MUTED))
                .child(spacer())
                .child(code("Ctrl K", MUTED))
                .on_press(palette::toggle),
        )
        .child(spacer())
        .child(dot(status(t.status)))
        .child(small(t.status.label(), SOFT))
        .child(
            tool("save", "保存参数与布局  Ctrl+S", &SAVE, false).on_press(|s: &mut Workbench| {
                s.dispatch(Action::Save);
                if s.model.note.is_empty() {
                    s.model.note = if s.model.isolated {
                        "模拟环境仅在本次运行中保存"
                    } else {
                        "已保存参数与布局"
                    }
                    .into();
                }
            }),
        )
        .child(el().w(133.))
}

fn tabs(m: &Model, width: f32) -> El {
    let mut all = row()
        .key("tab-strip")
        .min_w(0.)
        .grow(1.)
        .h(36.)
        .gap(3.)
        .scroll_x()
        .center_y();
    for (i, t) in m.tabs.iter().enumerate() {
        let active = i == m.active;
        let name = if t.cfg.port.is_empty() {
            format!("会话 {}", i + 1)
        } else {
            t.cfg.port.clone()
        };
        let tab = row()
            .key(format!("tab-{i}"))
            .h(32.)
            .px(9.)
            .center_y()
            .gap(8.)
            .radius(6.)
            .fill(c(if active { HOVER } else { BG }))
            .hover(c(HEADER))
            .cursor(Cursor::Pointer)
            .role("tab")
            .label(name.clone())
            .focusable(true)
            .child(dot(status(t.status)))
            .child(label(name, if active { TEXT } else { MUTED }).max_w(180.))
            .child(
                button(format!("close-{i}"), "关闭会话", false)
                    .size(18., 18.)
                    .px(0.)
                    .child(glyph(&CLOSE, 11., MUTED))
                    .on_press(move |s: &mut Workbench| s.dispatch(Action::Close(i))),
            )
            .on_press(move |s: &mut Workbench| s.dispatch(Action::Switch(i)));
        all = all.child(tab);
    }
    let new = tool_action("new", "新建会话  Ctrl+T", &PLUS, false, Action::New);
    let bar = line().key("tabs").h(38.).gap(5.);
    // Keep the new-tab action reachable even when both side panels are open.
    let bar = if width < 70. + m.tabs.len() as f32 * 125. {
        bar.child(all).child(new)
    } else {
        bar.child(all.child(new))
    };
    bar.child(tool_action(
        "quick-connect",
        if m.tab().status == Status::Closed {
            "连接  F5"
        } else {
            "断开  F5"
        },
        if m.tab().status == Status::Closed {
            &PLAY
        } else {
            &STOP
        },
        false,
        Action::Connect,
    ))
}

const LEFT: [(&str, &str, &Icon); 5] = [
    ("ports", "串口与参数  Alt+1", &PORT),
    ("commands", "指令库  Alt+2", &CMD),
    ("transfer", "文件与抓包  Alt+3", &FILE),
    ("autoreply", "自动应答  Alt+7", &REPLY),
    ("sequence", "指令序列  Alt+8", &STEPS),
];
fn rail(m: &Model, left: bool) -> El {
    let mut rail = col().w(44.).h_full().px(5.).py(4.).gap(7.);
    let btn = |key: &str, name: &str, ic: &'static Icon, active: bool| {
        button(key, name, active)
            .size(34., 34.)
            .px(0.)
            .radius(7.)
            .help(name)
            .child(glyph(ic, 18., if active { TEXT } else { MUTED }))
    };
    if left {
        for (key, name, ic) in LEFT {
            rail = rail.child(
                btn(key, name, ic, m.layout.left_panel.as_deref() == Some(key))
                    .on_press(move |s: &mut Workbench| s.model.toggle_panel(key)),
            );
        }
        rail.child(spacer())
            .child(
                btn("scope", "实时波形  Alt+6", &WAVE, m.layout.plotter_open).on_press(
                    |s: &mut Workbench| s.dispatch(Action::SetPlot(!s.model.layout.plotter_open)),
                ),
            )
            .child(
                btn(
                    "toggle-compose",
                    "发送器  Alt+4",
                    &COMPOSE,
                    m.layout.composer_open,
                )
                .on_press(|s: &mut Workbench| {
                    s.model.layout.composer_open = !s.model.layout.composer_open
                }),
            )
    } else {
        rail.child(
            btn(
                "inspector",
                "帧检查器  Alt+5",
                &FRAME,
                m.layout.right_panel.is_some(),
            )
            .on_press(|s: &mut Workbench| toggle_right(&mut s.model)),
        )
    }
}

fn toggle_right(m: &mut Model) {
    m.layout.right_panel = if m.layout.right_panel.is_some() {
        None
    } else {
        Some("inspector".into())
    };
}

fn splitter(key: &'static str, vertical: bool) -> El {
    let base = el().key(key).radius(3.).hover(c(ACTIVE)).press(c(BLUE));
    let base = if vertical {
        base.w(6.).h_full().cursor(Cursor::ResizeColumn)
    } else {
        base.h(6.).w_full().cursor(Cursor::ResizeRow)
    };
    base.on_drag(move |s: &mut Workbench, d, _| {
        let l = &mut s.model.layout;
        let (size, delta, min, max) = match key {
            "left-split" => (&mut l.left_width, d.dx, 220., 440.),
            "right-split" => (&mut l.right_width, -d.dx, 230., 460.),
            "plot-split" => (&mut l.plotter_height, -d.dy, 150., 480.),
            _ => (&mut l.composer_height, -d.dy, 125., 360.),
        };
        if matches!(d.phase, Phase::Down) {
            d.data = *size as f32;
        }
        *size = (d.data + delta).clamp(min, max) as u32;
    })
}

fn footer(m: &Model, width: f32) -> El {
    let t = m.tab();
    let cnt = &t.counter;
    let note = if m.note.is_empty() { &t.error } else { &m.note };
    let mut bar = line()
        .h(29.)
        .px(13.)
        .gap(9.)
        .child(code(&t.cfg.port, SOFT).max_w(164.))
        .child(vline())
        .child(code(
            format!("RX {}   {}/s", bytes(cnt.rx), bytes(cnt.rx_rate)),
            GREEN,
        ))
        .child(code(
            format!("TX {}   {}/s", bytes(cnt.tx), bytes(cnt.tx_rate)),
            YELLOW,
        ));
    if cnt.lost > 0 {
        bar = bar.child(code(format!("丢失 {} B", cnt.lost), RED));
    }
    if t.capture {
        bar = bar.child(small("● 抓包中", RED));
    }
    if t.auto_send {
        bar = bar.child(small("定时发送", ACCENT));
    }
    if t.auto_reply {
        bar = bar.child(small(
            format!("应答 {}", t.hits.values().sum::<u64>()),
            GREEN,
        ));
    }
    if t.reconnect_count > 0 {
        bar = bar.child(small(format!("重连 {}", t.reconnect_count), GREEN));
    }
    if !note.is_empty() {
        bar = bar.child(
            small(note, if t.error.is_empty() { YELLOW } else { RED })
                .min_w(0.)
                .grow(1.)
                .help(note.clone()),
        );
    } else {
        bar = bar.child(spacer());
        if width >= 1060. {
            bar = bar.child(small(format!("累计淘汰 {} 帧", cnt.expired), MUTED));
        }
    }
    bar.child(vline())
        .child(code(format!("{} / 4096", t.packets.len()), SOFT))
}

pub fn view(s: &Workbench, cx: &mut Cx<Workbench>) -> El {
    let m = &s.model;
    let l = &m.layout;
    let (w, h) = cx.window_size();
    let left = l.left_panel.is_some();
    let right = l.right_panel.is_some();
    let side_space = (w - 88. - 12. - 375.).max(0.);
    let lw = if left {
        (l.left_width as f32)
            .min(if right { side_space - 230. } else { side_space })
            .max(217.)
    } else {
        0.
    };
    let rw = if right {
        (l.right_width as f32).min(side_space - lw).max(224.)
    } else {
        0.
    };
    let width = w - 88. - if left { lw + 6. } else { 0. } - if right { rw + 6. } else { 0. };
    let mut body = row().w_full().min_h(0.).grow(1.).child(rail(m, true));
    if left {
        body = body
            .child(panels::left(m, lw))
            .child(splitter("left-split", true));
    }
    // Keep enough space for the terminal toolbar and empty state, including
    // at the minimum window size with both bottom panes open.
    let available = (h - 73. - 38.).max(0.);
    let free = (available - 178.).max(240.);
    let composer_height = if l.composer_open {
        ((l.composer_height as f32).max(if m.advanced { 162. } else { 124. }))
            .min(free - if l.plotter_open { 162. } else { 6. })
    } else {
        0.
    };
    let plot_height = if l.plotter_open {
        (l.plotter_height as f32)
            .min(free - composer_height - 12.)
            .max(142.)
    } else {
        0.
    };
    let splits = 6. * (u8::from(l.composer_open) + u8::from(l.plotter_open)) as f32;
    let terminal_height = available - composer_height - plot_height - splits;
    let mut center = col()
        .key("workspace")
        .min_w(0.)
        .grow(1.)
        .h_full()
        .child(tabs(m, width))
        .child(terminal::view(m, width, terminal_height));
    if l.plotter_open {
        center = center
            .child(splitter("plot-split", false))
            .child(plotter::view(m, plot_height, width));
    }
    if l.composer_open {
        center = center
            .child(splitter("composer-split", false))
            .child(composer::view(m, composer_height, width));
    }
    body = body.child(center);
    if right {
        body = body
            .child(splitter("right-split", true))
            .child(panels::inspector(m, rw));
    }
    let mut page = col()
        .w_full()
        .h_full()
        .fill(c(BG))
        .child(title(m))
        .child(body.child(rail(m, false)))
        .child(footer(m, w));
    if m.palette.is_some() {
        page = page.child(palette::view(m, w, h));
    }
    page
}

pub fn key(s: &mut Workbench, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.key == Key::Escape {
        if s.model.palette.is_some() {
            palette::toggle(s, tx);
        } else if s.model.editor.is_some() {
            s.model.editor = None;
        } else if s.model.picker.is_some() {
            s.model.picker = None;
        } else if s.model.tab().search_open {
            terminal::search(s, tx);
        } else {
            return false;
        }
    } else if e.is_command('k') {
        palette::toggle(s, tx);
    } else if s.model.palette.is_some() {
        return false;
    } else if e.key == Key::Tab && (e.mods.ctrl || e.mods.cmd) {
        let count = s.model.tabs.len();
        let offset = if e.mods.shift { count - 1 } else { 1 };
        s.dispatch(Action::Switch((s.model.active + offset) % count));
    } else if e.is_command('t') {
        s.dispatch(Action::New);
    } else if e.is_command('w') {
        s.dispatch(Action::Close(s.model.active));
    } else if e.is_command('s') {
        s.dispatch(Action::Save);
    } else if e.is_command('f') {
        terminal::search(s, tx);
    } else if e.key == Key::Function(5) {
        s.dispatch(Action::Connect);
    } else if let Some(i) = (1..=8).find(|i| e.is_command((b'0' + *i) as char)) {
        s.dispatch(Action::Slot(i as usize - 1, e.mods.shift));
    } else if e.mods.alt
        && let Key::Text(k) = &e.key
    {
        match k.as_str() {
            "1" => s.model.toggle_panel("ports"),
            "2" => s.model.toggle_panel("commands"),
            "3" => s.model.toggle_panel("transfer"),
            "4" => s.model.layout.composer_open = !s.model.layout.composer_open,
            "5" => toggle_right(&mut s.model),
            "6" => s.dispatch(Action::SetPlot(!s.model.layout.plotter_open)),
            "7" => s.model.toggle_panel("autoreply"),
            "8" => s.model.toggle_panel("sequence"),
            _ => return false,
        }
    } else {
        return false;
    }
    true
}
