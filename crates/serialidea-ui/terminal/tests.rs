use super::{state::Selection, *};
use crate::{Controller, Tab};
use rune::{AppSpec, Env, Key, KeyEvent, Mods, Runtime, Waker};
use serialidea_core::{
    codec::{LIMIT, Packet},
    settings::Settings,
};

fn tab() -> Tab {
    Tab::new(
        "fixture".into(),
        Settings {
            view_mode: 'T',
            show_time: true,
            follow: true,
            text_encoding: "utf-8".into(),
            ..Settings::default()
        },
    )
}

fn packet(id: u64, data: &[u8]) -> Packet {
    Packet {
        id,
        tx: id.is_multiple_of(2),
        time: format!("14:20:05.{:03}", id % 1000),
        bytes: data.to_vec(),
    }
}

fn feed(t: &mut Tab, ids: impl Iterator<Item = u64>) {
    for id in ids {
        t.push(packet(id, format!("CH={id} OK").as_bytes()));
    }
}

fn filter(t: &mut Tab, query: &str, regex: bool) {
    t.regex = regex;
    t.search = TextEdit::new(query);
    assert!(t.sync_filter(false));
    assert!(!t.sync_filter(false));
}

fn ids(t: &Tab) -> Vec<u64> {
    t.visible().iter().map(|p| p.id).collect()
}

fn raw_tab(encoding: &str) -> Tab {
    let mut t = tab();
    t.cfg.frame_mode = 'R';
    t.cfg.text_encoding = encoding.into();
    t.sync_filter(false);
    t
}

#[test]
fn view_export_owns_original_decoding_and_format_after_filter_change_and_clear() {
    let mut t = raw_tab("gb18030");
    t.push(packet(1, &[0xce]));
    t.push(packet(2, b"ignore"));
    t.push(packet(3, &[0xc2]));
    filter(&mut t, "温", false);
    let raw = t.view_snapshot();
    t.cfg.view_mode = 'H';
    t.cfg.show_time = false;
    filter(&mut t, "C2", false);
    let hex = t.view_snapshot();
    t.clear(3);
    drop(t);
    let (text, bytes) = std::thread::spawn(move || {
        (
            raw.lines().collect::<String>(),
            hex.lines().collect::<String>(),
        )
    })
    .join()
    .unwrap();
    assert_eq!(text, "[14:20:05.003] RX  温\n");
    assert_eq!(bytes, "RX  C2\n");
}

#[test]
fn gbk_simulator_defaults_to_readable_lines_only_when_entering_the_device() {
    let mut t = tab();
    t.cfg.port = "SIM:GBK".into();
    t.cfg.view_mode = 'H';
    t.cfg.frame_mode = 'I';
    t.sync_filter(false);
    assert_eq!(t.config().unwrap().frame_mode, 'N');
    assert_eq!(t.cfg.view_mode, 'T');
    assert_eq!(t.cfg.text_encoding, "gb18030");
    t.push(rx(1, b"\xce\xc2\xb6\xc8\r\n"));
    assert_eq!(t.body(&t.packets[0]), "温度\\r\\n");
    t.clear(1);
    t.cfg.frame_mode = 'R';
    t.sync_filter(false);
    t.push(rx(2, b"\xce"));
    t.push(rx(3, b"\xc2"));
    assert_eq!(t.config().unwrap().frame_mode, 'R');
    assert_eq!(t.body(&t.packets[1]), "温");
    t.cfg.view_mode = 'D';
    t.sync_filter(false);
    assert_eq!(t.cfg.view_mode, 'D');
    t.cfg.port = "SIM:LOOP".into();
    t.sync_filter(false);
    assert_eq!(t.cfg.text_encoding, "utf-8");
    assert_eq!(t.cfg.frame_mode, 'R');
}

fn rx(id: u64, bytes: &[u8]) -> Packet {
    Packet {
        tx: false,
        ..packet(id, bytes)
    }
}

