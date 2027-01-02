pub mod model;
mod palette;
pub mod recovery;
pub mod shell;

use crate::{
    components::{icons::*, *},
    composer, panels, plotter, terminal,
    theme::*,
};
use model::{Action, Model, Status, Workbench};
use rune::{
    Align, ChromeInsets, Cursor, Cx, El, Icon, Key, KeyEvent, Phase, ScrollSpec, Side, Tx, col, el,
    row,
};
use shell::{
    Geometry, PANELS, Pane, Popup, RAIL, SPLIT, STATUS_HEIGHT, TABS_HEIGHT, TITLE_HEIGHT, TabDrag,
};

fn dismiss(s: &mut Workbench) {
    s.model.shell.popup = None;
}

fn title(m: &Model, w: f32, chrome: ChromeInsets) -> El {
    let t = m.tab();
    let space = w - chrome.leading - chrome.trailing;
    let compact = space < 930.;
    let badge = row()
        .size(25., 25.)
        .radius(7.)
        .center()
        .fill(c(PRIMARY))
        .gradient(c(0x237e88), c(PRIMARY))
        .child(glyph(&WAVE, 18., ON_PRIMARY));
    let port = if t.cfg.port.is_empty() {
        "选择串口"
    } else {
        &t.cfg.port
    };
    let picker = button(
        "title-port",
        "切换当前串口",
        matches!(m.shell.popup, Some(Popup::Ports)),
    )
    .gap(5.)
    .h(28.)
    .child(code(port, TEXT).max_w(if compact { 84. } else { 144. }))
    .child(glyph(&CHEVRON_DOWN, 13., MUTED));
    let picker = if t.status == Status::Closed {
        picker.help("切换当前串口").on_press(|s: &mut Workbench| {
            s.model.picker = None;
            s.model.shell.popup = Some(Popup::Ports);
        })
    } else {
        unavailable(picker, "断开连接或取消重连后可切换串口")
    };
    let mut top = line()
        .key("titlebar")
        .h(TITLE_HEIGHT)
        .pl(chrome.leading + 12.)
        .pr(chrome.trailing + 10.)
        .gap(8.)
        .window_drag()
        .child(badge)
        .child(bold("SerialIDEA"))
        .child(vline())
        .child(picker)
        .child(
            code(
                format!(
                    "{} · {}{}{}",
                    t.baud.text, t.cfg.bits, t.cfg.parity, t.cfg.stop
                ),
                SOFT,
            )
            .max_w(if compact { 106. } else { 155. })
            .shrink(),
        );
    if m.isolated {
        top = top.child(
            row()
                .px(7.)
                .h(22.)
                .radius(5.)
                .center()
                .fill(c(GREEN).alpha(0.10))
                .child(small("模拟环境", GREEN)),
        );
    }
    let search = button("palette", "搜索命令", false)
        .w(if compact { 138. } else { 216. })
        .h(28.)
        .fill(c(SURFACE))
        .border(1., c(BORDER))
        .help("搜索命令与指令")
        .help_keys(["Ctrl", "K"])
        .child(glyph(&SEARCH, 14., MUTED))
        .child(small("搜索命令", MUTED))
        .child(spacer())
        .child(code("Ctrl K", MUTED))
        .on_press(palette::toggle);
    top = top.child(spacer()).child(search).child(spacer());
    if !compact {
        top = top.child(tool_action(
            "title-new",
            "新建会话  Ctrl+T",
            &PLUS,
            false,
            Action::New,
        ));
    }
    let closed = t.status == Status::Closed;
    let can_connect = shell::connectable(m);
    let mut connect = button("title-connect", shell::connect_title(m), false)
        .h(28.)
        .px(9.)
        .gap(6.)
        .radius(6.)
        .child(dot(status(t.status)))
        .child(small(
            t.status.label(),
            if !can_connect {
                MUTED
            } else if closed {
                GREEN
            } else {
                RED
            },
        ))
        .child(glyph(
            if closed { &PLAY } else { &STOP },
            13.,
            if !can_connect {
                MUTED
            } else if closed {
                GREEN
            } else {
                RED
            },
        ));
    connect = if !can_connect {
        connect.fill(c(SURFACE)).border(1., c(BORDER))
    } else if closed {
        connect
            .fill(c(GREEN).alpha(0.12))
            .hover(c(GREEN).alpha(0.20))
            .border(1., c(GREEN).alpha(0.45))
    } else {
        connect
            .fill(c(DANGER_BG))
            .hover(c(RED).alpha(0.22))
            .border(1., c(0x85434c))
    };
    let connect = if can_connect {
        connect
            .help(shell::connect_title(m))
            .help_keys(["F5"])
            .on_press(|s: &mut Workbench| s.dispatch(Action::Connect))
    } else {
        unavailable(connect, "请先选择串口")
    };
    top.child(connect)
        .child(vline())
        .child(tool("save", "保存参数与布局  Ctrl+S", &SAVE, false).on_press(shell::save))
        .child(
            tool(
                "theme",
                if m.shell.light {
                    "切换到深色主题"
                } else {
                    "切换到浅色主题"
                },
                if m.shell.light { &MOON } else { &SUN },
                false,
            )
            .on_press(shell::change_theme),
        )
        .child(
            tool(
                "layout",
                "面板布局",
                &LAYOUT,
                matches!(m.shell.popup, Some(Popup::Layout)),
            )
            .on_press(|s: &mut Workbench| s.model.shell.popup = Some(Popup::Layout)),
        )
}

