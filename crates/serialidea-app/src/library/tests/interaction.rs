//! Headless Rune interaction tests. All sessions use the isolated simulator.
use super::*;
use rune::{Env, Key, KeyEvent, Mods, Runtime, Titlebar};
use std::time::{Duration, Instant};

fn panel(name: &str, size: (f32, f32)) -> Runtime<Workbench> {
    let mut w = driver::workbench(true);
    w.model.layout.left_panel = Some(name.to_owned());
    w.model.layout.left_width = 220;
    w.model.layout.plotter_open = false;
    let mut rt = crate::spec()
        .with_state(w)
        .titlebar(Titlebar::new(44.))
        .headless_runtime(
            size,
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
    rt.frame(0.);
    rt
}

fn click(rt: &mut Runtime<Workbench>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}

fn drag_key(rt: &mut Runtime<Workbench>, from: &str, to: &str) {
    let (x0, y0) = rt.find(from).unwrap_or_else(|| panic!("missing {from}"));
    let (x1, y1) = rt.find(to).unwrap_or_else(|| panic!("missing {to}"));
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    rt.frame(1. / 60.);
    rt.pointer_move(x0, (y0 + y1) * 0.5);
    rt.frame(1. / 60.);
    rt.pointer_move(x1, y1);
    rt.frame(1. / 60.);
    rt.pointer_up(x1, y1);
    rt.frame(1. / 60.);
}

fn text(rt: &mut Runtime<Workbench>, key: &str, value: &str) {
    click(rt, key);
    rt.key(KeyEvent {
        key: Key::Text(value.into()),
        mods: Mods::NONE,
    });
    rt.frame(1. / 60.);
}

fn wait(rt: &mut Runtime<Workbench>, done: impl Fn(&Model) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(9);
    while !done(&rt.state.model) {
        assert!(
            Instant::now() < deadline,
            "{} {}",
            rt.state.model.note,
            rt.state.model.tab().error
        );
        std::thread::sleep(Duration::from_millis(10));
        rt.frame(1. / 60.);
    }
}

#[test]
fn load_and_direct_send_dispatch_distinct_actions_for_the_original_index() {
    use rune::{Tx, Waker};
    use serialidea_ui::Controller;
    struct Observe;
    impl Controller for Observe {
        fn setup(&mut self, _: &mut Model, _: Waker) -> Result<(), String> {
            Ok(())
        }
        fn poll(&mut self, _: &mut Model, _: &mut Tx) -> bool {
            false
        }
        fn handle(&mut self, m: &mut Model, action: Action) -> Result<(), String> {
            let Action::UseCommand(i, send) = action else {
                panic!("unexpected {action:?}");
            };
            m.note = format!("{i} {send}");
            Ok(())
        }
    }
    let mut rt = panel("commands", (1280., 800.));
    rt.update(|s, _| s.driver = Box::new(Observe));
    // Command sets start collapsed by default; expand Modbus RTU before clicking.
    assert!(rt.find("command-2").is_none());
    click(&mut rt, "group-2");
    click(&mut rt, "command-2");
    assert_eq!(rt.state.model.note, "2 false");
    click(&mut rt, "send-command-2");
    assert_eq!(rt.state.model.note, "2 true");
    click(&mut rt, "library-filter");
    text(&mut rt, "library-query", "gmr");
    click(&mut rt, "send-command-1");
    assert_eq!(rt.state.model.note, "1 true");
}

#[test]
fn search_reveals_collapsed_commands_and_right_click_saves_without_loading() {
    let mut rt = panel("commands", (1280., 800.));
    // Built-in default command set is permanently visible; all sets start collapsed.
    assert!(rt.find("group-default").is_some());
    assert!(rt.find("command-0").is_none());
    click(&mut rt, "library-filter");
    text(&mut rt, "library-query", " gmr ");
    assert!(rt.find("command-0").is_none());
    assert!(rt.find("command-2").is_none());
    click(&mut rt, "command-1");
    assert_eq!(rt.state.model.tab().input.text, "AT+GMR");
    let (x, y) = rt.find("slot-0").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1. / 60.);
    assert_eq!(rt.state.model.tab().cfg.presets[0], "AT+GMR");
    rt.update(|s, _| s.model.tab_mut().input.replace_text(""));
    rt.frame(1. / 60.);
    click(&mut rt, "store-0");
    assert!(!rt.state.model.note.is_empty());
    assert_eq!(rt.state.model.tab().cfg.presets[0], "AT+GMR");
    // Right-double-clicking an occupied slot clears it.
    let (x, y) = rt.find("slot-0").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1. / 60.);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1. / 60.);
    assert!(rt.state.model.tab().cfg.presets[0].is_empty());
    click(&mut rt, "library-filter");
    assert!(rt.find("command-1").is_none());
    click(&mut rt, "group-0");
    drag_key(&mut rt, "drag-command-0", "drag-command-1");
    assert_eq!(rt.state.model.commands[0].payload, "AT+GMR");
    // Test floating dropdowns in command edit form (mode, group, shortcut).
    click(&mut rt, "edit-command-0");
    click(&mut rt, "field-group-options");
    assert!(rt.find("form-group-menu").is_some());
    click(&mut rt, "form-group-0");
    assert_eq!(
        rt.state.model.editor.as_ref().unwrap().value(1),
        "默认指令集"
    );
    click(&mut rt, "wire-shortcut");
    assert!(rt.find("form-shortcut-menu").is_some());
    click(&mut rt, "wire-shortcut-2");
    assert_eq!(
        rt.state.model.editor.as_ref().unwrap().shortcut_slot,
        Some(2)
    );
    click(&mut rt, "wire-mode");
    assert!(rt.find("form-wire-mode-menu").is_some());
    click(&mut rt, "wire-mode-H");
    assert_eq!(
        rt.state.model.editor.as_ref().unwrap().wire,
        Some(('H', 'N', 0))
    );
    click(&mut rt, "submit-edit");
    assert!(rt.find("edit-error").is_some());
    click(&mut rt, "cancel-edit");
    assert_eq!(rt.state.model.commands[0].mode, 'T');

    // Bind Modbus command to slot #2 (Ctrl+2) and verify slot triggers with its wire format + right-double-click clears.
    click(&mut rt, "group-2");
    click(&mut rt, "edit-command-2");
    click(&mut rt, "wire-shortcut");
    click(&mut rt, "wire-shortcut-2");
    click(&mut rt, "submit-edit");
    assert_eq!(rt.state.model.commands[2].shortcut_slot, Some(2));
    click(&mut rt, "slot-1");
    assert_eq!(rt.state.model.tab().input.text, "01 03 00 00 00 0A");
    assert_eq!(rt.state.model.tab().cfg.send_mode, 'H');
    assert_eq!(rt.state.model.tab().cfg.checksum, 'C');
    let (x, y) = rt.find("slot-1").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1. / 60.);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1. / 60.);
    assert_eq!(rt.state.model.commands[2].shortcut_slot, None);
}