#[test]
fn split_characters_are_decoded_once_in_the_completing_packet_without_modifying_bytes() {
    for (encoding, bytes, expected) in [
        ("gb18030", &b"\xce\xc2\xb6\xc8=23\r\n"[..], "温度=23\\r\\n"),
        ("utf-8", "温度🌡=23\r\n".as_bytes(), "温度🌡=23\\r\\n"),
    ] {
        for split in 1..bytes.len() {
            let mut t = raw_tab(encoding);
            t.push(rx(1, &bytes[..split]));
            t.push(packet(2, b"TX"));
            t.push(rx(3, &bytes[split..]));
            let before = t.body(&t.packets[0]);
            let after = t.body(&t.packets[2]);
            assert_eq!(format!("{before}{after}"), expected);
            assert_eq!(t.packets[0].bytes, bytes[..split]);
            assert_eq!(t.packets[2].bytes, bytes[split..]);
            assert_eq!(t.body(&t.packets[1]), "TX");
            filter(&mut t, "温度", false);
            assert_eq!(ids(&t), [if before.contains("温度") { 1 } else { 3 }]);
            filter(&mut t, "温度", true);
            assert_eq!(
                t.visible().len(),
                usize::from(before.contains("温度") || after.contains("温度"))
            );
        }
    }
}

#[test]
fn raw_search_handles_interleaved_directions_freezing_and_connection_boundaries() {
    let mut t = raw_tab("gb18030");
    filter(&mut t, "温度OK", false);
    t.push(rx(1, b"\xce"));
    t.push(packet(2, b"\xb6"));
    t.push(rx(3, b"\xc2"));
    t.push(packet(4, b"\xc8"));
    t.push(rx(5, b"\xb6"));
    t.freeze();
    t.push(rx(6, b"\xc8o"));
    t.push(rx(7, b"K"));
    assert!(t.visible().is_empty());
    assert_eq!(t.body(&t.rows()[3]), "度");
    assert_eq!(t.body(&t.rows()[2]), "温");
    t.freeze();
    assert_eq!(ids(&t), [7]);
    assert_eq!(t.raw.as_ref().unwrap().prefix_hit(7), 1);
    filter(&mut t, "温度", false);
    assert_eq!(ids(&t), [6]);
    assert_eq!(t.raw.as_ref().unwrap().prefix_hit(6), "度".len());
    t.cfg.view_mode = 'H';
    t.sync_filter(false);
    assert!(t.visible().is_empty());
    t.cfg.view_mode = 'T';
    t.sync_filter(false);
    assert_eq!(ids(&t), [6]);
    t.clear(1);
    t.push(rx(8, b"\xce\xc2"));
    t.push(rx(10, b"\xb6\xc8"));
    t.push(rx(11, b"\xce\xc2"));
    t.generation += 1;
    t.push(rx(12, b"\xb6\xc8"));
    t.push(rx(13, b"\xce"));
    t.reconnect_count += 1;
    t.push(rx(14, b"\xc2\xb6\xc8\r\n"));
    assert!(t.visible().is_empty());
    t.freeze();
    t.cfg.view_mode = 'H';
    t.sync_filter(false);
    t.cfg.view_mode = 'T';
    t.sync_filter(false);
    assert!(t.visible().is_empty());
    t.freeze();
    assert!(t.visible().is_empty());
    t.push(rx(15, b"\xce\xc2\xb6\xc8"));
    assert_eq!(ids(&t), [15]);
}

#[test]
fn expired_raw_prefix_invalidates_only_dependent_rows_and_keeps_other_matches() {
    let mut t = raw_tab("utf-8");
    filter(&mut t, "abc", false);
    t.push(rx(1, b"a"));
    t.push(packet(2, b"abc"));
    t.push(rx(3, b"bc"));
    t.push(packet(4, b"abc"));
    assert_eq!(ids(&t), [2, 3, 4]);
    t.select(3);
    t.interaction.expanded = Some(3);
    t.interaction.selection = Some(Selection { anchor: 3, head: 4 });
    t.toggle_bookmark(3);
    let stream = t.stream_id;
    feed(&mut t, 5..=LIMIT as u64 + 1);
    assert_eq!(ids(&t), [2, 4]);
    assert_ne!(stream, t.stream_id);
    assert_eq!(t.selection(), Some(Selection::single(4)));
    assert!(t.selected.is_none());
    assert!(t.interaction.expanded.is_none());
    assert!(t.raw.as_ref().unwrap().get(1).is_none());
    assert_eq!(t.raw.as_ref().unwrap().prefix_hit(3), 0);
    assert!(t.interaction.bookmarks.contains(&3));
    filter(&mut t, "", false);
    assert_eq!(t.neighbor(false, true), Some(3));
    feed(&mut t, LIMIT as u64 + 2..=LIMIT as u64 + 3);
    assert!(t.interaction.bookmarks.is_empty());
}

