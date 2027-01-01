//! End-to-end tests use the isolated bus, serial worker, assembler and pump.
//! No platform port enumeration, persisted settings or user capture files.

use serialidea_core::{
    link::Config,
    rx_stream::{RxAnalysisStream, TextEncoding},
    session::{SessionBatch, SessionEvent, SessionManager},
    settings::default_auto_replies,
    simulator::Simulator,
};
use std::{
    fs,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

fn connect(manager: &SessionManager, port: &str, mode: char) -> Receiver<SessionBatch> {
    let (tx, rx) = mpsc::channel();
    manager
        .connect(
            port.into(),
            41,
            Config {
                port: port.into(),
                baud: 921600,
                bits: 8,
                stop: 1,
                parity: 'N',
                flow: 'N',
                frame_mode: mode,
                frame_timeout_ms: 20,
            },
            false,
            true,
            tx,
        )
        .unwrap();
    rx
}

fn until(rx: &Receiver<SessionBatch>, mut check: impl FnMut(&SessionEvent) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let batch = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("timed out waiting for simulated serial event");
        assert_eq!(batch.generation, 41);
        for event in &batch.events {
            match event {
                SessionEvent::Error { message } => panic!("{message}"),
                SessionEvent::Packets { lost, .. } => assert_eq!(*lost, 0),
                _ => {}
            }
            if check(event) {
                return;
            }
        }
    }
}

#[test]
fn catalog_preserves_demo_order_and_tracks_hotplug_without_touching_hardware() {
    let bus = Simulator::default();
    let standard = ["SIM:WAVE", "SIM:FAST", "SIM:AT", "SIM:LOOP", "SIM:FLOAT"];
    assert!(Simulator::standard_names().eq(standard));
    let extra = [
        "SIM:MODBUS",
        "SIM:GBK",
        "SIM:NOISE",
        "SIM:BURST",
        "SIM:FLAKY",
        "SIM:LONG",
        "SIM:REPLAY",
    ];
    assert!(Simulator::names().eq(standard.into_iter().chain(extra)));
    let manager = SessionManager::with_simulator(bus.clone());
    let ports = manager.refresh_ports_now();
    assert!(ports.iter().map(|p| p.name.as_str()).eq(Simulator::names()));
    bus.set_online("SIM:LONG", false).unwrap();
    assert!(
        manager
            .refresh_ports_now()
            .iter()
            .all(|p| p.name != "SIM:LONG")
    );
    assert!(Simulator::names().any(|port| port == "SIM:LONG"));
    assert!(Simulator::standard_names().eq(standard));
    bus.set_online("SIM:LONG", true).unwrap();
    assert_eq!(manager.refresh_ports_now(), ports);
}

#[test]
fn modbus_accepts_the_builtin_read_preset_and_returns_a_valid_exception() {
    let manager = SessionManager::with_simulator(Simulator::default());
    let port = "SIM:MODBUS";
    let events = connect(&manager, port, 'R');
    until(&events, |e| matches!(e, SessionEvent::Opened { .. }));
    let request = vec![1, 3, 0, 0, 0, 10, 0xC5, 0xCD];
    manager.send(port, request.clone()).unwrap();
    until(&events, |e| {
        matches!(e, SessionEvent::Packets { rx: 25, tx: 8, .. })
    });
    let mut bad = request;
    bad.swap(6, 7);
    manager.send(port, bad).unwrap();
    let mut invalid = vec![1, 3, 0xFF, 0xFF, 0, 1];
    invalid.extend_from_slice(&serialidea_core::codec::crc16_modbus(&invalid).to_le_bytes());
    manager.send(port, invalid).unwrap();
    until(&events, |e| {
        matches!(e, SessionEvent::Packets { rx: 30, tx: 24, .. })
    });
    manager
        .with_log(port, |log| {
            assert_eq!(
                log.received_bytes(),
                [
                    1, 3, 20, 0, 100, 0, 101, 0, 102, 0, 103, 0, 104, 0, 105, 0, 106, 0, 107, 0,
                    108, 0, 109, 0x63, 0xD1, 1, 0x83, 2, 0xC0, 0xF1,
                ]
            );
        })
        .unwrap();
    manager.remove_session(port).unwrap();
}

