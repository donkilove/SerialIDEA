use crate::{
    Action, Model, Status, Workbench,
    components::{icons::*, *},
    theme::*,
    workbench::shell::Popup,
};
use rune::{Align, El, ScrollSpec, Side, TextEdit, col};
use rune_kit::{ScrollBar, ScrollBarStyle};
use serialidea_core::{link::PortInfo, simulator::Simulator};

pub(crate) fn timeout_menu(m: &Model) -> El {
    let current = m.tab().timeout.text.trim();
    let mut menu = popover("timeout-menu", "常用空闲超时")
        .anchored("timeout-presets", Side::Top, Align::End, 5.)
        .w(152.)
        .modal(true, |s: &mut Workbench| s.model.shell.popup = None)
        .child(line().h(26.).px(8.).child(bold("常用合包超时")))
        .child(hline());
    for (ms, desc) in [
        ("10", "10 ms"),
        ("20", "20 ms（默认）"),
        ("50", "50 ms"),
        ("100", "100 ms"),
        ("200", "200 ms"),
        ("500", "500 ms"),
    ] {
        let active = current == ms;
        let mut item = button(format!("timeout-{ms}"), desc, active)
            .w_full()
            .h(28.)
            .child(small(desc, if active { TEXT } else { SOFT }))
            .child(spacer());
        if active {
            item = item.child(glyph(&CHECK, 14., ACCENT));
        }
        menu = menu.child(item.on_press(move |s: &mut Workbench| {
            s.model.tab_mut().timeout = TextEdit::new(ms);
            s.model.shell.popup = None;
            s.dispatch(Action::Frame('I'));
        }));
    }
    menu
}

fn selector(key: &'static str, name: &str, val: &str, enabled: bool, open: bool) -> El {
    let btn = if enabled {
        button(
            key,
            if name.is_empty() {
                "串口设备"
            } else {
                name
            },
            open,
        )
    } else {
        rune::row()
            .key(key)
            .role("button")
            .label(format!("{name} {val}"))
            .center_y()
            .px(8.)
            .radius(5.)
            .disabled(true)
            .help("连接期间参数已锁定，断开后可修改")
    };
    let btn = btn
        .h(30.)
        .min_w(0.)
        .fill(c(INPUT))
        .border(1., c(if open { ACCENT } else { BORDER }))
        .child(label(val, if enabled { TEXT } else { MUTED }).shrink())
        .child(spacer())
        .child(glyph(&CHEVRON_DOWN, 13., if open { ACCENT } else { MUTED }));
    let btn = if enabled {
        btn.on_press(move |s: &mut Workbench| {
            let next = if key == "port-picker" {
                Popup::PortPicker
            } else {
                Popup::PortParam(key)
            };
            let same = match (&s.model.shell.popup, &next) {
                (Some(Popup::PortPicker), Popup::PortPicker) => true,
                (Some(Popup::PortParam(a)), Popup::PortParam(b)) => a == b,
                _ => false,
            };
            s.model.picker = None;
            s.model.shell.popup = if same { None } else { Some(next) };
        })
    } else {
        btn
    };
    if name.is_empty() {
        btn.w_full()
    } else {
        line().child(small(name, SOFT).w(63.)).child(btn.grow(1.))
    }
}

pub(crate) fn port_picker_menu(m: &Model) -> El {
    let port = &m.tab().cfg.port;
    let mut menu = popover("port-picker-popover", "选择串口")
        .anchored("port-picker", Side::Bottom, Align::Start, 4.)
        .w(248.)
        .modal(true, |s: &mut Workbench| s.model.shell.popup = None);
    if !m.isolated && m.ports.is_empty() {
        return menu.child(small("未检测到可用串口，请接入设备后点击刷新", MUTED).padding(8.));
    }
    if m.isolated && !m.ports.iter().any(|p| !p.name.starts_with("SIM:")) {
        menu = menu.child(small("模拟模式 · 可选择以下虚拟设备", MUTED).px(6.).py(3.));
    }
    menu.child(port_options(&m.ports, port, m.isolated))
}