fn ports_menu(m: &Model) -> El {
    let mut list = col()
        .key("title-ports-list")
        .w_full()
        .max_h(262.)
        .gap(3.)
        .scroll(ScrollSpec::default());
    if m.ports.is_empty() {
        list = list.child(small("未发现可用串口，请接入设备后刷新", MUTED).padding(9.));
    }
    for port in &m.ports {
        let name = port.name.clone();
        let active = name == m.tab().cfg.port;
        let mut item = button(format!("title-port-{name}"), &name, active)
            .h(34.)
            .w_full()
            .child(code(&name, TEXT).max_w(130.))
            .child(
                small(&port.description, MUTED)
                    .min_w(0.)
                    .grow(1.)
                    .help_when_truncated(&port.description),
            );
        if active {
            item = item.child(glyph(&CHECK, 14., ACCENT));
        }
        list = list.child(item.on_press(move |s: &mut Workbench| {
            dismiss(s);
            s.dispatch(Action::Choose(name.clone()));
        }));
    }
    popover("title-ports", "可用串口")
        .anchored("title-port", Side::Bottom, Align::Start, 5.)
        .w(316.)
        .modal(true, dismiss)
        .child(
            line()
                .px(6.)
                .child(bold(format!("可用串口 ({})", m.ports.len())))
                .child(spacer())
                .child(tool_action(
                    "title-refresh",
                    "刷新串口列表",
                    &REFRESH,
                    false,
                    Action::Refresh,
                )),
        )
        .child(hline())
        .child(list)
}

pub(crate) fn export_button(m: &Model) -> El {
    let session = m.tab().file_session();
    let open = matches!(visible_popup(m), Some(Popup::Exports(_)));
    tool("terminal-export", "导出终端记录", &EXPORT, open).on_press(move |s: &mut Workbench| {
        if s.model.tab().file_session() == session {
            s.model.shell.popup = Some(Popup::Exports(session));
        }
    })
}

pub(crate) fn dismiss_exports(s: &mut Workbench) {
    if matches!(s.model.shell.popup, Some(Popup::Exports(_))) {
        dismiss(s);
    }
}

fn export_menu(m: &Model) -> El {
    let menu = popover("terminal-exports", "导出终端记录")
        .anchored("terminal-export", Side::Bottom, Align::End, 5.)
        .w(210.)
        .modal(true, dismiss)
        // A resize or disconnect can remove the menu without a dismiss event.
        .on_unmount(|s: &mut Workbench, _| dismiss_exports(s));
    panels::log_exports(menu, m.tab(), "terminal-")
}

fn layout_menu(m: &Model) -> El {
    let mut menu = popover("layout-menu", "面板布局")
        .anchored("layout", Side::Bottom, Align::End, 5.)
        .w(218.)
        .modal(true, dismiss)
        .child(line().h(28.).px(8.).child(bold("面板布局")));
    let right_title = if m.layout.right_panel.as_deref() == Some("highlights") {
        "终端高亮"
    } else {
        "帧检查器"
    };
    for (id, name, pane) in [
        ("terminal", "终端", Pane::Terminal),
        ("left", "左侧工具面板", Pane::Left),
        ("right", right_title, Pane::Right),
        ("plot", "实时波形", Pane::Plot),
        ("composer", "发送器", Pane::Composer),
    ] {
        let active = shell::maximized(m) == Some(pane);
        let label_text = if active {
            "还原布局".to_owned()
        } else {
            format!("最大化{name}")
        };
        let item = button(format!("max-{id}"), &label_text, active)
            .w_full()
            .h(31.)
            .child(glyph(if active { &RESTORE } else { &EXPAND }, 15., MUTED))
            .child(label(label_text, if pane.open(m) { TEXT } else { MUTED }))
            .child(spacer());
        let item = if pane.open(m) {
            item.on_press(move |s: &mut Workbench| pane.maximize(&mut s.model))
        } else {
            unavailable(item, "先展开该面板")
        };
        menu = menu.child(item);
    }
    menu.child(hline())
        .child(small("双击分隔条最大化 · Esc 还原", MUTED).padding(6.))
}

