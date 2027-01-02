//! Regression cases for stale events and discontinuous raw serial streams.
use super::*;
use serialidea_core::plotter::PlotProtocol;

#[test]
fn oversized_channel_warning_survives_replay_and_clears_without_affecting_log_bytes() {
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    dispatch(&mut rt, Action::Protocol(PlotProtocol::Text));
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, Tab::connected);
    let payload = format!("{}: 1,2\n", "A".repeat(300));
    let t = rt.state.model.tab_mut();
    t.cfg.ending = 0;
    t.input.replace_text(&payload);
    dispatch(&mut rt, Action::Send);
    wait_for(&mut rt, |t| {
        t.trace.limited && t.counter.rx == payload.len() as u64
    });
    assert!(rt.find("plot-limit").is_some());
    dispatch(&mut rt, Action::SetPlot(false));
    dispatch(&mut rt, Action::SetPlot(true));
    assert!(rt.find("plot-limit").is_some());
    dispatch(&mut rt, Action::ClearPlot);
    assert!(rt.find("plot-limit").is_none());
    let t = rt.state.model.tab();
    assert_eq!(
        t.packets.iter().find(|p| !p.tx).unwrap().bytes,
        payload.as_bytes()
    );
}

#[test]
fn background_reconnect_is_announced_without_changing_the_active_tab_or_draft() {
    let mut rt = app();
    dispatch(&mut rt, Action::New);
    rt.state.model.tab_mut().input.replace_text("draft");
    assert!(rt.find("reconnected").is_none());
    let announce = |rt: &mut Runtime<Workbench>| {
        rt.update(|s, _| {
            let tab = &mut s.model.tabs[0];
            tab.status = Status::Waiting;
            tab.generation = 12;
            let batch = SessionBatch {
                session_id: tab.id.clone(),
                generation: 12,
                clear_epoch: 1,
                events: vec![SessionEvent::Opened { reconnected: true }],
            };
            assert!(events::apply(&mut s.model, batch));
        });
        tick(rt);
        assert_eq!(rt.state.model.active, 1);
        assert!(rt.find("reconnected").is_some());
        assert_eq!(rt.state.model.tab().input.text, "draft");
    };
    announce(&mut rt);
    for _ in 0..30 {
        rt.frame(0.1);
    }
    assert!(rt.find("reconnected").is_none());
    announce(&mut rt);
    dispatch(&mut rt, Action::Close(0));
    assert!(rt.find("reconnected").is_none());
}

#[test]
fn choosing_a_device_preserves_exportable_history_until_a_successful_open() {
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, Tab::connected);
    dispatch(&mut rt, Action::AutoReply);
    rt.state.model.tab_mut().input.replace_text("probe=42");
    dispatch(&mut rt, Action::Send);
    wait_for(&mut rt, |t| {
        t.counter.rx > 0 && !t.trace.series.samples.is_empty()
    });
    dispatch(&mut rt, Action::Connect);
    let previous = rt.state.model.tab().counter.rx;
    let packets = rt.state.model.tab().packets.len();
    let epoch = rt.state.model.tab().epoch;
    dispatch(&mut rt, Action::Choose("SIM:FAST".into()));
    let retained = rt.state.model.tab();
    assert!(!retained.auto_reply);
    assert_eq!(retained.counter.rx, previous);
    assert_eq!(retained.log_port, "SIM:LOOP");
    assert!(rt.find("history-port").is_some());
    assert_eq!(retained.packets.len(), packets);
    assert!(retained.copy_log().contains("probe=42"));
    assert_eq!(retained.trace.series.samples.len(), 1);
    dispatch(&mut rt, Action::Plug);
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, |t| {
        t.status == Status::Closed && !t.error.is_empty()
    });
    assert_eq!(rt.state.model.tab().counter.rx, previous);
    let dir = std::env::temp_dir().join(format!("serialidea-retained-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("retained.bin");
    let tab = rt.state.model.tab();
    let request = Action::File(
        serialidea_ui::FileTask::Binary,
        tab.id.clone(),
        tab.generation,
        path.clone(),
    );
    dispatch(&mut rt, request);
    wait_for(&mut rt, |_| path.exists());
    assert_eq!(std::fs::read(&path).unwrap(), b"probe=42\r\n");
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    dispatch(&mut rt, Action::Choose("SIM:AT".into()));
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, Tab::connected);
    let current = rt.state.model.tab();
    assert!(current.epoch > epoch);
    assert_eq!(current.log_port, "SIM:AT");
    assert!(rt.find("history-port").is_none());
    assert!(!current.copy_log().contains("probe=42"));
    assert!(current.trace.series.samples.is_empty());
    assert_eq!(current.counter.tx, 0);
}