struct ParamMenuSpec<'a> {
    menu_key: &'static str,
    title: &'static str,
    anchor: &'static str,
    align: Align,
    width: f32,
    current: String,
    options: &'a [(&'static str, &'static str)],
}

pub(crate) fn param_menu(m: &Model, key: &'static str) -> El {
    let t = m.tab();
    let spec = match key {
        "baud-options" => ParamMenuSpec {
            menu_key: "options-baud-options",
            title: "常用波特率",
            anchor: "baud-row",
            align: Align::End,
            width: 156.,
            current: t.baud.text.trim().to_owned(),
            options: &[
                ("9600", "9600"),
                ("19200", "19200"),
                ("38400", "38400"),
                ("57600", "57600"),
                ("115200", "115200"),
                ("230400", "230400"),
                ("460800", "460800"),
                ("921600", "921600"),
            ],
        },
        "bits" => ParamMenuSpec {
            menu_key: "options-bits",
            title: "数据位",
            anchor: "bits",
            align: Align::Start,
            width: 148.,
            current: t.cfg.bits.clone(),
            options: &[("5", "5"), ("6", "6"), ("7", "7"), ("8", "8")],
        },
        "stop" => ParamMenuSpec {
            menu_key: "options-stop",
            title: "停止位",
            anchor: "stop",
            align: Align::Start,
            width: 148.,
            current: t.cfg.stop.clone(),
            options: &[("1", "1"), ("2", "2")],
        },
        "parity" => ParamMenuSpec {
            menu_key: "options-parity",
            title: "校验位",
            anchor: "parity",
            align: Align::Start,
            width: 148.,
            current: t.cfg.parity.to_string(),
            options: &[("N", "无"), ("O", "奇校验"), ("E", "偶校验")],
        },
        "flow" => ParamMenuSpec {
            menu_key: "options-flow",
            title: "流控",
            anchor: "flow",
            align: Align::Start,
            width: 148.,
            current: t.cfg.flow.to_string(),
            options: &[("N", "无"), ("H", "RTS / CTS"), ("S", "XON / XOFF")],
        },
        _ => return popover("options-unknown", "参数").w(120.),
    };
    let mut menu = popover(spec.menu_key, spec.title)
        .anchored(spec.anchor, Side::Bottom, spec.align, 4.)
        .w(spec.width)
        .modal(true, |s: &mut Workbench| s.model.shell.popup = None)
        .child(line().h(26.).px(8.).child(bold(spec.title)))
        .child(hline());
    for &(value, text) in spec.options {
        let active = spec.current == value;
        let value = value.to_owned();
        let mut item = button(format!("{key}-{value}"), text, active)
            .w_full()
            .h(28.)
            .child(small(text, if active { TEXT } else { SOFT }))
            .child(spacer());
        if active {
            item = item.child(glyph(&CHECK, 14., ACCENT));
        }
        menu = menu.child(item.on_press(move |s: &mut Workbench| {
            s.model.shell.popup = None;
            if key == "baud-options" {
                s.model.tab_mut().baud = TextEdit::new(&value);
                s.dispatch(Action::Baud);
                return;
            }
            let t = s.model.tab_mut();
            if t.status != Status::Closed {
                return;
            }
            let ch = value.chars().next().unwrap();
            match key {
                "bits" => t.cfg.bits = value.clone(),
                "stop" => t.cfg.stop = value.clone(),
                "parity" => t.cfg.parity = ch,
                "flow" => t.cfg.flow = ch,
                _ => {}
            }
        }));
    }
    menu
}

const ROW_HEIGHT: f32 = 31.;
const ROW_GAP: f32 = 3.;
const LIST_PADDING: f32 = 4.;
const VISIBLE_ROWS: usize = 5;

fn connect_selected(s: &mut Workbench, name: &str) {
    let t = s.model.tab();
    if t.cfg.port == name
        && t.status == Status::Closed
        && s.model.ports.iter().any(|p| p.name == name)
    {
        s.dispatch(Action::Connect);
    }
}