#[test]
fn partial_raw_rollover_keeps_decoded_suffix_and_clips_the_frozen_selection() {
    let mut t = raw_tab("gb18030");
    let n = LIMIT as u64;
    t.push(rx(1, b"\xce"));
    t.push(rx(2, b"\xc2"));
    feed(&mut t, 3..n);
    t.push(rx(n, b"\xb6"));
    t.interaction.selection = Some(Selection { anchor: 4, head: 1 });
    t.freeze();
    t.push(rx(n + 1, b"\xc8"));
    assert_eq!(t.selected_rows().len(), 4);
    t.freeze();
    assert_eq!(t.selection(), Some(Selection { anchor: 4, head: 2 }));
    assert_eq!(t.body(t.rows().front().unwrap()), "温");
    assert_eq!(t.body(t.rows().back().unwrap()), "度");
    filter(&mut t, "温", false);
    assert_eq!(ids(&t), [2]);
    t.freeze();
    feed(&mut t, n + 2..=2 * n + 1);
    t.freeze();
    assert!(t.visible().is_empty());
    assert!(t.raw.as_ref().unwrap().get(2).is_none());
}

#[test]
fn raw_text_handles_a_packet_larger_than_the_analysis_window() {
    let mut t = raw_tab("utf-8");
    let payload = "温度🌡".repeat(14000);
    t.push(rx(1, payload.as_bytes()));
    assert_eq!(t.body(&t.packets[0]), payload);
    t.push(rx(2, b"\0\n"));
    assert_eq!(t.body(&t.packets[1]), r"\0\n");
}

#[test]
fn filter_compiles_once_handles_errors_metadata_encodings_and_split_columns() {
    let mut t = tab();
    t.push(packet(1, b"AA.X"));
    t.push(packet(2, b"aa2x"));
    t.push(packet(3, &[0xD6, 0xD0]));
    filter(&mut t, "aa.x", false);
    assert_eq!(ids(&t), [1]);
    filter(&mut t, r"^aa\dx$", true);
    assert_eq!(ids(&t), [2]);
    let stream = t.stream_id;
    t.push(packet(4, b"AA4X"));
    assert_eq!(ids(&t), [2, 4]);
    assert_eq!(t.stream_id, stream);
    filter(&mut t, "(?<=a)b", true);
    assert!(t.filter.error().is_some());
    t.push(packet(5, b"ab"));
    assert!(t.visible().is_empty());
    filter(&mut t, "05.003", false);
    assert_eq!(ids(&t), [3]);
    filter(&mut t, "^rx$", true);
    assert_eq!(ids(&t), [1, 3, 5]);
    t.direction = Some(true);
    t.sync_filter(false);
    assert!(t.visible().is_empty());
    t.direction = None;
    filter(&mut t, "中", false);
    assert!(t.visible().is_empty());
    t.cfg.text_encoding = "gb18030".into();
    t.sync_filter(false);
    assert_eq!(ids(&t), [3]);
    t.cfg.view_mode = 'S';
    filter(&mut t, "^aa4x$", true);
    assert_eq!(ids(&t), [4]);
    filter(&mut t, "D6 D0", false);
    assert_eq!(ids(&t), [3]);
    assert_eq!(t.copy_log(), "[14:20:05.003] RX  D6 D0  |  ..\n");
    t.cfg.show_time = false;
    assert_eq!(t.copy_log(), "RX  D6 D0  |  ..\n");
}