#[test]
fn small_panel_rule_defaults_modes_and_highlight_reset() {
    let mut rt = panel("autoreply", (960., 620.));
    click(&mut rt, "add-rule");
    let e = rt.state.model.editor.as_ref().unwrap();
    assert!(e.option);
    assert_eq!(e.value(4), "10");
    text(&mut rt, "field-2", "PING");
    text(&mut rt, "field-3", "PONG");
    for (key, wire) in [
        ("wire-mode-H", ('H', 'N', 0)),
        ("wire-mode-D", ('D', 'N', 0)),
        ("wire-mode-T", ('T', 'N', 1)),
    ] {
        click(&mut rt, "wire-mode");
        click(&mut rt, key);
        assert_eq!(rt.state.model.editor.as_ref().unwrap().wire, Some(wire));
    }
    click(&mut rt, "submit-edit");
    assert_eq!(rt.state.model.rules[2].name, "文本: PING");
    assert_eq!(rt.state.model.rules[2].group, "默认规则集");
    assert!(rt.state.model.rules[2].enabled);
    assert_eq!(rt.state.model.reply_group.as_deref(), Some("默认规则集"));
    rt.update(|s, _| s.model.toggle_panel("highlights"));
    rt.frame(1. / 60.);
    click(&mut rt, "toggle-highlights");
    click(&mut rt, "add-highlight");
    text(&mut rt, "field-0", "ALARM");
    click(&mut rt, "submit-edit");
    assert_eq!(rt.state.model.tab().highlights.rules[3].color, "blue");
    click(&mut rt, "reset-highlights");
    assert!(rt.state.model.tab().highlights.enabled);
    assert_eq!(rt.state.model.tab().highlights.compiled.len(), 3);
}

