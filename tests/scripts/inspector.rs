//! Terminal and inspector share the active tab's filtered, possibly frozen rows.
use super::*;
use serialidea_core::{
    codec::{LIMIT, Packet},
    highlight::inspect_bytes,
};

fn packet(id: u64, tx: bool, bytes: &[u8]) -> Packet {
    Packet {
        id,
        tx,
        time: "10:00:01.235".into(),
        bytes: bytes.to_vec(),
    }
}

fn push(rt: &mut Runtime<Workbench>, p: Packet) {
    rt.update(|s, _| s.model.tab_mut().push(p));
    tick(rt);
}

fn assert_copy(rt: &mut Runtime<Workbench>, key: &str, expected: &str) {
    click(rt, key);
    let copied = rt.take_copy_request().expect("missing clipboard request");
    assert_eq!(copied.len(), expected.len(), "{key} copied a partial frame");
    assert_eq!(&*copied, expected);
}

fn has_text(rt: &Runtime<Workbench>, text: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref() == Some(text))
}

#[test]
fn restore_all_clears_direction_query_and_regex_without_thawing_or_closing_search() {
    let mut rt = sized_app((960., 620.));
    click(&mut rt, "inspector");
    click(&mut rt, "direction");
    click(&mut rt, "search");
    click(&mut rt, "search-regex");
    click(&mut rt, "filter");
    event(&mut rt, Key::Text("^missing$".into()), Mods::NONE);
    assert!(rt.find("open-empty").is_some());
    assert!(rt.find("restore-all").is_none());
    assert!(rt.find("inspector-empty").is_some());
    rt.update(|s, _| {
        let t = s.model.tab_mut();
        t.push(packet(1, false, b"RX["));
        for id in 2..=50 {
            t.push(packet(id, true, b"TX"));
        }
    });
    tick(&mut rt);
    click(&mut rt, "freeze");
    push(&mut rt, packet(51, false, b"missing"));
    assert!(has_text(&rt, "没有匹配的数据"));
    assert!(rt.find("copy-HEX").is_none());
    assert!(rt.find("open-empty").is_none());
    click(&mut rt, "restore-all");
    let t = rt.state.model.tab();
    assert!(t.search_open && t.search.text.is_empty());
    assert!(t.direction.is_none() && t.frozen.is_some());
    assert_eq!(t.visible().len(), 50);
    assert!(rt.find("restore-all").is_none());
    assert!(rt.find("packet-50").is_some());
    // The search field keeps focus. A literal '[' would be an invalid regex.
    event(&mut rt, Key::Text("[".into()), Mods::NONE);
    assert_eq!(rt.state.model.tab().visible().len(), 1);
    assert_copy(&mut rt, "copy-HEX", "52 58 5B");
    click(&mut rt, "search-regex");
    assert!(rt.find("search-error").is_some());
    click(&mut rt, "restore-all");
    assert!(rt.find("search-error").is_none());
    assert_copy(&mut rt, "copy-HEX", "54 58");
    click(&mut rt, "resume");
    assert_eq!(rt.state.model.tab().visible().len(), 51);
    assert_copy(&mut rt, "copy-HEX", "6D 69 73 73 69 6E 67");
}

#[test]
fn empty_snapshot_and_direction_only_miss_have_distinct_recovery_actions() {
    let mut rt = app();
    click(&mut rt, "inspector");
    click(&mut rt, "freeze");
    push(&mut rt, packet(1, true, b"A"));
    assert!(has_text(&rt, "冻结时没有数据帧"));
    assert!(rt.find("restore-all").is_none());
    assert!(rt.find("copy-HEX").is_none());
    click(&mut rt, "resume");
    assert_copy(&mut rt, "copy-HEX", "41");
    click(&mut rt, "direction-rx");
    assert!(rt.find("inspector-empty").is_some());
    assert!(has_text(&rt, "已隐藏 1 帧，仅看 RX"));
    click(&mut rt, "restore-all");
    assert!(!rt.state.model.tab().search_open);
    assert_copy(&mut rt, "copy-HEX", "41");
}