#[test]
fn gbk_cross_packet_text_decodes_and_triggers_real_auto_reply() {
    let manager = SessionManager::with_simulator(Simulator::default());
    let port = "SIM:GBK";
    let mut rules = default_auto_replies();
    rules[0].match_pattern = "温度".into();
    manager.set_auto_reply_rules(rules).unwrap();
    manager
        .set_session_encoding(port, TextEncoding::Gb18030)
        .unwrap();
    manager.set_session_auto_reply(port, true).unwrap();
    let events = connect(&manager, port, 'R');
    until(
        &events,
        |e| matches!(e, SessionEvent::Packets { tx, .. } if *tx >= 4),
    );
    manager
        .with_log(port, |log| {
            let mut stream = RxAnalysisStream::new(41, TextEncoding::Gb18030);
            let mut packets = log.rows.iter().filter(|p| !p.tx);
            let first = packets.next().unwrap();
            assert_eq!(first.bytes, [0xCE]);
            stream.append(&first.bytes);
            assert_eq!(stream.text(), "");
            stream.append(&packets.next().unwrap().bytes);
            assert_eq!(stream.text(), "温");
            stream.append(&packets.next().unwrap().bytes);
            assert_eq!(stream.text(), "温度=25.6℃ 湿度=60%\r\n");
            assert!(log.rows.iter().any(|p| p.tx && p.bytes == b"OK\r\n"));
        })
        .unwrap();
    manager.remove_session(port).unwrap();
}

#[test]
fn noise_is_binary_and_long_line_flushes_before_the_next_normal_line() {
    let manager = SessionManager::with_simulator(Simulator::default());
    let noise = connect(&manager, "SIM:NOISE", 'R');
    let long = connect(&manager, "SIM:LONG", 'N');
    until(
        &noise,
        |e| matches!(e, SessionEvent::Packets { rx, .. } if *rx >= 46),
    );
    manager
        .with_log("SIM:NOISE", |log| {
            let bytes = log.received_bytes();
            assert!(bytes.starts_with(b"\0\xFF\xFE\x80"));
            assert!(std::str::from_utf8(&bytes).is_err());
            assert!(bytes.windows(7).any(|w| w == b"\x01\x03\x02\x00\x64\0\0"));
        })
        .unwrap();
    until(&long, |e| {
        matches!(e, SessionEvent::Packets { packets, .. }
        if packets.iter().any(|p| p.bytes == b"SHORT OK\r\n"))
    });
    manager
        .with_log("SIM:LONG", |log| {
            let mut expected = b"LONG #00000000 ".to_vec();
            expected.extend(std::iter::repeat_n(b'L', 65536));
            expected.extend_from_slice(b" END\r\nSHORT OK\r\n");
            assert!(log.received_bytes().starts_with(&expected));
            assert_eq!(log.rows.iter().next().unwrap().bytes.len(), 4096);
            assert_eq!(log.lost, 0);
        })
        .unwrap();
    manager.remove_session("SIM:NOISE").unwrap();
    manager.remove_session("SIM:LONG").unwrap();
}

#[test]
fn burst_wraps_history_with_contiguous_frames_and_zero_core_loss() {
    let manager = SessionManager::with_simulator(Simulator::default());
    let port = "SIM:BURST";
    let events = connect(&manager, port, 'N');
    until(
        &events,
        |e| matches!(e, SessionEvent::Packets { expired, .. } if *expired >= 256),
    );
    manager
        .with_log(port, |log| {
            assert_eq!(log.rows.len(), 4096);
            assert_eq!(log.lost, 0);
            assert_eq!(
                log.rx,
                (log.expired + 4096) * b"BURST #00000000  sample 0000\r\n".len() as u64
            );
            for (i, packet) in log.rows.iter().enumerate() {
                let seq = log.expired + i as u64;
                assert_eq!(
                    packet.bytes,
                    format!("BURST #{seq:08}  sample {:04}\r\n", seq % 1000).as_bytes()
                );
            }
            eprintln!(
                "BURST rx={} lost={} expired={} retained={}",
                log.rx,
                log.lost,
                log.expired,
                log.rows.len()
            );
        })
        .unwrap();
    manager.remove_session(port).unwrap();
}

