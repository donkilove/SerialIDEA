//! Included as a child of tests/scripts/native.rs to share its isolated Rune runtime.
use super::*;
use serialidea_ui::{Controller, Model};

const CTRL: Mods = Mods {
    ctrl: true,
    cmd: true,
    ..Mods::NONE
};
const ALT: Mods = Mods {
    alt: true,
    ..Mods::NONE
};

fn query(rt: &mut Runtime<Workbench>, value: &str) {
    event(rt, Key::Command('k'), CTRL);
    assert!(rt.find("palette-input").is_some());
    if !value.is_empty() {
        event(rt, Key::Text(value.into()), Mods::NONE);
    }
}

fn select(rt: &mut Runtime<Workbench>, value: &str) {
    query(rt, value);
    event(rt, Key::Enter, Mods::NONE);
    assert!(rt.state.model.palette.is_none());
}

#[test]
fn scene_caption_uses_the_fixture_theme_before_rune_builds_the_window() {
    for (name, apply_scene) in crate::scenes::SCENES {
        if *name != "light" && !name.starts_with("light-") {
            continue;
        }
        for mut args in [
            vec!["--scene".to_owned(), name.to_string()],
            vec![format!("--scene={name}")],
        ] {
            let mut wb = crate::initial_state(&mut args);
            assert!(wb.model.isolated && wb.model.shell.light, "{name}");
            apply_scene(&mut wb);
            assert!(wb.model.shell.light, "{name}");
        }
    }
    let mut args = vec!["--scene".to_owned(), "highlights".to_owned()];
    assert!(!crate::initial_state(&mut args).model.shell.light);
}

#[test]
fn title_picker_never_connects_on_selection_and_locks_when_busy() {
    let mut rt = sized_app((960., 620.));
    click(&mut rt, "title-port");
    click(&mut rt, "title-refresh");
    click(&mut rt, "title-port-SIM:LOOP");
    assert_eq!(rt.state.model.tab().cfg.port, "SIM:LOOP");
    assert_eq!(rt.state.model.tab().status, Status::Closed);
    click(&mut rt, "title-connect");
    wait_for(&mut rt, Tab::connected);
    click(&mut rt, "title-port");
    assert!(rt.find("title-ports").is_none());
    event(&mut rt, Key::Function(5), Mods::NONE);
    wait_for(&mut rt, |t| t.status == Status::Closed);
    click(&mut rt, "theme");
    assert!(rt.state.model.shell.light);
    select(&mut rt, "主题");
    assert!(!rt.state.model.shell.light);
}

#[test]
fn palette_handles_groups_unicode_editing_and_both_dismissal_paths() {
    let mut rt = app();
    query(&mut rt, "   modbus rTu  ");
    assert!(rt.find("result-12").is_some());
    event(&mut rt, Key::Command('k'), CTRL);
    assert!(rt.state.model.palette.is_none());
    query(&mut rt, "口参");
    assert!(rt.find("result-2").is_some());
    event(&mut rt, Key::Command('k'), Mods { alt: true, ..CTRL });
    assert!(rt.state.model.palette.is_some());
    event(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.state.model.palette.is_none());
    query(&mut rt, "非匹配内容");
    event(&mut rt, Key::Down, Mods::NONE);
    event(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.model.palette.is_some());
    rt.pointer_down(36., 420.);
    rt.pointer_up(36., 420.);
    tick(&mut rt);
    assert!(rt.state.model.palette.is_none());
    assert_eq!(rt.state.model.layout.left_panel.as_deref(), Some("ports"));
    query(&mut rt, "导出");
    assert!(rt.find("result-export-txt").is_some() && rt.find("result-export-bin").is_some());
    event(&mut rt, Key::Escape, Mods::NONE);
    query(&mut rt, "清空");
    assert!(rt.find("result-clear").is_some());
    event(&mut rt, Key::Escape, Mods::NONE);
    select(&mut rt, "仅 RX");
    assert_eq!(rt.state.model.tab().direction, Some(false));
    select(&mut rt, "仅 tx");
    assert_eq!(rt.state.model.tab().direction, Some(true));
    select(&mut rt, "全部方向");
    assert_eq!(rt.state.model.tab().direction, None);
}

// Observe the UI boundary without opening dialogs or transmitting any data.
struct Recorder;
impl Controller for Recorder {
    fn setup(&mut self, _: &mut Model, _: rune::Waker) -> Result<(), String> {
        Ok(())
    }
    fn poll(&mut self, _: &mut Model, _: &mut rune::Tx) -> bool {
        false
    }
    fn handle(&mut self, m: &mut Model, action: Action) -> Result<(), String> {
        match action {
            Action::UseCommand(index, direct) => {
                m.note = format!("preset {index} {direct}");
                m.use_command(index);
            }
            Action::Slot(index, direct) => m.note = format!("slot {index} {direct}"),
            Action::Clear => m.note = "clear".into(),
            action => panic!("unexpected action {action:?}"),
        }
        Ok(())
    }
}

