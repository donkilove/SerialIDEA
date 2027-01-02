//! Run with cargo test -p serialidea-app. These drive real Rune input routing,
//! through the same controller and serial driver as the interactive binary.
use super::*;
#[path = "automation_tests.rs"]
mod automation_tests;
#[path = "highlight_tabs.rs"]
mod highlight_tabs;
#[path = "inspector.rs"]
mod inspector;
#[path = "integration_edges.rs"]
mod integration_edges;
#[path = "plot_exports.rs"]
mod plot_exports;
#[path = "presets.rs"]
mod presets;
#[path = "quality_additions.rs"]
mod quality_additions;
#[path = "recovery.rs"]
mod recovery;
#[path = "relaunch.rs"]
mod relaunch;
#[path = "send_tests.rs"]
mod send_tests;
#[path = "shell_tests.rs"]
mod shell_tests;
#[path = "sources.rs"]
mod sources;
#[path = "terminal_exports.rs"]
mod terminal_exports;
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};
use serialidea_core::session::{SessionBatch, SessionEvent};
use serialidea_ui::{Status, Tab};
use std::{
    thread,
    time::{Duration, Instant},
};

fn app() -> Runtime<Workbench> {
    sized_app((1280., 800.))
}
fn sized_app(size: (f32, f32)) -> Runtime<Workbench> {
    let mut rt = spec()
        .with_state(driver::workbench(true))
        .titlebar(Titlebar::new(44.))
        .headless_runtime(
            size,
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
    rt.frame(0.0);
    rt
}
fn tick(rt: &mut Runtime<Workbench>) {
    rt.frame(1. / 60.);
}
fn click(rt: &mut Runtime<Workbench>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing control {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    tick(rt);
}
fn event(rt: &mut Runtime<Workbench>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    tick(rt);
}
fn wait_for(rt: &mut Runtime<Workbench>, predicate: impl Fn(&Tab) -> bool) {
    let start = Instant::now();
    while !predicate(rt.state.model.tab()) {
        let tab = rt.state.model.tab();
        assert!(
            start.elapsed() < Duration::from_secs(9),
            "{} {:?} rx={} tx={} error={} note={}",
            tab.cfg.port,
            tab.status,
            tab.counter.rx,
            tab.counter.tx,
            tab.error,
            rt.state.model.note
        );
        thread::sleep(Duration::from_millis(15));
        tick(rt);
    }
}
fn choose(rt: &mut Runtime<Workbench>, name: &str) {
    click(rt, "port-picker");
    click(rt, &format!("port-{name}"));
    assert_eq!(rt.state.model.tab().cfg.port, name);
}
fn dispatch(rt: &mut Runtime<Workbench>, a: Action) {
    rt.update(|s, _| s.dispatch(a));
    tick(rt);
}

#[test]
fn discovering_system_ports_never_redirects_or_opens_the_current_device() {
    use serialidea_core::link::PortInfo;
    let mut bench = driver::workbench(true);
    let ports = |a: &[&str]| {
        a.iter()
            .map(|name| PortInfo {
                name: (*name).into(),
                description: "fixture".into(),
            })
            .collect()
    };
    let queue = events::Sender::default();
    // Only the pure queue and selection policy see fixture names. No setup,
    // monitor, I/O or configuration storage is started for this model.
    bench.model.isolated = false;
    bench.model.tab_mut().cfg.port.clear();
    queue
        .ports(ports(&["SIM:WAVE", "COM511", "COM512"]))
        .unwrap();
    queue.drain(&mut bench.model);
    assert_eq!(bench.model.tab().cfg.port, "COM511");
    assert_eq!(bench.model.tab().status, Status::Closed);
    assert_eq!(bench.model.tab().generation, 0);
    queue.ports(ports(&["COM512", "SIM:WAVE"])).unwrap();
    queue.drain(&mut bench.model);
    assert_eq!(bench.model.tab().cfg.port, "COM511");
    bench.model.tab_mut().cfg.port = "SIM:WAVE".into();
    bench.dispatch(Action::New);
    assert_eq!(bench.model.tab().cfg.port, "COM512");
    assert_eq!(bench.model.tab().status, Status::Closed);
    bench.model.tab_mut().status = Status::Waiting;
    queue.ports(ports(&["COM513", "SIM:WAVE"])).unwrap();
    queue.drain(&mut bench.model);
    assert_eq!(bench.model.tabs[0].cfg.port, "SIM:WAVE");
    assert_eq!(bench.model.tabs[1].cfg.port, "COM512");
    assert_eq!(bench.model.tab().status, Status::Waiting);
}

#[test]
fn device_click_selects_once_and_double_click_opens_only_the_simulated_device() {
    let mut rt = sized_app((960., 620.));
    let (x, y) = rt.find("port-description").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    tick(&mut rt);
    assert_eq!(rt.state.model.tab().status, Status::Closed);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    tick(&mut rt);
    wait_for(&mut rt, Tab::connected);
    assert_eq!(rt.state.model.tab().cfg.port, "SIM:WAVE");
    dispatch(&mut rt, Action::Connect);
    rt.update(|s, _| {
        for i in 0..7 {
            s.model.ports.push(serialidea_core::link::PortInfo {
                name: format!("COM{}", i + 501),
                description: "Long port description ".repeat(12),
            });
        }
    });
    tick(&mut rt);
    assert!(rt.find("device-rows").is_some());
    click(&mut rt, "detected-COM502");
    assert_eq!(rt.state.model.tab().cfg.port, "COM502");
    assert_eq!(rt.state.model.tab().status, Status::Closed);
    assert_eq!(rt.state.model.tab().generation, 0);
}

#[test]
fn paged_inspector_can_navigate_a_long_frame_and_copy_all_bytes() {
    let mut rt = sized_app((960., 620.));
    rt.update(|s, _| {
        let t = s.model.tab_mut();
        t.push(serialidea_core::codec::Packet {
            id: 57,
            tx: false,
            bytes: (0..=255).cycle().take(4096).collect(),
            time: "10:00:01.235".into(),
        });
        t.selected = t.packets.back().cloned();
        s.model.layout.right_panel = Some("inspector".into());
        s.model.layout.right_width = 220;
    });
    tick(&mut rt);
    click(&mut rt, "next-HEX");
    assert_eq!(rt.state.model.inspection.pages, [1, 0, 0, 0]);
    click(&mut rt, "prev-HEX");
    click(&mut rt, "prev-HEX");
    assert_eq!(rt.state.model.inspection.pages[0], 42);
    click(&mut rt, "copy-HEX");
    assert_eq!(rt.state.model.note, "已复制");
    let copied = rt.take_copy_request().unwrap();
    let expected = (0..=255)
        .cycle()
        .take(4096)
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(&*copied, expected);
    click(&mut rt, "next-HEX");
    assert_eq!(rt.state.model.inspection.pages[0], 0);
}

#[test]
fn renderer_backpressure_preserves_connections_and_latest_automation_state() {
    let mut bench = driver::workbench(true);
    let m = &mut bench.model;
    let t = m.tab_mut();
    t.status = Status::Opening;
    t.generation = 1;
    let sender = events::Sender::default();
    let push = |event| {
        sender
            .push(SessionBatch {
                session_id: "s1".into(),
                generation: 1,
                clear_epoch: 1,
                events: vec![event],
            })
            .unwrap()
    };
    push(SessionEvent::Opened { reconnected: false });
    push(SessionEvent::AutoSendState {
        active: true,
        error: None,
    });
    for n in 1..=350 {
        push(SessionEvent::AutoReplyHits {
            hit_epoch: 0,
            hits: [("ar-at-ok".to_owned(), n)].into(),
        });
    }
    push(SessionEvent::Rates {
        rx_rate: 999,
        tx_rate: 9,
    });
    assert!(sender.drain(m));
    assert!(m.tab().connected());
    assert!(m.tab().auto_send);
    assert_eq!(m.tab().hits["ar-at-ok"], 350);
    assert_eq!(m.tab().counter.rx_rate, 0);
    assert!(m.note.contains("跳过 97 个显示批次"), "{}", m.note);
    assert_eq!(m.skipped_batches, 97);
    m.note.clear();
    assert!(!sender.drain(m));
    for n in 1..=350 {
        push(SessionEvent::Rates {
            rx_rate: n,
            tx_rate: 0,
        });
    }
    assert!(sender.drain(m));
    assert_eq!(m.tab().counter.rx_rate, 350);
    assert_eq!(m.skipped_batches, 97 + 94);
    push(SessionEvent::Closed);
    for n in 1..=350 {
        push(SessionEvent::Rates {
            rx_rate: n,
            tx_rate: 0,
        });
    }
    assert!(sender.drain(m));
    assert_eq!(m.tab().status, Status::Closed);
    assert!(!m.tab().auto_send);
    assert_eq!(m.tab().counter.rx_rate, 0);
}

#[test]
fn changing_virtual_devices_releases_binary_and_fast_display_defaults() {
    use serialidea_core::plotter::PlotProtocol;
    let mut rt = app();
    let baud = rt.state.model.tab().baud.text.to_string();
    choose(&mut rt, "SIM:FLOAT");
    assert_eq!(rt.state.model.tab().cfg.view_mode, 'H');
    assert_eq!(rt.state.model.tab().trace.protocol, PlotProtocol::JustFloat);
    choose(&mut rt, "SIM:FAST");
    assert_eq!(rt.state.model.tab().cfg.view_mode, 'T');
    assert_eq!(rt.state.model.tab().baud.text, "921600");
    choose(&mut rt, "SIM:WAVE");
    assert_eq!(rt.state.model.tab().trace.protocol, PlotProtocol::Text);
    assert_eq!(rt.state.model.tab().baud.text.as_str(), baud);
    assert_eq!(rt.state.model.tab().cfg.frame_mode, 'N');
}

#[test]
fn narrow_window_keeps_active_tab_and_new_button_reachable_by_mouse_and_keyboard() {
    let mut rt = sized_app((960., 620.));
    click(&mut rt, "inspector");
    let ctrl = Mods {
        cmd: true,
        ctrl: true,
        ..Mods::NONE
    };
    for i in 1..=7 {
        if i % 2 == 0 {
            click(&mut rt, "new");
        } else {
            event(&mut rt, Key::Command('t'), ctrl);
        }
        assert_eq!(rt.state.model.active, i);
        tick(&mut rt);
        let x = rt.find(&format!("close-{i}")).unwrap().0;
        let boundary = rt.find("quick-connect").unwrap().0;
        assert!(
            x < boundary && x > 310.,
            "active tab {i} at {x} outside strip ending at {boundary}"
        );
    }
    event(&mut rt, Key::Tab, ctrl);
    assert_eq!(rt.state.model.active, 0);
    tick(&mut rt);
    assert!(rt.find("tab-0").unwrap().0 > 310.);
    event(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..ctrl
        },
    );
    assert_eq!(rt.state.model.active, 7);
    event(&mut rt, Key::Command('w'), ctrl);
    assert_eq!(rt.state.model.active, 6);
    assert_eq!(rt.state.model.tabs.len(), 7);
    click(&mut rt, "close-6");
    assert_eq!(rt.state.model.active, 5);
}

#[test]
fn resizing_the_workbench_and_clearing_a_paused_plot_reject_old_samples() {
    use serialidea_core::plotter::PlotSample;
    let mut rt = app();
    let width = rt.state.model.layout.left_width;
    let (x, y) = rt.find("left-split").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x + 50., y);
    tick(&mut rt);
    rt.pointer_up(x + 50., y);
    tick(&mut rt);
    assert_eq!(rt.state.model.layout.left_width, width + 50);
    click(&mut rt, "connect");
    wait_for(&mut rt, |t| t.trace.series.samples.len() >= 4);
    click(&mut rt, "zoom-in");
    assert_eq!(rt.state.model.tab().trace.zoom, 1);
    click(&mut rt, "zoom-out");
    assert_eq!(rt.state.model.tab().trace.zoom, 2);
    click(&mut rt, "channel-1");
    assert_eq!(rt.state.model.tab().trace.hidden, [1]);
    click(&mut rt, "pause-plot");
    let t = rt.state.model.tab();
    let old = SessionBatch {
        session_id: t.id.clone(),
        generation: t.generation,
        clear_epoch: t.epoch,
        events: vec![SessionEvent::PlotSamples {
            channels: vec!["stale".into()],
            limited: true,
            samples: vec![PlotSample {
                seq: u64::MAX,
                time: String::new(),
                values: vec![Some(999.)],
            }],
            plot_epoch: t.trace.epoch,
        }],
    };
    let epoch = t.trace.epoch;
    click(&mut rt, "clear-plot");
    assert!(rt.state.model.tab().trace.epoch > epoch);
    assert!(rt.state.model.tab().trace.frozen.is_none());
    events::apply(&mut rt.state.model, old);
    wait_for(&mut rt, |t| !t.trace.series.samples.is_empty());
    let trace = &rt.state.model.tab().trace;
    assert_eq!(trace.series.channels, ["CH1", "CH2", "CH3"]);
    assert!(trace.series.samples.iter().all(|s| s.seq < u64::MAX));
}