#[test]
fn filtered_eviction_clips_both_ends_and_freeze_keeps_the_snapshot_independent() {
    let mut t = tab();
    let n = LIMIT as u64;
    t.direction = Some(false);
    t.sync_filter(false);
    feed(&mut t, 1..=n);
    t.select(1);
    t.interaction.selection = Some(Selection { anchor: 5, head: 1 });
    t.interaction.expanded = Some(1);
    t.toggle_bookmark(1);
    t.toggle_bookmark(5);
    feed(&mut t, n + 1..=n + 2);
    assert_eq!(t.evicted_rows, 1);
    assert_eq!(
        t.selected_rows().iter().map(|p| p.id).collect::<Vec<_>>(),
        [3, 5]
    );
    assert_eq!(t.interaction.bookmarks.len(), 1);
    assert!(t.selected.is_none());
    assert!(t.interaction.expanded.is_none());
    t.interaction.selection = Some(Selection { anchor: 3, head: 5 });
    t.push(packet(n + 3, b"OK"));
    assert_eq!(t.selection(), Some(Selection::single(5)));
    t.select(5);
    t.freeze();
    let stream = t.stream_id;
    t.scroll_pending = false;
    feed(&mut t, n + 4..=2 * n + 3);
    assert_eq!(t.evicted_rows, 2);
    assert_eq!(stream, t.stream_id);
    assert!(!t.scroll_pending);
    assert_eq!(t.selected_rows()[0].id, 5);
    assert_eq!(t.neighbor(false, true), Some(5));
    assert_eq!(t.visible().front().unwrap().id, 5);
    t.freeze();
    assert!(t.scroll_pending);
    assert_ne!(stream, t.stream_id);
    assert_eq!(t.visible().len(), LIMIT / 2);
    assert_eq!(t.evicted_rows, 0);
    assert_eq!(t.visible().front().unwrap().id, n + 5);
    assert!(t.selection().is_none());
    assert!(t.interaction.bookmarks.is_empty());
    t.select(n + 5);
    t.toggle_bookmark(n + 5);
    t.freeze();
    t.clear(7);
    assert_eq!(t.epoch, 7);
    assert!(t.visible().is_empty() && t.selection().is_none());
    assert!(t.frozen.is_none() && t.interaction.bookmarks.is_empty());
}

#[test]
fn a_broader_filter_never_inserts_frames_into_a_previous_drag() {
    let mut t = tab();
    t.direction = Some(true);
    t.sync_filter(false);
    feed(&mut t, 1..=10);
    t.interaction.selection = Some(Selection { anchor: 2, head: 8 });
    assert_eq!(t.selected_rows().len(), 4);
    t.direction = None;
    t.sync_filter(false);
    assert!(t.selected_rows().is_empty());
    t.toggle_bookmark(3);
    t.toggle_bookmark(8);
    assert_eq!(t.neighbor(true, true), Some(8));
    t.select(8);
    assert_eq!(t.neighbor(false, true), Some(3));
    t.direction = Some(false);
    t.sync_filter(false);
    assert_eq!(t.neighbor(true, true), Some(3));
    assert_eq!(t.interaction.bookmarks.len(), 2);
}

// The actual workbench poll and Rune input pipeline, without session setup,
// serial I/O, persisted settings, native windows or the system clipboard.
struct Offline;
impl Controller for Offline {
    fn setup(&mut self, _: &mut Model, _: Waker) -> Result<(), String> {
        Ok(())
    }
    fn poll(&mut self, _: &mut Model, _: &mut Tx) -> bool {
        false
    }
    fn handle(&mut self, m: &mut Model, action: Action) -> Result<(), String> {
        match action {
            Action::Clear => m.tab_mut().clear(1),
            _ => panic!("unexpected action {action:?}"),
        }
        Ok(())
    }
}

