//! Catch a genuine panic inside Rune's window boundary and interact with
//! the fallback. No native drivers, panic logs, or system clipboard required.
use super::*;

#[test]
fn rendering_failure_stops_serial_workers_and_can_return_to_the_retained_log() {
    fn failing_view(s: &Workbench, cx: &mut rune::Cx<Workbench>) -> rune::El {
        assert_ne!(s.model.note, "test-trigger", "private fixture bytes");
        serialidea_ui::view(s, cx)
    }
    let mut config = spec();
    config.view = failing_view;
    let mut rt = recoverable(config.with_state(driver::workbench(true))).headless_runtime(
        (1000., 680.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    tick(&mut rt);
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, |t| t.counter.rx > 0);
    dispatch(&mut rt, Action::New);
    dispatch(&mut rt, Action::Choose("SIM:LOOP".into()));
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, Tab::connected);
    rt.state.model.tab_mut().input.replace_text("outgoing");
    dispatch(&mut rt, Action::AutoReply);
    dispatch(&mut rt, Action::AutoSend);
    wait_for(&mut rt, |t| t.auto_send && t.counter.rx > 0);
    rt.update(|s, _| s.model.note = "test-trigger".into());
    for _ in 0..3 {
        tick(&mut rt);
    }
    assert!(rt.panic_report().is_some());
    assert!(rt.find("recover-workbench").is_some());
    assert!(rt.find("copy-diagnostic").is_some());
    assert!(rt.find("close-fallback").is_some());
    click(&mut rt, "copy-diagnostic");
    let diagnostic = rt.take_copy_request().expect("diagnostic");
    assert!(diagnostic.starts_with("SerialIDEA "));
    for secret in [
        "private fixture bytes",
        "test-trigger",
        "outgoing",
        "/",
        "\\",
    ] {
        assert!(!diagnostic.contains(secret));
    }
    dispatch(&mut rt, Action::Connect);
    for tab in &rt.state.model.tabs {
        assert_eq!(tab.status, Status::Closed);
        assert_eq!(tab.generation, 0);
        assert!(!tab.running && !tab.auto_send && !tab.auto_reply);
        assert!(!tab.packets.is_empty());
    }
    let count = rt.state.model.tab().counter.tx;
    click(&mut rt, "recover-workbench");
    tick(&mut rt);
    assert!(rt.find("recover-workbench").is_none());
    assert!(rt.find("title-connect").is_some());
    let tab = rt.state.model.tab();
    assert_eq!(tab.input.text, "outgoing");
    assert_eq!(tab.counter.tx, count);
    assert!(tab.copy_log().contains("outgoing"));
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, Tab::connected);
    assert_eq!(rt.state.model.tab().counter.tx, 0);
}

#[test]
fn missing_tabs_allow_exit_without_resuming_or_saving_invalid_state() {
    let mut rt = recoverable(spec().with_state(driver::workbench(true))).headless_runtime(
        (960., 620.),
        Env {
            system_dark: false,
            scale: 1.,
        },
    );
    tick(&mut rt);
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, Tab::connected);
    rt.update(|s, _| s.model.tabs.clear());
    for _ in 0..3 {
        tick(&mut rt);
    }
    assert!(rt.panic_report().is_some());
    assert!(rt.find("recover-workbench").is_none());
    assert!(rt.find("close-fallback").is_some());
    rt.state.dispatch(Action::Save);
    assert!(rt.state.model.tabs.is_empty());
    click(&mut rt, "close-fallback");
}