#[test]
fn leaving_simulation_restores_hardware_settings_without_carrying_a_send_draft() {
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, Tab::connected);
    rt.state.model.tab_mut().input.replace_text("test-only");
    dispatch(&mut rt, Action::Send);
    wait_for(&mut rt, |t| t.counter.rx > 0);
    dispatch(&mut rt, Action::Connect);
    let rx = rt.state.model.tab().counter.rx;
    // Inject only a picker row. No physical port is opened or enumerated.
    rt.state.model.ports.push(serialidea_core::link::PortInfo {
        name: "COM507".into(),
        description: "fixture".into(),
    });
    rt.state.dispatch(Action::Choose("COM507".into()));
    let t = rt.state.model.tab();
    assert_eq!(t.cfg.port, "COM507");
    assert_eq!(t.status, Status::Closed);
    assert_eq!(t.counter.rx, rx);
    assert_eq!(t.log_port, "SIM:LOOP");
    assert!(t.input.text.is_empty() && t.history.is_empty());
}

#[test]
fn queued_hits_never_restore_deleted_rule_counters() {
    let mut bench = driver::workbench(true);
    let sender = events::Sender::default();
    let t = bench.model.tab_mut();
    t.generation = 8;
    t.status = Status::Open;
    let hits = [("ar-at-ok".to_string(), 4), ("ar-modbus-03".to_string(), 7)];
    t.hits = hits.clone().into();
    sender
        .push(SessionBatch {
            session_id: t.id.clone(),
            generation: t.generation,
            clear_epoch: t.epoch,
            events: vec![SessionEvent::AutoReplyHits {
                hit_epoch: t.hit_epoch,
                hits: hits.into(),
            }],
        })
        .unwrap();
    let at = bench
        .model
        .rules
        .iter()
        .position(|r| r.id == "ar-at-ok")
        .unwrap();
    bench.dispatch(Action::DeleteRule(at));
    assert!(bench.model.note.is_empty());
    assert_eq!(bench.model.tab().hits.len(), 1);
    sender.drain(&mut bench.model);
    assert_eq!(bench.model.tab().hits, [("ar-modbus-03".into(), 7)].into());
}

#[test]
fn old_hits_do_not_reappear_after_reset_before_the_next_ui_poll() {
    let mut bench = driver::workbench(true);
    bench.dispatch(Action::AutoReply);
    let sender = events::Sender::default();
    let t = bench.model.tab_mut();
    t.generation = 9;
    t.status = Status::Open;
    let pending = SessionBatch {
        session_id: t.id.clone(),
        generation: t.generation,
        clear_epoch: t.epoch,
        events: vec![SessionEvent::AutoReplyHits {
            hit_epoch: 0,
            hits: [("ar-at-ok".to_string(), 1)].into(),
        }],
    };
    sender.push(pending.clone()).unwrap();
    bench.dispatch(Action::ResetHits);
    assert!(bench.model.note.is_empty());
    sender.drain(&mut bench.model);
    assert!(bench.model.tab().hits.is_empty());
    let mut fresh = pending.clone();
    fresh.events = vec![SessionEvent::AutoReplyHits {
        hit_epoch: 1,
        hits: [("ar-at-ok".to_string(), 2)].into(),
    }];
    sender.push(fresh).unwrap();
    sender.push(pending).unwrap();
    sender.drain(&mut bench.model);
    assert_eq!(bench.model.tab().hits["ar-at-ok"], 2);
}

