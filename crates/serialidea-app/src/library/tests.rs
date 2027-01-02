use super::*;
use crate::driver;
use serialidea_ui::Workbench;

mod interaction;

fn submit(w: &mut Workbench, mut form: Editor, action: Action) {
    form.error.clear();
    w.model.open_library_form(form);
    w.dispatch(action);
    assert!(w.model.note.is_empty(), "{}", w.model.note);
    assert!(w.model.editor.as_ref().is_none_or(|e| !e.is_form()));
}

fn step(name: &str, payload: &str, expected: &str) -> Editor {
    let mut form = Editor::new(None, &[name, payload, expected, "200", "300"]);
    form.step = true;
    form.option = true;
    form.wire = Some(('T', 'N', 0));
    form
}

#[test]
fn invalid_input_keeps_edits_and_does_not_mutate_any_live_rule() {
    let mut w = driver::workbench(true);
    let mut command = Editor::new(Some(0), &["指令", "", "0"]);
    command.wire = Some(('H', 'N', 0));
    let mut rule = Editor::new(Some(0), &["", "AT 调试", "AT", "OK", "10001"]);
    rule.wire = Some(('T', 'N', 0));
    let mut regex = Editor::new(Some(0), &["(?<=a)b"]);
    regex.option = true;
    let mut bad_step = step("", "x", "(");
    bad_step.mode = 2;
    let mut short = step("", "x", "y");
    short.fields[4].replace_text("49");
    let mut oversized = step("", "x", "y");
    oversized.fields[3].replace_text("3600001");
    let mut bad_hex = step("", "x", "01 0");
    bad_hex.mode = 1;
    let mut decimal = Editor::new(None, &["", "", "A", "256", "0"]);
    decimal.wire = Some(('D', 'N', 0));
    let mut bad_mode = step("", "x", "ok");
    bad_mode.wire = Some(('?', 'N', 1));
    for (form, action) in [
        (command, Action::SaveCommand),
        (rule, Action::SaveRule),
        (decimal, Action::SaveRule),
        (regex, Action::SaveHighlight),
        (Editor::new(Some(0), &["", "10000"]), Action::SaveSequence),
        (bad_step, Action::AddStep),
        (bad_mode, Action::AddStep),
        (short, Action::AddStep),
        (oversized, Action::AddStep),
        (bad_hex, Action::AddStep),
        (step("", "   ", ""), Action::AddStep),
    ] {
        w.model.open_library_form(form);
        w.dispatch(action);
        assert!(!w.model.note.is_empty());
        assert_eq!(w.model.editor.as_ref().unwrap().error, w.model.note);
        assert_eq!(w.model.commands[0].payload, "AT");
        assert_eq!(w.model.rules[0].delay_ms, 10);
        assert_eq!(w.model.tab().highlights.revision, 0);
        assert_eq!(w.model.sequences[0].loops, 3);
        assert_eq!(w.model.sequences[0].steps.len(), 2);
    }
}

#[test]
fn re_enabling_invalid_legacy_entries_requires_repair() {
    let mut w = driver::workbench(true);
    w.model.rules[1].match_pattern = "1".into();
    let mut legacy = settings::default_highlights();
    legacy[0].enabled = false;
    legacy[0].pattern = "(".into();
    w.model.tab_mut().highlights = serialidea_ui::Highlights::new(legacy, true);
    w.model.sequences[0].steps[1].enabled = false;
    w.model.sequences[0].steps[1].expect_pattern = "00 0".into();
    for a in [
        Action::Rule(1),
        Action::ToggleHighlight(0),
        Action::ToggleStep(1),
    ] {
        w.dispatch(a);
        assert!(!w.model.note.is_empty());
    }
    assert!(!w.model.rules[1].enabled);
    assert!(!w.model.tab().highlights.rules[0].enabled);
    assert!(!w.model.sequences[0].steps[1].enabled);
    assert_eq!(w.model.tab().highlights.revision, 0);
}