#[test]
fn filtered_snapshot_survives_an_entire_ring_turnover_then_resumes_at_the_new_tail() {
    use serialidea_core::codec::{LIMIT, Packet};
    let mut rt = app();
    let feed = |t: &mut Tab, from: usize| {
        for i in from..from + LIMIT {
            t.push(Packet {
                id: i as u64,
                time: "12:00:00.000".into(),
                tx: false,
                bytes: if i % 4 == 0 {
                    b"ERROR".to_vec()
                } else {
                    b"OK".to_vec()
                },
            });
        }
    };
    // A manual fixture must mark the view dirty, just as a nonempty driver
    // poll does when accepting real packets.
    rt.update(|s, _| feed(s.model.tab_mut(), 1));
    tick(&mut rt);
    click(&mut rt, "search");
    click(&mut rt, "filter");
    event(&mut rt, Key::Text("error".into()), Mods::NONE);
    click(&mut rt, "freeze");
    rt.update(|s, _| feed(s.model.tab_mut(), LIMIT + 1));
    tick(&mut rt);
    let t = rt.state.model.tab();
    assert_eq!(t.visible().len(), LIMIT / 4);
    assert_eq!(t.visible().back().unwrap().id, LIMIT as u64);
    assert_eq!(t.packets.front().unwrap().id, LIMIT as u64 + 1);
    click(&mut rt, "resume");
    tick(&mut rt);
    let t = rt.state.model.tab();
    assert_eq!(t.visible().len(), LIMIT / 4);
    assert_eq!(t.visible().front().unwrap().id, LIMIT as u64 + 4);
    assert_eq!(t.visible().back().unwrap().id, 2 * LIMIT as u64);
    assert!(rt.find("packet-8192").is_some());
    assert!(rt.find("packet-4096").is_none());
    rt.update(|s, _| feed(s.model.tab_mut(), 2 * LIMIT + 1));
    tick(&mut rt);
    tick(&mut rt);
    assert_eq!(rt.state.model.tab().visible().len(), LIMIT / 4);
    assert!(rt.find("packet-12288").is_some());
    assert!(rt.find("packet-8192").is_none());
}

