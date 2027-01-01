//! Acceptance checklist §§2, 5 and 9. All devices and settings are isolated.
use serialidea_core::{
    link::Config,
    session::{SessionBatch, SessionEvent as Event, SessionManager},
    settings::default_sequences,
    simulator::Simulator,
};
use std::{
    fs,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

const LOOP: &str = "SIM:LOOP";
const TIMEOUT: Duration = Duration::from_secs(5);

struct Fixture(std::path::PathBuf);

impl Fixture {
    fn new() -> Self {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("serialidea-session-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir.join("data.bin"))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir(self.0.parent().unwrap());
    }
}

struct Tab {
    id: &'static str,
    events: Receiver<SessionBatch>,
}

impl Tab {
    fn connect(manager: &SessionManager, id: &'static str, port: &str, flow: char) -> Self {
        let (sink, events) = mpsc::channel();
        // Reuse the generation deliberately. Routing must also include the tab.
        manager
            .connect(
                id.into(),
                7,
                Config {
                    port: port.into(),
                    baud: 115200,
                    bits: 8,
                    stop: 1,
                    parity: 'N',
                    flow,
                    frame_mode: 'N',
                    frame_timeout_ms: 20,
                },
                false,
                true,
                sink,
            )
            .unwrap();
        Self { id, events }
    }

    fn until(&self, mut done: impl FnMut(&Event) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline {
            let batch = self
                .events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|err| panic!("{}: {err}", self.id));
            assert_eq!(batch.session_id, self.id);
            assert_eq!(batch.generation, 7);
            for event in &batch.events {
                if done(event) {
                    return;
                }
                assert!(
                    !matches!(event, Event::Error { .. } | Event::Closed),
                    "{}: unexpected {event:?}",
                    self.id
                );
            }
        }
        panic!("{}: timeout", self.id);
    }

    fn opened(&self, expected: bool) {
        self.until(|e| matches!(e, Event::Opened { reconnected } if *reconnected == expected));
    }

    fn released(&self) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match self
                .events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => panic!("{} retained a sender", self.id),
                Ok(_) => assert!(Instant::now() < deadline),
            }
        }
    }
}

#[test]
fn first_open_busy_is_terminal_but_retry_busy_preserves_the_original_session() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let owner = Tab::connect(&manager, "owner", LOOP, 'N');
    owner.opened(false);
    let blocked = Tab::connect(&manager, "blocked", LOOP, 'N');
    blocked.until(|e| matches!(e, Event::Error { message } if message.contains("其他会话")));
    assert!(manager.start_auto_send("blocked", vec![1], 1).is_err());
    manager.send("owner", b"before\n".to_vec()).unwrap();
    owner.until(|e| matches!(e, Event::Packets { rx: 7, .. }));

    // Even a rapid out/in invalidates the original exclusive handle.
    bus.set_online(LOOP, false).unwrap();
    bus.set_online(LOOP, true).unwrap();
    owner.until(|e| matches!(e, Event::Reconnecting { .. }));
    let other = Tab::connect(&manager, "other", LOOP, 'N');
    other.opened(false);
    manager.refresh_ports_now();
    owner
        .until(|e| matches!(e, Event::Reconnecting { message: Some(s) } if s.contains("其他会话")));
    manager.send("other", b"other\n".to_vec()).unwrap();
    other.until(|e| matches!(e, Event::Packets { rx: 6, .. }));
    manager.remove_session("other").unwrap();
    other.released();

    manager.refresh_ports_now();
    owner.opened(true);
    manager.send("owner", b"after\n".to_vec()).unwrap();
    owner.until(|e| matches!(e, Event::Packets { rx: 13, tx: 13, .. }));
    manager
        .with_log("owner", |log| {
            assert_eq!(log.received_bytes(), b"before\nafter\n")
        })
        .unwrap();
    assert!(blocked.events.try_recv().is_err());
    manager
        .with_log("blocked", |log| assert!(log.rows.is_empty()))
        .unwrap();
    manager.remove_session("owner").unwrap();
    owner.released();
}

#[test]
fn concurrent_refreshes_claim_one_reconnect_and_leave_the_other_tab_live() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let a = Tab::connect(&manager, "a", LOOP, 'N');
    let b = Tab::connect(&manager, "b", "SIM:AT", 'N');
    a.opened(false);
    b.opened(false);
    bus.set_online(LOOP, false).unwrap();
    a.until(|e| matches!(e, Event::Reconnecting { .. }));
    manager.send("b", b"PING\n".to_vec()).unwrap();
    bus.set_online(LOOP, true).unwrap();

    let start = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                start.wait();
                manager.refresh_ports_now();
            });
        }
    });
    a.opened(true);
    manager.send("a", b"only once\n".to_vec()).unwrap();
    a.until(|e| {
        assert!(!matches!(
            e,
            Event::Opened { .. } | Event::Reconnecting { .. }
        ));
        matches!(e, Event::Packets { rx: 10, tx: 10, .. })
    });
    b.until(|e| {
        assert!(!matches!(e, Event::Opened { .. } | Event::Reconnecting { .. }));
        matches!(e, Event::Packets { packets, .. } if packets.iter().any(|p| !p.tx && p.bytes == b"PONG\r\n"))
    });
    for tab in [a, b] {
        manager.remove_session(tab.id).unwrap();
        tab.released();
    }
}