#[test]
fn command_group_and_rule_edits_preserve_identity_counts_and_disabled_state() {
    let mut w = driver::workbench(true);
    w.dispatch(Action::MoveGroup(0, 2));
    w.dispatch(Action::MoveCommand(1, 2));
    assert_eq!(w.model.commands[0].group, "Modbus RTU");
    assert_eq!(w.model.commands[1].payload, "AT+GMR");
    let id = w.model.commands[1].id.clone();
    let mut cmd = Editor::new(Some(1), &["  调试  ", "", " 空 格 "]);
    cmd.wire = Some(('T', 'N', 0));
    cmd.shortcut_slot = Some(2);
    submit(&mut w, cmd, Action::SaveCommand);
    let c = &w.model.commands[1];
    assert_eq!(c.group, "默认指令集");
    assert_eq!(c.payload, " 空 格 ");
    assert_eq!(c.id, id);
    assert_eq!(c.shortcut_slot, Some(2));
    // Binding another command to the same slot automatically clears the previous holder.
    let mut other = Editor::new(Some(0), &["重绑", "Modbus RTU", "01 03"]);
    other.wire = Some(('H', 'C', 0));
    other.shortcut_slot = Some(2);
    submit(&mut w, other, Action::SaveCommand);
    assert_eq!(w.model.commands[0].shortcut_slot, Some(2));
    assert_eq!(w.model.commands[1].shortcut_slot, None);
    w.dispatch(Action::DeleteCommand(1));
    assert_eq!(w.model.commands.len(), 2);

    let id = w.model.rules[0].id.clone();
    w.model.tab_mut().hits.insert(id.clone(), 5);
    w.dispatch(Action::MoveRuleGroup(0, 1));
    assert_eq!(w.model.rules[0].group, "Modbus RTU");
    assert_eq!(w.model.rules[1].id, id);
    // Independent rule-set toggle preserves individual rule enabled states.
    w.dispatch(Action::ToggleRuleGroup("AT 调试".into()));
    assert!(!w.model.rules[1].group_enabled);
    assert!(w.model.rules[1].enabled);
    assert!(!w.model.rules[1].is_active());
    w.dispatch(Action::ToggleRuleGroup("AT 调试".into()));
    assert!(w.model.rules[1].is_active());
    let mut rule = Editor::new(Some(1), &["", "", "你好", "  世界  \r\n", "0"]);
    rule.option = true;
    rule.wire = Some(('T', 'N', 1));
    submit(&mut w, rule, Action::SaveRule);
    assert_eq!(w.model.rules[1].id, id);
    assert_eq!(w.model.rules[1].group, "默认规则集");
    assert_eq!(w.model.rules[1].name, "文本: 你好");
    assert_eq!(w.model.rules[1].reply_payload, "  世界  \r\n");
    assert_eq!(w.model.tab().hits[&id], 5);
    w.dispatch(Action::DeleteRule(1));
    assert!(w.model.tab().hits.is_empty());
    let id = w.model.tab().highlights.rules[0].id.clone();
    w.dispatch(Action::ToggleHighlight(0));
    w.dispatch(Action::MoveHighlight(0, 1));
    submit(
        &mut w,
        Editor::new(Some(1), &["FAIL"]),
        Action::SaveHighlight,
    );
    assert_eq!(w.model.tab().highlights.rules[1].id, id);
    assert!(!w.model.tab().highlights.rules[1].enabled);
    assert_eq!(w.model.tab().highlights.compiled.len(), 2);
    w.dispatch(Action::ToggleHighlight(1));
    assert_eq!(w.model.tab().highlights.compiled[1].id, id);
    w.dispatch(Action::DeleteHighlight(1));
    w.model.set_highlighting(false);
    w.dispatch(Action::ResetHighlights);
    assert!(w.model.tab().highlights.enabled);
    assert_eq!(w.model.tab().highlights.compiled.len(), 3);
    assert_eq!(w.model.tab().highlights.compiled[0].id, "hl-error");
}

#[test]
fn library_files_round_trip_and_failed_writes_keep_the_old_model() {
    use std::{env, fs, process::Command};
    const CHILD: &str = "SERIALIDEA_LIBRARY_TEST_HOME";
    if env::var_os(CHILD).is_none() {
        let root = env::temp_dir().join(format!(
            "serialidea-library-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let child = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "library::tests::library_files_round_trip_and_failed_writes_keep_the_old_model",
            ])
            .env(CHILD, &root)
            .env("APPDATA", &root)
            .env("LOCALAPPDATA", &root)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        let config = root.join("SerialIDEA");
        for name in [
            "commands.json",
            "autoreply.json",
            "highlights.json",
            "sequences.json",
        ] {
            assert!(config.join(name).is_file());
        }
        for item in fs::read_dir(&config).unwrap() {
            fs::remove_file(item.unwrap().path()).unwrap();
        }
        fs::remove_dir(config).unwrap();
        fs::remove_dir(root).unwrap();
        return;
    }
    let root = std::path::PathBuf::from(env::var_os(CHILD).unwrap());
    assert_eq!(env::var_os("APPDATA"), env::var_os(CHILD));
    assert_eq!(env::var_os("LOCALAPPDATA"), env::var_os(CHILD));
    let mut w = driver::workbench(true);
    // Only exercise the settings writer. Keep the simulator and never start
    // the hardware port monitor, even in this isolated child.
    w.model.isolated = false;
    let blocked = root.join("SerialIDEA");
    fs::write(&blocked, b"blocked").unwrap();
    w.model.set_highlighting(false);
    w.dispatch(Action::ResetHighlights);
    assert!(!w.model.note.is_empty());
    assert!(!w.model.tab().highlights.enabled);
    assert!(!w.model.highlight_defaults.enabled);
    assert_eq!(w.model.tab().highlights.revision, 0);
    let mut rule = Editor::new(None, &["", "", "PING", "PONG", "50"]);
    rule.wire = Some(('T', 'N', 0));
    rule.option = true;
    w.model.open_library_form(rule);
    w.dispatch(Action::SaveRule);
    assert!(!w.model.editor.as_ref().unwrap().error.is_empty());
    assert_eq!(w.model.rules.len(), 2);
    fs::remove_file(blocked).unwrap();
    w.dispatch(Action::SaveRule);
    assert!(w.model.editor.is_none());
    assert_eq!(settings::load_auto_replies()[2].name, "文本: PING");
    w.dispatch(Action::MoveCommand(0, 1));
    assert_eq!(settings::load_commands()[0].payload, "AT+GMR");
    w.dispatch(Action::MoveHighlight(2, 0));
    assert_eq!(settings::load_highlights()[0].id, "hl-ok");
    let mut seq = Editor::new(None, &["", "0"]);
    seq.option = true;
    submit(&mut w, seq, Action::SaveSequence);
    submit(&mut w, step("", "USB", "USB"), Action::AddStep);
    submit(&mut w, step("检查", "Test", ""), Action::AddStep);
    w.dispatch(Action::MoveStep(1, 0));
    w.dispatch(Action::ToggleStep(1));
    w.dispatch(Action::MoveSequence(1, 0));
    let loaded = settings::load_sequences();
    assert_eq!(loaded[0].name, "测试序列 2");
    assert!(loaded[0].stop_on_fail);
    assert_eq!(loaded[0].loops, 0);
    assert_eq!(loaded[0].steps[0].name, "检查");
    let step = &loaded[0].steps[1];
    assert_eq!(step.name, "步骤 1");
    assert!(!step.enabled);
    assert_eq!(step.expect_pattern, "USB");
    assert_eq!((step.timeout_ms, step.delay_ms), (300, 200));
    assert_eq!(w.model.current_sequence, 0);
    w.dispatch(Action::DeleteStep(0));
    assert_eq!(settings::load_sequences()[0].steps.len(), 1);
    w.dispatch(Action::DeleteSequence(0));
    assert_eq!(settings::load_sequences().len(), 1);
}