#[test]
fn live_tabs_stress_reconnect_freeze_plot_and_reply() {
    let mut rt = app();
    click(&mut rt, "connect");
    wait_for(&mut rt, |t| t.trace.series.samples.len() >= 4);
    assert_eq!(
        rt.state.model.tab().trace.series.channels,
        ["CH1", "CH2", "CH3"]
    );
    click(&mut rt, "pause-plot");
    let n = rt.state.model.tab().trace.visible().samples.len();
    wait_for(&mut rt, |t| t.trace.series.samples.len() > n + 1);
    assert_eq!(rt.state.model.tab().trace.visible().samples.len(), n);
    click(&mut rt, "pause-plot");
    click(&mut rt, "freeze");
    let frames = rt.state.model.tab().visible().len();
    wait_for(&mut rt, |t| t.packets.len() > frames);
    assert_eq!(rt.state.model.tab().visible().len(), frames);
    click(&mut rt, "freeze");
    let first = rt.state.model.tab().packets[0].id;
    click(&mut rt, "plug");
    wait_for(&mut rt, |t| t.status == Status::Waiting);
    click(&mut rt, "plug");
    wait_for(&mut rt, |t| {
        t.connected() && t.reconnect_count == 1 && t.packets.len() > frames
    });
    assert_eq!(rt.state.model.tab().packets[0].id, first);
    click(&mut rt, "new");
    assert_eq!(rt.state.model.active, 1);
    assert_eq!(rt.state.model.tab().cfg.port, "SIM:FAST");
    click(&mut rt, "connect");
    wait_for(&mut rt, |t| t.counter.expired > 0);
    let t = rt.state.model.tab();
    assert_eq!(t.packets.len(), 4096);
    assert_eq!(t.counter.lost, 0);
    assert!(t.packets.back().unwrap().bytes.starts_with(b"#"));
    let fast_rx = t.counter.rx;
    click(&mut rt, "new");
    assert_eq!(rt.state.model.tab().cfg.port, "SIM:AT");
    click(&mut rt, "autoreply");
    click(&mut rt, "auto-reply");
    event(&mut rt, Key::Function(5), Mods::NONE);
    wait_for(&mut rt, |t| {
        t.hits.get("ar-at-ok").copied().unwrap_or(0) > 0
            && t.packets.iter().any(|p| p.tx && p.bytes == b"OK\r\n")
    });
    click(&mut rt, "tab-0");
    assert_eq!(rt.state.model.active, 0);
    assert_eq!(rt.state.model.tab().counter.tx, 0);
    assert!(
        rt.state
            .model
            .tab()
            .packets
            .iter()
            .all(|p| p.bytes.starts_with(b"CH1="))
    );
    click(&mut rt, "tab-1");
    wait_for(&mut rt, |t| t.counter.rx > fast_rx);
    assert!(!rt.state.model.tab().auto_reply);
    click(&mut rt, "clear");
    let epoch = rt.state.model.tab().epoch;
    assert!(epoch > 1);
    wait_for(&mut rt, |t| t.counter.rx > 0);
    assert!(rt.state.model.tab().counter.rx < fast_rx);
    click(&mut rt, "close-1");
    assert_eq!(rt.state.model.tabs.len(), 2);
    assert_eq!(rt.state.model.tabs[1].cfg.port, "SIM:AT");
}