#[test]
fn cancelling_by_button_toggle_or_tab_close_never_reopens_the_port() {
    for action in ["disconnect", "toggle", "remove"] {
        let bus = Simulator::default();
        let manager = SessionManager::with_simulator(bus.clone());
        let tab = Tab::connect(&manager, "a", LOOP, 'N');
        tab.opened(false);
        bus.set_online(LOOP, false).unwrap();
        tab.until(|e| matches!(e, Event::Reconnecting { .. }));
        match action {
            "disconnect" => manager.disconnect("a").unwrap(),
            "toggle" => {
                manager.set_session_auto_reconnect("a", false).unwrap();
                tab.until(|e| matches!(e, Event::Closed));
                manager.set_session_auto_reconnect("a", true).unwrap();
            }
            _ => manager.remove_session("a").unwrap(),
        }
        tab.released();
        bus.set_online(LOOP, true).unwrap();
        manager.refresh_ports_now();
        assert!(bus.inject(LOOP, b"no owner").is_err());
        let other = Tab::connect(&manager, "b", LOOP, 'N');
        other.opened(false);
        manager.remove_session("b").unwrap();
    }
}

#[test]
fn disabling_reconnect_while_live_stops_on_loss_and_allows_a_fresh_manual_open() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let old = Tab::connect(&manager, "same", LOOP, 'N');
    old.opened(false);
    manager.set_session_auto_reconnect("same", false).unwrap();
    manager
        .start_auto_send("same", b"old\n".to_vec(), 10)
        .unwrap();
    old.until(|e| matches!(e, Event::Packets { rx, .. } if *rx > 0));
    bus.set_online(LOOP, false).unwrap();
    let mut stopped = false;
    old.until(|e| {
        stopped |= matches!(e, Event::AutoSendState { active: false, .. });
        assert!(!matches!(e, Event::Reconnecting { .. }));
        matches!(e, Event::Error { message } if message.contains("拔出"))
    });
    assert!(stopped);
    assert!(manager.send("same", vec![1]).is_err());

    // Enabling retries later must not resurrect an already closed connection.
    manager.set_session_auto_reconnect("same", true).unwrap();
    bus.set_online(LOOP, true).unwrap();
    manager.refresh_ports_now();
    assert!(bus.inject(LOOP, b"no owner").is_err());
    let new = Tab::connect(&manager, "same", LOOP, 'N');
    old.released();
    new.opened(false);
    manager.send("same", b"fresh\n".to_vec()).unwrap();
    new.until(|e| matches!(e, Event::Packets { rx: 6, tx: 6, .. }));
    manager.remove_session("same").unwrap();
    new.released();
}

#[test]
fn line_controls_are_per_tab_and_hardware_flow_owns_rts() {
    let manager = SessionManager::with_simulator(Simulator::default());
    let a = Tab::connect(&manager, "a", LOOP, 'N');
    let b = Tab::connect(&manager, "b", "SIM:AT", 'H');
    a.opened(false);
    b.opened(false);
    a.until(|e| {
        matches!(e, Event::Lines { lines } if lines.cts == Some(false)
        && lines.dsr == Some(false) && lines.ri == Some(false) && lines.cd == Some(true))
    });
    b.until(|e| matches!(e, Event::Lines { lines } if lines.cts == Some(true) && lines.dsr == Some(false)));
    manager.set_line("a", true, true).unwrap();
    manager.set_line("a", false, true).unwrap();
    a.until(|e| matches!(e, Event::Lines { lines } if lines.cts == Some(true) && lines.dsr == Some(true)));
    assert!(
        manager
            .set_line("b", false, false)
            .unwrap_err()
            .contains("硬件流控")
    );
    manager.set_line("b", true, true).unwrap();
    b.until(|e| matches!(e, Event::Lines { lines } if lines.cts == Some(true) && lines.dsr == Some(true)));
    manager.set_line("a", true, false).unwrap();
    manager.set_line("a", false, false).unwrap();
    a.until(|e| matches!(e, Event::Lines { lines } if lines.cts == Some(false) && lines.dsr == Some(false)));
    manager.disconnect("a").unwrap();
    assert!(manager.set_line("a", true, true).is_err());
    manager.send("b", b"PING\n".to_vec()).unwrap();
    b.until(|e| matches!(e, Event::Packets { packets, .. } if packets.iter().any(|p| !p.tx && p.bytes == b"PONG\r\n")));
    manager.remove_session("b").unwrap();
}

