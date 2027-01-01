use crate::{
    Action, Model, Status, Workbench,
    components::{icons::*, *},
    theme::*,
};
use rune::{El, TextEdit, col};

fn selector(key: &'static str, name: &str, val: &str, enabled: bool) -> El {
    let btn = button(key, name, false)
        .h(30.)
        .min_w(0.)
        .fill(c(INPUT))
        .border(1., c(BORDER))
        .child(label(val, if enabled { TEXT } else { MUTED }).shrink())
        .child(spacer())
        .child(glyph(&CHEVRON_DOWN, 13., MUTED));
    let btn = if enabled {
        btn.on_press(move |s: &mut Workbench| {
            let p = &mut s.model.picker;
            *p = if *p == Some(key) { None } else { Some(key) };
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

fn alternatives(m: &Model, mut body: El, key: &'static str, options: &[(&str, &str)]) -> El {
    if m.picker != Some(key) {
        return body;
    }
    let mut list = col()
        .key(format!("options-{key}"))
        .w_full()
        .gap(2.)
        .fill(c(INPUT))
        .padding(4.)
        .radius(6.);
    for &(value, label) in options {
        let value = value.to_owned();
        list = list.child(
            pill(format!("{key}-{value}"), label, false)
                .w_full()
                .on_press(move |s: &mut Workbench| {
                    let t = s.model.tab_mut();
                    if t.status != Status::Closed {
                        return;
                    }
                    let ch = value.chars().next().unwrap();
                    match key {
                        "baud-options" => t.baud = TextEdit::new(&value),
                        "bits" => t.cfg.bits = value.clone(),
                        "stop" => t.cfg.stop = value.clone(),
                        "parity" => t.cfg.parity = ch,
                        "flow" => t.cfg.flow = ch,
                        _ => {}
                    }
                    s.model.picker = None;
                }),
        );
    }
    body = body.child(list);
    body
}

pub fn view(m: &Model) -> El {
    let t = m.tab();
    let port = &t.cfg.port;
    let online = m.ports.iter().find(|p| p.name == *port);
    let unlocked = t.status == Status::Closed;
    let mut body = scroll_panel()
        .key("port-settings")
        .gap(7.)
        .child(
            line()
                .child(small("串口设备", SOFT))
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
        ));
    if m.picker == Some("port-picker") && unlocked {
        let mut list = col()
            .key("port-options")
            .w_full()
            .gap(3.)
            .padding(4.)
            .fill(c(INPUT))
            .radius(6.);
        for p in &m.ports {
            let name = p.name.clone();
            list = list.child(
                button(format!("port-{}", p.name), &p.name, p.name == *port)
                    .w_full()
                    .h(31.)
                    .child(code(&p.name, TEXT))
                    .child(spacer())
                    .child(small(&p.description, MUTED).min_w(0.).shrink())
                    .on_press(move |s: &mut Workbench| s.dispatch(Action::Choose(name.clone()))),
            );
        }
        // A closed tab must not strand its unplugged device until the next launch.
        for name in serialidea_core::simulator::Simulator::names()
            .filter(|name| !m.ports.iter().any(|p| p.name == *name))
        {
            list = list.child(
                act(
                    &format!("restore-{name}"),
                    &format!("重新插入  {name}"),
                    true,
                    Action::Restore(name),
                )
                .w_full(),
            );
        }
        body = body.child(list);
    }
    let mut detail = line().key("port-detail").child(
        small(
            online
                .map(|p| p.description.as_str())
                .unwrap_or("未检测到设备"),
            MUTED,
        )
        .min_w(0.)
        .grow(1.),
    );
    if t.virtual_port() {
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
    let baud = if unlocked {
        field("baud", &t.baud, "波特率")
            .grow(1.)
            .min_w(0.)
            .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().baud)
    } else {
        code(&t.baud.text, MUTED).grow(1.)
    };
    body = body.child(
        line()
            .h(30.)
            .child(small("波特率", SOFT).w(63.))
            .child(baud)
            .child(if unlocked {
                tool("baud-options", "常用波特率", &CHEVRON_DOWN, false).on_press(
                    |s: &mut Workbench| {
                        s.model.picker = if s.model.picker.is_some() {
                            None
                        } else {
                            Some("baud-options")
                        };
                    },
                )
            } else {
                glyph(&CHEVRON_DOWN, 13., MUTED)
            }),
    );
    body = alternatives(
        m,
        body,
        "baud-options",
        &[
            ("9600", "9600"),
            ("19200", "19200"),
            ("38400", "38400"),
            ("57600", "57600"),
            ("115200", "115200"),
            ("230400", "230400"),
            ("460800", "460800"),
            ("921600", "921600"),
        ],
    );
    body = body.child(selector("bits", "数据位", &t.cfg.bits, unlocked));
    body = alternatives(
        m,
        body,
        "bits",
        &[("5", "5"), ("6", "6"), ("7", "7"), ("8", "8")],
    );
    body = body.child(selector("stop", "停止位", &t.cfg.stop, unlocked));
    body = alternatives(m, body, "stop", &[("1", "1"), ("2", "2")]);
    body = body.child(selector(
        "parity",
        "校验位",
        match t.cfg.parity {
            'O' => "奇校验",
            'E' => "偶校验",
            _ => "无",
        },
        unlocked,
    ));
    body = alternatives(
        m,
        body,
        "parity",
        &[("N", "无"), ("O", "奇校验"), ("E", "偶校验")],
    );
    body = body.child(selector(
        "flow",
        "流控",
        match t.cfg.flow {
            'H' => "RTS / CTS",
            'S' => "XON / XOFF",
            _ => "无",
        },
        unlocked,
    ));
    body = alternatives(
        m,
        body,
        "flow",
        &[("N", "无"), ("H", "RTS / CTS"), ("S", "XON / XOFF")],
    );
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
        act(
            "connect",
            if t.status == Status::Waiting {
                "取消重连    F5"
            } else {
                "断开串口    F5"
            },
            false,
            Action::Connect,
        )
        .h(33.)
        .w_full()
        .fill(c(0x573138))
        .border(1., c(0x85434c))
    };
    body = body.child(connect).child(hline()).child(bold("接收分帧"));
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
                .child(small("空闲超时", SOFT))
                .child(
                    field("frame-timeout", &t.timeout, "20")
                        .grow(1.)
                        .min_w(0.)
                        .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().timeout)
                        .on_submit(|s: &mut Workbench, _| s.dispatch(Action::Frame('I'))),
                )
                .child(small("ms", MUTED))
                .child(tool_action(
                    "apply-timeout",
                    "应用",
                    &CHECK,
                    true,
                    Action::Frame('I'),
                )),
        );
    }
    let mut states = line().gap(5.);
    for (key, v) in [
        ("CTS", t.lines.cts),
        ("DSR", t.lines.dsr),
        ("RI", t.lines.ri),
        ("CD", t.lines.cd),
    ] {
        states = states
            .child(dot(if v == Some(true) { GREEN } else { BORDER }))
            .child(code(key, MUTED));
    }
    body = body
        .child(hline())
        .child(
            line()
                .child(bold("线路状态"))
                .child(spacer())
                .child(act("dtr", "DTR", t.dtr, Action::Line(true)))
                .child(act("rts", "RTS", t.rts, Action::Line(false))),
        )
        .child(states);
    body
}