fn runtime(t: Tab, size: (f32, f32)) -> Runtime<Workbench> {
    let highlight_defaults = t.highlights.clone();
    let model = Model {
        replay_name: None,
        replay_loading: false,
        inspection: Default::default(),
        skipped_batches: 0,
        shell: Default::default(),
        tabs: vec![t],
        active: 0,
        reveal_tab: false,
        ports: vec![],
        isolated: true,
        layout: Default::default(),
        commands: vec![],
        rules: vec![],
        sequences: vec![],
        highlight_defaults,
        note: String::new(),
        palette: None,
        picker: None,
        editor: None,
        highlight_filter: None,
        group_rename: None,
        reply_group: None,
        current_sequence: 0,
        sequence_detail: false,
        advanced: false,
    };
    let spec = AppSpec {
        poll: Some(Workbench::poll),
        on_key: Some(crate::key),
        ..AppSpec::without_init("Terminal", size, |s: &Workbench, cx| {
            let (w, h) = cx.window_size();
            col().w_full().h_full().child(view(&s.model, w, h))
        })
    };
    let mut rt = spec
        .with_state(Workbench {
            model,
            driver: Box::new(Offline),
        })
        .headless_runtime(size, Env::new(true, 1.));
    rt.use_clipboard(&rune::clipboard::memory());
    rt.frame(0.);
    tick(&mut rt);
    rt
}

fn tick(rt: &mut Runtime<Workbench>) {
    rt.frame(1. / 60.);
}

fn click(rt: &mut Runtime<Workbench>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    tick(rt);
}

fn key(rt: &mut Runtime<Workbench>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    tick(rt);
}

fn menu(rt: &mut Runtime<Workbench>, id: u64) {
    let (x, y) = rt.find(&format!("packet-{id}")).unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    tick(rt);
    assert!(rt.popup_menu().is_some());
}

#[test]
fn drag_reverse_copy_all_formats_and_keep_menu_snapshot_during_eviction() {
    let mut t = tab();
    t.push(packet(1, &[0, b'A', 0xff]));
    t.push(packet(2, b"B\r\n"));
    t.push(packet(3, b"Z"));
    let mut rt = runtime(t, (760., 310.));
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    let (x, y) = rt.find("packet-2").unwrap();
    let (_, top) = rt.find("packet-1").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x, top);
    rt.pointer_up(x, top);
    tick(&mut rt);
    assert_eq!(
        rt.state.model.tab().selection(),
        Some(Selection { anchor: 2, head: 1 })
    );
    assert!(rt.state.model.layout.right_panel.is_none());
    key(
        &mut rt,
        Key::Command('c'),
        Mods {
            ctrl: true,
            ..Mods::NONE
        },
    );
    assert!(board.text().unwrap().contains("RX"));
    menu(&mut rt, 1);
    rt.resolve_popup(Some("copy-hex")).unwrap();
    tick(&mut rt);
    assert_eq!(board.text().unwrap().as_str(), "00 41 FF 42 0D 0A");
    menu(&mut rt, 2);
    rt.resolve_popup(Some("copy-ascii")).unwrap();
    tick(&mut rt);
    assert_eq!(board.text().unwrap().as_str(), r"\x00A\xffB\r\n");
    menu(&mut rt, 1);
    rt.update(|s, _| feed(s.model.tab_mut(), 4..=LIMIT as u64 + 3));
    tick(&mut rt);
    rt.resolve_popup(Some("copy-raw")).unwrap();
    tick(&mut rt);
    assert_eq!(
        board.read_format("application/octet-stream").unwrap(),
        b"\0A\xffB\r\n"
    );
    assert_eq!(board.text().unwrap().as_str(), "00 41 FF 42 0D 0A");
}