#[test]
fn unplug_stops_capture_sequence_and_timer_before_automatic_reopen() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let tab = Tab::connect(&manager, "a", LOOP, 'N');
    tab.opened(false);
    let fixture = Fixture::new();
    let path = fixture.0.clone();
    manager.start_capture("a", path.clone()).unwrap();
    tab.until(|e| matches!(e, Event::CaptureState { active: true, .. }));
    manager.start_auto_send("a", vec![1], 3_600_000).unwrap();
    tab.until(|e| matches!(e, Event::AutoSendState { active: true, .. }));
    let mut sequence = default_sequences().remove(0);
    sequence.steps.truncate(1);
    sequence.steps[0].payload = "CHECK".into();
    sequence.steps[0].expect_pattern = "NEVER".into();
    sequence.steps[0].timeout_ms = 60_000;
    manager.start_sequence("a", sequence).unwrap();
    let (mut timer_stopped, mut received) = (false, false);
    tab.until(|e| {
        timer_stopped |= matches!(e, Event::AutoSendState { active: false, .. });
        received |= matches!(e, Event::Packets { rx, .. } if *rx > 0);
        timer_stopped && received
    });
    assert!(manager.start_auto_send("a", vec![1], 1).is_err());

    // A second start must not truncate the capture that is still active.
    manager.start_capture("a", path.clone()).unwrap();
    tab.until(|e| {
        matches!(
            e,
            Event::CaptureState {
                active: true,
                error: Some(_)
            }
        )
    });
    bus.set_online(LOOP, false).unwrap();
    let (mut sequence_stopped, mut capture_stopped) = (false, false);
    tab.until(|e| {
        sequence_stopped |= matches!(e, Event::SequenceStatus { running: false, .. });
        capture_stopped |= matches!(
            e,
            Event::CaptureState {
                active: false,
                error: None
            }
        );
        matches!(e, Event::Reconnecting { .. })
    });
    assert!(sequence_stopped && capture_stopped);
    let captured = fs::read(&path).unwrap();
    assert!(captured.starts_with(b"CHECK"));
    bus.set_online(LOOP, true).unwrap();
    manager.refresh_ports_now();
    tab.opened(true);
    manager.send("a", b"new\n".to_vec()).unwrap();
    tab.until(|e| matches!(e, Event::Packets { packets, .. } if packets.iter().any(|p| !p.tx && p.bytes == b"new\n")));
    assert_eq!(fs::read(&path).unwrap(), captured);
    manager.remove_session("a").unwrap();
    tab.released();
}

#[test]
fn a_file_open_failure_stops_the_timer_and_releases_the_transfer_slot() {
    let fixture = Fixture::new();
    let manager = SessionManager::with_simulator(Simulator::default());
    let tab = Tab::connect(&manager, "file", LOOP, 'N');
    tab.opened(false);
    manager.start_auto_send("file", vec![1], 3_600_000).unwrap();
    tab.until(|e| matches!(e, Event::AutoSendState { active: true, .. }));
    manager.send_file("file", fixture.0.clone()).unwrap();
    let (mut failed, mut stopped) = (false, false);
    tab.until(|e| {
        failed |= matches!(e, Event::FileFinished { cancelled: false, error: Some(s) } if s.contains("无法读取文件"));
        stopped |= matches!(e, Event::AutoSendState { active: false, .. });
        failed && stopped
    });
    fs::write(&fixture.0, b"retry\n").unwrap();
    manager.send_file("file", fixture.0.clone()).unwrap();
    let (mut finished, mut echoed) = (false, false);
    tab.until(|e| {
        finished |= matches!(
            e,
            Event::FileFinished {
                cancelled: false,
                error: None
            }
        );
        echoed |= matches!(e, Event::Packets { rx: 6, tx: 6, .. });
        finished && echoed
    });
    manager.remove_session("file").unwrap();
    tab.released();
}

#[test]
fn dropping_the_last_manager_releases_monitor_timer_and_port() {
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let (tx, ports) = mpsc::channel();
    manager
        .start_port_monitor(Duration::from_secs(60), tx)
        .unwrap();
    ports.recv_timeout(TIMEOUT).unwrap();
    let tab = Tab::connect(&manager, "live", LOOP, 'N');
    tab.opened(false);
    manager
        .start_auto_send("live", b"T\n".to_vec(), 3_600_000)
        .unwrap();
    tab.until(|e| matches!(e, Event::AutoSendState { active: true, .. }));
    drop(manager);
    assert_eq!(
        ports.recv_timeout(TIMEOUT),
        Err(RecvTimeoutError::Disconnected)
    );
    tab.released();
    assert!(bus.inject(LOOP, b"closed").is_err());
}

#[test]
fn close_during_open_allows_immediate_reuse_by_another_tab() {
    let manager = SessionManager::with_simulator(Simulator::default());
    for _ in 0..5 {
        let old = Tab::connect(&manager, "old", LOOP, 'N');
        manager.remove_session("old").unwrap();
        old.released();
        let new = Tab::connect(&manager, "new", LOOP, 'N');
        new.opened(false);
        manager.send("new", b"ok\n".to_vec()).unwrap();
        new.until(|e| matches!(e, Event::Packets { rx: 3, tx: 3, .. }));
        manager.disconnect("new").unwrap();
        new.released();
    }
}