fn tab_name(m: &Model, i: usize) -> String {
    let port = &m.tabs[i].cfg.port;
    if port.is_empty() {
        format!("会话 {}", i + 1)
    } else {
        port.clone()
    }
}

fn tabs(m: &Model, width: f32) -> El {
    const GAP: f32 = 3.;
    let mut all = row()
        .key("tab-strip")
        .role("tablist")
        .label("串口会话")
        .min_w(0.)
        .grow(1.)
        .h(36.)
        .gap(GAP)
        .scroll_x()
        .center_y();
    // Equal strides make the insertion point independent of port name, DPI
    // and scroll offset. Reserve room for New, Maximize, Connect and card padding.
    let tab_width = ((width - 116.) / m.tabs.len() as f32 - GAP)
        .floor()
        .clamp(122., 178.);
    let stride = tab_width + GAP;
    for (i, t) in m.tabs.iter().enumerate() {
        let active = i == m.active;
        let name = tab_name(m, i);
        let dragging = m.shell.drag.is_some_and(|d| d.from == i);
        let mut tab = row()
            .key(format!("tab-{i}"))
            .role("tab")
            .label(&name)
            .size(tab_width, 30.)
            .px(8.)
            .center_y()
            .gap(6.)
            .radius(6.)
            .fill(c(if active { HEADER } else { SURFACE }))
            .hover(c(HOVER))
            .cursor(if dragging {
                Cursor::Grabbing
            } else {
                Cursor::Pointer
            })
            .focusable(true)
            .help(format!("{name} · {} · {}", t.baud.text, t.status.label()))
            .help_row("拖动排序 · 右键查看会话操作")
            .child(dot(status(t.status)))
            .child(
                code(name, if active { TEXT } else { SOFT })
                    .min_w(0.)
                    .grow(1.),
            );
        if tab_width >= 162. {
            tab = tab.child(code(t.baud.text.to_string(), MUTED).max_w(49.));
        }
        if active {
            tab = tab.child(
                el().absolute(7., 28.)
                    .size(tab_width - 14., 2.)
                    .radius(1.)
                    .fill(c(BLUE)),
            );
        }
        if let Some(d) = m.shell.drag
            && d.to == i
            && d.from != i
        {
            let x = if d.from < i { tab_width - 3. } else { 0. };
            tab = tab.child(el().absolute(x, 3.).size(3., 26.).radius(1.).fill(c(BLUE)));
        }
        let id = t.id.clone();
        let tab = tab
            .child(
                tool(&format!("close-{i}"), "关闭会话", &CLOSE, false)
                    .size(19., 19.)
                    .on_press(move |s: &mut Workbench| s.dispatch(Action::Close(i))),
            )
            .on_press(move |s: &mut Workbench| s.dispatch(Action::Switch(i)))
            .on_middle_press(move |s: &mut Workbench| s.dispatch(Action::Close(i)))
            .on_secondary_press(move |s: &mut Workbench, at, _| {
                s.model.shell.popup = Some(Popup::Tab { id: id.clone(), at });
            })
            .click_slop(5.)
            .on_drag(move |s: &mut Workbench, d, tx| {
                let m = &mut s.model;
                match d.phase {
                    Phase::Down => m.shell.drag = None,
                    Phase::Move => {
                        if d.dx.abs() >= 5. {
                            m.shell.drag = Some(TabDrag::at(i, m.tabs.len(), d.dx, stride));
                        }
                    }
                    Phase::Up => {
                        m.shell.drag = None;
                        if !d.cancelled() && d.y >= -12. && d.y <= d.h + 12. {
                            TabDrag::at(i, m.tabs.len(), d.dx, stride).commit(m);
                            tx.instant();
                        }
                    }
                }
            });
        all = all.child(tab);
    }
    let new = tool_action("new", "新建会话  Ctrl+T", &PLUS, false, Action::New);
    let bar = line()
        .key("tabs")
        .h(TABS_HEIGHT)
        .px(6.)
        .gap(5.)
        .fill(c(SURFACE));
    let bar = if width < 116. + m.tabs.len() as f32 * stride {
        bar.child(all).child(new)
    } else {
        bar.child(all.child(new))
    };
    let full = shell::maximized(m).is_some();
    let connect = tool(
        "quick-connect",
        &format!("{}  F5", shell::connect_title(m)),
        if m.tab().status == Status::Closed {
            &PLAY
        } else {
            &STOP
        },
        false,
    );
    bar.child(
        tool(
            "maximize",
            if full {
                "还原布局  F11"
            } else {
                "最大化终端  F11"
            },
            if full { &RESTORE } else { &EXPAND },
            full,
        )
        .on_press(|s: &mut Workbench| toggle_maximize(&mut s.model)),
    )
    .child(if shell::connectable(m) {
        connect.on_press(|s: &mut Workbench| s.dispatch(Action::Connect))
    } else {
        unavailable(connect, "请先选择串口")
    })
}

