//! Real Rune hit testing and file callbacks, with the isolated serial driver.
use super::*;
use std::{fs, path::Path};

const CTRL: Mods = Mods {
    ctrl: true,
    cmd: true,
    ..Mods::NONE
};

fn loopback() -> Runtime<Workbench> {
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    rt
}

fn alt_three(rt: &mut Runtime<Workbench>) {
    let alt = Mods {
        alt: true,
        ..Mods::NONE
    };
    event(rt, Key::Text("3".into()), alt);
    assert!(rt.find("panel-transfer-view").is_some());
}

fn open_menu(rt: &mut Runtime<Workbench>) {
    click(rt, "terminal-export");
    assert!(rt.find("terminal-exports").is_some());
}

fn save(rt: &mut Runtime<Workbench>, key: &str, path: &Path) {
    click(rt, key);
    assert!(rt.find("terminal-exports").is_none());
    let (kind, options) = rt.file_dialog().expect("save dialog");
    assert_eq!(kind, rune::FileDialogKind::Save);
    let name = options.file_name.as_deref().unwrap();
    assert_eq!(Path::new(name).extension(), path.extension());
    rt.resolve_file_dialog(Some(path.into())).unwrap();
    tick(rt);
}

#[test]
fn capture_and_four_exports_preserve_rx_bytes_and_frozen_view() {
    let dir = std::env::temp_dir().join(format!("serialidea-terminal-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut rt = loopback();
    click(&mut rt, "terminal-capture");
    rt.resolve_file_dialog(None).unwrap();
    tick(&mut rt);
    assert!(rt.state.model.tab().capture_path.is_none());
    let capture = dir.join("抓包.bin");
    save(&mut rt, "terminal-capture", &capture);
    wait_for(&mut rt, |t| t.capture);
    assert_eq!(rt.state.model.tab().capture_path.as_ref(), Some(&capture));

    // Both entry points must reflect one capture, even when both are mounted.
    alt_three(&mut rt);
    assert!(rt.find("stop-capture").is_some());
    assert!(rt.find("capture-path").is_some());
    click(&mut rt, "encoding");
    if rt.state.model.tab().cfg.show_time {
        click(&mut rt, "time");
    }
    click(&mut rt, "send-H");
    for (hex, count) in [("CE C2 B6 C8", 4), ("42 00 0D 0A", 8)] {
        rt.update(|s, _| s.model.tab_mut().input.replace_text_recorded(hex));
        click(&mut rt, "send");
        wait_for(&mut rt, |t| t.counter.rx == count);
        if count == 4 {
            click(&mut rt, "direction");
            click(&mut rt, "direction");
            click(&mut rt, "freeze");
        }
    }
    click(&mut rt, "terminal-stop-capture");
    wait_for(&mut rt, |t| !t.capture && t.capture_path.is_none());
    let raw = &[0xce, 0xc2, 0xb6, 0xc8, 0x42, 0, 13, 10];
    assert_eq!(&fs::read(&capture).unwrap(), raw);
    fs::remove_file(capture).unwrap();

    assert!(rt.find("capture").is_some());
    assert!(rt.find("export-text").is_some());
    for (key, file, bytes) in [
        (
            "terminal-export-text",
            "all.txt",
            "TX  温度\nRX  温度\nTX  B\\0\\r\\n\nRX  B\\0\\r\\n\n".as_bytes(),
        ),
        (
            "terminal-export-rx-text",
            "rx.txt",
            "RX  温度\nRX  B\\0\\r\\n\n".as_bytes(),
        ),
        ("terminal-export-binary", "rx.bin", raw.as_slice()),
        ("terminal-export-view", "view.txt", "TX  温度\n".as_bytes()),
    ] {
        if key == "terminal-export-binary" {
            // Retained logs are still exportable after a manual disconnect.
            click(&mut rt, "title-connect");
            assert_eq!(rt.state.model.tab().status, Status::Closed);
        }
        open_menu(&mut rt);
        let path = dir.join(file);
        save(&mut rt, key, &path);
        wait_for(&mut rt, |_| path.exists());
        assert_eq!(fs::read(&path).unwrap(), bytes, "{key}");
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn escape_outside_click_and_shortcuts_dismiss_only_the_menu() {
    let mut rt = app();
    click(&mut rt, "terminal-capture");
    assert!(rt.file_dialog().is_none());
    click(&mut rt, "search");
    open_menu(&mut rt);
    click(&mut rt, "terminal-export-view");
    assert!(rt.file_dialog().is_none());
    event(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.find("terminal-exports").is_none());
    assert!(rt.find("filter").is_some());

    open_menu(&mut rt);
    click(&mut rt, "freeze");
    assert!(rt.find("terminal-exports").is_none());
    assert!(rt.state.model.tab().frozen.is_none());
    open_menu(&mut rt);
    click(&mut rt, "terminal-export-text");
    assert!(rt.find("terminal-exports").is_none());
    rt.resolve_file_dialog(None).unwrap();
    tick(&mut rt);
    assert!(rt.find("terminal-exports").is_none());
    assert!(rt.state.model.note.is_empty());

    open_menu(&mut rt);
    event(&mut rt, Key::Command('k'), CTRL);
    assert!(rt.find("palette-input").is_some());
    event(&mut rt, Key::Text("导出".into()), Mods::NONE);
    assert!(rt.find("terminal-exports").is_none());
    click(&mut rt, "result-export-txt");
    assert_eq!(rt.file_dialog().unwrap().1.title, "保存完整 TX/RX 记录");
    rt.resolve_file_dialog(None).unwrap();
    tick(&mut rt);
    open_menu(&mut rt);
    alt_three(&mut rt);
    assert!(rt.find("export-binary").is_some());
    assert!(rt.find("terminal-exports").is_none());
}

#[test]
fn stale_dialogs_and_menus_do_not_follow_a_new_connection_or_tab() {
    let mut rt = loopback();
    let dir =
        std::env::temp_dir().join(format!("serialidea-stale-terminal-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("stale.bin");
    let reject = |rt: &mut Runtime<Workbench>| {
        rt.resolve_file_dialog(Some(path.clone())).unwrap();
        tick(rt);
        assert!(rt.state.model.note.contains("会话已改变"));
        assert!(rt.state.model.tab().capture_path.is_none());
    };

    open_menu(&mut rt);
    click(&mut rt, "terminal-export-binary");
    dispatch(&mut rt, Action::Plug);
    wait_for(&mut rt, |t| t.status == Status::Waiting);
    reject(&mut rt);
    dispatch(&mut rt, Action::Restore("SIM:LOOP"));
    wait_for(&mut rt, Tab::connected);

    click(&mut rt, "terminal-capture");
    let generation = rt.state.model.tab().generation;
    dispatch(&mut rt, Action::Plug);
    wait_for(&mut rt, |t| t.status == Status::Waiting);
    dispatch(&mut rt, Action::Restore("SIM:LOOP"));
    wait_for(&mut rt, Tab::connected);
    assert_eq!(rt.state.model.tab().generation, generation);
    reject(&mut rt);

    click(&mut rt, "terminal-capture");
    dispatch(&mut rt, Action::New);
    reject(&mut rt);
    open_menu(&mut rt);
    dispatch(&mut rt, Action::Switch(0));
    assert!(rt.find("terminal-exports").is_none());
    open_menu(&mut rt);
    dispatch(&mut rt, Action::Connect);
    assert!(rt.find("terminal-exports").is_none());
    open_menu(&mut rt);
    dispatch(&mut rt, Action::Choose("SIM:AT".into()));
    assert!(rt.find("terminal-exports").is_none());
    open_menu(&mut rt);
    click(&mut rt, "terminal-export-binary");
    rt.state.dispatch(Action::Choose("SIM:LOOP".into()));
    rt.state.dispatch(Action::Choose("SIM:AT".into()));
    reject(&mut rt);
    drop(rt);
    assert!(!path.exists());
    fs::remove_dir(dir).unwrap();
}

#[test]
fn a_held_shortcut_cannot_be_released_on_another_tab() {
    let mut rt = loopback();
    click(&mut rt, "new");
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    for key in ["terminal-capture", "terminal-export"] {
        let (x, y) = rt.find(key).unwrap();
        let previous = rt.state.model.active;
        rt.pointer_down(x, y);
        event(&mut rt, Key::Tab, CTRL);
        assert_ne!(rt.state.model.active, previous);
        rt.pointer_up(x, y);
        tick(&mut rt);
        assert!(rt.file_dialog().is_none(), "{key}");
        assert!(rt.find("terminal-exports").is_none(), "{key}");
    }
}

#[test]
fn shrink_and_restore_remove_the_anchor_without_blocking_alt_three() {
    let mut rt = app();
    open_menu(&mut rt);
    rt.set_viewport((960., 620.), 1.);
    tick(&mut rt);
    for key in ["terminal-exports", "terminal-export", "terminal-capture"] {
        assert!(rt.find(key).is_none(), "{key}");
    }
    // Resizing back must not resurrect a dismissed modal.
    rt.set_viewport((1280., 800.), 1.);
    tick(&mut rt);
    assert!(rt.find("terminal-exports").is_none());
    assert!(rt.find("terminal-export").is_some());
    rt.set_viewport((960., 620.), 1.);
    tick(&mut rt);
    alt_three(&mut rt);
    assert!(rt.find("capture").is_some());
    click(&mut rt, "export-text");
    assert_eq!(rt.file_dialog().unwrap().1.title, "保存完整 TX/RX 记录");
    rt.resolve_file_dialog(None).unwrap();
}