#[test]
fn palette_arrows_select_the_displayed_command_and_ime_cannot_send() {
    let mut rt = app();
    rt.state.driver = Box::new(Recorder);
    query(&mut rt, "AT");
    event(&mut rt, Key::Down, Mods::NONE);
    event(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.model.note, "preset 1 false");
    assert_eq!(rt.state.model.tab().input.text, "AT+GMR");
    rt.update(|s, _| s.model.tab_mut().status = Status::Open);
    query(&mut rt, "AT");
    event(&mut rt, Key::Down, Mods::NONE);
    event(&mut rt, Key::Up, Mods::NONE);
    event(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.model.note, "preset 0 true");
    query(&mut rt, "AT");
    click(&mut rt, "result-11");
    assert_eq!(rt.state.model.note, "preset 1 true");
    query(&mut rt, "AT");
    event(&mut rt, Key::Down, Mods::NONE);
    event(&mut rt, Key::Text("+GMR".into()), Mods::NONE);
    event(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.model.note, "preset 1 true");
    query(&mut rt, "");
    rt.ime(Ime::Preedit("qing".into(), Some((4, 4)), Vec::new()));
    tick(&mut rt);
    event(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.model.palette.is_some());
    rt.ime(Ime::Commit("清空".into()));
    tick(&mut rt);
    event(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.model.note, "clear");
}

#[test]
fn scrolling_past_eighty_results_keeps_keyboard_selection_visible() {
    let mut rt = sized_app((960., 620.));
    rt.state.driver = Box::new(Recorder);
    rt.update(|s, _| {
        let mut template = s.model.commands[0].clone();
        s.model.commands.clear();
        for n in 0..96 {
            template.id = format!("cmd-{n}");
            template.name = format!("自定义测试-{n:02}");
            s.model.commands.push(template.clone());
        }
    });
    query(&mut rt, "自定义测试");
    for _ in 0..83 {
        event(&mut rt, Key::Down, Mods::NONE);
    }
    for _ in 0..20 {
        tick(&mut rt);
    }
    let y = rt.find("result-93").expect("selected row mounted").1;
    assert!(y > rt.find("palette-input").unwrap().1 && y < 530., "y={y}");
    event(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.model.note, "preset 83 false");
}

#[test]
fn all_panel_and_slot_shortcuts_route_through_the_same_controls() {
    let mut rt = app();
    for (i, key) in [
        "ports",
        "commands",
        "transfer",
        "toggle-compose",
        "inspector",
        "scope",
        "autoreply",
        "sequence",
    ]
    .iter()
    .enumerate()
    {
        let before = rt.state.model.layout.clone();
        event(&mut rt, Key::Text((i + 1).to_string()), ALT);
        assert_ne!(rt.state.model.layout, before, "{key}");
        click(&mut rt, key);
        if i == 0 || matches!(i, 3..=5) {
            assert_eq!(rt.state.model.layout, before, "{key}");
        } else {
            assert!(rt.state.model.layout.left_panel.is_none());
        }
    }
    rt.state.driver = Box::new(Recorder);
    for (i, symbol) in "!@#$%^&*".chars().enumerate() {
        let number = char::from(b'1' + i as u8);
        event(&mut rt, Key::Command(number), CTRL);
        assert_eq!(rt.state.model.note, format!("slot {i} false"));
        for key in [Key::Command(number), Key::Command(symbol)] {
            rt.state.model.note.clear();
            event(
                &mut rt,
                key,
                Mods {
                    shift: true,
                    ..CTRL
                },
            );
            assert_eq!(rt.state.model.note, format!("slot {i} true"));
        }
    }
    event(&mut rt, Key::Command('1'), Mods { alt: true, ..CTRL });
    event(&mut rt, Key::Text("1".into()), Mods { alt: true, ..CTRL });
    event(&mut rt, Key::Command('!'), CTRL);
    assert_eq!(rt.state.model.note, "slot 7 true");
}

fn drag(rt: &mut Runtime<Workbench>, from: &str, to: &str, cancel: bool) {
    let (x, y) = rt.find(from).unwrap();
    let end = rt.find(to).unwrap().0;
    rt.pointer_down(x, y);
    rt.pointer_move(end, y);
    tick(rt);
    if cancel {
        event(rt, Key::Escape, Mods::NONE);
    }
    rt.pointer_up(end, y);
    tick(rt);
}