fn tab_menu(m: &Model, id: &str, at: rune::PointerPress) -> El {
    let Some(i) = m.tabs.iter().position(|t| t.id == id) else {
        return el();
    };
    let mut menu = popover("tab-menu", "会话操作")
        .w(210.)
        .anchored_rect([at.x, at.y, 0., 0.], Side::Bottom, Align::Start, 3.)
        .modal(true, dismiss)
        .child(
            line()
                .px(8.)
                .h(27.)
                .child(dot(status(m.tabs[i].status)))
                .child(bold(tab_name(m, i)).min_w(0.).grow(1.))
                .child(small(m.tabs[i].status.label(), MUTED)),
        )
        .child(hline());
    let option = |key: &str, name: &str, icon, color| {
        button(key, name, false)
            .w_full()
            .h(30.)
            .gap(9.)
            .child(glyph(icon, 15., color))
            .child(label(name, color))
            .child(spacer())
    };
    menu = menu.child(
        option("tab-activate", "切换到此会话", &PORT, TEXT).on_press(move |s: &mut Workbench| {
            dismiss(s);
            s.dispatch(Action::Switch(i));
        }),
    );
    for (key, name, icon, to) in [
        ("tab-left", "向左移动", &LEFT_ARROW, i.checked_sub(1)),
        (
            "tab-right",
            "向右移动",
            &RIGHT_ARROW,
            (i + 1 < m.tabs.len()).then_some(i + 1),
        ),
    ] {
        let item = option(key, name, icon, if to.is_some() { TEXT } else { MUTED });
        menu = menu.child(if let Some(to) = to {
            item.on_press(move |s: &mut Workbench| {
                dismiss(s);
                TabDrag { from: i, to }.commit(&mut s.model);
            })
        } else {
            unavailable(item, "已在边界")
        });
    }
    menu.child(hline())
        .child(
            option("tab-new", "新建会话", &PLUS, TEXT)
                .child(code("Ctrl+T", MUTED))
                .on_press(|s: &mut Workbench| {
                    dismiss(s);
                    s.dispatch(Action::New);
                }),
        )
        .child(
            option("tab-close", "关闭此会话", &CLOSE, RED).on_press(move |s: &mut Workbench| {
                dismiss(s);
                s.dispatch(Action::Close(i));
            }),
        )
}

fn rail(m: &Model, left: bool) -> El {
    let rail = col().w(RAIL).h_full().px(5.).py(4.).gap(7.);
    let control = |i: usize| {
        let panel = PANELS[i];
        let active = panel.active(m) && shell::maximized(m).is_none_or(|p| p == panel.pane);
        button(panel.key, panel.name, active)
            .size(34., 34.)
            .px(0.)
            .radius(7.)
            .help(panel.name)
            .help_keys(["Alt".to_owned(), (i + 1).to_string()])
            .help_side(if left { Side::Right } else { Side::Left })
            .child(glyph(panel.icon, 18., if active { ACCENT } else { MUTED }))
            .on_press(move |s: &mut Workbench| panel.toggle(s))
    };
    if left {
        [0, 1, 2, 6, 7]
            .into_iter()
            .fold(rail, |rail, i| rail.child(control(i)))
            .child(spacer())
            .child(control(5))
            .child(control(3))
    } else {
        rail.child(control(4)).child(control(8))
    }
}

fn toggle_maximize(m: &mut Model) {
    shell::maximized(m).unwrap_or(Pane::Terminal).maximize(m);
}

