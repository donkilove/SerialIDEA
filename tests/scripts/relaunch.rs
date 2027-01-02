//! Exercise startup and the close action in fresh processes. Never call setup:
//! a normal Workbench would then start enumerating real serial devices.
use super::{Action, Status, Workbench, initial_state};
use serde_json::{Value, json};
use serialidea_core::settings::{self, Settings, WorkbenchLayout};
use serialidea_ui::Editor;
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::{self, Command},
    time::{SystemTime, UNIX_EPOCH},
};

const PHASE: &str = "SERIALIDEA_RELAUNCH_PHASE";

#[test]
fn placement_restores_unpositioned_layout_and_preserves_normal_bounds_when_minimized() {
    use crate::{centered_options, remember_placement};
    let mut layout = WorkbenchLayout {
        window_width: Some(1450),
        window_height: Some(890),
        ..Default::default()
    };
    let options = centered_options(&layout);
    assert_eq!(options.physical_size, Some((1450, 890)));
    assert_eq!(options.position, None);
    let mut p = rune::WindowPlacement {
        scale: 1.25,
        content_size: (1920, 1080),
        maximized: true,
        restore: Some(((-1710, 102), (1620, 840))),
        ..Default::default()
    };
    remember_placement(&mut layout, p);
    assert!(layout.window_maximized);
    assert_eq!(layout.window_x, Some(-1710));
    assert_eq!(layout.window_height, Some(840));
    let saved = layout.clone();
    p.minimized = true;
    p.maximized = false;
    p.restore = None;
    p.position = (-32000, -32000);
    remember_placement(&mut layout, p);
    assert_eq!(layout, saved);
    p.minimized = false;
    p.full_screen = true;
    remember_placement(&mut layout, p);
    assert_eq!(layout, saved);
    p.full_screen = false;
    p.position = (-110, 135);
    p.content_size = (1400, 970);
    remember_placement(&mut layout, p);
    assert!(!layout.window_maximized);
    assert_eq!(layout.window_x, Some(-110));
    assert_eq!(layout.window_y, Some(135));
    assert_eq!(layout.window_width, Some(1400));
    assert_eq!(layout.window_height, Some(970));
}
const FILES: [&str; 7] = [
    "settings.ini",
    "commands.json",
    "highlights.json",
    "autoreply.json",
    "sequences.json",
    "layout.json",
    "rune.json",
];

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn normal_exit_migrates_and_restores_preferences() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let qa = workspace.join("target/rune-qa");
    if let Ok(phase) = env::var(PHASE) {
        // Fail closed before constructing even a SessionManager: it loads rules too.
        let root = env::current_dir().unwrap();
        assert_eq!(root.parent(), Some(qa.as_path()));
        assert!(
            root.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("relaunch-")
        );
        for (key, dir) in [("APPDATA", "roaming"), ("LOCALAPPDATA", "local")] {
            assert_eq!(env::var_os(key).unwrap(), root.join(dir));
        }
        run_phase(&phase, &root.join("roaming"));
        assert!(fs::read_dir(root.join("local")).unwrap().next().is_none());
        println!("relaunch completed {phase}");
        return;
    }

    fs::create_dir_all(&qa).unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = qa.join(format!("relaunch-{}-{stamp}", process::id()));
    fs::create_dir(&root).unwrap();
    let _cleanup = Sandbox(root.clone());
    fs::create_dir(root.join("roaming")).unwrap();
    fs::create_dir(root.join("local")).unwrap();
    for phase in ["blocked", "migrate", "simulate", "restart", "recover"] {
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::relaunch::normal_exit_migrates_and_restores_preferences",
                "--nocapture",
                "--test-threads=1",
            ])
            .current_dir(&root)
            .env(PHASE, phase)
            .env("APPDATA", root.join("roaming"))
            .env("LOCALAPPDATA", root.join("local"))
            .output()
            .unwrap();
        // An outdated --exact filter would otherwise succeed with zero tests.
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains(&format!("relaunch completed {phase}")),
            "{phase} ({})\n{stdout}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