#[test]
fn editing_a_migrated_unknown_mode_requires_an_explicit_choice() {
    let mut rt = panel("autoreply", (1280., 800.));
    rt.update(|s, _| {
        let rule = &mut s.model.rules[0];
        rule.enabled = false;
        rule.match_mode = "unsupported".into();
    });
    rt.frame(1. / 60.);
    click(&mut rt, "reply-group-0");
    click(&mut rt, "edit-rule-0");
    click(&mut rt, "submit-edit");
    assert!(rt.find("edit-error").is_some());
    assert_eq!(rt.state.model.rules[0].match_mode, "unsupported");
    click(&mut rt, "edit-mode");
    click(&mut rt, "edit-mode-0");
    click(&mut rt, "submit-edit");
    assert_eq!(rt.state.model.rules[0].match_mode, "text");
    assert!(!rt.state.model.rules[0].enabled);
}

#[test]
fn reply_rule_sets_drill_down_and_group_toggle_preserve_rule_memory() {
    let mut rt = panel("autoreply", (1280., 800.));
    // Level 1 shows built-in default rule set + AT 调试 + Modbus RTU.
    assert!(rt.find("reply-group-default").is_some());
    assert!(rt.find("reply-group-0").is_some());
    assert!(rt.find("reply-group-1").is_some());

    // Toggle AT 调试 off on Level 1: remembers individual rule[0].enabled == true.
    click(&mut rt, "toggle-reply-group-0");
    assert!(!rt.state.model.rules[0].group_enabled);
    assert!(rt.state.model.rules[0].enabled);

    // Drill into AT 调试 (Level 2): shows paused banner and pre-fills group on Add Rule.
    click(&mut rt, "reply-group-0");
    assert_eq!(rt.state.model.reply_group.as_deref(), Some("AT 调试"));
    assert!(rt.find("reply-group-paused-banner").is_some());
    assert!(rt.find("rule-0").is_some());
    click(&mut rt, "toggle-reply-group-current");
    assert!(rt.state.model.rules[0].group_enabled);
    assert!(rt.find("reply-group-paused-banner").is_none());

    // Add a second rule inside AT 调试, then drag-reorder inside the group.
    click(&mut rt, "add-rule");
    assert_eq!(rt.state.model.editor.as_ref().unwrap().value(1), "AT 调试");
    text(&mut rt, "field-2", "VER");
    text(&mut rt, "field-3", "V1");
    click(&mut rt, "submit-edit");
    assert_eq!(rt.state.model.rules[2].group, "AT 调试");
    drag_key(&mut rt, "drag-rule-0", "drag-rule-2");
    assert_eq!(rt.state.model.rules[0].match_pattern, "01 03");
    assert_eq!(rt.state.model.rules[2].match_pattern, "AT");

    // Return to Level 1 overview.
    click(&mut rt, "reply-back");
    assert!(rt.state.model.reply_group.is_none());
    assert!(rt.find("reply-group-default").is_some());
}

#[test]
fn narrow_library_keeps_all_slots_visible_with_a_long_list() {
    let mut rt = panel("commands", (960., 620.));
    rt.update(|s, _| {
        for i in 0..40 {
            let mut cmd = s.model.commands[0].clone();
            cmd.id = format!("fixture-{i}");
            s.model.commands.push(cmd);
        }
        s.model.tab_mut().input.replace_text("测试");
    });
    rt.frame(1. / 60.);
    for i in 0..8 {
        let (x, y) = rt.find(&format!("slot-{i}")).unwrap();
        let (save_x, save_y) = rt.find(&format!("store-{i}")).unwrap();
        assert!(x < save_x && save_x < 290. && y < 620. && save_y < 620.);
    }
    click(&mut rt, "store-7");
    assert_eq!(rt.state.model.tab().cfg.presets[7], "测试");
}