fn splitter(key: &'static str, pane: Pane, current: f32) -> El {
    let base = el()
        .key(key)
        .radius(3.)
        .hover(c(ACTIVE))
        .press(c(BLUE))
        .help("拖动调整大小，双击最大化");
    let base = if matches!(pane, Pane::Left | Pane::Right) {
        base.w(SPLIT).h_full().cursor(Cursor::ResizeColumn)
    } else {
        base.h(SPLIT).w_full().cursor(Cursor::ResizeRow)
    };
    base.on_double_press(move |s: &mut Workbench| pane.maximize(&mut s.model))
        .on_drag(move |s: &mut Workbench, d, _| {
            let l = &mut s.model.layout;
            let (size, delta, min, max) = match pane {
                Pane::Left => (&mut l.left_width, d.dx, 220., 440.),
                Pane::Right => (&mut l.right_width, -d.dx, 230., 460.),
                Pane::Plot => (&mut l.plotter_height, -d.dy, 150., 480.),
                Pane::Composer => (&mut l.composer_height, -d.dy, 125., 360.),
                Pane::Terminal => unreachable!(),
            };
            if matches!(d.phase, Phase::Down) {
                d.data = *size as f32;
                d.data_xy = [current, 0.];
            } else if d.cancelled() || delta == 0. {
                *size = d.data as u32;
            } else {
                *size = (d.data_xy[0] + delta).round().clamp(min, max) as u32;
            }
        })
}

fn status_detail(m: &Model) -> String {
    let cfg = &m.tab().cfg;
    let flow = match cfg.flow {
        'H' => "RTS/CTS",
        'S' => "XON/XOFF",
        _ => "无流控",
    };
    let view = match cfg.view_mode {
        'H' => "HEX",
        'S' => "HEX+ASCII",
        'D' => "DEC",
        _ if cfg.text_encoding == "utf-8" => "UTF-8",
        _ => "GB18030",
    };
    let ending = ["无结束符", "CRLF", "LF", "CR"]
        .get(cfg.ending)
        .unwrap_or(&"—");
    let framing = match cfg.frame_mode {
        'N' => "换行分帧".to_owned(),
        'R' => "原始直出".to_owned(),
        _ => format!("空闲 {} ms", cfg.frame_timeout_ms),
    };
    format!("{flow}  ·  {view}  ·  {ending}  ·  {framing}")
}

fn notice(m: &Model) -> (&str, u32) {
    if !m.tab().error.is_empty() {
        (&m.tab().error, RED)
    } else {
        (&m.note, YELLOW)
    }
}

fn clear_notice(s: &mut Workbench) {
    dismiss(s);
    if !s.model.tab().error.is_empty() {
        s.model.tab_mut().error.clear();
    } else {
        s.model.note.clear();
    }
}

fn notice_popup(m: &Model) -> El {
    let (message, color) = notice(m);
    popover("notice-detail", "通知详情")
        .w(370.)
        .padding(12.)
        .gap(9.)
        .anchored("notice", Side::Top, Align::End, 5.)
        .modal(true, dismiss)
        .child(
            line()
                .child(glyph(&ALERT, 17., color))
                .child(bold(if color == RED {
                    "会话错误"
                } else {
                    "工作台通知"
                }))
                .child(spacer())
                .child(tool("copy-notice", "复制通知全文", &COPY, false).on_press(
                    |s: &mut Workbench, tx: &mut Tx| {
                        // Keep the original notification available for another copy.
                        tx.copy(notice(&s.model).0.to_owned());
                    },
                ))
                .child(tool("dismiss-notice", "清除通知", &CLOSE, false).on_press(clear_notice)),
        )
        .child(
            col()
                .w_full()
                .max_h(180.)
                .scroll(ScrollSpec::default())
                .child(
                    rune::text(message.to_owned())
                        .font(BODY)
                        .color(c(TEXT))
                        .w_full()
                        .wrap()
                        .wrap_anywhere()
                        .selectable(true),
                ),
        )
}

