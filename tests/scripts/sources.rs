//! Verify integration of the fault and replay sources with the Rune controller.
use super::*;
use std::fs;

fn start_with(mut args: Vec<String>) -> Runtime<Workbench> {
    let state = initial_state(&mut args);
    assert!(state.model.isolated);
    assert!(args.is_empty(), "unconsumed arguments {args:?}");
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
    rt
}

#[test]
fn modbus_demo_has_a_valid_query_and_no_extra_line_ending() {
    let mut rt = start_with(vec!["--simulate=modbus".into()]);
    wait_for(&mut rt, Tab::connected);
    let request = [1, 3, 0, 0, 0, 10, 0xc5, 0xcd];
    assert_eq!(rt.state.model.tab().encode().unwrap(), request);
    click(&mut rt, "send");
    wait_for(&mut rt, |t| t.counter.rx == 25);
    let t = rt.state.model.tab();
    assert_eq!(t.counter.tx, 8);
    let reply = t
        .packets
        .iter()
        .filter(|p| !p.tx)
        .flat_map(|p| p.bytes.iter().copied())
        .collect::<Vec<_>>();
    assert_eq!(&reply[..5], &[1, 3, 20, 0, 100]);
    assert_eq!(&reply[23..], &[0x63, 0xd1]);
    assert_eq!(t.counter.lost, 0);
}

#[test]
fn chinese_demo_reassembles_split_gbk_and_does_not_leak_encoding() {
    let mut rt = start_with(vec!["--simulate=SIM:GBK".into()]);
    wait_for(&mut rt, |t| t.counter.rx > 0);
    let t = rt.state.model.tab();
    assert_eq!(t.cfg.text_encoding, "gb18030");
    assert!(t.copy_log().contains("温度=25.6℃ 湿度=60%"));
    dispatch(&mut rt, Action::Connect);
    dispatch(&mut rt, Action::Choose("SIM:BURST".into()));
    assert_eq!(rt.state.model.tab().cfg.text_encoding, "utf-8");
    assert_eq!(rt.state.model.tab().baud.text, "921600");
    dispatch(&mut rt, Action::Choose("SIM:NOISE".into()));
    assert_eq!(rt.state.model.tab().cfg.view_mode, 'H');
    assert_eq!(rt.state.model.tab().baud.text, "115200");
}

#[test]
fn raw_gbk_stream_decodes_and_filters_across_three_physical_reads() {
    let mut rt = app();
    dispatch(&mut rt, Action::Choose("SIM:GBK".into()));
    dispatch(&mut rt, Action::Frame('R'));
    assert_eq!(rt.state.model.tab().cfg.frame_mode, 'R');
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, |t| t.packets.len() >= 3);
    let tab = rt.state.model.tab();
    assert_eq!(tab.packets[0].bytes, [0xce]);
    assert_eq!(tab.packets[1].bytes, [0xc2, 0xb6]);
    assert_eq!(tab.packets[2].bytes[0], 0xc8);
    let text = tab.copy_log();
    assert!(text.contains('温') && text.contains("度=25.6℃ 湿度=60%"));
    assert!(!text.contains('\u{fffd}'), "{text}");
    rt.update(|s, _| {
        let t = s.model.tab_mut();
        t.search.replace_text("温度=25.6");
        t.sync_filter(true);
    });
    tick(&mut rt);
    assert!(
        rt.state
            .model
            .tab()
            .visible()
            .front()
            .is_some_and(|p| p.bytes[0] == 0xc8)
    );
    dispatch(&mut rt, Action::Connect);
    dispatch(&mut rt, Action::Choose("SIM:WAVE".into()));
    assert_eq!(
        rt.state.model.tab().encoding(),
        serialidea_core::rx_stream::TextEncoding::Utf8
    );
}

#[test]
fn replay_cli_and_file_replacement_are_byte_exact_and_session_scoped() {
    let dir = std::env::temp_dir().join(format!(
        "serialidea-replay-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let capture = dir.join("测试 RX.bin");
    let data = (0..=255u8).cycle().take(9175).collect::<Vec<_>>();
    fs::write(&capture, &data).unwrap();
    let mut rt = start_with(vec![
        "--replay".into(),
        capture.to_string_lossy().into_owned(),
    ]);
    wait_for(&mut rt, |t| t.counter.rx == data.len() as u64);
    assert_eq!(rt.state.model.replay_name.as_deref(), Some("测试 RX.bin"));
    let received = |t: &Tab| {
        t.packets
            .iter()
            .flat_map(|p| p.bytes.iter().copied())
            .collect::<Vec<_>>()
    };
    assert_eq!(received(rt.state.model.tab()), data);
    let id = rt.state.model.tab().id.clone();
    dispatch(&mut rt, Action::Connect);
    assert!(rt.find("replay-open").is_some());
    fs::write(&capture, []).unwrap();
    dispatch(
        &mut rt,
        Action::LoadReplay(id.clone(), capture.clone(), false),
    );
    wait_for(&mut rt, |t| t.error.contains("为空"));
    fs::File::create(&capture)
        .unwrap()
        .set_len(Simulator::MAX_REPLAY_BYTES as u64 + 1)
        .unwrap();
    dispatch(
        &mut rt,
        Action::LoadReplay(id.clone(), capture.clone(), false),
    );
    wait_for(&mut rt, |t| t.error.contains("8 MiB"));
    assert_eq!(rt.state.model.tab().status, Status::Closed);
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, |t| {
        t.counter.rx == data.len() as u64 && t.connected()
    });
    assert_eq!(received(rt.state.model.tab()), data);
    dispatch(&mut rt, Action::Connect);
    fs::write(&capture, [1, 0, 255]).unwrap();
    rt.update(|s, _| {
        s.dispatch(Action::LoadReplay(id, capture.clone(), true));
        s.dispatch(Action::Choose("SIM:WAVE".into()));
    });
    tick(&mut rt);
    assert!(!rt.state.model.replay_loading);
    assert_eq!(rt.state.model.tab().status, Status::Closed);
    assert_eq!(rt.state.model.tab().cfg.port, "SIM:WAVE");
    drop(rt);
    fs::remove_file(capture).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn invalid_replay_path_is_isolated_and_never_falls_back_to_fixture() {
    let missing = initial_state(&mut vec!["--replay".into()]);
    assert!(missing.model.isolated);
    assert_eq!(missing.model.tab().status, Status::Closed);
    assert!(missing.model.note.contains("--replay"));
    let mut rt = start_with(vec!["--replay=missing-no-such-capture.bin".into()]);
    wait_for(&mut rt, |t| t.error.contains("无法打开"));
    assert_eq!(rt.state.model.tab().counter.rx, 0);
    assert!(rt.state.model.replay_name.is_none());
    assert_eq!(rt.state.model.tab().status, Status::Closed);
}

#[test]
fn intermittent_source_recovers_after_two_failed_opens_and_keeps_history() {
    let mut rt = start_with(vec!["--simulate=flaky".into()]);
    wait_for(&mut rt, |t| {
        t.connected() && t.reconnect_count == 1 && t.copy_log().contains("RECOVERED")
    });
    let tab = rt.state.model.tab();
    let log = tab.copy_log();
    assert!(log.contains("FLAKY READY") && log.contains("FLAKY DELAYED"));
    assert!(tab.error.is_empty());
}
