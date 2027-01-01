//! Regression cases for stale events and discontinuous raw serial streams.
use super::*;
use serialidea_core::plotter::PlotProtocol;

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
    }
}