fn footer(m: &Model, width: f32) -> El {
    let t = m.tab();
    let cnt = &t.counter;
    let (note, color) = notice(m);
    let info = status_detail(m);
    let source = if !t.log_port.is_empty() && t.log_port != t.cfg.port {
        small(format!("记录来自 {}", t.log_port), YELLOW)
            .key("history-port")
            .help(format!(
                "当前保留 {} 的记录，新串口连接成功后清空",
                t.log_port
            ))
    } else {
        code(&t.cfg.port, SOFT).help(info.clone())
    };
    let mut bar = line()
        .key("status-bar")
        .h(STATUS_HEIGHT)
        .px(12.)
        .gap(8.)
        .child(source.max_w(164.))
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
    if m.skipped_batches > 0 {
        bar = bar.child(
            small(format!("界面跳过 {} 批", m.skipped_batches), YELLOW)
                .key("skipped-batches")
                .help("本次运行所有会话因界面繁忙跳过的显示批次，串口丢失字节另计"),
        );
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
    if t.running {
        bar = bar.child(small("序列运行中", ACCENT));
    }
    if t.reconnect_count > 0 {
        bar = bar.child(small(format!("重连 {}", t.reconnect_count), GREEN));
    }
    if !note.is_empty() {
        bar = bar
            .child(
                button("notice", note, false)
                    .role("alert")
                    .min_w(0.)
                    .grow(1.)
                    .h(23.)
                    .help(note)
                    .fill(if color == RED {
                        c(DANGER_BG)
                    } else {
                        c(YELLOW).alpha(0.09)
                    })
                    .child(glyph(&ALERT, 14., color))
                    .child(small(note, color).min_w(0.).grow(1.))
                    .on_press(|s: &mut Workbench| s.model.shell.popup = Some(Popup::Notice)),
            )
            .child(
                tool("close-notice", "清除通知", &CLOSE, false)
                    .size(20., 20.)
                    .on_press(clear_notice),
            );
    } else {
        bar = bar.child(spacer());
        if width >= 1160. {
            bar = bar.child(
                small(&info, MUTED)
                    .min_w(0.)
                    .shrink()
                    .help_when_truncated(info),
            );
        }
        if width >= 1060. {
            bar = bar.child(small(format!("累计淘汰 {} 帧", cnt.expired), MUTED));
        }
    }
    bar.child(
        tool("status-follow", "跟随最新数据", &FOLLOW, t.following())
            .size(23., 23.)
            .on_press(terminal::toggle_follow),
    )
    .child(vline())
    .child(code(format!("{} / 4096", t.packets.len()), SOFT))
}

fn workspace(m: &Model, g: &Geometry) -> El {
    let full = shell::maximized(m);
    let mut center = col().key("workspace").min_w(0.).grow(1.).h_full();
    if full == Some(Pane::Left) {
        return center
            .gap(5.)
            .child(tabs(m, g.width).clip_rounded(8.))
            .child(
                panels::left(m, g.left, g.panel_height)
                    .h(0.)
                    .min_h(0.)
                    .grow(1.),
            );
    }
    if full == Some(Pane::Right) {
        return center
            .gap(5.)
            .child(tabs(m, g.width).clip_rounded(8.))
            .child(panels::right(m, g.right).h(0.).min_h(0.).grow(1.));
    }
    if g.terminal > 0. {
        center = center.child(
            col()
                .key("session-card")
                .w_full()
                .min_h(0.)
                .grow(1.)
                .clip_rounded(8.)
                .fill(c(INPUT))
                .child(tabs(m, g.width))
                .child(hline())
                .child(terminal::view(m, g.width, g.terminal)),
        );
    } else {
        center = center.gap(5.).child(tabs(m, g.width).clip_rounded(8.));
    }
    if g.plot > 0. {
        if full.is_none() {
            center = center.child(splitter("plot-split", Pane::Plot, g.plot));
        }
        center = center.child(plotter::view(m, g.plot, g.width));
    }
    if g.composer > 0. {
        if full.is_none() {
            center = center.child(splitter("composer-split", Pane::Composer, g.composer));
        }
        center = center.child(composer::view(m, g.composer, g.width));
    }
    center
}

// A reconnect may clear an error while its details are open. A vanished
// popup must not continue blocking keyboard commands.
fn visible_popup(m: &Model) -> Option<&Popup> {
    m.shell.popup.as_ref().filter(|popup| match popup {
        Popup::Exports(session) => *session == m.tab().file_session(),
        Popup::Notice => !notice(m).0.is_empty(),
        Popup::Tab { id, .. } => m.tabs.iter().any(|tab| tab.id == *id),
        Popup::Ending | Popup::Checksum => {
            m.layout.composer_open && shell::maximized(m).is_none_or(|p| p == Pane::Composer)
        }
        Popup::Interval => {
            m.layout.composer_open
                && !m.tab().auto_send
                && shell::maximized(m).is_none_or(|p| p == Pane::Composer)
        }
        Popup::Timeout => {
            m.layout.left_panel.as_deref() == Some("ports")
                && m.tab().cfg.frame_mode == 'I'
                && shell::maximized(m).is_none_or(|p| p == Pane::Left)
        }
        Popup::PortPicker => {
            m.layout.left_panel.as_deref() == Some("ports")
                && m.tab().status == Status::Closed
                && shell::maximized(m).is_none_or(|p| p == Pane::Left)
        }
        Popup::PortParam("baud-options") => {
            m.layout.left_panel.as_deref() == Some("ports")
                && m.tab().status != Status::Opening
                && shell::maximized(m).is_none_or(|p| p == Pane::Left)
        }
        Popup::PortParam(_) => {
            m.layout.left_panel.as_deref() == Some("ports")
                && m.tab().status == Status::Closed
                && shell::maximized(m).is_none_or(|p| p == Pane::Left)
        }
        Popup::PlotProtocol | Popup::PlotWindow => {
            m.layout.plotter_open && shell::maximized(m).is_none_or(|p| p == Pane::Plot)
        }
        Popup::FormGroup
        | Popup::FormWireMode
        | Popup::FormWireEnding
        | Popup::FormWireCheck
        | Popup::FormShortcut => {
            m.editor.as_ref().is_some_and(crate::Editor::is_form)
                && m.layout.left_panel.is_some()
                && shell::maximized(m).is_none_or(|p| p == Pane::Left)
        }
        Popup::FormChoice => {
            let is_hl = m.editor.as_ref().is_some_and(|e| e.owner == "highlights");
            m.editor.as_ref().is_some_and(crate::Editor::is_form)
                && if is_hl {
                    m.layout.right_panel.as_deref() == Some("highlights")
                        && shell::maximized(m).is_none_or(|p| p == Pane::Right)
                } else {
                    m.layout.left_panel.is_some()
                        && shell::maximized(m).is_none_or(|p| p == Pane::Left)
                }
        }
        _ => true,
    })
}

pub fn view(s: &Workbench, cx: &mut Cx<Workbench>) -> El {
    let m = &s.model;
    themed(m.shell.light, cx, |cx| {
        let (w, h) = cx.window_size();
        let g = Geometry::fit(m, w, h);
        let full = shell::maximized(m);
        let mut body = row().w_full().min_h(0.).grow(1.).child(rail(m, true));
        if full.is_some()
            || m.tab().search_open
            || m.editor.is_some()
            || m.group_rename.is_some()
            || m.picker.is_some()
        {
            // Rune handles IME and drag cancellation first. Otherwise a focused
            // text field would consume Escape to blur before our app shortcut.
            body = body
                .on_key_preview(|s: &mut Workbench, e, tx| e.key == Key::Escape && key(s, e, tx));
        }
        if full.is_none() && g.left > 0. {
            body = body
                .child(panels::left(m, g.left, g.panel_height))
                .child(splitter("left-split", Pane::Left, g.left));
        }
        body = body.child(workspace(m, &g));
        if full.is_none() && g.right > 0. {
            body = body
                .child(splitter("right-split", Pane::Right, g.right))
                .child(panels::right(m, g.right));
        }
        let mut page = col()
            .w_full()
            .h_full()
            .fill(c(BG))
            .child(title(m, w, cx.chrome_insets()))
            .child(body.child(rail(m, false)))
            .child(footer(m, w));
        if let Some(text) = m.shell.reconnect_text() {
            page = page.child(
                row()
                    .key("reconnected")
                    .role("status")
                    .absolute((w - 244.) * 0.5, TITLE_HEIGHT + TABS_HEIGHT + 8.)
                    .size(244., 33.)
                    .center()
                    .gap(7.)
                    .radius(7.)
                    .fill(c(SURFACE))
                    .border(1., c(GREEN))
                    .inert()
                    .child(glyph(&CHECK, 16., GREEN))
                    .child(small(text, TEXT).max_w(198.)),
            );
        }
        if m.palette.is_some() {
            return page.child(palette::view(m, w, h));
        }
        match visible_popup(m) {
            Some(Popup::Ports) => page.child(ports_menu(m)),
            Some(Popup::Layout) => page.child(layout_menu(m)),
            Some(Popup::Tab { id, at }) => page.child(tab_menu(m, id, *at)),
            Some(Popup::Notice) => page.child(notice_popup(m)),
            Some(Popup::Ending) if g.composer > 0. => page.child(composer::ending_menu(m)),
            Some(Popup::Checksum) if g.composer > 0. => page.child(composer::checksum_menu(m)),
            Some(Popup::Interval) if g.composer > 0. => page.child(composer::interval_menu(m)),
            Some(Popup::Timeout) if g.left > 0. => page.child(panels::timeout_menu(m)),
            Some(Popup::PortPicker) if g.left > 0. => page.child(panels::port_picker_menu(m)),
            Some(Popup::PortParam(key)) if g.left > 0. => page.child(panels::param_menu(m, key)),
            Some(Popup::PlotProtocol) if g.plot > 0. => page.child(plotter::protocol_menu(m)),
            Some(Popup::PlotWindow) if g.plot > 0. => page.child(plotter::window_menu(m)),
            Some(
                popup @ (Popup::FormGroup
                | Popup::FormWireMode
                | Popup::FormWireEnding
                | Popup::FormWireCheck
                | Popup::FormShortcut),
            ) if g.left > 0. => page.child(panels::form_menu(m, popup)),
            Some(popup @ Popup::FormChoice)
                if if m.editor.as_ref().is_some_and(|e| e.owner == "highlights") {
                    g.right > 0.
                } else {
                    g.left > 0.
                } =>
            {
                page.child(panels::form_menu(m, popup))
            }
            Some(Popup::Exports(_)) if g.terminal > 0. && g.width >= terminal::FILE_TOOLS_WIDTH => {
                page.child(export_menu(m))
            }
            Some(
                Popup::Exports(_)
                | Popup::Ending
                | Popup::Checksum
                | Popup::Interval
                | Popup::Timeout
                | Popup::PortPicker
                | Popup::PortParam(_)
                | Popup::PlotProtocol
                | Popup::PlotWindow
                | Popup::FormGroup
                | Popup::FormWireMode
                | Popup::FormWireEnding
                | Popup::FormWireCheck
                | Popup::FormShortcut
                | Popup::FormChoice,
            )
            | None => page,
        }
    })
}

fn show_search(s: &mut Workbench, tx: &mut Tx) {
    if shell::maximized(&s.model) != Some(Pane::Terminal) {
        s.model.shell.maximized = None;
    }
    if s.model.tab().search_open {
        tx.focus("filter", false);
    } else {
        terminal::search(s, tx);
    }
}

pub fn key(s: &mut Workbench, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.model.shell.recovery.is_some() {
        return false;
    }
    if s.model.palette.is_some() {
        return palette::input_key(s, e, tx);
    }
    if visible_popup(&s.model).is_none() {
        s.model.shell.popup = None;
    }
    if e.key == Key::Escape {
        if s.model.shell.popup.take().is_some() {
            return true;
        } else if s.model.group_rename.is_some() {
            s.model.group_rename = None;
        } else if s.model.editor.is_some() {
            s.model.editor = None;
        } else if s.model.picker.is_some() {
            s.model.picker = None;
        } else if s.model.reply_group.is_some()
            && s.model.layout.left_panel.as_deref() == Some("autoreply")
        {
            s.model.reply_group = None;
        } else if s.model.sequence_detail
            && !s.model.tab().running
            && s.model.layout.left_panel.as_deref() == Some("sequence")
        {
            s.model.sequence_detail = false;
        } else if let Some(pane) = shell::maximized(&s.model) {
            pane.maximize(&mut s.model);
        } else if s.model.tab().search_open {
            terminal::search(s, tx);
        } else {
            return false;
        }
    } else if e.is_command('k') && !e.mods.alt {
        palette::toggle(s, tx);
    } else if let Some(panel) = shell::panel_key(e)
        && matches!(s.model.shell.popup, None | Some(Popup::Exports(_)))
    {
        panel.toggle(s);
    } else if s.model.shell.popup.is_some() || e.mods.alt {
        return false;
    } else if e.key == Key::Tab && (e.mods.ctrl || e.mods.cmd) {
        shell::cycle(s, e.mods.shift);
    } else if e.is_command('t') {
        s.dispatch(Action::New);
    } else if e.is_command('w') {
        s.dispatch(Action::Close(s.model.active));
    } else if e.is_command('s') {
        shell::save(s);
    } else if e.is_command('f') {
        show_search(s, tx);
    } else if e.key == Key::Function(5) {
        if shell::connectable(&s.model) {
            s.dispatch(Action::Connect);
        } else {
            s.model.shell.popup = Some(Popup::Ports);
        }
    } else if e.key == Key::Function(11) {
        toggle_maximize(&mut s.model);
    } else if let Some(i) = shell::slot_key(e) {
        s.model.shell.maximized = None;
        s.dispatch(Action::Slot(i, e.mods.shift));
    } else {
        return false;
    }
    true
}