#[test]
fn ime_does_not_transmit_until_explicit_submit_and_loopback_preserves_bytes() {
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    click(&mut rt, "payload");
    rt.ime(Ime::Preedit("wen".into(), Some((3, 3)), Vec::new()));
    tick(&mut rt);
    assert!(rt.state.model.tab().input.is_composing());
    event(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.model.tab().history.is_empty());
    rt.ime(Ime::Commit("温度".into()));
    tick(&mut rt);
    assert_eq!(rt.state.model.tab().input.text, "温度");
    assert!(rt.state.model.tab().history.is_empty());
    event(
        &mut rt,
        Key::Enter,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    assert_eq!(rt.state.model.tab().input.text, "温度\n");
    assert!(rt.state.model.tab().history.is_empty());
    event(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, |t| t.counter.rx > 0);
    let t = rt.state.model.tab();
    assert_eq!(t.packets.len(), 2);
    assert_eq!(t.packets[0].bytes, "温度\n\r\n".as_bytes());
    assert_eq!(t.packets[1].bytes, t.packets[0].bytes);
    assert_eq!(t.counter.rx, t.counter.tx);
    click(&mut rt, "search");
    click(&mut rt, "filter");
    event(&mut rt, Key::Text("未命中".into()), Mods::NONE);
    assert!(rt.state.model.tab().visible().is_empty());
    click(&mut rt, "end-search");
    assert_eq!(rt.state.model.tab().visible().len(), 2);
    click(&mut rt, "mode-S");
    assert_eq!(rt.state.model.tab().cfg.view_mode, 'S');
    click(&mut rt, "packet-1");
    assert_eq!(rt.state.model.tab().selected.as_ref().unwrap().id, 1);
    assert!(rt.find("inspector-pane").is_some());
    click(&mut rt, "clear");
    assert!(rt.state.model.tab().selected.is_none());
}

#[test]
fn library_edit_validation_and_sequence_use_real_loopback() {
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    click(&mut rt, "commands");
    click(&mut rt, "group-0");
    click(&mut rt, "command-0");
    assert_eq!(rt.state.model.tab().input.text, "AT");
    click(&mut rt, "store-0");
    assert_eq!(rt.state.model.tab().cfg.presets[0], "AT");
    click(&mut rt, "sequence");
    click(&mut rt, "quick-run-0");
    wait_for(&mut rt, |t| !t.running && t.sequence.is_some());
    let result = rt.state.model.tab().sequence.as_ref().unwrap();
    assert_eq!(result.fail_count, 0, "{:?}", result);
    assert!(result.pass_count > 0);
    click(&mut rt, "autoreply");
    click(&mut rt, "add-rule");
    click(&mut rt, "field-0");
    event(&mut rt, Key::Text("规则".into()), Mods::NONE);
    click(&mut rt, "edit-mode");
    click(&mut rt, "edit-mode-1");
    click(&mut rt, "submit-edit");
    assert!(rt.state.model.editor.is_some());
    assert!(!rt.state.model.note.is_empty());
    click(&mut rt, "cancel-edit");
    assert!(rt.state.model.editor.is_none());
}

#[test]
fn disabling_reconnect_clears_waiting_and_does_not_autostart_after_restore() {
    let mut rt = app();
    click(&mut rt, "connect");
    wait_for(&mut rt, |t| t.connected() && !t.packets.is_empty());
    click(&mut rt, "plug");
    wait_for(&mut rt, |t| t.status == Status::Waiting);
    assert!(!rt.state.model.tab().error.is_empty());
    click(&mut rt, "reconnect");
    wait_for(&mut rt, |t| t.status == Status::Closed);
    let t = rt.state.model.tab();
    assert!(t.error.is_empty() && !t.cfg.auto_reconnect);
    assert_eq!(t.generation, 0);
    let rx = t.counter.rx;
    click(&mut rt, "plug");
    dispatch(&mut rt, Action::Refresh);
    for _ in 0..6 {
        tick(&mut rt);
    }
    let t = rt.state.model.tab();
    assert_eq!(t.status, Status::Closed);
    assert_eq!(t.counter.rx, rx);
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    assert_eq!(rt.state.model.tab().reconnect_count, 0);
}

#[test]
fn rejects_stale_session_and_epochs_and_stops_on_manual_disconnect() {
    let mut rt = app();
    click(&mut rt, "connect");
    wait_for(&mut rt, |t| t.counter.rx > 0);
    let t = rt.state.model.tab();
    let generation = t.generation;
    let id = t.id.clone();
    let batch = |generation, clear_epoch| SessionBatch {
        session_id: id.clone(),
        generation,
        clear_epoch,
        events: vec![SessionEvent::Packets {
            packets: vec![],
            analysis_packets: vec![],
            rx: u64::MAX,
            tx: 0,
            lost: 0,
            expired: 0,
        }],
    };
    dispatch(&mut rt, Action::Clear);
    events::apply(&mut rt.state.model, batch(generation, 0));
    assert_ne!(rt.state.model.tab().counter.rx, u64::MAX);
    click(&mut rt, "plug");
    wait_for(&mut rt, |t| t.status == Status::Waiting);
    click(&mut rt, "connect");
    click(&mut rt, "plug");
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    assert_ne!(rt.state.model.tab().generation, generation);
    assert!(!events::apply(
        &mut rt.state.model,
        batch(generation, u64::MAX)
    ));
    assert_ne!(rt.state.model.tab().counter.rx, u64::MAX);
    click(&mut rt, "connect");
    assert_eq!(rt.state.model.tab().status, Status::Closed);
}

#[test]
fn simulator_attached_before_setup_wakes_the_host_after_each_drain() {
    use std::sync::{Arc, mpsc};
    let mut bench = driver::workbench(true);
    bench.dispatch(Action::Connect);
    let (tx, rx) = mpsc::channel();
    bench.setup(Arc::new(move || {
        let _ = tx.send(());
    }));
    let mut tx = rune::Tx::default();
    let mut changes = 0;
    let mut last_rx = 0;
    let deadline = Instant::now() + Duration::from_secs(6);
    while changes < 4 {
        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("worker did not wake Rune");
        bench.poll(0., &mut tx);
        let received = bench.model.tab().counter.rx;
        if received > last_rx {
            changes += 1;
            last_rx = received;
        }
    }
}

#[test]
fn reopening_an_unplugged_device_after_closing_its_tab_never_carries_an_old_reply() {
    let mut rt = sized_app((960., 620.));
    click(&mut rt, "connect");
    wait_for(&mut rt, |t| t.counter.rx > 0);
    click(&mut rt, "plug");
    wait_for(&mut rt, |t| t.status == Status::Waiting);
    click(&mut rt, "close-0");
    assert_eq!(rt.state.model.tab().cfg.port, "SIM:FAST");
    click(&mut rt, "port-picker");
    click(&mut rt, "restore-SIM:WAVE");
    click(&mut rt, "port-SIM:WAVE");
    click(&mut rt, "connect");
    wait_for(&mut rt, |t| t.connected() && t.counter.rx > 0);
    assert_eq!(rt.state.model.tab().reconnect_count, 0);
    dispatch(&mut rt, Action::AutoReply);
    click(&mut rt, "connect");
    let previous = rt.state.model.tab();
    let received = previous.counter.rx;
    let plotted = previous.trace.series.samples.len();
    assert!(received > 0 && plotted > 0);
    choose(&mut rt, "SIM:LOOP");
    let pending = rt.state.model.tab();
    assert!(!pending.auto_reply);
    assert_eq!(pending.log_port, "SIM:WAVE");
    assert_eq!(pending.counter.rx, received);
    assert_eq!(pending.trace.series.samples.len(), plotted);
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    let loopback = rt.state.model.tab();
    assert!(!loopback.auto_reply);
    assert_eq!(loopback.log_port, "SIM:LOOP");
    assert_eq!(loopback.counter.rx, 0);
    assert!(loopback.packets.is_empty());
    assert!(loopback.trace.series.samples.is_empty());
    click(&mut rt, "payload");
    event(&mut rt, Key::Text("AT".into()), Mods::NONE);
    event(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, |t| t.counter.rx >= 4);
    assert_eq!(rt.state.model.tab().counter.tx, 4);
    assert_eq!(rt.state.model.tab().counter.rx, 4);
    assert_eq!(rt.state.model.tab().visible().len(), 2);
}

#[test]
fn timed_send_framing_history_and_modem_lines_are_local_to_each_tab() {
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    click(&mut rt, "rts");
    click(&mut rt, "dtr");
    wait_for(&mut rt, |t| {
        t.lines.cts == Some(true) && t.lines.dsr == Some(true)
    });
    click(&mut rt, "send-H");
    click(&mut rt, "payload");
    event(&mut rt, Key::Text("01 03 00 00 00 0A".into()), Mods::NONE);
    click(&mut rt, "advanced");
    click(&mut rt, "header");
    event(&mut rt, Key::Text("AA".into()), Mods::NONE);
    click(&mut rt, "footer");
    event(&mut rt, Key::Text("55".into()), Mods::NONE);
    rt.state.model.tab_mut().interval = rune::TextEdit::new("25");
    tick(&mut rt);
    let expected = [0xaa, 1, 3, 0, 0, 0, 10, 0x55];
    click(&mut rt, "send");
    wait_for(&mut rt, |t| t.counter.rx == expected.len() as u64);
    assert_eq!(rt.state.model.tab().history.len(), 1);
    click(&mut rt, "auto-send");
    wait_for(&mut rt, |t| {
        t.auto_send && t.counter.rx >= expected.len() as u64 * 2
    });
    click(&mut rt, "auto-send");
    wait_for(&mut rt, |t| !t.auto_send && t.counter.rx == t.counter.tx);
    let t = rt.state.model.tab();
    assert!(
        t.packets
            .iter()
            .filter(|p| p.tx)
            .all(|p| p.bytes == expected),
        "{:?}",
        t.packets.front()
    );
    assert_eq!(t.history.len(), 1);
    click(&mut rt, "new");
    assert!(rt.state.model.tab().input.text.is_empty());
    assert!(!rt.state.model.tab().dtr && !rt.state.model.tab().auto_send);
    click(&mut rt, "tab-0");
    assert!(rt.state.model.tab().dtr);
    click(&mut rt, "payload");
    event(
        &mut rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    event(&mut rt, Key::Text("FF".into()), Mods::NONE);
    assert_eq!(rt.state.model.tab().input.text, "FF");
    event(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.model.tab().input.text, "01 03 00 00 00 0A");
    assert_eq!(rt.state.model.tab().draft, "FF");
    assert_eq!(rt.state.model.tab().history_pos, Some(0));
    event(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(rt.state.model.tab().input.text, "FF");
}

#[test]
fn binary_send_capture_export_and_loaded_text_round_trip() {
    use serialidea_ui::FileTask;
    use std::fs;
    let dir = std::env::temp_dir().join(format!(
        "serialidea-rune-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    let generation = rt.state.model.tab().generation;
    let id = rt.state.model.tab().id.clone();
    let file = |task, name: &str| Action::File(task, id.clone(), generation, dir.join(name));
    fs::write(dir.join("input.txt"), "串口调试\nAT").unwrap();
    let bytes = (0..16_777).map(|i| i as u8).collect::<Vec<_>>();
    fs::write(dir.join("payload.bin"), &bytes).unwrap();
    dispatch(&mut rt, file(FileTask::Load, "input.txt"));
    wait_for(&mut rt, |t| t.input.text == "串口调试\nAT");
    dispatch(&mut rt, file(FileTask::Capture, "capture.bin"));
    wait_for(&mut rt, |t| t.capture);
    dispatch(&mut rt, file(FileTask::Send, "payload.bin"));
    wait_for(&mut rt, |t| {
        t.file.is_none() && t.counter.rx == bytes.len() as u64
    });
    dispatch(&mut rt, Action::StopCapture);
    wait_for(&mut rt, |t| !t.capture);
    assert_eq!(fs::read(dir.join("capture.bin")).unwrap(), bytes);
    dispatch(&mut rt, file(FileTask::Binary, "export.bin"));
    wait_for(&mut rt, |_| {
        fs::read(dir.join("export.bin")).is_ok_and(|buf| buf == bytes)
    });
    click(&mut rt, "connect");
    dispatch(&mut rt, file(FileTask::Send, "payload.bin"));
    assert!(rt.state.model.note.contains("会话已改变"));
    for name in ["input.txt", "payload.bin", "capture.bin", "export.bin"] {
        fs::remove_file(dir.join(name)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn simulation_never_overwrites_existing_hardware_preferences() {
    // Set APPDATA only on a fresh child. Other concurrently running tests keep
    // their original environment. Never start a system port monitor in this test.
    use serialidea_core::settings::{self, Settings};
    use std::{fs, process::Command};
    let key = "SERIALIDEA_CONFIG_TEST_CHILD";
    if std::env::var_os(key).is_none() {
        let root = std::env::temp_dir().join(format!(
            "serialidea-rune-config-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::simulation_never_overwrites_existing_hardware_preferences",
            ])
            .env(key, &root)
            .env("APPDATA", &root)
            .env("LOCALAPPDATA", &root)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        let config = root.join("SerialIDEA");
        assert!(config.join("settings.ini").exists());
        for item in fs::read_dir(&config).unwrap() {
            fs::remove_file(item.unwrap().path()).unwrap();
        }
        fs::remove_dir(config).unwrap();
        fs::remove_dir(root).unwrap();
        return;
    }
    assert_eq!(std::env::var_os("APPDATA"), std::env::var_os(key));
    let cfg = Settings {
        port: "COM507".into(),
        baud: "57600".into(),
        frame_mode: 'I',
        bits: "7".into(),
        ..Default::default()
    };
    cfg.save().unwrap();
    settings::save_auto_replies(&[]).unwrap();
    let mut isolated = driver::workbench(true);
    assert_eq!(isolated.model.tab().cfg.port, "SIM:WAVE");
    assert!(!isolated.model.rules.is_empty());
    isolated.model.tab_mut().input.replace_text("simulated");
    isolated.dispatch(Action::StoreSlot(0));
    isolated.dispatch(Action::Save);
    assert_eq!(Settings::load(), cfg);
    assert!(settings::load_auto_replies().is_empty());
    let mut normal = driver::workbench(false);
    assert_eq!(normal.model.tab().cfg, cfg);
    assert!(normal.model.rules.is_empty());
    // Normal launch never exposes simulator devices in the port list or accepts choosing one.
    assert!(normal.model.ports.is_empty());
    normal.dispatch(Action::Choose("SIM:FAST".into()));
    assert!(!normal.model.note.is_empty());
    assert_eq!(normal.model.tab().cfg.port, cfg.port);
    normal.dispatch(Action::Save);
    assert!(normal.model.note.is_empty(), "{}", normal.model.note);
    assert_eq!(Settings::load(), cfg);
    normal.model.tab_mut().input.replace_text("AT+GMR");
    normal.dispatch(Action::StoreSlot(2));
    let mut expected = cfg;
    expected.presets[2] = "AT+GMR".into();
    assert_eq!(Settings::load(), expected);
    normal.model.ports.push(serialidea_core::link::PortInfo {
        name: "COM507".into(),
        description: "test device".into(),
    });
    normal.dispatch(Action::Choose("COM507".into()));
    assert_eq!(normal.model.tab().cfg, expected);
    assert_eq!(normal.model.tab().baud.text, "57600");
    normal.model.layout.left_width = 344;
    normal.model.shell.light = true;
    normal.model.set_highlighting(false);
    normal.model.advanced = true;
    normal.dispatch(Action::Save);
    assert!(normal.model.note.is_empty(), "{}", normal.model.note);
    assert_eq!(settings::load_layout().left_width, 344);
    let restored = driver::workbench(false);
    assert!(restored.model.shell.light && restored.model.advanced);
    assert!(!restored.model.tab().highlights.enabled);
    assert_eq!(restored.model.tab().cfg, expected);

    // Dragging must persist the final geometry. No hardware, live port
    // monitor or sleep is needed to test the background writer's drain.
    let mut store = preferences::Store::new(&normal.model, events::Sender::default()).unwrap();
    for width in 330..=390 {
        normal.model.layout.left_width = width;
        store.observe(&normal.model).unwrap();
    }
    drop(store);
    assert_eq!(settings::load_layout().left_width, 390);
    let sandbox = driver::workbench(true);
    assert!(!sandbox.model.shell.light && sandbox.model.tab().highlights.enabled);
    assert_eq!(sandbox.model.layout.left_width, 262);
    normal.model.shell.light = false;
    normal.dispatch(Action::Save);
    let native =
        std::path::PathBuf::from(std::env::var_os(key).unwrap()).join("SerialIDEA/rune.json");
    fs::write(native, "{broken").unwrap();
    assert!(driver::workbench(false).model.shell.light);

    // Every "COM" name below is a form value in the isolated child. No
    // monitor or device is opened. Creating a new tab in normal mode never
    // falls back to a simulated port; saving while an unassigned tab has focus
    // still preserves the previous hardware tab's valid edits.
    normal.model.tab_mut().baud.replace_text(" 230400 ");
    normal.model.tab_mut().header.replace_text("aa55");
    normal.model.tab_mut().interval.replace_text("invalid");
    normal.model.tab_mut().cfg.show_time = false;
    normal.dispatch(Action::New);
    assert!(!normal.model.tab().virtual_port());
    assert!(normal.model.tab().cfg.port.is_empty());
    normal.model.tab_mut().baud.replace_text("921600");
    normal.dispatch(Action::Save);
    expected.baud = "230400".into();
    expected.frame_header = "AA 55".into();
    expected.show_time = false;
    assert_eq!(Settings::load(), expected);
    normal.dispatch(Action::Switch(0));
    normal.model.tab_mut().interval.replace_text("120");
    normal.model.tab_mut().timeout.replace_text("5001");
    normal.model.tab_mut().baud.replace_text("0");
    normal.model.tab_mut().header.replace_text("a");
    normal.model.tab_mut().footer.replace_text("ee");
    normal.dispatch(Action::Save);
    for key in ["分帧超时", "波特率", "帧头"] {
        assert!(normal.model.note.contains(key), "{}", normal.model.note);
    }
    expected.interval_ms = 120;
    expected.frame_footer = "EE".into();
    assert_eq!(Settings::load(), expected);
    normal.model.tab_mut().input.replace_text("AT+VERSION");
    normal.model.tab_mut().baud.replace_text("38400");
    normal.dispatch(Action::StoreSlot(2));
    expected.presets[2] = "AT+VERSION".into();
    expected.baud = "38400".into();
    assert_eq!(Settings::load(), expected);
    normal.model.tab_mut().timeout.replace_text("77");
    normal.dispatch(Action::Close(0));
    assert!(!normal.model.tab().virtual_port());
    assert!(normal.model.tab().cfg.port.is_empty());
    drop(normal);
    expected.frame_timeout_ms = 77;
    assert_eq!(Settings::load(), expected);
}

#[test]
fn closing_middle_tab_selects_left_neighbor_without_reusing_its_draft() {
    let mut bench = driver::workbench(true);
    bench.model.tab_mut().input.replace_text("first");
    bench.dispatch(Action::New);
    bench.model.tab_mut().input.replace_text("middle");
    bench.dispatch(Action::New);
    bench.model.tab_mut().input.replace_text("last");
    bench.dispatch(Action::Switch(1));
    bench.dispatch(Action::Close(1));
    assert_eq!(bench.model.active, 0);
    assert_eq!(bench.model.tab().input.text, "first");
    bench.dispatch(Action::Switch(1));
    bench.dispatch(Action::Close(0));
    assert_eq!(bench.model.tab().input.text, "last");
    bench.dispatch(Action::Close(0));
    assert_eq!(bench.model.tabs.len(), 1);
    assert!(bench.model.tab().input.text.is_empty());
}

#[test]
fn startup_flags_isolate_device_access_and_keep_scenes_deterministic() {
    for flag in [
        "--tree",
        "--snap=x.png",
        "--inspect-socket",
        "--window-script",
        "--scene",
        "--realtime",
        "--strip",
        "--frames",
    ] {
        let workbench = initial_state(&mut vec![flag.into()]);
        assert!(workbench.model.isolated);
        assert!(
            workbench
                .model
                .ports
                .iter()
                .all(|p| p.name.starts_with("SIM:"))
        );
        assert_eq!(workbench.model.tab().status, Status::Closed);
    }
    let mut args = vec!["--simulate=fast".into(), "--scene".into(), "empty".into()];
    let workbench = initial_state(&mut args);
    assert_eq!(args, ["--scene", "empty"]);
    assert_eq!(workbench.model.tab().status, Status::Closed);
    let mut args = vec!["--simulate=unknown".into()];
    let workbench = initial_state(&mut args);
    assert!(workbench.model.isolated && !workbench.model.note.is_empty());
    assert_eq!(workbench.model.tab().status, Status::Closed);
    assert!(args.is_empty());
}

// Validate every FAST frame before the ring turns over, including the ninth
// digit that appears after ~12 hours. The final viewport alone cannot detect
// a gap that happened hours ago. Counters include the two line ending bytes.
#[derive(Default, Clone, Copy)]
struct FastStream {
    frames: u64,
    bytes: u64,
    loop_rx: u64,
    loop_tx: u64,
}
const LOOP_FRAME: &[u8] = &[0, 0x80, 0xff, 0x42, 13, 10, 0x55, 0xaa];
thread_local! {
    static FAST_STREAM: std::cell::Cell<Option<FastStream>> = const { std::cell::Cell::new(None) };
}

// The observer lives on the test's own Rune UI thread. The app may receive
// over 4096 frames while initializing the remaining four simulated devices.
pub(crate) fn observe_packets(tab: &Tab, packets: &[serialidea_core::codec::Packet], rx: u64) {
    let Some(mut stream) = FAST_STREAM.get() else {
        return;
    };
    if tab.cfg.port == "SIM:LOOP" {
        for packet in packets {
            let position = if packet.tx {
                &mut stream.loop_tx
            } else {
                &mut stream.loop_rx
            };
            for &byte in &packet.bytes {
                assert_eq!(byte, LOOP_FRAME[*position as usize % LOOP_FRAME.len()]);
                *position += 1;
            }
        }
        assert_eq!(stream.loop_rx, rx);
        FAST_STREAM.set(Some(stream));
        return;
    }
    if tab.cfg.port != "SIM:FAST" {
        return;
    }
    for p in packets {
        assert!(!p.tx);
        let line = std::str::from_utf8(&p.bytes).unwrap();
        let (seq, _) = line.strip_prefix('#').unwrap().split_once(' ').unwrap();
        assert_eq!(
            seq.parse::<u64>().unwrap(),
            stream.frames,
            "FAST sequence gap"
        );
        assert!(line.ends_with("\r\n"));
        stream.frames += 1;
        stream.bytes += p.bytes.len() as u64;
    }
    assert_eq!(stream.bytes, rx);
    FAST_STREAM.set(Some(stream));
}
#[test]
fn five_simulators_remain_independent_and_bounded_under_load() {
    FAST_STREAM.set(Some(FastStream::default()));
    let mut args = vec!["--simulate=all".to_string()];
    let state = initial_state(&mut args);
    assert!(args.is_empty());
    assert!(state.model.isolated);
    assert_eq!(state.model.tabs.len(), 5);
    let mut rt = spec()
        .with_state(state)
        .titlebar(Titlebar::new(44.))
        .headless_runtime(
            (1280., 800.),
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
    rt.frame(0.);
    for i in 0..5 {
        dispatch(&mut rt, Action::Switch(i));
        wait_for(&mut rt, Tab::connected);
    }
    dispatch(&mut rt, Action::Switch(3));
    rt.update(|s, _| {
        let t = s.model.tab_mut();
        t.input.replace_text("00 80 FF 42 0D 0A 55 AA");
        t.cfg.send_mode = 'H';
        t.cfg.ending = 0;
        t.interval.replace_text("200");
        assert_eq!(t.encode().unwrap(), LOOP_FRAME);
    });
    dispatch(&mut rt, Action::AutoSend);
    wait_for(&mut rt, |t| t.auto_send && t.counter.rx > 0);
    // Longer runs use the exact same test, with a periodic unplug/replug while
    // all the other sessions keep running. Only the virtual bus is reachable.
    let duration = std::env::var("SERIALIDEA_SOAK_SECONDS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(3)
        .clamp(3, 86_400);
    let initial_rx = rt.state.model.tabs[1].counter.rx;
    let start = Instant::now();
    let mut frames = 0;
    let mut switches = 0;
    let mut next_switch = 0;
    let mut hotplugs = 0;
    let mut next_plug = 10;
    let mut last_rx = 0;
    let mut next_sample = 10;
    let mut minimum_rate = u64::MAX;

    while start.elapsed().as_secs() < duration {
        let sec = start.elapsed().as_secs();
        if sec >= next_plug {
            dispatch(&mut rt, Action::Switch(0));
            click(&mut rt, "plug");
            wait_for(&mut rt, |t| t.status == Status::Waiting);
            click(&mut rt, "plug");
            wait_for(&mut rt, Tab::connected);
            hotplugs += 1;
            next_plug += 20;
        }
        if start.elapsed().as_millis() >= next_switch {
            let tab = switches % 5;
            click(&mut rt, &format!("tab-{tab}"));
            assert_eq!(rt.state.model.active, tab);
            switches += 1;
            next_switch += 400;
        }
        let m = &rt.state.model;
        let fast = &m.tabs[1];
        assert!(fast.counter.rx >= last_rx);
        assert!(fast.packets.len() <= 4096);
        assert_eq!(fast.counter.lost, 0);
        assert_eq!(m.skipped_batches, 0, "{}", m.note);
        let validated = FAST_STREAM.get().unwrap();
        assert_eq!(validated.bytes, fast.counter.rx);
        last_rx = fast.counter.rx;
        for tab in &m.tabs {
            assert!(tab.connected(), "{}", tab.cfg.port);
            assert_eq!(tab.counter.lost, 0, "{}", tab.cfg.port);
            assert!(tab.packets.len() <= serialidea_core::codec::LIMIT);
            assert!(tab.trace.series.samples.len() <= serialidea_core::plotter::MAX_PLOT_SAMPLES);
            assert!(tab.error.is_empty(), "{} {}", tab.cfg.port, tab.error);
        }
        if sec >= next_sample {
            let elapsed_ms = start.elapsed().as_millis();
            if fast.counter.rx_rate > 0 {
                minimum_rate = minimum_rate.min(fast.counter.rx_rate);
            }
            eprintln!(
                "t={sec}s frames={frames} switches={switches} fast_rx={last_rx} rate={} lost={} expired={} hits={} hotplugs={hotplugs} ui_skipped={} validated_frames={} loop_rx={} loop_tx={} at_tx={} initial_rx={initial_rx} elapsed_ms={elapsed_ms}",
                fast.counter.rx_rate,
                fast.counter.lost,
                fast.counter.expired,
                m.tabs[2].hits.get("ar-at-ok").unwrap_or(&0),
                m.skipped_batches,
                validated.frames,
                validated.loop_rx,
                validated.loop_tx,
                m.tabs[2].counter.tx
            );
            next_sample += 10;
        }
        thread::sleep(Duration::from_millis(16));
        tick(&mut rt);
        frames += 1;
    }
    dispatch(&mut rt, Action::Switch(3));
    assert!(rt.state.model.tab().auto_send);
    dispatch(&mut rt, Action::AutoSend);
    wait_for(&mut rt, |t| !t.auto_send && t.counter.rx == t.counter.tx);
    let m = &rt.state.model;
    let wave = &m.tabs[0];
    assert_eq!(wave.reconnect_count, hotplugs);
    assert!(
        wave.packets
            .iter()
            .all(|p| !p.tx && p.bytes.starts_with(b"CH1="))
    );
    assert_eq!(wave.trace.series.channels, ["CH1", "CH2", "CH3"]);
    let fast = &m.tabs[1];
    let elapsed_ms = start.elapsed().as_millis();
    assert_eq!(fast.packets.len(), 4096);
    assert!(fast.counter.expired > 0);
    assert!(
        fast.counter.rx - initial_rx >= duration * 80_000,
        "{} bytes in {duration}s",
        fast.counter.rx
    );
    let validated = FAST_STREAM.get().unwrap();
    assert_eq!(validated.bytes, fast.counter.rx);
    assert_eq!(fast.counter.lost, 0);
    assert_eq!(m.skipped_batches, 0);
    assert_eq!(
        validated.frames,
        fast.counter.expired + fast.packets.len() as u64
    );
    assert!(m.tabs[2].hits.get("ar-at-ok").copied().unwrap_or_default() > 0);
    assert!(
        m.tabs[2]
            .packets
            .iter()
            .any(|p| p.tx && p.bytes == b"OK\r\n")
    );
    assert_eq!(validated.loop_tx, validated.loop_rx);
    assert_eq!(validated.loop_tx, m.tabs[3].counter.tx);
    assert!(validated.loop_tx.is_multiple_of(LOOP_FRAME.len() as u64));
    assert!(validated.loop_tx >= duration * LOOP_FRAME.len() as u64);
    assert_eq!(m.tabs[4].trace.series.channels, ["CH1", "CH2", "CH3"]);
    assert!(
        m.tabs[4]
            .packets
            .iter()
            .all(|p| !p.tx && p.bytes.len() % 16 == 0)
    );
    eprintln!(
        "completed {duration}s frames={frames} switches={switches} fast_rx={} min_sampled_rate={:?} lost={} expired={} hotplugs={hotplugs} ui_skipped={} validated_frames={} loop_rx={} loop_tx={} at_tx={} hits={} initial_rx={initial_rx} elapsed_ms={elapsed_ms}",
        fast.counter.rx,
        (minimum_rate != u64::MAX).then_some(minimum_rate),
        fast.counter.lost,
        fast.counter.expired,
        m.skipped_batches,
        validated.frames,
        validated.loop_rx,
        validated.loop_tx,
        m.tabs[2].counter.tx,
        m.tabs[2].hits.get("ar-at-ok").unwrap_or(&0)
    );
}
