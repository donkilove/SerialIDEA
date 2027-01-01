//! No enumerator, physical ports, persisted settings, or artificial mock links.
//! cargo --offline test --locked -p serialidea-core --test session_stress -- --ignored --nocapture --test-threads=1

use serialidea_core::{
    link::{Config, LineStates},
    session::{SessionBatch, SessionEvent, SessionManager},
    simulator::Simulator,
};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

const PORT: &str = "SIM:LOOP";

struct Cycle {
    id: &'static str,
    generation: u64,
    events: Receiver<SessionBatch>,
}

impl Cycle {
    fn wait(&self, stage: &str, mut seen: impl FnMut(&SessionEvent) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let batch = self
                .events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|err| panic!("round {} {stage}: {err}", self.generation));
            assert_eq!(batch.session_id, self.id);
            assert_eq!(batch.generation, self.generation);
            for event in &batch.events {
                if let SessionEvent::Error { message } = event {
                    panic!("round {} {stage}: {message}", self.generation);
                }
                if seen(event) {
                    return;
                }
            }
            assert!(
                Instant::now() < deadline,
                "round {} {stage}",
                self.generation
            );
        }
    }
}

fn exercise(rounds: u64) {
    let started = Instant::now();
    let bus = Simulator::default();
    let manager = SessionManager::with_simulator(bus.clone());
    let mut lost = 0;
    let mut expired = 0;
    for generation in 1..=rounds {
        let id = if generation % 2 == 0 { "a" } else { "b" };
        let (sink, events) = mpsc::channel();
        let cycle = Cycle {
            id,
            generation,
            events,
        };
        manager
            .connect(
                id.into(),
                generation,
                Config {
                    port: PORT.into(),
                    baud: 115200,
                    bits: 8,
                    stop: 1,
                    parity: 'N',
                    flow: 'N',
                    frame_mode: 'N',
                    frame_timeout_ms: 20,
                },
                false,
                true,
                sink,
            )
            .unwrap();
        cycle.wait("open", |event| {
            matches!(event, SessionEvent::Opened { reconnected: false })
        });
        manager.start_auto_send(id, b"T\n".to_vec(), 4).unwrap();
        cycle.wait("timed loopback", |event| {
            matches!(event, SessionEvent::Packets { packets, .. }
                if packets.iter().any(|p| !p.tx && p.bytes == b"T\n"))
        });

        bus.set_online(PORT, false).unwrap();
        let (mut stopped, mut idle, mut lines_reset) = (false, false, false);
        cycle.wait("unplug", |event| {
            match event {
                SessionEvent::AutoSendState { active: false, .. } => stopped = true,
                SessionEvent::Rates {
                    rx_rate: 0,
                    tx_rate: 0,
                } => idle = true,
                SessionEvent::Lines { lines } => lines_reset = *lines == LineStates::default(),
                SessionEvent::Reconnecting { .. } => return true,
                _ => {}
            }
            false
        });
        assert!(
            stopped && idle && lines_reset,
            "round {generation} missed shutdown events"
        );
        assert!(manager.send(id, vec![1]).is_err());
        assert!(manager.start_auto_send(id, vec![1], 1).is_err());
        assert!(manager.set_line(id, true, true).is_err());
        let (rx, tx) = manager.with_log(id, |log| (log.rx, log.tx)).unwrap();
        assert!(rx >= 2 && tx >= 2);

        // Drive the same reconnect path as the port monitor, without a polling sleep.
        // There is no second connect() call in this cycle.
        bus.set_online(PORT, true).unwrap();
        manager.refresh_ports_now();
        cycle.wait("automatic reopen", |event| {
            matches!(event, SessionEvent::Opened { reconnected: true })
        });
        let marker = format!("R{generation}\n").into_bytes();
        manager.send(id, marker.clone()).unwrap();
        cycle.wait("manual loopback", |event| {
            assert!(!matches!(
                event,
                SessionEvent::AutoSendState { active: true, .. }
            ));
            matches!(event, SessionEvent::Packets { packets, .. }
                if packets.iter().any(|p| !p.tx && p.bytes == marker))
        });
        manager
            .with_log(id, |log| {
                assert_eq!(
                    log.tx,
                    tx + marker.len() as u64,
                    "timer restarted in round {generation}"
                );
                assert_eq!(
                    log.rx,
                    rx + marker.len() as u64,
                    "history changed in round {generation}"
                );
                assert!(log.rows.iter().any(|p| !p.tx && p.bytes == b"T\n"));
                lost += log.lost;
                expired += log.expired;
            })
            .unwrap();

        // remove_session joins the I/O, pump and timer workers. Their sink clones
        // and the exclusive device must already be gone on return.
        manager.remove_session(id).unwrap();
        while cycle.events.try_recv().is_ok() {}
        assert!(
            matches!(cycle.events.try_recv(), Err(TryRecvError::Disconnected)),
            "round {generation} leaked a worker or retained the sink"
        );
        assert!(
            bus.inject(PORT, b"closed").is_err(),
            "round {generation} leaked the port"
        );
        if generation % 100 == 0 {
            println!(
                "{generation}/{rounds} cycles, elapsed {:.2?}",
                started.elapsed()
            );
        }
    }
    println!(
        "cycles={rounds}, opens={}, automatic_reconnects={rounds}, core_lost_bytes={lost}, expired_frames={expired}, elapsed={:.2?}",
        rounds * 2,
        started.elapsed()
    );
    assert_eq!((lost, expired), (0, 0));
}

#[test]
fn repeated_reconnect_smoke() {
    exercise(3);
}

#[test]
#[ignore = "1000 complete simulated unplug/reconnect/release cycles"]
fn simulated_unplug_reconnect_1000() {
    exercise(1000);
}