#[test]
fn reordering_and_context_menu_preserve_the_active_session() {
    let mut rt = app();
    click(&mut rt, "new");
    click(&mut rt, "new");
    rt.update(|s, _| s.model.tab_mut().input.replace_text("活动会话"));
    let active = rt.state.model.tab().id.clone();
    let first = rt.state.model.tabs[0].id.clone();
    drag(&mut rt, "tab-0", "tab-2", true);
    assert_eq!(rt.state.model.tabs[0].id, first);
    drag(&mut rt, "tab-0", "tab-2", false);
    assert_eq!(rt.state.model.tabs[2].id, first);
    assert_eq!(rt.state.model.tab().id, active);
    assert_eq!(rt.state.model.active, 1);
    assert_eq!(rt.state.model.tab().input.text, "活动会话");
    let (x, y) = rt.find("tab-2").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    tick(&mut rt);
    click(&mut rt, "tab-left");
    assert_eq!(rt.state.model.tabs[1].id, first);
    assert_eq!(rt.state.model.tab().id, active);
    let (x, y) = rt.find("tab-1").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    tick(&mut rt);
    click(&mut rt, "tab-close");
    assert_eq!(rt.state.model.tabs.len(), 2);
    assert_eq!(rt.state.model.tab().id, active);
}

#[test]
fn maximization_and_cancelled_resize_preserve_persisted_geometry() {
    let mut rt = sized_app((960., 620.));
    click(&mut rt, "inspector");
    click(&mut rt, "advanced");
    let before = rt.state.model.layout.clone();
    for (action, pane) in [
        ("max-plot", "plotter"),
        ("max-composer", "composer"),
        ("max-left", "left-panel"),
        ("max-right", "inspector-pane"),
        ("max-terminal", "terminal"),
    ] {
        click(&mut rt, "layout");
        click(&mut rt, action);
        assert!(rt.find(pane).is_some(), "{action}");
        assert!(rt.find("left-split").is_none());
        event(&mut rt, Key::Escape, Mods::NONE);
        assert!(rt.find("left-split").is_some());
        assert_eq!(rt.state.model.layout, before, "{action}");
    }
    drag(&mut rt, "left-split", "right-split", true);
    assert_eq!(rt.state.model.layout, before);
    click(&mut rt, "left-split");
    click(&mut rt, "left-split");
    assert!(rt.find("left-panel").is_some() && rt.find("terminal").is_none());
    event(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(rt.state.model.layout, before);
    event(&mut rt, Key::Function(11), Mods::NONE);
    assert!(rt.find("composer").is_none());
    click(&mut rt, "maximize");
    assert!(rt.find("payload").is_some());
    assert_eq!(rt.state.model.layout, before);
}

#[test]
fn notice_details_and_follow_actions_are_local_to_the_active_tab() {
    let mut rt = app();
    rt.update(|s, _| s.model.tab_mut().error = "模拟连接失败".repeat(40));
    tick(&mut rt);
    click(&mut rt, "notice");
    assert!(rt.find("copy-notice").is_some());
    click(&mut rt, "dismiss-notice");
    assert!(rt.find("notice").is_none());
    rt.update(|s, _| s.model.note = "模拟通知".into());
    tick(&mut rt);
    click(&mut rt, "notice");
    click(&mut rt, "copy-notice");
    assert_eq!(rt.state.model.note, "模拟通知");
    rt.update(|s, _| s.model.note.clear());
    tick(&mut rt);
    assert!(rt.find("notice-detail").is_none());
    event(&mut rt, Key::Function(11), Mods::NONE);
    assert!(rt.find("composer").is_none());
    event(&mut rt, Key::Escape, Mods::NONE);
    let before = rt.state.model.tab().cfg.follow;
    click(&mut rt, "status-follow");
    assert_ne!(rt.state.model.tab().cfg.follow, before);
    click(&mut rt, "follow");
    assert_eq!(rt.state.model.tab().cfg.follow, before);
}

#[test]
fn repeated_search_preserves_text_and_modal_keys_do_not_reach_the_composer() {
    let mut rt = app();
    click(&mut rt, "payload");
    event(&mut rt, Key::Command('f'), CTRL);
    event(&mut rt, Key::Text("loop".into()), Mods::NONE);
    event(&mut rt, Key::Command('f'), CTRL);
    assert_eq!(rt.state.model.tab().search.text, "loop");
    assert!(rt.find("filter").is_some());
    click(&mut rt, "payload");
    query(&mut rt, "回车");
    event(&mut rt, Key::Command('t'), CTRL);
    assert_eq!(rt.state.model.tabs.len(), 1);
    assert!(rt.state.model.tab().input.text.is_empty());
    event(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.state.model.palette.is_none());
    assert!(rt.find("filter").is_some());
    click(&mut rt, "payload");
    rt.ime(Ime::Preedit("ce".into(), Some((2, 2)), Vec::new()));
    tick(&mut rt);
    event(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.find("filter").is_some());
    rt.ime(Ime::Commit("测".into()));
    tick(&mut rt);
    event(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.find("filter").is_none());
    assert_eq!(rt.state.model.tab().input.text, "测");
}