#[test]
fn raw_gbk_render_and_copy_respect_original_frame_boundaries() {
    let mut t = raw_tab("gb18030");
    t.push(rx(1, b"\xce"));
    t.push(rx(2, b"\xc2\xb6"));
    t.push(rx(3, b"\xc8\0\xff"));
    let mut rt = runtime(t, (520., 240.));
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("温"))
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("〔多字节字符片段〕"))
    );
    click(&mut rt, "expand-1");
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("frame-body") && e.text.as_deref() == Some("CE"))
    );
    click(&mut rt, "copy-frame");
    assert_eq!(
        board.read_format("application/octet-stream").unwrap(),
        b"\xce"
    );
    key(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.find("packets").is_some());
    menu(&mut rt, 2);
    rt.resolve_popup(Some("copy-raw")).unwrap();
    tick(&mut rt);
    assert_eq!(
        board.read_format("application/octet-stream").unwrap(),
        b"\xc2\xb6"
    );
    let (x, top) = rt.find("packet-1").unwrap();
    let (_, bottom) = rt.find("packet-3").unwrap();
    rt.pointer_down(x, top);
    rt.pointer_move(x, bottom);
    rt.pointer_up(x, bottom);
    tick(&mut rt);
    menu(&mut rt, 2);
    rt.resolve_popup(Some("copy-raw")).unwrap();
    tick(&mut rt);
    assert_eq!(
        board.read_format("application/octet-stream").unwrap(),
        b"\xce\xc2\xb6\xc8\0\xff"
    );
    assert_eq!(board.text().unwrap().as_str(), "CE C2 B6 C8 00 FF");
    menu(&mut rt, 2);
    rt.update(|s, _| feed(s.model.tab_mut(), 4..=LIMIT as u64 + 3));
    tick(&mut rt);
    rt.resolve_popup(Some("copy-selection")).unwrap();
    tick(&mut rt);
    assert!(board.text().unwrap().contains("RX  温\n"));
}

#[test]
fn drag_cancellation_restores_the_range_and_theme_invalidates_reused_rows() {
    let mut t = tab();
    feed(&mut t, 1..=5);
    t.select(3);
    let mut rt = runtime(t, (760., 310.));
    let version = |rt: &Runtime<Workbench>| {
        rt.elements()
            .into_iter()
            .find(|e| e.text.as_deref() == Some("CH=3 OK"))
            .unwrap()
            .memo
            .unwrap()
            .1
    };
    let before = version(&rt);
    rt.update(|s, _| s.model.shell.light = !s.model.shell.light);
    tick(&mut rt);
    assert_ne!(before, version(&rt));
    let (x, y) = rt.find("packet-2").unwrap();
    let (_, bottom) = rt.find("packet-5").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x, bottom);
    tick(&mut rt);
    assert_eq!(rt.state.model.tab().selected_rows().len(), 4);
    rt.cancel_pointer();
    tick(&mut rt);
    assert_eq!(rt.state.model.tab().selection(), Some(Selection::single(3)));
    assert!(rt.state.model.tab().interaction.drag.is_none());
}

#[test]
fn terminal_buttons_fit_when_frozen_with_search_and_bookmarks() {
    let mut overflow = Vec::new();
    for width in [
        280., 310., 360., 375., 410., 430., 440., 455., 490., 520., 579., 580., 610., 679., 680.,
        729., 730., 820., 860., 861.,
    ] {
        let mut t = tab();
        t.cfg.view_mode = 'S';
        t.cfg.text_encoding = "gb18030".into();
        t.sync_filter(false);
        t.search_open = true;
        t.push(rx(9999999, &[0; 4096]));
        t.toggle_bookmark(9999999);
        t.select(9999999);
        t.freeze();
        let rt = runtime(t, (width, 178.));
        if width >= 375. {
            for key in [
                "encoding",
                "direction",
                "time",
                "highlight",
                "next-bookmark",
            ] {
                assert!(rt.find(key).is_some(), "{width} missing {key}");
            }
        }
        if width >= 490. {
            for key in ["mode-H", "mode-T", "mode-S", "mode-D"] {
                assert!(rt.find(key).is_some(), "{width} missing {key}");
            }
        }
        if width >= 580. {
            for key in ["direction-all", "direction-rx", "direction-tx"] {
                assert!(rt.find(key).is_some(), "{width} missing {key}");
            }
        }
        for key in ["terminal-capture", "terminal-export"] {
            assert_eq!(rt.find(key).is_some(), width >= 680., "{width} {key}");
        }
        for e in rt.elements() {
            if e.role == "button" || e.key.as_deref() == Some("filter") {
                let [x, y, w, h] = e.rect;
                if x < 0. || y < 0. || x + w > width + 0.5 || y + h > 178.5 || w <= 0. || h <= 0. {
                    overflow.push((width, e.key, e.rect));
                }
            }
        }
    }
    assert!(overflow.is_empty(), "{overflow:?}");
}