#[test]
fn inspector_tracks_visible_tail_until_selection_and_falls_back_on_filter_or_eviction() {
    let mut rt = app();
    click(&mut rt, "inspector");
    push(&mut rt, packet(1, true, b"A"));
    push(&mut rt, packet(2, false, b"B"));
    assert_copy(&mut rt, "copy-HEX", "42");
    assert!(rt.find("inspect-copy-u16-LE").is_none());
    assert!(rt.state.model.tab().selected.is_none());
    click(&mut rt, "packet-1");
    push(&mut rt, packet(3, true, b"C"));
    assert_copy(&mut rt, "copy-HEX", "41");
    click(&mut rt, "direction-rx");
    assert!(rt.state.model.tab().selected.is_none());
    assert_copy(&mut rt, "copy-HEX", "42");
    push(&mut rt, packet(4, false, b"D"));
    push(&mut rt, packet(5, true, b"E"));
    assert_copy(&mut rt, "copy-HEX", "44");
    click(&mut rt, "packet-2");
    click(&mut rt, "freeze");
    rt.update(|s, _| {
        let t = s.model.tab_mut();
        for id in 6..=LIMIT as u64 + 5 {
            t.push(packet(id, !id.is_multiple_of(2), &[id as u8]));
        }
    });
    tick(&mut rt);
    assert_copy(&mut rt, "copy-HEX", "42");
    click(&mut rt, "resume");
    assert!(rt.state.model.tab().selected.is_none());
    assert_copy(&mut rt, "copy-HEX", "04");
    click(&mut rt, "clear");
    assert!(rt.find("copy-HEX").is_none());
    assert!(rt.find("inspector-empty").is_some());
}

#[test]
fn live_eviction_and_reused_ids_never_expose_a_previous_frame_or_page() {
    let mut rt = app();
    push(&mut rt, packet(1, false, &[b'A'; 200]));
    click(&mut rt, "packet-1");
    click(&mut rt, "next-HEX");
    push(&mut rt, packet(2, false, b"B"));
    assert!(has_text(&rt, "2/3"));
    assert_copy(&mut rt, "copy-HEX", &["41"; 200].join(" "));
    dispatch(&mut rt, Action::New);
    push(&mut rt, packet(1, true, &[b'C'; 200]));
    assert!(has_text(&rt, "1/3"));
    assert_copy(&mut rt, "copy-HEX", &["43"; 200].join(" "));
    dispatch(&mut rt, Action::Switch(0));
    assert!(has_text(&rt, "2/3"));
    rt.update(|s, _| {
        for id in 3..=LIMIT as u64 + 1 {
            s.model.tab_mut().push(packet(id, false, b"D"));
        }
    });
    tick(&mut rt);
    assert!(rt.state.model.tab().selected.is_none());
    assert_copy(&mut rt, "copy-HEX", "44");
    click(&mut rt, "clear");
    push(&mut rt, packet(LIMIT as u64 + 1, false, b"E"));
    assert_copy(&mut rt, "copy-HEX", "45");
}

#[test]
fn unselected_long_frame_pages_copy_whole_values_and_reset_on_a_new_frame() {
    let mut rt = sized_app((1440., 1600.));
    rt.update(|s, _| s.model.layout.right_width = 460);
    click(&mut rt, "inspector");
    let bytes = "温度\r\n".repeat(8192).into_bytes();
    assert_eq!(bytes.len(), 64 * 1024);
    let info = inspect_bytes(&bytes);
    push(&mut rt, packet(1, true, &bytes));
    assert!(has_text(&rt, "#1  TX"));
    assert!(has_text(&rt, "10:00:01.235"));
    assert!(has_text(&rt, "65536 字节"));
    for (i, (name, value)) in [
        ("HEX", info.hex),
        ("DEC", info.dec),
        ("UTF-8", info.utf8),
        ("GB18030", info.gb18030),
    ]
    .into_iter()
    .enumerate()
    {
        click(&mut rt, &format!("prev-{name}"));
        let last = if i < 2 {
            (bytes.len() - 1) / 96
        } else {
            (value.chars().count() - 1) / 192
        };
        assert_eq!(rt.state.model.inspection.pages[i], last);
        let key = format!("bytes-{name}");
        let displayed = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&key))
            .unwrap()
            .text
            .unwrap();
        assert!(!displayed.is_empty() && value.ends_with(&displayed));
        if i < 2 {
            assert_eq!(displayed.split(' ').count(), bytes.len() - last * 96);
        } else {
            assert_eq!(
                displayed.chars().count(),
                value.chars().count() - last * 192
            );
        }
        assert_copy(&mut rt, &format!("copy-{name}"), &value);
    }
    assert_copy(&mut rt, "inspect-copy-CRC-32", &info.crc32);
    assert_copy(
        &mut rt,
        "inspect-copy-u16-LE",
        &info.u16_le.unwrap().to_string(),
    );
    assert!(rt.state.model.tab().selected.is_none());
    click(&mut rt, "freeze");
    click(&mut rt, "resume");
    assert!(has_text(&rt, "683/683"));
    click(&mut rt, "freeze");
    push(&mut rt, packet(2, false, &[0xAB; 200]));
    assert!(has_text(&rt, "683/683"));
    click(&mut rt, "resume");
    assert!(has_text(&rt, "1/3"));
    click(&mut rt, "next-HEX");
    assert_eq!(rt.state.model.inspection.pages, [1, 0, 0, 0]);
    assert_copy(&mut rt, "copy-HEX", &["AB"; 200].join(" "));
}