#[test]
fn step_order_enablement_and_summary_are_bound_to_the_selected_sequence() {
    let mut rt = panel("sequence", (1280., 800.));
    // Starts on Level 1 sequence overview; drill into sequence 0.
    assert!(rt.find("sequence-0").is_some());
    assert!(rt.find("new-step").is_none());
    click(&mut rt, "sequence-0");
    assert!(rt.state.model.sequence_detail);
    drag_key(&mut rt, "drag-step-0", "drag-step-1");
    assert_eq!(rt.state.model.sequences[0].steps[0].id, "step-2");
    click(&mut rt, "toggle-step-0");
    assert!(!rt.state.model.sequences[0].steps[0].enabled);
    click(&mut rt, "sequence-back");
    assert!(!rt.state.model.sequence_detail);
    click(&mut rt, "new-sequence");
    assert!(rt.state.model.editor.as_ref().unwrap().option);
    click(&mut rt, "submit-edit");
    assert_eq!(rt.state.model.current_sequence, 1);
    assert!(rt.state.model.sequence_detail);
    click(&mut rt, "new-step");
    let form = rt.state.model.editor.as_ref().unwrap();
    assert_eq!(
        (form.value(3), form.value(4)),
        ("150".into(), "1000".into())
    );
    text(&mut rt, "field-1", "PING");
    text(&mut rt, "field-2", "PING");
    click(&mut rt, "submit-edit");
    assert_eq!(rt.state.model.sequences[1].steps[0].name, "步骤 1");
    rt.update(|s, _| {
        s.dispatch(Action::Choose("SIM:LOOP".into()));
        s.dispatch(Action::Connect);
    });
    wait(&mut rt, |m| m.tab().connected());
    click(&mut rt, "run");
    wait(&mut rt, |m| !m.tab().running && m.tab().sequence.is_some());
    assert_eq!(
        rt.state.model.tab().sequence.as_ref().unwrap().pass_count,
        1
    );
    assert!(rt.find("sequence-stats").is_some());
    click(&mut rt, "sequence-back");
    click(&mut rt, "sequence-0");
    assert!(rt.find("sequence-stats").is_none());
    assert!(rt.find("sequence-result").is_none());
    click(&mut rt, "sequence-back");
    click(&mut rt, "sequence-1");
    assert!(rt.find("sequence-result").is_some());
    click(&mut rt, "sequence-back");
    click(&mut rt, "library-filter");
    text(&mut rt, "library-query", "no such sequence");
    assert!(rt.find("sequence-empty").is_some());
    assert!(rt.find("sequence-1").is_none());
    click(&mut rt, "library-filter");
    click(&mut rt, "sequence-1");
    assert!(rt.find("sequence-result").is_some());
    click(&mut rt, "delete-step-0");
    assert!(rt.state.model.sequences[1].steps.is_empty());
    assert!(rt.find("sequence-result").is_none());
}

#[test]
fn loopback_reports_each_step_and_the_two_failure_policies() {
    use serialidea_core::automation::StepRunStatus;
    for (stop, loops) in [(false, 2), (true, 1)] {
        let mut rt = panel("sequence", (1280., 800.));
        rt.update(|s, _| {
            let mut seq = Editor::new(None, &["产测", "2"]);
            seq.option = stop;
            submit(s, seq, Action::SaveSequence);
            for (name, mode, expect) in [
                ("发送", 0, ""),
                ("文本", 0, "HELLO"),
                ("正则", 2, "HE[L]+O"),
                ("超时", 0, "NO_MATCH"),
            ] {
                let mut e = step(name, "HELLO", expect);
                e.mode = mode;
                e.fields[3].replace_text("30");
                e.fields[4].replace_text(if name == "超时" { "400" } else { "2000" });
                submit(s, e, Action::AddStep);
            }
            s.dispatch(Action::Choose("SIM:LOOP".into()));
            s.dispatch(Action::Connect);
        });
        wait(&mut rt, |m| m.tab().connected());
        click(&mut rt, "run");
        wait(&mut rt, |m| !m.tab().running && m.tab().sequence.is_some());
        let m = &rt.state.model;
        let result = m.tab().sequence.as_ref().unwrap();
        assert_eq!((result.current_loop, result.total_loops), (loops, 2));
        assert_eq!(result.pass_count, u64::from(loops) * 3);
        assert_eq!(result.fail_count, u64::from(loops));
        assert_eq!(m.tab().counter.tx, u64::from(loops) * 20);
        let steps = &m.sequences[1].steps;
        for step in &steps[..3] {
            assert_eq!(result.step_statuses[&step.id].status, StepRunStatus::Pass);
        }
        let failed = &result.step_statuses[&steps[3].id];
        assert_eq!(failed.status, StepRunStatus::Fail);
        assert_eq!(failed.detail.as_deref(), Some("超时 400ms"));
        assert!(rt.find("sequence-stats").is_some());
    }
}