#[test]
fn flaky_delays_ping_disconnects_fails_twice_and_recovers_in_same_session() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let port = "SIM:FLAKY";
    let (tx, _ports) = mpsc::channel();
    manager
        .start_port_monitor(Duration::from_millis(50), tx)
        .unwrap();
    let events = connect(&manager, port, 'N');
    let mut reasons = Vec::new();
    until(&events, |e| {
        if let SessionEvent::Reconnecting { message } = e {
            reasons.push(message.clone().unwrap());
        }
        matches!(e, SessionEvent::Opened { reconnected: true })
    });
    assert_eq!(reasons.len(), 3);
    assert!(reasons[0].contains("掉线"));
    assert!(reasons[1].contains("1/2"));
    assert!(reasons[2].contains("2/2"));
    assert!(bus.online(port));
    let sent = Instant::now();
    manager.send(port, b"PING\r\n".to_vec()).unwrap();
    until(&events, |e| {
        matches!(e, SessionEvent::Packets { packets, .. }
        if packets.iter().any(|p| !p.tx && p.bytes == b"PONG\r\n"))
    });
    assert!(sent.elapsed() >= Duration::from_millis(250));
    manager
        .with_log(port, |log| {
            let bytes = log.received_bytes();
            assert!(bytes.starts_with(b"FLAKY READY\r\nFLAKY DELAYED\r\nFLAKY RECOVERED\r\n"));
            assert!(bytes.ends_with(b"PONG\r\n"));
        })
        .unwrap();
    manager.stop_port_monitor();
    manager.remove_session(port).unwrap();
}

#[test]
fn capture_loopback_rx_then_replay_the_bin_exactly_across_multiple_reads() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let path = std::env::temp_dir().join(format!("serialidea-sim-{}.bin", std::process::id()));
    assert!(!path.exists());
    let events = connect(&manager, "SIM:LOOP", 'R');
    until(&events, |e| matches!(e, SessionEvent::Opened { .. }));
    manager.start_capture("SIM:LOOP", path.clone()).unwrap();
    until(&events, |e| {
        matches!(
            e,
            SessionEvent::CaptureState {
                active: true,
                error: None
            }
        )
    });
    let bytes: Vec<u8> = (0..=255).cycle().take(8203).collect();
    manager.send("SIM:LOOP", bytes.clone()).unwrap();
    until(&events, |e| {
        matches!(e, SessionEvent::Packets { rx: 8203, .. })
    });
    manager.stop_capture("SIM:LOOP").unwrap();
    until(&events, |e| {
        matches!(
            e,
            SessionEvent::CaptureState {
                active: false,
                error: None
            }
        )
    });
    manager.remove_session("SIM:LOOP").unwrap();
    let file = fs::read(&path).unwrap();
    fs::remove_file(path).unwrap();
    assert_eq!(file, bytes);

    bus.set_replay_bytes(file).unwrap();
    let events = connect(&manager, "SIM:REPLAY", 'R');
    until(&events, |e| {
        matches!(e, SessionEvent::Packets { rx: 8203, .. })
    });
    manager
        .with_log("SIM:REPLAY", |log| {
            assert!(log.rows.len() > 2);
            assert_eq!(log.received_bytes(), bytes);
            assert_eq!((log.lost, log.expired, log.tx), (0, 0, 0));
        })
        .unwrap();
    manager.remove_session("SIM:REPLAY").unwrap();
}