#[test]
fn wheel_detaches_and_returning_to_live_restores_follow() {
    let mut t = tab();
    feed(&mut t, 1..=300);
    let mut rt = runtime(t, (700., 300.));
    assert!(rt.find("packet-300").is_some());
    rt.wheel(360., 145., 720.);
    rt.update(|s, _| s.model.tab_mut().push(packet(301, b"in flight")));
    for _ in 0..15 {
        tick(&mut rt);
    }
    assert!(!rt.state.model.tab().following());
    assert!(rt.state.model.tab().cfg.follow);
    rt.update(|s, _| feed(s.model.tab_mut(), 302..=310));
    tick(&mut rt);
    assert!(rt.find("packet-310").is_none());
    rt.wheel(360., 145., -3000.);
    for _ in 0..18 {
        tick(&mut rt);
    }
    assert!(rt.state.model.tab().following());
    click(&mut rt, "follow");
    assert!(!rt.state.model.tab().cfg.follow);
    rt.update(|s, _| feed(s.model.tab_mut(), 311..=350));
    tick(&mut rt);
    assert!(rt.find("packet-350").is_none());
    click(&mut rt, "follow");
    tick(&mut rt);
    assert!(rt.find("packet-350").is_some());
}

#[test]
fn filtered_view_tracks_the_live_tail_during_rollover_and_keeps_a_parked_row_still() {
    let n = LIMIT as u64;
    let mut t = tab();
    t.direction = Some(false);
    t.sync_filter(false);
    feed(&mut t, 1..=n);
    let mut rt = runtime(t, (720., 340.));
    let mut end = n;
    for _ in 0..5 {
        rt.update(|s, _| feed(s.model.tab_mut(), end + 1..=end + 1000));
        tick(&mut rt);
        end += 1000;
        assert!(rt.find(&format!("packet-{}", end - 1)).is_some());
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text == Some(format!("CH={} OK", end - 1)))
        );
        assert_eq!(rt.state.model.tab().visible().len(), LIMIT / 2);
    }
    assert_eq!(rt.state.model.tab().evicted_rows, 2500);
    rt.wheel(360., 145., 660.);
    for _ in 0..32 {
        tick(&mut rt);
    }
    let parked = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.key.as_ref().is_some_and(|k| k.starts_with("packet-"))
                && (95. ..260.).contains(&e.rect[1])
        })
        .unwrap();
    let name = parked.key.unwrap();
    let y = rt.find(&name).unwrap().1;
    rt.update(|s, _| feed(s.model.tab_mut(), end + 1..=end + 120));
    tick(&mut rt);
    assert!(!rt.state.model.tab().following());
    assert!((rt.find(&name).unwrap().1 - y).abs() < 1.);
    assert!(rt.find(&format!("packet-{}", end + 119)).is_none());
}

#[test]
fn narrow_mode_cycle_and_direction_filter_change_display_and_copy_together() {
    let mut t = tab();
    t.push(packet(1, b"AB"));
    t.push(packet(2, b"OK"));
    let mut rt = runtime(t, (375., 200.));
    click(&mut rt, "time");
    click(&mut rt, "direction");
    assert_eq!(rt.state.model.tab().copy_log(), "RX  AB\n");
    click(&mut rt, "mode-T");
    assert_eq!(rt.state.model.tab().copy_log(), "RX  41 42\n");
    click(&mut rt, "mode-H");
    click(&mut rt, "direction");
    assert_eq!(rt.state.model.tab().copy_log(), "TX  4F 4B  |  OK\n");
    click(&mut rt, "mode-S");
    assert_eq!(rt.state.model.tab().copy_log(), "TX  79 75\n");
    click(&mut rt, "mode-D");
    click(&mut rt, "direction");
    click(&mut rt, "time");
    assert_eq!(
        rt.state.model.tab().copy_log(),
        "[14:20:05.001] RX  AB\n[14:20:05.002] TX  OK\n"
    );
}