fn contents(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().into_string().unwrap(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .collect()
}

fn run_phase(phase: &str, roaming: &Path) {
    let old = roaming.join("ComTester");
    let current = roaming.join("SerialIDEA");
    if phase == "blocked" {
        seed_legacy(&old);
    }
    let original = contents(&old);
    match phase {
        "blocked" => {
            // A file where the new directory should be forces a deterministic write error.
            fs::write(&current, b"blocked").unwrap();
            let mut w = normal();
            w.dispatch(Action::DeleteCommand(0));
            assert!(w.model.note.contains("失败"), "{}", w.model.note);
            assert_eq!(w.model.commands[0].id, "legacy");
            w.model.tab_mut().baud.replace_text("9600");
            w.dispatch(Action::Save);
            assert!(
                w.model.note.contains("保存串口设置失败"),
                "{}",
                w.model.note
            );
            drop(w);
            assert_eq!(fs::read(&current).unwrap(), b"blocked");
            fs::remove_file(&current).unwrap();
        }
        "migrate" => migrate(&current),
        "simulate" => {
            let before = contents(&current);
            simulate();
            assert_eq!(contents(&current), before);
        }
        "restart" => {
            let mut w = restored();
            let first = contents(&current);
            // Commit a different second revision through the real writers so
            // every backup must contain the previous, fully restored version.
            delete_first_entries(&mut w);
            let mut expected = w.model.tab().cfg.clone();
            expected.baud = "4800".into();
            w.model.tab_mut().baud.replace_text("4800");
            w.model.tab_mut().interval.replace_text("invalid");
            w.model.tab_mut().header.replace_text("a");
            w.model.layout.left_width = 400;
            w.model.shell.light = false;
            // An explicit save reports incomplete fields only after flushing
            // the valid edits. Check disk before Drop can drain the queue.
            w.dispatch(Action::Save);
            for field in ["发送间隔", "帧头"] {
                assert!(w.model.note.contains(field), "{}", w.model.note);
            }
            assert_eq!(Settings::load(), expected);
            assert_eq!(settings::load_layout(), w.model.layout);
            drop(w);
            for name in FILES {
                let primary = current.join(name);
                assert_ne!(fs::read(&primary).unwrap(), first[name], "{name}");
                assert_eq!(
                    fs::read(current.join(format!("{name}.bak"))).unwrap(),
                    first[name],
                    "{name}"
                );
                fs::write(primary, b"{truncated").unwrap();
            }
        }
        "recover" => close(restored()),
        _ => panic!("unexpected phase {phase}"),
    }
    assert_eq!(contents(&old), original);
}

fn normal() -> Workbench {
    let w = initial_state(&mut Vec::new());
    assert!(!w.model.isolated);
    assert_eq!(w.model.tabs.len(), 1);
    assert_eq!(w.model.tab().status, Status::Closed);
    assert_eq!(w.model.tab().generation, 0);
    assert!(w.model.ports.iter().all(|p| p.name.starts_with("SIM:")));
    w
}

fn apply(w: &mut Workbench, action: Action) {
    w.dispatch(action);
    assert!(w.model.note.is_empty(), "{}", w.model.note);
}

fn close(mut w: Workbench) {
    // Same synchronous flush as main's on_close, followed by Driver/Store drop.
    apply(&mut w, Action::Save);
}

fn delete_first_entries(w: &mut Workbench) {
    apply(w, Action::DeleteCommand(0));
    apply(w, Action::DeleteHighlight(0));
    apply(w, Action::DeleteRule(0));
    apply(w, Action::DeleteSequence(0));
}

fn seed_legacy(old: &Path) {
    fs::create_dir(old).unwrap();
    // A partial, unversioned INI with the original boolean mode keys and
    // hex-encoded UTF-8 slot. The port is just a deliberately fictitious form value.
    fs::write(
        old.join("settings.ini"),
        concat!(
            "\u{feff}port=RELAUNCH-FIXTURE\r\nbaud=57600\r\nbits=7\r\n",
            "hex_send=true\r\nhex_view=true\r\npreset_0=E697A73D310D0A4154\r\n"
        ),
    )
    .unwrap();
    for (name, data) in legacy_json().as_object().unwrap() {
        fs::write(old.join(name), data.to_string()).unwrap();
    }
}

fn legacy_json() -> Value {
    let step = |id: &str| {
        json!({
            "id": id, "name": id, "enabled": true, "payload": id, "mode": "T",
            "checksum": "N", "ending": 1, "delayMs": 25, "expectMode": "text",
            "expectPattern": "OK", "timeoutMs": 800
        })
    };
    json!({
        "commands.json": [{"id":"legacy", "group":"诊断", "name":"旧指令",
            "payload":"AT", "mode":"T", "checksum":"N", "ending":1}],
        "highlights.json": [{"id":"mark", "pattern":"就绪", "isRegex":false,
            "color":"purple", "enabled":true}],
        "autoreply.json": [{"id":"ack", "name":"查询", "enabled":false,
            "matchMode":"text", "matchPattern":"PING", "replyPayload":"PONG",
            "replyMode":"T", "replyChecksum":"N", "replyEnding":2, "delayMs":35}],
        "sequences.json": [{"id":"check", "name":"自检", "loops":4,
            "stopOnFail":true, "steps":[step("AT"), step("ATI")]}],
        "layout.json": {"leftPanel":"commands", "leftWidth":310, "rightPanel":null,
            "rightWidth":330, "composerOpen":true, "composerHeight":205,
            "plotterOpen":false, "plotterHeight":260, "windowWidth":1300,
            "windowHeight":780, "windowMaximized":false}
    })
}

fn assert_libraries(w: &Workbench, expected: &Value) {
    assert_eq!(json!(w.model.commands), expected["commands.json"]);
    assert_eq!(
        json!(w.model.tab().highlights.rules.as_ref()),
        expected["highlights.json"]
    );
    let mut expected_replies = expected["autoreply.json"].clone();
    if let Some(list) = expected_replies.as_array_mut() {
        for item in list {
            if let Some(obj) = item.as_object_mut() {
                obj.entry("group").or_insert_with(|| json!("默认规则集"));
                obj.entry("groupEnabled").or_insert_with(|| json!(true));
            }
        }
    }
    assert_eq!(json!(w.model.rules), expected_replies);
    assert_eq!(json!(w.model.sequences), expected["sequences.json"]);
}

fn saved_layout() -> WorkbenchLayout {
    WorkbenchLayout {
        left_panel: Some("ports".into()),
        left_width: 365,
        right_panel: Some("inspector".into()),
        right_width: 355,
        composer_open: false,
        composer_height: 248,
        plotter_open: true,
        plotter_height: 324,
        window_width: Some(1480),
        window_height: Some(890),
        window_x: Some(-1510),
        window_y: Some(42),
        window_maximized: true,
    }
}

fn migrate(current: &Path) {
    let mut w = normal();
    let cfg = &w.model.tab().cfg;
    assert_eq!(cfg.port, "RELAUNCH-FIXTURE");
    assert_eq!(cfg.baud, "57600");
    assert_eq!(cfg.bits, "7");
    assert_eq!((cfg.send_mode, cfg.view_mode), ('H', 'H'));
    assert_eq!(cfg.presets[0], "旧=1\r\nAT");
    let legacy = legacy_json();
    assert_libraries(&w, &legacy);
    // A size-only legacy layout survives in the model. main needs both
    // coordinates too before it can pass a placement to a native window.
    assert_eq!(
        w.model.layout,
        serde_json::from_value::<WorkbenchLayout>(legacy["layout.json"].clone()).unwrap()
    );
    assert!(!current.exists());

    let mut edit = Editor::new(Some(0), &["旧指令", "诊断", "AT+GMR"]);
    edit.wire = Some(('T', 'N', 1));
    w.model.open_library_form(edit);
    apply(&mut w, Action::SaveCommand);
    apply(&mut w, Action::ToggleHighlight(0));
    apply(&mut w, Action::Rule(0));
    apply(&mut w, Action::MoveStep(0, 1));
    w.model.tab_mut().input.replace_text("重启=2\r\nAT");
    w.dispatch(Action::StoreSlot(7));
    assert_eq!(w.model.tab().cfg.presets[7], "重启=2\r\nAT");

    let t = w.model.tab_mut();
    t.baud.replace_text(" 230400 ");
    t.interval.replace_text("125");
    t.timeout.replace_text("64");
    t.header.replace_text("aa55");
    t.footer.replace_text("0d0a");
    t.cfg.stop = "2".into();
    t.cfg.parity = 'E';
    t.cfg.flow = 'H';
    t.cfg.send_mode = 'D';
    t.cfg.view_mode = 'S';
    t.cfg.checksum = 'X';
    t.cfg.text_encoding = "gb18030".into();
    t.cfg.ending = 0;
    t.cfg.frame_mode = 'R';
    t.cfg.follow = false;
    t.cfg.show_time = false;
    t.cfg.auto_reconnect = false;
    t.cfg.escape_text = true;
    apply(&mut w, Action::New);
    assert!(!w.model.tab().virtual_port());
    assert!(w.model.tab().cfg.port.is_empty());
    w.model.tab_mut().baud.replace_text("921600");
    w.model.shell.light = true;
    w.model.set_highlighting(false);
    w.model.advanced = true;
    w.model.layout = saved_layout();
    w.model.layout.left_panel = Some("highlights".into());
    // Leave the final drag unpolled so only the close action sees it.
    w.model.layout.left_width = 320;
    w.poll(0., &mut rune::Tx::default());
    w.model.layout.left_width = 365;
    close(w);

    let ini = fs::read_to_string(current.join("settings.ini")).unwrap();
    for line in [
        "schema_version=1",
        "send_mode=D",
        "view_mode=S",
        "preset_0=E697A73D310D0A4154",
        "preset_7=E9878DE590AF3D320D0A4154",
    ] {
        assert!(ini.lines().any(|l| l == line), "{line}");
    }
    // Older clients rewrite layout.json, so the three native preferences
    // need to remain independent of the shared geometry.
    let read_json = |name: &str| {
        serde_json::from_slice::<Value>(&fs::read(current.join(name)).unwrap()).unwrap()
    };
    assert_eq!(read_json("layout.json"), json!(saved_layout()));
    assert_eq!(
        read_json("rune.json"),
        json!({"light": true, "highlighting": false, "advanced": true})
    );
}

fn restored() -> Workbench {
    let w = normal();
    let t = w.model.tab();
    let mut expected = Settings {
        port: "RELAUNCH-FIXTURE".into(),
        baud: "230400".into(),
        bits: "7".into(),
        stop: "2".into(),
        parity: 'E',
        flow: 'H',
        send_mode: 'D',
        view_mode: 'S',
        checksum: 'X',
        text_encoding: "gb18030".into(),
        ending: 0,
        frame_mode: 'R',
        frame_timeout_ms: 64,
        frame_header: "AA 55".into(),
        frame_footer: "0D 0A".into(),
        interval_ms: 125,
        follow: false,
        show_time: false,
        auto_reconnect: false,
        escape_text: true,
        ..Settings::default()
    };
    expected.presets[0] = "旧=1\r\nAT".into();
    expected.presets[7] = "重启=2\r\nAT".into();
    assert_eq!(t.cfg, expected);
    assert_eq!(t.baud.text, "230400");
    assert_eq!(t.interval.text, "125");
    assert_eq!(t.timeout.text, "64");
    assert_eq!(t.header.text, "AA 55");
    assert_eq!(t.footer.text, "0D 0A");
    assert!(!t.auto_send && !t.auto_reply && !t.running && t.input.text.is_empty());
    assert_eq!(w.model.layout, saved_layout());
    assert!(w.model.shell.light && !w.model.tab().highlights.enabled && w.model.advanced);
    let mut files = legacy_json();
    files["commands.json"][0]["payload"] = json!("AT+GMR");
    files["highlights.json"][0]["enabled"] = json!(false);
    files["autoreply.json"][0]["enabled"] = json!(true);
    files["sequences.json"][0]["steps"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    assert_libraries(&w, &files);
    w
}

fn simulate() {
    let mut w = initial_state(&mut vec!["--simulate=idle".into()]);
    let m = &w.model;
    assert!(m.isolated);
    assert_eq!(m.tab().status, Status::Closed);
    assert_eq!(
        m.tab().cfg,
        Settings {
            port: "SIM:WAVE".into(),
            frame_mode: 'N',
            ..Settings::default()
        }
    );
    assert!(!m.shell.light && m.tab().highlights.enabled && !m.advanced);
    assert_eq!(m.layout.window_x, None);
    assert_eq!(m.layout.window_width, None);
    assert!(!m.layout.window_maximized);
    assert_libraries(
        &w,
        &json!({
            "commands.json": settings::default_commands(),
            "highlights.json": settings::default_highlights(),
            "autoreply.json": settings::default_auto_replies(),
            "sequences.json": settings::default_sequences(),
        }),
    );
    delete_first_entries(&mut w);
    w.model.tab_mut().input.replace_text("simulation only");
    w.dispatch(Action::StoreSlot(7));
    assert_eq!(w.model.tab().cfg.presets[7], "simulation only");
    w.model.layout.left_width = 410;
    w.model.advanced = true;
    close(w);
}