#[test]
fn stopping_during_a_step_delay_keeps_its_pass_and_skips_the_next_step() {
    let mut rt = panel("sequence", (960., 620.));
    rt.update(|s, _| {
        let seq = &mut s.model.sequences[0];
        seq.loops = 0;
        seq.steps[0].expect_pattern.clear();
        seq.steps[0].delay_ms = 3_600_000;
        s.dispatch(Action::Choose("SIM:LOOP".into()));
        s.dispatch(Action::Connect);
    });
    wait(&mut rt, |m| m.tab().connected());
    click(&mut rt, "quick-run-0");
    wait(&mut rt, |m| {
        m.tab().running && m.tab().sequence.as_ref().is_some_and(|s| s.pass_count == 1)
    });
    click(&mut rt, "stop");
    wait(&mut rt, |m| !m.tab().running);
    let result = rt.state.model.tab().sequence.as_ref().unwrap();
    assert_eq!(result.summary, "已停止");
    assert_eq!(
        (result.current_loop, result.pass_count, result.fail_count),
        (1, 1, 0)
    );
    use serialidea_core::automation::StepRunStatus;
    assert_eq!(result.step_statuses["step-1"].status, StepRunStatus::Pass);
    assert_eq!(result.step_statuses["step-2"].status, StepRunStatus::Idle);
}

#[test]
fn running_sequence_keeps_stop_reachable_and_rejects_mutations_across_tabs() {
    let mut rt = panel("sequence", (960., 620.));
    rt.update(|s, _| {
        s.model.sequences[0].loops = 0;
        s.model.sequences[0].steps[0].expect_pattern = "NEVER".into();
        s.model.sequences[0].steps[0].timeout_ms = 3_600_000;
        s.dispatch(Action::Choose("SIM:LOOP".into()));
        s.dispatch(Action::Connect);
    });
    wait(&mut rt, |m| m.tab().connected());
    click(&mut rt, "sequence-0");
    click(&mut rt, "run");
    wait(&mut rt, |m| m.tab().running && m.tab().sequence.is_some());
    for key in [
        "new-sequence",
        "sequence-back",
        "edit-seq",
        "sequence-0",
        "toggle-step-0",
        "edit-step-0",
        "delete-step-0",
        "new-step",
        "drag-step-0",
    ] {
        assert!(rt.find(key).is_none(), "unexpected {key}");
    }
    rt.update(|s, _| {
        for action in [
            Action::DeleteStep(0),
            Action::MoveStep(1, 0),
            Action::ToggleStep(0),
            Action::SelectSequence(0),
            Action::DeleteSequence(0),
        ] {
            s.dispatch(action);
            assert!(!s.model.note.is_empty());
        }
        s.dispatch(Action::New);
        s.dispatch(Action::DeleteSequence(0));
        assert!(!s.model.note.is_empty());
        s.dispatch(Action::Switch(0));
        assert_eq!(s.model.sequences[0].steps.len(), 2);
    });
    rt.frame(1. / 60.);
    click(&mut rt, "stop");
    wait(&mut rt, |m| !m.tab().running);
    let state = rt.state.model.tab().sequence.as_ref().unwrap();
    assert_eq!(state.summary, "已停止");
    assert_eq!(state.pass_count + state.fail_count, 0);
    assert!(rt.find("new-step").is_some());
    let (_, second_status) = rt.find("status-step-2").unwrap();
    let (_, summary) = rt.find("sequence-stats").unwrap();
    assert!(second_status + 20. < summary);
}

