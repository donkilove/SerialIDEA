use serialidea_core::{
    link::Config,
    plotter::PlotProtocol,
    session::{SessionBatch, SessionEvent, SessionManager},
    settings::default_auto_replies,
    simulator::Simulator,
};
use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

fn connect(manager: &SessionManager, id: &str, port: &str, mode: char) -> Receiver<SessionBatch> {
    let (tx, rx) = mpsc::channel();
    manager
        .connect(
            id.into(),
            7,
            Config {
                port: port.into(),
                baud: 921600,
                bits: 8,
                stop: 1,
                parity: 'N',
                flow: 'N',
                frame_mode: mode,
                frame_timeout_ms: 10,
            },
            false,
            true,
            tx,
        )
        .unwrap();
    rx
}

fn until(rx: &Receiver<SessionBatch>, mut check: impl FnMut(&SessionEvent) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let batch = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("missing serial event");
        assert_eq!(batch.generation, 7);
        if batch.events.iter().any(&mut check) {
            return;
        }
    }
}

#[test]
fn isolated_bus_never_opens_a_system_port_or_double_opens_a_virtual_port() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let ports = manager.refresh_ports_now();
    assert!(ports.iter().map(|p| p.name.as_str()).eq(Simulator::names()));
    assert!(Simulator::standard_names().eq([
        "SIM:WAVE",
        "SIM:FAST",
        "SIM:AT",
        "SIM:LOOP",
        "SIM:FLOAT"
    ]));
    assert!(bus.inject("SIM:LOOP", b"not connected").is_err());
    let blocked = connect(&manager, "blocked", "COM1", 'R');
    until(
        &blocked,
        |e| matches!(e, SessionEvent::Error { message } if message.contains("模拟总线")),
    );
    let one = connect(&manager, "one", "SIM:LOOP", 'R');
    until(&one, |e| matches!(e, SessionEvent::Opened { .. }));
    let two = connect(&manager, "two", "SIM:LOOP", 'R');
    until(
        &two,
        |e| matches!(e, SessionEvent::Error { message } if message.contains("其他会话")),
    );
    manager.send("one", vec![0xab, 0, 0xff, 0x42]).unwrap();
    until(&one, |e| {
        matches!(e, SessionEvent::Packets { packets, rx: 4, tx: 4, .. }
        if packets.iter().any(|p| !p.tx && p.bytes == [0xab, 0, 0xff, 0x42]))
    });
    manager.disconnect("one").unwrap();
    assert!(bus.inject("SIM:LOOP", b"closed").is_err());
}

#[test]
fn unplug_monitor_reconnect_preserves_log_and_rejects_stale_rx() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let (tx, _ports) = mpsc::channel();
    manager
        .start_port_monitor(Duration::from_millis(50), tx)
        .unwrap();
    let rx = connect(&manager, "test", "SIM:LOOP", 'N');
    until(&rx, |e| {
        matches!(e, SessionEvent::Opened { reconnected: false })
    });
    bus.inject("SIM:LOOP", b"before\r\n").unwrap();
    until(&rx, |e| matches!(e, SessionEvent::Packets { rx: 8, .. }));
    bus.set_online("SIM:LOOP", false).unwrap();
    until(&rx, |e| matches!(e, SessionEvent::Reconnecting { .. }));
    assert!(bus.inject("SIM:LOOP", b"missing").is_err());
    assert!(
        !manager
            .refresh_ports_now()
            .iter()
            .any(|p| p.name == "SIM:LOOP")
    );
    bus.set_online("SIM:LOOP", true).unwrap();
    until(&rx, |e| {
        matches!(e, SessionEvent::Opened { reconnected: true })
    });
    bus.inject("SIM:LOOP", b"after\r\n").unwrap();
    until(&rx, |e| matches!(e, SessionEvent::Packets { rx: 15, .. }));
    manager
        .with_log("test", |log| {
            assert_eq!(log.received_bytes(), b"before\r\nafter\r\n")
        })
        .unwrap();
    manager.remove_session("test").unwrap();
    manager.stop_port_monitor();
}

