use super::*;
use serialidea_core::{codec::Packet, highlight::split_highlighted_text};
use serialidea_ui::Editor;
use std::sync::Arc;

// Only the ERROR span in this RX fixture can be red. Ignore antialiasing
// differences between fonts and inspect the actual memoized subtree.
fn has_red(rt: &mut Runtime<Workbench>, key: &str) -> bool {
    rt.capture_subtree_pixels(key)
        .unwrap()
        .with_rgba(|_, _, pixels| {
            pixels.as_chunks::<4>().0.iter().any(|&[r, g, b, a]| {
                a > 100 && r.saturating_sub(g) > 45 && r.saturating_sub(b) > 45
            })
        })
        .unwrap()
}

#[test]
fn identical_packet_ids_use_each_tabs_rules_in_rows_and_expanded_frames() {
    let mut rt = app();
    click(&mut rt, "new");
    rt.update(|s, _| {
        for t in &mut s.model.tabs {
            t.cfg.view_mode = 'T';
            t.push(Packet {
                id: 7,
                tx: false,
                time: "10:00:00".into(),
                bytes: b"ERROR".to_vec(),
            });
        }
    });
    tick(&mut rt);
    click(&mut rt, "highlight");
    assert!(has_red(&mut rt, "packet-7"));
    click(&mut rt, "edit-hl-0");
    rt.update(|s, _| {
        s.model.editor.as_mut().unwrap().fields[0].replace_text("ALARM");
    });
    tick(&mut rt);
    click(&mut rt, "submit-edit");
    assert!(!has_red(&mut rt, "packet-7"));
    click(&mut rt, "tab-0");
    click(&mut rt, "hl-1");
    // Both pages now have revision 1 and different compiled rules.
    assert_eq!(rt.state.model.tabs[0].highlights.revision, 1);
    assert_eq!(rt.state.model.tabs[1].highlights.revision, 1);
    assert!(has_red(&mut rt, "packet-7"));
    click(&mut rt, "tab-1");
    assert!(!has_red(&mut rt, "packet-7"));
    click(&mut rt, "edit-hl-0");
    assert_eq!(rt.state.model.editor.as_ref().unwrap().value(0), "ALARM");
    click(&mut rt, "cancel-edit");
    click(&mut rt, "expand-7");
    assert!(!has_red(&mut rt, "frame-body"));
    click(&mut rt, "tab-0");
    click(&mut rt, "expand-7");
    assert!(has_red(&mut rt, "frame-body"));
    click(&mut rt, "toggle-highlights");
    assert!(!has_red(&mut rt, "frame-body"));
    click(&mut rt, "tab-1");
    assert!(rt.state.model.tab().highlights.enabled);
    assert!(!has_red(&mut rt, "frame-body"));
    click(&mut rt, "reset-highlights");
    assert!(has_red(&mut rt, "frame-body"));
    click(&mut rt, "tab-0");
    assert!(!rt.state.model.tab().highlights.enabled);
    assert!(!rt.state.model.tab().highlights.rules[1].enabled);
    assert!(!has_red(&mut rt, "frame-body"));
}

#[test]
fn new_tabs_inherit_only_the_last_successful_edit_of_each_setting() {
    let mut w = driver::workbench(true);
    w.dispatch(Action::New);
    w.model.set_highlighting(false);
    w.dispatch(Action::Switch(0));
    let mut edit = Editor::new(Some(0), &[r"ALARM=\d+"]);
    edit.option = true;
    w.model.open_library_form(edit);
    w.dispatch(Action::SaveHighlight);
    assert!(w.model.note.is_empty(), "{}", w.model.note);
    let a = w.model.tab().highlights.clone();
    assert!(a.enabled);
    assert!(
        split_highlighted_text("ALARM=42", &a.compiled)
            .primary_color
            .is_some()
    );
    w.dispatch(Action::Switch(1));
    let b = &w.model.tab().highlights;
    assert!(!b.enabled);
    assert!(
        split_highlighted_text("ALARM=42", &b.compiled)
            .primary_color
            .is_none()
    );
    let mut invalid = Editor::new(Some(0), &["("]);
    invalid.option = true;
    w.model.open_library_form(invalid);
    w.dispatch(Action::SaveHighlight);
    assert!(!w.model.note.is_empty());
    w.dispatch(Action::New);
    let c = &w.model.tab().highlights;
    assert!(!c.enabled);
    assert!(Arc::ptr_eq(&a.rules, &c.rules));
    assert!(Arc::ptr_eq(&a.compiled, &c.compiled));
    w.dispatch(Action::Switch(1));
    w.model.set_highlighting(true);
    w.dispatch(Action::Close(0));
    w.dispatch(Action::New);
    let d = &w.model.tab().highlights;
    assert!(d.enabled);
    assert!(Arc::ptr_eq(&a.compiled, &d.compiled));
    w.dispatch(Action::DeleteHighlight(0));
    assert_eq!(w.model.tab().highlights.rules.len(), 2);
    assert_eq!(w.model.tabs[1].highlights.rules.len(), 3);
    assert!(!w.model.tabs[1].highlights.enabled);
}

#[test]
fn save_from_an_older_tab_keeps_the_last_edits() {
    use std::{env, fs, process::Command};
    const HOME: &str = "SERIALIDEA_HIGHLIGHT_TEST_HOME";
    let Some(root) = env::var_os(HOME) else {
        let root = env::temp_dir().join(format!(
            "serialidea-highlights-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let result = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::highlight_tabs::save_from_an_older_tab_keeps_the_last_edits",
            ])
            .env(HOME, &root)
            .env("APPDATA", &root)
            .env("LOCALAPPDATA", &root)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(root.join("SerialIDEA/highlights.json").is_file());
        assert!(root.join("SerialIDEA/rune.json").is_file());
        fs::remove_dir_all(root).unwrap();
        return;
    };
    assert_eq!(env::var_os("APPDATA").as_ref(), Some(&root));
    assert_eq!(env::var_os("LOCALAPPDATA").as_ref(), Some(&root));
    // Only load preferences in this child. Never set up a port monitor.
    let mut w = driver::workbench(false);
    w.dispatch(Action::Save);
    w.dispatch(Action::New);
    w.dispatch(Action::ToggleHighlight(0));
    w.model.set_highlighting(false);
    w.dispatch(Action::Switch(0));
    assert!(w.model.tab().highlights.enabled && w.model.tab().highlights.rules[0].enabled);
    w.dispatch(Action::Save);
    assert!(w.model.note.is_empty(), "{}", w.model.note);
    drop(w);
    let restored = driver::workbench(false);
    let saved = &restored.model.tab().highlights;
    assert!(!saved.enabled && !saved.rules[0].enabled);
    assert_eq!(saved.compiled.len(), 2);
}
