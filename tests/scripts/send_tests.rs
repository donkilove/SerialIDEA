//! Exercises the real Rune controls with native.rs's isolated headless harness.
//! Include as a child of native.rs with #[path = "send_tests.rs"] mod send_tests;
use super::*;
use serialidea_ui::FileTask;
use std::{fs, path::PathBuf};

fn loopback(size: (f32, f32)) -> Runtime<Workbench> {
    let mut rt = sized_app(size);
    choose(&mut rt, "SIM:LOOP");
    // Small chunks make the simulated transfer interruptible even when the
    // test host can loop back a whole 4096-byte block without a clock tick.
    rt.update(|s, _| s.model.tab_mut().baud.replace_text_recorded("1200"));
    dispatch(&mut rt, Action::SetPlot(false));
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    rt.update(|s, _| {
        s.model.layout.left_panel = Some("transfer".into());
        s.model.layout.right_panel = Some("inspector".into());
        s.model.tab_mut().cfg.show_time = false;
        s.model.tab_mut().cfg.view_mode = 'T';
    });
    tick(&mut rt);
    rt
}

fn replace(rt: &mut Runtime<Workbench>, key: &str, text: &str) {
    click(rt, key);
    event(
        rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    event(rt, Key::Text(text.into()), Mods::NONE);
}

fn pick(rt: &mut Runtime<Workbench>, key: &str, id: &str) {
    let (x, y) = rt.find(key).unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    tick(rt);
    rt.resolve_popup(Some(id)).unwrap();
    tick(rt);
}

fn select_file(rt: &mut Runtime<Workbench>, key: &str, path: Option<PathBuf>) {
    click(rt, key);
    let (_, opts) = rt
        .file_dialog()
        .unwrap_or_else(|| panic!("missing dialog {key}"));
    if let Some(name) = &opts.file_name {
        assert!(name.starts_with("serialidea-"));
        let stamp = &name[name.len() - 19..name.len() - 4];
        assert_eq!(&stamp[8..9], "-");
        assert!(stamp.replace('-', "").bytes().all(|b| b.is_ascii_digit()));
    }
    rt.resolve_file_dialog(path).unwrap();
    tick(rt);
}

fn test_directory(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("serialidea-{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    dir
}

#[test]
fn send_modes_preview_and_popup_options_reach_the_wire_at_minimum_size() {
    let mut rt = loopback((960., 620.));
    click(&mut rt, "send-H");
    assert_eq!(rt.state.model.tab().cfg.ending, 0);
    replace(&mut rt, "payload", "01 0");
    click(&mut rt, "send");
    assert!(rt.state.model.note.contains("HEX"));
    assert_eq!(rt.state.model.tab().counter.tx, 0);
    replace(&mut rt, "payload", "01 03 00 00 00 0A");
    assert!(rt.find("frame-preview").is_some());
    for (checksum, tail) in [("C", [0xc5, 0xcd]), ("M", [0xcd, 0xc5])] {
        pick(&mut rt, "checksum", checksum);
        let expected = [&[1, 3, 0, 0, 0, 10][..], &tail].concat();
        assert_eq!(rt.state.model.tab().encode().unwrap(), expected);
        let rx = rt.state.model.tab().counter.rx;
        click(&mut rt, "send");
        wait_for(&mut rt, |t| t.counter.rx == rx + 8);
        assert_eq!(rt.state.model.tab().packets.back().unwrap().bytes, expected);
    }
    click(&mut rt, "ending");
    assert!(rt.find("ending-menu").is_some());
    click(&mut rt, "ending-1");
    assert!(rt.find("ending-menu").is_none());
    click(&mut rt, "checksum");
    assert!(rt.find("checksum-menu").is_some());
    click(&mut rt, "checksum-N");
    assert!(rt.find("checksum-menu").is_none());
    assert!(rt.state.model.tab().encode().unwrap().ends_with(&[13, 10]));
    click(&mut rt, "send-D");
    replace(&mut rt, "payload", "256");
    event(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.model.note.contains("0–255"));
    replace(&mut rt, "payload", "65, 66 67");
    event(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, |t| t.counter.rx == 19);
    assert_eq!(rt.state.model.tab().packets.back().unwrap().bytes, b"ABC");
    click(&mut rt, "send-T");
    assert_eq!(rt.state.model.tab().cfg.ending, 1);
}

#[test]
fn invalid_wrap_and_escapes_do_not_send_or_pollute_history() {
    let mut rt = loopback((960., 620.));
    click(&mut rt, "advanced");
    click(&mut rt, "escape");
    pick(&mut rt, "checksum", "S");
    replace(&mut rt, "payload", r"HI\x+1");
    for (field, value, error) in [
        ("header", "A", "帧头"),
        ("header", "AA 55", "转义"),
        ("footer", "GG", "帧尾"),
        ("footer", "EE FF", "转义"),
    ] {
        replace(&mut rt, field, value);
        click(&mut rt, "send");
        assert!(
            rt.state.model.note.contains(error),
            "{}",
            rt.state.model.note
        );
        assert_eq!(rt.state.model.tab().counter.tx, 0);
        assert!(rt.state.model.tab().history.is_empty());
    }
    replace(&mut rt, "payload", r"HI\x01");
    let expected = [0xaa, 0x55, b'H', b'I', 1, 0x92, 0xee, 0xff, 13, 10];
    assert_eq!(rt.state.model.tab().encode().unwrap(), expected);
    click(&mut rt, "send");
    wait_for(&mut rt, |t| t.counter.rx == expected.len() as u64);
    assert_eq!(rt.state.model.tab().packets.back().unwrap().bytes, expected);
    assert_eq!(rt.state.model.tab().history, [r"HI\x01"]);
}

#[test]
fn history_draft_slot_recall_and_read_only_timer_use_real_inputs() {
    let mut rt = loopback((960., 620.));
    for text in ["A", "B", "A"] {
        replace(&mut rt, "payload", text);
        event(&mut rt, Key::Enter, Mods::NONE);
    }
    wait_for(&mut rt, |t| t.counter.rx == 9);
    assert_eq!(rt.state.model.tab().history, ["A", "B"]);
    replace(&mut rt, "payload", "草稿");
    for (key, expected) in [
        (Key::Up, "A"),
        (Key::Up, "B"),
        (Key::Down, "A"),
        (Key::Down, "草稿"),
    ] {
        event(&mut rt, key, Mods::NONE);
        assert_eq!(rt.state.model.tab().input.text, expected);
    }
    event(&mut rt, Key::Up, Mods::NONE);
    event(&mut rt, Key::Text("X".into()), Mods::NONE);
    assert_eq!(rt.state.model.tab().history_pos, None);
    dispatch(&mut rt, Action::StoreSlot(7));
    let slot = rt.state.model.tab().input.text.to_string();
    replace(&mut rt, "payload", "other");
    event(
        &mut rt,
        Key::Command('8'),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    assert_eq!(rt.state.model.tab().input.text, slot);
    for bad in ["0", "abc", "3600001"] {
        replace(&mut rt, "interval", bad);
        click(&mut rt, "auto-send");
        assert!(!rt.state.model.tab().auto_send);
        assert!(rt.state.model.note.contains("3600000"));
    }
    replace(&mut rt, "interval", "50");
    click(&mut rt, "auto-send");
    wait_for(&mut rt, |t| t.auto_send && t.counter.rx > 9);
    replace(&mut rt, "interval", "7");
    assert_eq!(rt.state.model.tab().interval.text, "50");
    click(&mut rt, "auto-send");
    wait_for(&mut rt, |t| !t.auto_send);
    replace(&mut rt, "interval", "100");
    assert_eq!(rt.state.model.tab().interval.text, "100");
}

#[test]
fn raw_exports_decode_each_direction_across_packets_and_keep_rx_bytes() {
    let dir = test_directory("raw-dialog");
    let mut rt = loopback((1440., 900.));
    assert_eq!(rt.state.model.tab().cfg.frame_mode, 'R');
    click(&mut rt, "send-H");
    for (chunks, raw) in [
        (["E6", "B8 A9 E5", "BA A6"], "温度".as_bytes()),
        (["CE", "C2 B6", "C8"], &[0xce, 0xc2, 0xb6, 0xc8][..]),
    ] {
        dispatch(&mut rt, Action::Clear);
        let mut received = 0;
        for chunk in chunks {
            replace(&mut rt, "payload", chunk);
            received += chunk.split_whitespace().count() as u64;
            click(&mut rt, "send");
            wait_for(&mut rt, |t| t.counter.rx == received);
        }
        for (key, name, expected) in [
            (
                "export-text",
                "all.txt",
                "TX  \nRX  \nTX  温\nRX  温\nTX  度\nRX  度\n".as_bytes(),
            ),
            (
                "export-rx-text",
                "rx.txt",
                "RX  \nRX  温\nRX  度\n".as_bytes(),
            ),
            ("export-binary", "rx.bin", raw),
        ] {
            let path = dir.join(name);
            select_file(&mut rt, key, Some(path.clone()));
            wait_for(&mut rt, |_| path.exists());
            assert_eq!(fs::read(&path).unwrap(), expected);
            fs::remove_file(path).unwrap();
        }
        dispatch(&mut rt, Action::Encoding);
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn full_and_rx_exports_ignore_freeze_search_direction_and_display_loss() {
    let dir = test_directory("export-dialog");
    let mut rt = loopback((1440., 900.));
    dispatch(&mut rt, Action::Encoding);
    click(&mut rt, "send-H");
    replace(&mut rt, "payload", "CE C2 B6 C8");
    click(&mut rt, "send");
    wait_for(&mut rt, |t| t.counter.rx == 4);
    rt.update(|s, _| {
        let t = s.model.tab_mut();
        t.freeze();
        t.direction = Some(true);
        t.search.replace_text_recorded("温");
        t.sync_filter(true);
    });
    tick(&mut rt);
    replace(&mut rt, "payload", "42 00 0D 0A");
    click(&mut rt, "send");
    wait_for(&mut rt, |t| t.counter.rx == 8);
    let view = dir.join("view.txt");
    select_file(&mut rt, "export-view", Some(view.clone()));
    wait_for(&mut rt, |_| view.exists());
    assert_eq!(fs::read_to_string(&view).unwrap(), "TX  温度\n");
    fs::remove_file(view).unwrap();
    rt.update(|s, _| {
        let t = s.model.tab_mut();
        t.search.replace_text_recorded("no match");
        t.sync_filter(true);
    });
    tick(&mut rt);
    assert!(rt.state.model.tab().visible().is_empty());
    rt.state.model.tab_mut().packets.clear(); // model an entirely skipped display batch
    for (key, name, expected) in [
        (
            "export-text",
            "all.txt",
            "TX  温度\nRX  温度\nTX  B\\0\\r\\n\nRX  B\\0\\r\\n\n".as_bytes(),
        ),
        (
            "export-rx-text",
            "rx.txt",
            "RX  温度\nRX  B\\0\\r\\n\n".as_bytes(),
        ),
        (
            "export-binary",
            "rx.bin",
            &[0xce, 0xc2, 0xb6, 0xc8, 0x42, 0, 13, 10][..],
        ),
    ] {
        let path = dir.join(name);
        select_file(&mut rt, key, Some(path.clone()));
        wait_for(&mut rt, |_| path.exists());
        assert_eq!(fs::read(&path).unwrap(), expected);
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn csv_export_keeps_hidden_channels_and_uses_the_paused_or_live_series() {
    use serialidea_core::plotter::PlotProtocol;
    let dir = test_directory("csv-dialog");
    let mut rt = loopback((1440., 900.));
    dispatch(&mut rt, Action::SetPlot(true));
    dispatch(&mut rt, Action::Protocol(PlotProtocol::Text));
    replace(&mut rt, "payload", &"1,2,3\n".repeat(60));
    click(&mut rt, "send");
    wait_for(&mut rt, |t| t.trace.series.samples.len() == 60);
    rt.update(|s, _| {
        let trace = &mut s.model.tab_mut().trace;
        trace.zoom = 0;
        trace.hidden = vec![1];
    });
    tick(&mut rt);
    click(&mut rt, "pause-plot");
    let paused = rt.state.model.tab().trace.visible().to_csv();
    assert!(paused.starts_with("seq,time,CH1,CH2,CH3\n"));
    assert_eq!(paused.lines().count(), 61);
    replace(&mut rt, "payload", "4,5,6");
    click(&mut rt, "send");
    wait_for(&mut rt, |t| t.trace.series.samples.len() == 61);
    let live = rt.state.model.tab().trace.series.to_csv();
    assert!(live.ends_with(",4,5,6\n"));
    for (name, expected) in [("paused.csv", paused), ("live.csv", live)] {
        let path = dir.join(name);
        select_file(&mut rt, "export-csv", Some(path.clone()));
        wait_for(&mut rt, |_| path.exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        fs::remove_file(path).unwrap();
        if rt.state.model.tab().trace.frozen.is_some() {
            click(&mut rt, "pause-plot");
            // A skipped display batch must not remove samples from live CSV.
            rt.state.model.tab_mut().trace.series.samples.pop();
            tick(&mut rt);
        }
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn load_dialog_cancel_invalid_utf8_and_large_text_preserve_whole_input() {
    let dir = test_directory("load-dialog");
    let mut rt = loopback((1440., 900.));
    replace(&mut rt, "payload", "keep");
    select_file(&mut rt, "composer-load-file", None);
    assert_eq!(rt.state.model.tab().input.text, "keep");
    let path = dir.join("large.txt");
    fs::write(&path, [0xff, 0xfe]).unwrap();
    select_file(&mut rt, "load-file", Some(path.clone()));
    let start = Instant::now();
    while !rt.state.model.note.contains("UTF-8") {
        assert!(start.elapsed() < Duration::from_secs(9));
        thread::sleep(Duration::from_millis(10));
        tick(&mut rt);
    }
    assert_eq!(rt.state.model.tab().input.text, "keep");
    let text = "温度\n".repeat(10_000);
    fs::write(&path, &text).unwrap();
    rt.update(|s, _| s.model.layout.composer_open = false);
    tick(&mut rt);
    select_file(&mut rt, "load-file", Some(path.clone()));
    wait_for(&mut rt, |t| t.input.text == text);
    assert!(rt.state.model.layout.composer_open);
    assert!(rt.state.model.tab().encode().is_err());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn streamed_file_can_be_cancelled_then_restarted_and_captured_byte_for_byte() {
    let dir = test_directory("send-dialog");
    let mut rt = loopback((1440., 900.));
    let input = dir.join("input.bin");
    let capture = dir.join("capture.bin");
    let total = 64 * 1024 * 1024;
    fs::File::create(&input).unwrap().set_len(total).unwrap();
    replace(&mut rt, "payload", "OLD");
    click(&mut rt, "auto-send");
    wait_for(&mut rt, |t| t.auto_send);
    let partial = dir.join("partial.bin");
    select_file(&mut rt, "capture", Some(partial.clone()));
    wait_for(&mut rt, |t| t.capture);
    assert_eq!(rt.state.model.tab().capture_path.as_ref(), Some(&partial));
    assert!(rt.find("capture-path").is_some());
    rt.update(|s, _| s.model.tab_mut().freeze());
    select_file(&mut rt, "composer-send-file", Some(input.clone()));
    wait_for(&mut rt, |t| {
        t.file.is_some_and(|(sent, count)| sent > 0 && sent < count)
    });
    assert!(!rt.state.model.tab().auto_send);
    assert!(rt.find("file-progress").is_some());
    assert!(rt.find("composer-file-progress").is_some());
    let (sent, reported_total) = rt.state.model.tab().file.unwrap();
    assert_eq!(reported_total, total);
    click(&mut rt, "composer-stop-file");
    wait_for(&mut rt, |t| t.file.is_none());
    assert!(rt.state.model.tab().error.is_empty());
    click(&mut rt, "stop-capture");
    wait_for(&mut rt, |t| !t.capture);
    // Raw capture precedes the bounded core event queue. Under stress its
    // exact content, unlike TX/RX display counters, proves partial delivery.
    let raw = fs::read(&partial).unwrap();
    let zeros = raw.iter().rev().take_while(|&&b| b == 0).count() as u64;
    let c = &rt.state.model.tab().counter;
    eprintln!(
        "cancelled after {zeros} B, reported progress {sent}/{total}, lost={} B, expired={} frames, note={}",
        c.lost, c.expired, rt.state.model.note
    );
    assert!((sent..total).contains(&zeros));
    fs::remove_file(partial).unwrap();
    dispatch(&mut rt, Action::Clear);
    let bytes = (0..131_075).map(|i| i as u8).collect::<Vec<_>>();
    fs::write(&input, &bytes).unwrap();
    select_file(&mut rt, "capture", Some(capture.clone()));
    wait_for(&mut rt, |t| t.capture);
    select_file(&mut rt, "send-file", Some(input.clone()));
    wait_for(&mut rt, |t| t.file.is_none());
    assert!(rt.state.model.tab().error.is_empty());
    click(&mut rt, "stop-capture");
    wait_for(&mut rt, |t| !t.capture);
    assert_eq!(fs::read(&capture).unwrap(), bytes);
    let c = &rt.state.model.tab().counter;
    eprintln!(
        "restart captured {} B, lost={} B, expired={} frames",
        bytes.len(),
        c.lost,
        c.expired
    );
    let t = rt.state.model.tab();
    let stale = Action::File(
        FileTask::Send,
        t.id.clone(),
        t.generation + 1,
        input.clone(),
    );
    dispatch(&mut rt, stale);
    assert!(rt.state.model.note.contains("会话已改变"));
    fs::remove_file(input).unwrap();
    fs::remove_file(capture).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn load_returns_to_the_original_draft_only_while_its_device_and_ticket_match() {
    let mut bench = driver::workbench(true);
    let id = bench.model.tab().id.clone();
    let result = |ticket| files::Loaded {
        id: id.clone(),
        generation: 0,
        ticket,
        original: "old".into(),
        result: Ok("FF 00".into()),
    };
    let tab = bench.model.tab_mut();
    tab.input.replace_text("old");
    tab.cfg.send_mode = 'H';
    tab.pending_text = Some(2);
    assert!(!result(1).apply(&mut bench.model));
    assert_eq!(bench.model.tab().pending_text, Some(2));
    bench.model.tab_mut().input.replace_text("updated");
    assert!(result(2).apply(&mut bench.model));
    assert_eq!(bench.model.tab().input.text, "updated");
    assert!(bench.model.note.contains("草稿"));
    bench.model.tab_mut().input.replace_text("old");
    bench.model.tab_mut().pending_text = Some(3);
    bench.dispatch(Action::New);
    bench.model.layout.composer_open = false;
    assert!(result(3).apply(&mut bench.model));
    assert!(!bench.model.layout.composer_open);
    assert!(bench.model.tab().input.text.is_empty());
    bench.dispatch(Action::Switch(0));
    assert_eq!(bench.model.tab().input.text, "FF 00");
    assert_eq!(bench.model.tab().cfg.send_mode, 'H');
    bench.model.tab_mut().input.replace_text("old");
    bench.model.tab_mut().pending_text = Some(4);
    bench.dispatch(Action::Choose("SIM:AT".into()));
    assert!(!result(4).apply(&mut bench.model));
    assert_eq!(bench.model.tab().input.text, "old");
}

#[test]
fn changed_device_while_file_dialog_is_open_does_not_replace_the_editor() {
    let mut rt = app();
    click(&mut rt, "composer-load-file");
    assert!(rt.file_dialog().is_some());
    rt.state.dispatch(Action::Choose("SIM:AT".into()));
    rt.state.dispatch(Action::Choose("SIM:WAVE".into()));
    rt.resolve_file_dialog(Some("unused.txt".into())).unwrap();
    tick(&mut rt);
    assert!(
        rt.state.model.note.contains("会话已改变"),
        "{}",
        rt.state.model.note
    );
    assert!(rt.state.model.tab().pending_text.is_none());
}

#[test]
fn immediate_clear_close_and_exit_preserve_the_confirmed_export_snapshot() {
    let dir = test_directory("immediate-export");
    let path = dir.join("输出.bin");
    let mut rt = loopback((1280., 800.));
    replace(&mut rt, "payload", "中文");
    click(&mut rt, "send");
    wait_for(&mut rt, |t| t.counter.rx == 8);
    let t = rt.state.model.tab();
    let save = Action::File(FileTask::Binary, t.id.clone(), t.generation, path.clone());
    rt.state.dispatch(save);
    assert!(rt.state.model.note.is_empty(), "{}", rt.state.model.note);
    rt.state.dispatch(Action::Clear);
    rt.state.dispatch(Action::Close(0));
    drop(rt);
    assert_eq!(fs::read(&path).unwrap(), "中文\r\n".as_bytes());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn baud_picker_timeout_presets_and_highlight_quick_toggle_work() {
    let mut rt = app();
    let connect_y = rt.find("connect").unwrap().1;

    // Serial parameter dropdowns open as floating popovers without shifting form layout.
    click(&mut rt, "bits");
    assert!(rt.find("options-bits").is_some());
    assert!((rt.find("connect").unwrap().1 - connect_y).abs() < 0.5);
    click(&mut rt, "bits-7");
    assert!(rt.find("options-bits").is_none());
    assert_eq!(rt.state.model.tab().cfg.bits, "7");
    click(&mut rt, "bits");
    click(&mut rt, "bits-8");

    click(&mut rt, "baud-options");
    assert!(rt.find("options-baud-options").is_some());
    assert!((rt.find("connect").unwrap().1 - connect_y).abs() < 0.5);
    click(&mut rt, "baud-options-921600");
    assert!(rt.find("options-baud-options").is_none());
    assert_eq!(rt.state.model.tab().baud.text, "921600");
    assert_eq!(rt.state.model.tab().cfg.baud, "921600");

    // Idle timeout preset dropdown applies immediately without changing layout height.
    click(&mut rt, "frame-I");
    click(&mut rt, "timeout-presets");
    assert!(rt.find("timeout-menu").is_some());
    click(&mut rt, "timeout-100");
    assert!(rt.find("timeout-menu").is_none());
    assert_eq!(rt.state.model.tab().timeout.text, "100");
    assert_eq!(rt.state.model.tab().cfg.frame_timeout_ms, 100);

    // Plotter sample window dropdown selects exact window count directly.
    click(&mut rt, "plot-window");
    assert!(rt.find("plot-window-menu").is_some());
    click(&mut rt, "plot-window-500");
    assert!(rt.find("plot-window-menu").is_none());
    assert_eq!(rt.state.model.tab().trace.visible().samples.len(), 0);
    assert!(rt.find("plot-window").is_some());

    // Live baud rate switching while connected keeps the session open and usable.
    rt.state.dispatch(Action::Choose("SIM:LOOP".into()));
    tick(&mut rt);
    rt.state.dispatch(Action::Connect);
    wait_for(&mut rt, Tab::connected);
    click(&mut rt, "baud-options");
    assert!(rt.find("options-baud-options").is_some());
    click(&mut rt, "baud-options-230400");
    assert_eq!(rt.state.model.tab().status, Status::Open);
    assert_eq!(rt.state.model.tab().cfg.baud, "230400");
    assert_eq!(rt.state.model.tab().baud.text, "230400");
    rt.state.model.tab_mut().baud.replace_text("460800");
    rt.state.dispatch(Action::Baud);
    assert_eq!(rt.state.model.tab().status, Status::Open);
    assert_eq!(rt.state.model.tab().cfg.baud, "460800");
    rt.state.model.tab_mut().input.replace_text("BAUD_OK");
    rt.state.dispatch(Action::Send);
    wait_for(&mut rt, |t| t.counter.rx >= 7);
    assert_eq!(rt.state.model.tab().status, Status::Open);

    // Right-clicking the terminal highlight icon toggles highlighting without replacing the sidebar.
    let was_enabled = rt.state.model.tab().highlights.enabled;
    assert_eq!(rt.state.model.layout.left_panel.as_deref(), Some("ports"));
    let (x, y) = rt.find("highlight").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    tick(&mut rt);
    assert_eq!(rt.state.model.tab().highlights.enabled, !was_enabled);
    assert_eq!(rt.state.model.layout.left_panel.as_deref(), Some("ports"));
}