#[test]
fn wide_direction_segment_switches_directly_between_all_rx_and_tx() {
    let mut t = tab();
    t.cfg.show_time = false;
    t.push(packet(1, b"AB"));
    t.push(packet(2, b"OK"));
    let mut rt = runtime(t, (760., 220.));
    assert!(rt.find("direction-all").is_some());
    assert!(rt.find("direction-rx").is_some());
    assert!(rt.find("direction-tx").is_some());
    click(&mut rt, "direction-tx");
    assert_eq!(rt.state.model.tab().copy_log(), "TX  OK\n");
    click(&mut rt, "direction-rx");
    assert_eq!(rt.state.model.tab().copy_log(), "RX  AB\n");
    click(&mut rt, "direction-all");
    assert_eq!(rt.state.model.tab().copy_log(), "RX  AB\nTX  OK\n");
}

#[test]
fn stationary_edge_drag_crosses_unmounted_rows_and_release_stops_it() {
    let mut t = tab();
    feed(&mut t, 1..=500);
    t.cfg.follow = false;
    t.scroll_pending = false;
    let mut rt = runtime(t, (700., 250.));
    let (x, start) = rt.find("packet-2").unwrap();
    rt.pointer_down(x, start);
    tick(&mut rt);
    rt.pointer_move(x, 247.);
    for _ in 0..62 {
        tick(&mut rt);
    }
    let selected = rt.state.model.tab().selection().unwrap();
    assert_eq!(selected.anchor, 2);
    assert!(selected.head > 18, "{selected:?}");
    assert!(rt.find("packet-2").is_none());
    rt.pointer_up(x, 247.);
    for _ in 0..6 {
        tick(&mut rt);
    }
    let released = rt.state.model.tab().selection().unwrap();
    assert!(released.head.abs_diff(selected.head) <= 1);
    assert!(rt.state.model.tab().interaction.drag.is_none());
}

#[test]
fn search_keys_bookmarks_and_reveal_work_on_virtual_rows() {
    let mut t = tab();
    feed(&mut t, 1..=250);
    let mut rt = runtime(t, (820., 340.));
    click(&mut rt, "search");
    click(&mut rt, "search-regex");
    click(&mut rt, "filter");
    key(&mut rt, Key::Text(r"CH=\d+ ".into()), Mods::NONE);
    assert_eq!(rt.state.model.tab().visible().len(), 250);
    key(&mut rt, Key::Enter, Mods::NONE);
    tick(&mut rt);
    assert_eq!(rt.state.model.tab().selected.as_ref().unwrap().id, 1);
    assert!(rt.find("packet-1").is_some());
    key(
        &mut rt,
        Key::Enter,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    tick(&mut rt);
    assert_eq!(rt.state.model.tab().selected.as_ref().unwrap().id, 250);
    assert!(rt.find("packet-250").is_some());
    click(&mut rt, "bookmark-250");
    assert!(rt.state.model.tab().interaction.bookmarks.contains(&250));
    click(&mut rt, "search-next");
    tick(&mut rt);
    click(&mut rt, "bookmark-1");
    click(&mut rt, "next-bookmark");
    tick(&mut rt);
    assert!(rt.find("packet-250").is_some());
    click(&mut rt, "prev-bookmark");
    tick(&mut rt);
    assert!(rt.find("packet-1").is_some());
    click(&mut rt, "packet-1");
    assert_eq!(
        rt.state.model.layout.right_panel.as_deref(),
        Some("inspector")
    );
}

#[test]
fn narrow_reader_and_frozen_filter_preserve_long_frame_tail() {
    let mut t = tab();
    let data = format!("{}尾部", "A".repeat(4090));
    t.push(packet(1, data.as_bytes()));
    let mut rt = runtime(t, (375., 178.));
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    click(&mut rt, "freeze");
    click(&mut rt, "search");
    click(&mut rt, "filter");
    key(&mut rt, Key::Text("尾部".into()), Mods::NONE);
    click(&mut rt, "expand-1");
    assert!(rt.find("frame-body").is_some());
    click(&mut rt, "copy-frame");
    assert_eq!(board.text().unwrap().as_str(), data);
    click(&mut rt, "collapse-frame");
    click(&mut rt, "resume");
    click(&mut rt, "clear");
    assert!(rt.state.model.tab().visible().is_empty());
}