#[test]
fn simulated_split_replies_use_session_counts_and_actual_encoded_bytes() {
    use std::time::{Duration, Instant};

    fn wait_for_rx(w: &mut Workbench, expected: u64) {
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut tx = rune::Tx::default();
        while if expected == 0 {
            !w.model.tab().connected()
        } else {
            w.model.tab().counter.rx < expected
        } {
            assert!(Instant::now() < deadline, "{}", w.model.tab().error);
            std::thread::sleep(Duration::from_millis(5));
            w.poll(0., &mut tx);
        }
    }

    let mut w = driver::workbench(true);
    w.dispatch(Action::Choose("SIM:LOOP".into()));
    for (mode, pattern, reply, wire, delay) in [
        (0, "PING", "PONG", ('T', 'N', 0), "50"),
        (1, "AA 55", "01 02", ('H', 'X', 0), "0"),
        (2, r"ID=\d+", "65 66", ('D', 'N', 2), "0"),
    ] {
        let mut form = Editor::new(None, &["", "", pattern, reply, delay]);
        form.option = true;
        form.mode = mode;
        form.wire = Some(wire);
        submit(&mut w, form, Action::SaveRule);
    }
    w.dispatch(Action::AutoReply);
    w.dispatch(Action::Connect);
    wait_for_rx(&mut w, 0);
    for (data, expected) in [
        ("50 49", 2),
        ("4E 47", 8),
        ("AA", 9),
        ("55", 13),
        ("49 44 3D", 16),
        ("37", 20),
    ] {
        let t = w.model.tab_mut();
        t.cfg.send_mode = 'H';
        t.cfg.ending = 0;
        t.input.replace_text(data);
        w.dispatch(Action::Send);
        assert!(w.model.note.is_empty(), "{}", w.model.note);
        wait_for_rx(&mut w, expected);
    }
    let t = w.model.tab();
    assert_eq!(t.counter.rx, 20);
    assert_eq!(t.counter.tx, 20);
    let bytes = t
        .packets
        .iter()
        .filter(|p| !p.tx)
        .flat_map(|p| p.bytes.iter().copied())
        .collect::<Vec<_>>();
    assert_eq!(bytes, b"PINGPONG\xAA\x55\x01\x02\x03ID=7AB\n");
    for rule in &w.model.rules[2..] {
        assert_eq!(t.hits[&rule.id], 1);
    }
    w.dispatch(Action::New);
    assert!(!w.model.tab().auto_reply);
    assert!(w.model.tab().hits.is_empty());
    w.dispatch(Action::Switch(0));
    assert_eq!(w.model.tab().hits.len(), 3);
    w.dispatch(Action::ResetHits);
    assert!(w.model.tab().hits.is_empty());
    w.dispatch(Action::Connect);
}

#[test]
fn invalid_indices_fail_without_panicking_or_changing_the_library() {
    let mut bench = driver::workbench(true);
    for action in [
        Action::DeleteCommand(100),
        Action::MoveGroup(0, 100),
        Action::ToggleHighlight(100),
        Action::MoveRule(0, 100),
        Action::Rule(100),
        Action::SelectSequence(100),
        Action::DeleteSequence(100),
        Action::MoveStep(0, 100),
        Action::ToggleStep(100),
        Action::DeleteStep(100),
    ] {
        bench.dispatch(action);
        assert!(!bench.model.note.is_empty());
    }
    assert_eq!(bench.model.commands.len(), 3);
    assert_eq!(bench.model.sequences[0].steps.len(), 2);
}