// A dropdown is dismissed on the first click. Keep the discovered devices
// in fixed rows too, so the second click still targets the same device.
fn detected_devices(ports: &[PortInfo], selected: &str) -> Option<El> {
    let rows = ports
        .iter()
        .filter(|p| !p.name.starts_with("SIM:"))
        .map(|p| {
            let name = p.name.clone();
            let open = name.clone();
            button(format!("detected-{name}"), &name, name == selected)
                .w_full()
                .h(ROW_HEIGHT)
                .help(format!("{name}  {} · 双击连接", p.description))
                .child(code(&name, TEXT).max_w(104.).shrink_by(0.))
                .child(spacer())
                .child(small(&p.description, MUTED).min_w(0.).shrink())
                .on_press(move |s: &mut Workbench| s.dispatch(Action::Choose(name.clone())))
                .on_double_press(move |s: &mut Workbench| connect_selected(s, &open))
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return None;
    }
    let count = rows.len();
    let height = (ROW_HEIGHT + ROW_GAP) * count.min(3) as f32 - ROW_GAP;
    Some(
        col()
            .key("discovered-devices")
            .w_full()
            .gap(4.)
            .child(
                line()
                    .child(small(format!("发现 {count} 个串口"), SOFT))
                    .child(spacer())
                    .child(small("双击连接", MUTED)),
            )
            .child(
                col()
                    .key("device-rows")
                    .w_full()
                    .h(height)
                    .gap(ROW_GAP)
                    .scroll(ScrollSpec::default())
                    .children(rows)
                    .scroll_bar_styled(ScrollBarStyle::native(c(MUTED), c(SOFT)).inside()),
            ),
    )
}

fn port_options(ports: &[PortInfo], selected: &str, isolated: bool) -> El {
    // Keep discovery order within each group and always list system ports first.
    let mut rows = Vec::with_capacity(ports.len());
    let mut system_count = 0;
    for p in ports.iter().filter(|p| !p.name.starts_with("SIM:")).chain(
        ports
            .iter()
            .filter(|p| isolated && p.name.starts_with("SIM:")),
    ) {
        let name = p.name.clone();
        if !name.starts_with("SIM:") {
            system_count += 1;
        }
        rows.push(
            button(format!("port-{name}"), &name, name == selected)
                .w_full()
                .h(ROW_HEIGHT)
                .help(format!("{name}  {}", p.description))
                // Truncate a long description before shortening the port identifier.
                .child(code(&name, TEXT).max_w(104.).shrink_by(0.))
                .child(spacer())
                .child(small(&p.description, MUTED).min_w(0.).shrink())
                .on_press(move |s: &mut Workbench| {
                    s.model.shell.popup = None;
                    s.dispatch(Action::Choose(name.clone()));
                }),
        );
    }
    // Keep an unplugged simulator's original slot in isolated/simulated runs.
    if isolated {
        for (index, name) in Simulator::names().enumerate() {
            if !ports.iter().any(|p| p.name == name) {
                rows.insert(
                    (system_count + index).min(rows.len()),
                    act(
                        &format!("restore-{name}"),
                        &format!("重新插入  {name}"),
                        true,
                        Action::Restore(name),
                    )
                    .w_full()
                    .h(ROW_HEIGHT),
                );
            }
        }
    }
    let visible = rows.len().min(VISIBLE_ROWS);
    let height = 2. * LIST_PADDING
        + ROW_HEIGHT * visible as f32
        + ROW_GAP * visible.saturating_sub(1) as f32;
    col()
        .key("port-options")
        .w_full()
        .h(height)
        .gap(ROW_GAP)
        .padding(LIST_PADDING)
        .fill(c(INPUT))
        .radius(6.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .children(rows)
        .scroll_bar_styled(
            ScrollBarStyle::native(c(MUTED), c(SOFT))
                .inside()
                .always_visible(),
        )
}

fn line_toggle(dtr: bool, on: bool, connected: bool, managed: bool) -> El {
    let (key, name) = if dtr { ("dtr", "DTR") } else { ("rts", "RTS") };
    if !connected || managed {
        return rune::row()
            .key(key)
            .role("button")
            .label(name)
            .disabled(true)
            .center()
            .px(8.)
            .h(27.)
            .help(if managed {
                "RTS 由硬件流控自动管理"
            } else {
                "连接后可控制线路"
            })
            .child(small(if managed { "RTS 自动" } else { name }, MUTED));
    }
    act(key, name, on, Action::Line(dtr)).checked(on)
}

pub fn view(m: &Model, height: f32) -> El {
    let t = m.tab();
    let port = &t.cfg.port;
    let online = m.ports.iter().find(|p| p.name == *port);
    let unlocked = t.status == Status::Closed;
    let port_open = matches!(m.shell.popup, Some(Popup::PortPicker));
    let param_open = |k: &str| matches!(m.shell.popup, Some(Popup::PortParam(cur)) if cur == k);
    let baud_editable = t.status != Status::Opening;
    let mut body = scroll_panel()
        .key("port-settings")
        // Keep all modem indicators above the status bar on a fresh
        // 960x620 window, even with the extra idle timeout row.
        .gap(if height < 606. { 4. } else { 7. })
        .child(
            line()
                .child(small(
                    if unlocked {
                        "串口设备"
                    } else if baud_editable {
                        "可在线改波特率"
                    } else {
                        "正在连接"
                    },
                    SOFT,
                ))
                .child(spacer())
                .child(dot(status(t.status)))
                .child(small(t.status.label(), status(t.status))),
        )
        .child(selector(
            "port-picker",
            "",
            if port.is_empty() {
                "选择串口"
            } else {
                port
            },
            unlocked,
            port_open,
        ));
    if unlocked && let Some(devices) = detected_devices(&m.ports, port) {
        body = body.child(devices);
    }
    let description = online
        .map(|p| p.description.as_str())
        .unwrap_or("未检测到设备");
    let mut about = small(description, MUTED)
        .key("port-description")
        .min_w(0.)
        .grow(1.);
    if online.is_some() && unlocked {
        let selected = port.clone();
        about = about
            .help(format!("{description} · 双击连接"))
            .on_double_press(move |s: &mut Workbench| connect_selected(s, &selected));
    }
    let mut detail = line().key("port-detail").child(about);
    if m.isolated && port.is_empty() && unlocked {
        detail = detail.child(act(
            "choose-wave",
            "试用模拟口",
            false,
            Action::Choose("SIM:WAVE".into()),
        ));
    }
    if m.isolated && t.virtual_port() {
        detail = detail.child(act(
            "plug",
            if online.is_some() {
                "模拟拔出"
            } else {
                "模拟插入"
            },
            true,
            Action::Plug,
        ));
    }
    body = body.child(detail);
    let baud_open = param_open("baud-options");
    let baud = if baud_editable {
        let input = field("baud", &t.baud, "波特率")
            .h(30.)
            .grow(1.)
            .min_w(0.)
            .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().baud)
            .on_submit(|s: &mut Workbench, _| s.dispatch(Action::Baud));
        if unlocked {
            input
        } else {
            input.help("支持在线切换波特率，回车生效或点击右侧选择常用值")
        }
    } else {
        rune::row()
            .key("baud")
            .center_y()
            .h(30.)
            .px(8.)
            .radius(5.)
            .fill(c(INPUT))
            .border(1., c(BORDER))
            .grow(1.)
            .min_w(0.)
            .child(code(&t.baud.text, MUTED))
            .help("连接建立中，请稍候")
    };
    let baud_trigger = if baud_editable {
        button("baud-options", "常用波特率", baud_open)
            .size(30., 30.)
            .px(0.)
            .center()
            .fill(c(INPUT))
            .border(1., c(if baud_open { ACCENT } else { BORDER }))
            .help(if unlocked {
                "选择常用波特率"
            } else {
                "在线切换常用波特率"
            })
            .child(glyph(
                &CHEVRON_DOWN,
                13.,
                if baud_open { ACCENT } else { MUTED },
            ))
            .on_press(|s: &mut Workbench| {
                s.model.picker = None;
                s.model.shell.popup =
                    if matches!(s.model.shell.popup, Some(Popup::PortParam("baud-options"))) {
                        None
                    } else {
                        Some(Popup::PortParam("baud-options"))
                    };
            })
    } else {
        rune::row()
            .key("baud-options")
            .role("button")
            .label("常用波特率")
            .disabled(true)
            .size(30., 30.)
            .center()
            .radius(5.)
            .fill(c(INPUT))
            .border(1., c(BORDER))
            .child(glyph(&CHEVRON_DOWN, 13., MUTED))
    };
    body = body.child(
        line().h(30.).child(small("波特率", SOFT).w(63.)).child(
            rune::row()
                .key("baud-row")
                .center_y()
                .gap(4.)
                .grow(1.)
                .min_w(0.)
                .child(baud)
                .child(baud_trigger),
        ),
    );
    body = body.child(selector(
        "bits",
        "数据位",
        &t.cfg.bits,
        unlocked,
        param_open("bits"),
    ));
    body = body.child(selector(
        "stop",
        "停止位",
        &t.cfg.stop,
        unlocked,
        param_open("stop"),
    ));
    body = body.child(selector(
        "parity",
        "校验位",
        match t.cfg.parity {
            'O' => "奇校验",
            'E' => "偶校验",
            _ => "无",
        },
        unlocked,
        param_open("parity"),
    ));
    body = body.child(selector(
        "flow",
        "流控",
        match t.cfg.flow {
            'H' => "RTS / CTS",
            'S' => "XON / XOFF",
            _ => "无",
        },
        unlocked,
        param_open("flow"),
    ));
    body = body.child(
        check("reconnect", "掉线自动重连", t.cfg.auto_reconnect)
            .on_press(|s: &mut Workbench| s.dispatch(Action::Reconnect)),
    );
    let connect = if unlocked {
        primary(
            "connect",
            "连接串口    F5",
            &PLAY,
            Action::Connect,
            !port.is_empty(),
        )
        .w_full()
    } else {
        let disconnect_text = match t.status {
            Status::Waiting => "取消重连    F5",
            Status::Opening => "取消连接    F5",
            _ => "断开串口    F5",
        };
        button("connect", disconnect_text, false)
            .h(33.)
            .w_full()
            .radius(6.)
            .gap(6.)
            .fill(c(DANGER_BG))
            .hover(c(RED).alpha(0.22))
            .border(1., c(0x85434c))
            .child(glyph(&STOP, 14., RED))
            .child(label(disconnect_text, RED).font(TITLE))
            .on_press(|s: &mut Workbench| s.dispatch(Action::Connect))
    };
    body = body.child(connect);
    if !t.error.is_empty() {
        body = body.child(
            rune::text(&t.error)
                .key("port-error")
                .font(SMALL)
                .color(c(if t.status == Status::Waiting {
                    YELLOW
                } else {
                    RED
                }))
                .w_full()
                .wrap()
                .wrap_anywhere()
                .selectable(true),
        );
    }
    body = body.child(hline()).child(bold("接收分帧"));
    let mut modes = line().gap(3.);
    for (ch, name) in [('I', "空闲"), ('N', "换行"), ('R', "原始")] {
        modes = modes.child(
            act(
                &format!("frame-{ch}"),
                name,
                t.cfg.frame_mode == ch,
                Action::Frame(ch),
            )
            .grow(1.),
        );
    }
    body = body.child(modes);
    if t.cfg.frame_mode == 'I' {
        body = body.child(
            line()
                .key("timeout-options")
                .gap(4.)
                .child(small("空闲超时", SOFT))
                .child(
                    field("frame-timeout", &t.timeout, "20")
                        .grow(1.)
                        .min_w(0.)
                        .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().timeout)
                        .on_submit(|s: &mut Workbench, _| s.dispatch(Action::Frame('I'))),
                )
                .child(small("ms", MUTED))
                .child(
                    tool(
                        "timeout-presets",
                        "常用合包超时档位",
                        &CHEVRON_DOWN,
                        matches!(m.shell.popup, Some(Popup::Timeout)),
                    )
                    .size(26., 28.)
                    .on_press(|s: &mut Workbench| {
                        s.model.shell.popup = if matches!(s.model.shell.popup, Some(Popup::Timeout))
                        {
                            None
                        } else {
                            Some(Popup::Timeout)
                        };
                    }),
                )
                .child(tool_action(
                    "apply-timeout",
                    "应用",
                    &CHECK,
                    true,
                    Action::Frame('I'),
                )),
        );
    }
    let mut states = line().gap(4.);
    for (key, v) in [
        ("CTS", t.lines.cts),
        ("DSR", t.lines.dsr),
        ("RI", t.lines.ri),
        ("CD", t.lines.cd),
    ] {
        let (level, color) = match v {
            Some(true) => ("高", GREEN),
            Some(false) => ("低", SOFT),
            None => ("—", MUTED),
        };
        states = states.child(
            col()
                .key(format!("line-{key}"))
                .grow(1.)
                .min_w(0.)
                .center()
                .gap(2.)
                .py(4.)
                .radius(4.)
                .fill(c(INPUT))
                .child(code(key, MUTED))
                .child(small(level, color)),
        );
    }
    body.child(hline())
        .child(
            line()
                .child(bold("线路状态"))
                .child(spacer())
                .child(line_toggle(true, t.dtr, t.connected(), false))
                .child(line_toggle(false, t.rts, t.connected(), t.cfg.flow == 'H')),
        )
        .child(states)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{AppSpec, Cx, Env};

    fn twelve_ports() -> Vec<PortInfo> {
        let mut ports = Simulator::default().virtual_ports();
        for device in ["MODBUS", "GBK", "NOISE", "BURST", "FLAKY", "LONG", "REPLAY"] {
            let name = format!("SIM:{device}");
            if !ports.iter().any(|p| p.name == name) {
                ports.push(PortInfo {
                    name,
                    description: "模拟设备".into(),
                });
            }
        }
        ports
    }

    fn menu(ports: Vec<PortInfo>) -> rune::Runtime<Vec<PortInfo>> {
        let mut rt = AppSpec::without_init(
            "ports",
            (260., 300.),
            |ports: &Vec<PortInfo>, _: &mut Cx<Vec<PortInfo>>| {
                col().w_full().h_full().child(port_options(ports, "", true))
            },
        )
        .with_state(ports)
        .headless_runtime(
            (260., 300.),
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        rt.frame(0.);
        rt
    }

    #[test]
    fn first_five_virtual_ports_and_their_restore_actions_stay_in_view() {
        let mut ports = twelve_ports();
        let rt = menu(ports.clone());
        let (_, y) = rt.find("port-options").unwrap();
        for name in ["WAVE", "FAST", "AT", "LOOP", "FLOAT"] {
            let (_, row) = rt.find(&format!("port-SIM:{name}")).unwrap();
            assert!((row - y).abs() + ROW_HEIGHT / 2. <= 87.5, "{name} clipped");
        }
        ports.remove(0);
        let restored = menu(ports);
        assert_eq!(restored.find("restore-SIM:WAVE"), rt.find("port-SIM:WAVE"));
        assert_eq!(restored.find("port-SIM:FLOAT"), rt.find("port-SIM:FLOAT"));
    }

    #[test]
    fn system_ports_come_first_and_a_wheel_reaches_the_last_virtual_port() {
        let mut ports = twelve_ports();
        let last = format!("port-{}", ports.last().unwrap().name);
        for name in ["TEST-A", "TEST-B"] {
            ports.push(PortInfo {
                name: name.into(),
                description: "系统设备夹具".into(),
            });
        }
        let mut rt = menu(ports);
        let (x, y) = rt.find("port-options").unwrap();
        // With two fixture system devices, the first page contains them
        // and the first three virtual devices, in their original order.
        let first = rt.find("port-TEST-A").unwrap().1;
        assert!(first < rt.find("port-TEST-B").unwrap().1);
        assert!(rt.find("port-TEST-B").unwrap().1 < rt.find("port-SIM:WAVE").unwrap().1);
        assert!(rt.find(&last).is_none_or(|(_, row)| row > y + 88.));
        rt.wheel(x, y, -1000.);
        for _ in 0..45 {
            rt.frame(1. / 60.);
        }
        let (_, last_y) = rt.find(&last).unwrap();
        assert!(
            (last_y - y).abs() < 88.,
            "last row {last_y}, list centre {y}"
        );
    }
}