#[test]
fn multiple_ports_decode_both_wave_formats_and_dispatch_delayed_reply() {
    let manager = SessionManager::with_simulator(Simulator::default());
    manager
        .set_auto_reply_rules(default_auto_replies())
        .unwrap();
    manager.set_session_auto_reply("at", true).unwrap();
    let at = connect(&manager, "at", "SIM:AT", 'N');
    let mut waves = Vec::new();
    for (port, mode, protocol) in [
        ("SIM:WAVE", 'N', PlotProtocol::Text),
        ("SIM:FLOAT", 'R', PlotProtocol::JustFloat),
    ] {
        manager.configure_plotter(port, true, protocol).unwrap();
        waves.push((port, connect(&manager, port, port, mode)));
    }
    // A single pump batch can carry both the hit and its transmitted bytes.
    let (mut hit, mut sent) = (false, false);
    until(&at, |e| {
        hit |= matches!(e, SessionEvent::AutoReplyHits { hits, .. } if hits.get("ar-at-ok") == Some(&1));
        sent |= matches!(e, SessionEvent::Packets { packets, .. } if packets.iter().any(|p| p.tx && p.bytes == b"OK\r\n"));
        hit && sent
    });
    for (port, rx) in waves {
        until(&rx, |e| {
            matches!(e, SessionEvent::PlotSamples { channels, samples, .. }
            if channels.len() == 3 && samples.iter().any(|s| s.values.iter().flatten().count() == 3))
        });
        manager.with_log(port, |l| assert_eq!(l.tx, 0)).unwrap();
        manager.disconnect(port).unwrap();
    }
    manager.disconnect("at").unwrap();
}

#[test]
fn high_rate_wraps_ring_without_dropping_live_frames() {
    let manager = SessionManager::with_simulator(Simulator::default());
    let rx = connect(&manager, "fast", "SIM:FAST", 'N');
    until(
        &rx,
        |e| matches!(e, SessionEvent::Packets { expired, .. } if *expired > 0),
    );
    manager
        .with_log("fast", |log| {
            assert_eq!(log.rows.len(), 4096);
            assert_eq!(log.lost, 0);
            assert!(log.rx > 140_000);
            assert!(log.rows.iter().all(|p| !p.tx && p.bytes.ends_with(b"\r\n")));
        })
        .unwrap();
    manager.remove_session("fast").unwrap();
}

#[test]
fn reconnect_keeps_the_latest_live_framing_including_changes_while_offline() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let events = connect(&manager, "line", "SIM:LOOP", 'R');
    until(&events, |e| {
        matches!(e, SessionEvent::Opened { reconnected: false })
    });
    manager.set_framing("line", 'N', 20).unwrap();
    for (attempt, expected_rows) in [(1, 2), (2, 1)] {
        bus.set_online("SIM:LOOP", false).unwrap();
        until(&events, |e| matches!(e, SessionEvent::Reconnecting { .. }));
        if attempt == 2 {
            manager.set_framing("line", 'R', 20).unwrap();
        }
        bus.set_online("SIM:LOOP", true).unwrap();
        manager.refresh_ports_now();
        until(&events, |e| {
            matches!(e, SessionEvent::Opened { reconnected: true })
        });
        manager.clear_log("line").unwrap();
        bus.inject("SIM:LOOP", b"a\nb\n").unwrap();
        until(&events, |e| {
            matches!(e, SessionEvent::Packets { rx: 4, .. })
        });
        manager
            .with_log("line", |log| {
                assert_eq!(log.rows.len(), expected_rows);
                assert_eq!(log.received_bytes(), b"a\nb\n");
            })
            .unwrap();
    }
    manager.remove_session("line").unwrap();
}

#[test]
fn live_baud_rate_change_keeps_session_open_and_survives_reconnect() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let events = connect(&manager, "baud", "SIM:LOOP", 'R');
    until(&events, |e| {
        matches!(e, SessionEvent::Opened { reconnected: false })
    });
    assert!(manager.set_baud_rate("baud", 0).is_err());
    manager.set_baud_rate("baud", 230_400).unwrap();
    manager.send("baud", b"LIVE".to_vec()).unwrap();
    until(&events, |e| {
        matches!(e, SessionEvent::Packets { rx: 4, .. })
    });

    bus.set_online("SIM:LOOP", false).unwrap();
    until(&events, |e| matches!(e, SessionEvent::Reconnecting { .. }));
    manager.set_baud_rate("baud", 460_800).unwrap();
    bus.set_online("SIM:LOOP", true).unwrap();
    manager.refresh_ports_now();
    until(&events, |e| {
        matches!(e, SessionEvent::Opened { reconnected: true })
    });
    manager.clear_log("baud").unwrap();
    manager.send("baud", b"OK".to_vec()).unwrap();
    until(&events, |e| {
        matches!(e, SessionEvent::Packets { rx: 2, .. })
    });
    manager.remove_session("baud").unwrap();
}