#[test]
fn inline_group_rename_works_and_merges_for_command_sets_and_rule_sets() {
    // 1. Command sets: rename AT 调试 -> 调试集, preserving expanded state, then merge into Modbus RTU.
    let mut rt = panel("commands", (1280., 800.));
    click(&mut rt, "group-0");
    assert!(
        rt.state
            .model
            .editor
            .as_ref()
            .is_some_and(|e| e.expanded_groups.contains("AT 调试"))
    );
    let set_rename = |rt: &mut Runtime<Workbench>, value: &str| {
        rt.update(|s, _| {
            s.model.group_rename.as_mut().unwrap().2.replace_text(value);
        });
        rt.frame(1. / 60.);
    };
    click(&mut rt, "rename-group-0");
    assert!(rt.find("group-rename-input").is_some());
    set_rename(&mut rt, "调试集");
    click(&mut rt, "group-rename-ok");
    assert!(rt.state.model.group_rename.is_none());
    assert_eq!(rt.state.model.commands[0].group, "调试集");
    assert_eq!(rt.state.model.commands[1].group, "调试集");
    assert!(
        rt.state
            .model
            .editor
            .as_ref()
            .is_some_and(|e| e.expanded_groups.contains("调试集"))
    );
    // Merge into existing Modbus RTU group.
    click(&mut rt, "rename-group-0");
    set_rename(&mut rt, "Modbus RTU");
    click(&mut rt, "group-rename-ok");
    assert!(
        rt.state
            .model
            .commands
            .iter()
            .all(|c| c.group == "Modbus RTU")
    );
    // Built-in default command set cannot be renamed.
    rt.update(|s, _| {
        s.dispatch(Action::RenameCommandGroup(
            "默认指令集".into(),
            "新默认".into(),
        ));
        assert!(s.model.note.contains("默认指令集不可重命名"));
    });

    // 2. Reply rule sets: rename from Level 1, then rename from Level 2 and merge into Modbus RTU.
    let mut rt = panel("autoreply", (1280., 800.));
    click(&mut rt, "rename-reply-group-0");
    set_rename(&mut rt, "串口应答");
    click(&mut rt, "group-rename-ok");
    assert_eq!(rt.state.model.rules[0].group, "串口应答");
    // Drill into 串口应答 and rename from Level 2 header into Modbus RTU (which is disabled).
    rt.update(|s, _| s.model.rules[1].group_enabled = false);
    rt.frame(1. / 60.);
    click(&mut rt, "reply-group-0");
    assert_eq!(rt.state.model.reply_group.as_deref(), Some("串口应答"));
    click(&mut rt, "rename-reply-group-current");
    set_rename(&mut rt, "Modbus RTU");
    click(&mut rt, "group-rename-ok");
    assert_eq!(rt.state.model.reply_group.as_deref(), Some("Modbus RTU"));
    assert!(
        rt.state
            .model
            .rules
            .iter()
            .all(|r| r.group == "Modbus RTU" && !r.group_enabled)
    );
    // Built-in default rule set cannot be renamed.
    rt.update(|s, _| {
        s.dispatch(Action::RenameRuleGroup(
            "默认规则集".into(),
            "新默认".into(),
        ));
        assert!(s.model.note.contains("默认规则集不可重命名"));
    });
}

#[test]
fn right_sidebar_highlights_coexists_with_left_panel_and_color_dropdown() {
    let mut rt = panel("commands", (1280., 800.));
    click(&mut rt, "highlights");
    assert_eq!(
        rt.state.model.layout.left_panel.as_deref(),
        Some("commands")
    );
    assert_eq!(
        rt.state.model.layout.right_panel.as_deref(),
        Some("highlights")
    );
    assert!(rt.find("left-panel").is_some());
    assert!(rt.find("right-panel").is_some());

    // Filtering highlights does not affect left-panel commands.
    click(&mut rt, "hl-filter");
    text(&mut rt, "hl-query", "WARN");
    assert!(rt.find("hl-1").is_some());
    assert!(rt.find("hl-0").is_none());
    assert!(rt.find("group-0").is_some());
    click(&mut rt, "hl-filter");

    // Editing a highlight rule on the right opens color dropdown without turning left panel into a form.
    click(&mut rt, "edit-hl-0");
    assert!(rt.find("group-0").is_some());
    click(&mut rt, "edit-mode");
    assert!(rt.find("form-choice-menu").is_some());
    click(&mut rt, "edit-mode-2");
    click(&mut rt, "submit-edit");
    assert_eq!(rt.state.model.tab().highlights.rules[0].color, "green");
}