#[test]
fn live_and_rebuilt_plot_do_not_concatenate_partial_samples_across_reconnect() {
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    dispatch(&mut rt, Action::Protocol(PlotProtocol::Text));
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, Tab::connected);
    let send_raw = |rt: &mut Runtime<Workbench>, payload: &str| {
        let t = rt.state.model.tab_mut();
        let expected = t.counter.rx + payload.len() as u64;
        t.cfg.ending = 0;
        t.input.replace_text(payload);
        dispatch(rt, Action::Send);
        wait_for(rt, |t| t.counter.rx == expected);
    };
    send_raw(&mut rt, "temp=1\ntemp=9");
    dispatch(&mut rt, Action::Plug);
    wait_for(&mut rt, |t| t.status == Status::Waiting);
    dispatch(&mut rt, Action::Restore("SIM:LOOP"));
    wait_for(&mut rt, |t| t.connected() && t.reconnect_count == 1);
    send_raw(&mut rt, "8\ntemp=2\n");
    let live = rt.state.model.tab().trace.series.clone();
    dispatch(&mut rt, Action::SetPlot(false));
    dispatch(&mut rt, Action::SetPlot(true));
    let rebuilt = &rt.state.model.tab().trace.series;
    for state in [&live, rebuilt] {
        let ix = state.channels.iter().position(|c| c == "temp").unwrap();
        let values = state
            .samples
            .iter()
            .filter_map(|s| s.values.get(ix).copied().flatten())
            .collect::<Vec<_>>();
        assert_eq!(values, [1., 2.], "{state:?}");
        // The isolated number 8 is a valid CH1 sample on the new stream.
        // A single sequence gap must separate it from the old temp point.
        assert_eq!(
            state.samples.iter().map(|s| s.seq).collect::<Vec<_>>(),
            [1, 3, 4]
        );
    }
}

#[test]
fn plotter_protocol_and_composer_interval_popovers_update_state() {
    let mut rt = app();
    dispatch(&mut rt, Action::SetPlot(true));
    tick(&mut rt);

    // Plotter protocol dropdown switches protocol directly.
    click(&mut rt, "protocol");
    assert!(rt.find("plot-protocol-menu").is_some());
    click(&mut rt, "protocol-justfloat");
    assert!(rt.find("plot-protocol-menu").is_none());
    assert_eq!(rt.state.model.tab().trace.protocol, PlotProtocol::JustFloat);

    // Composer interval preset dropdown fills the interval input.
    click(&mut rt, "interval-presets");
    assert!(rt.find("interval-menu").is_some());
    click(&mut rt, "interval-100");
    assert!(rt.find("interval-menu").is_none());
    assert_eq!(rt.state.model.tab().interval.text, "100");
}

#[test]
fn background_tab_data_events_and_noop_active_rates_do_not_request_redraw() {
    let mut rt = app();
    dispatch(&mut rt, Action::New);
    // Tab 0 is now in the background; tab 1 is active.
    rt.update(|s, _| {
        s.model.tabs[0].status = Status::Open;
        s.model.tabs[0].generation = 1;
        s.model.tabs[1].status = Status::Open;
        s.model.tabs[1].generation = 2;

        // Background tab receives packets and rate updates: data is applied, but dirty == false.
        let bg_packets = SessionBatch {
            session_id: s.model.tabs[0].id.clone(),
            generation: 1,
            clear_epoch: 0,
            events: vec![
                SessionEvent::Packets {
                    packets: vec![serialidea_core::codec::Packet {
                        id: 1,
                        time: "10:00:00.000".into(),
                        tx: false,
                        bytes: b"BG".to_vec(),
                    }],
                    rx: 2,
                    tx: 0,
                    lost: 0,
                    expired: 0,
                    analysis_packets: vec![],
                },
                SessionEvent::Rates {
                    rx_rate: 128,
                    tx_rate: 0,
                },
            ],
        };
        assert!(!events::apply(&mut s.model, bg_packets));
        assert_eq!(s.model.tabs[0].packets.len(), 1);
        assert_eq!(s.model.tabs[0].counter.rx_rate, 128);

        // Background tab status change (Closed) IS visible in the tab strip -> dirty == true.
        let bg_closed = SessionBatch {
            session_id: s.model.tabs[0].id.clone(),
            generation: 1,
            clear_epoch: 0,
            events: vec![SessionEvent::Closed],
        };
        assert!(events::apply(&mut s.model, bg_closed));
        assert_eq!(s.model.tabs[0].status, Status::Closed);

        // Active tab receiving an unchanged 0 B/s rate tick -> dirty == false.
        let noop_rate = SessionBatch {
            session_id: s.model.tabs[1].id.clone(),
            generation: 2,
            clear_epoch: 0,
            events: vec![SessionEvent::Rates {
                rx_rate: 0,
                tx_rate: 0,
            }],
        };
        assert!(!events::apply(&mut s.model, noop_rate));
    });
}
