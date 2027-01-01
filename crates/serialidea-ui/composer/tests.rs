use super::*;
use rune::{Key, TextEdit};
use serialidea_core::settings::Settings;

fn tab() -> Tab {
    Tab::new("test".into(), Settings::default())
}

#[test]
fn mode_click_resets_ending_but_explicit_overrides_are_preserved() {
    let mut t = tab();
    t.input = TextEdit::new("AT");
    t.select_send_mode('T');
    assert_eq!(t.wire_preview().unwrap(), "帧长 4 B · 尾部 HEX 41 54 0D 0A");
    t.input = TextEdit::new("01 03 00 00 00 0A");
    t.select_send_mode('H');
    assert_eq!(t.encode().unwrap(), [1, 3, 0, 0, 0, 10]);
    t.cfg.checksum = 'C';
    assert_eq!(
        t.wire_preview().unwrap(),
        "帧长 8 B · 尾部 HEX 00 00 00 0A C5 CD"
    );
    t.cfg.checksum = 'M';
    assert!(t.wire_preview().unwrap().ends_with("CD C5"));
    t.cfg.ending = 1;
    assert!(t.encode().unwrap().ends_with(&[0xcd, 0xc5, 13, 10]));
    t.select_send_mode('D');
    t.input = TextEdit::new("65, 66 67");
    t.cfg.checksum = 'N';
    assert_eq!(t.encode().unwrap(), b"ABC");
    t.cfg.ending = 3;
    t.select_send_mode('D');
    assert_eq!(t.cfg.ending, 0);
}

#[test]
fn preview_uses_only_payload_for_checksum_and_utf8_for_text() {
    let mut t = tab();
    t.cfg.text_encoding = "gb18030".into();
    t.cfg.ending = 0;
    t.input = TextEdit::new("温度");
    assert_eq!(t.encode().unwrap(), "温度".as_bytes());
    t.input = TextEdit::new(r"HI\x01\r\n");
    t.header = TextEdit::new("AA 55");
    t.footer = TextEdit::new("0D 0A");
    t.cfg.escape_text = true;
    assert_eq!(t.encode().unwrap(), [0xaa, 0x55, 72, 73, 1, 13, 10, 13, 10]);
    assert_eq!(
        t.wire_preview().unwrap(),
        "帧长 9 B · 尾部 HEX 49 01 0D 0A 0D 0A"
    );
    t.cfg.checksum = 'S';
    t.cfg.ending = 1;
    assert_eq!(
        t.encode().unwrap(),
        [0xaa, 0x55, 72, 73, 1, 13, 10, 169, 13, 10, 13, 10]
    );
    t.input = TextEdit::new(r"HI\x+1");
    assert_eq!(t.wire_preview().unwrap_err(), t.encode().unwrap_err());
    t.cfg.ending = usize::MAX;
    assert!(t.wire_preview().is_err());
}

#[test]
fn history_is_bounded_deduplicated_and_restores_the_edited_draft() {
    let mut t = tab();
    t.remember();
    assert!(t.history.is_empty());
    for i in 0..55 {
        t.input.replace_text_recorded(format!("帧 {i}"));
        t.remember();
    }
    t.input.replace_text_recorded("帧 53");
    t.remember();
    assert_eq!(t.history.len(), 50);
    assert_eq!(&t.history[..2], &["帧 53", "帧 54"]);
    assert_eq!(t.history.last().unwrap(), "帧 5");
    t.input.replace_text_recorded("草稿");
    for (prev, expected) in [
        (true, "帧 53"),
        (true, "帧 54"),
        (false, "帧 53"),
        (false, "草稿"),
    ] {
        assert!(t.recall(prev));
        assert_eq!(t.input.text, expected);
    }
    t.history_pos = Some(usize::MAX);
    assert!(t.recall(true));
    t.input.replace_text_recorded("编辑后");
    assert!(!t.recall(false));
    assert!(t.recall(true));
    assert!(t.recall(false));
    assert_eq!(t.input.text, "编辑后");
    t.remember();
    assert!(t.draft.is_empty());
    assert_eq!(t.history_pos, None);
}

#[test]
fn loading_text_clears_recall_and_preserves_the_selected_wire_format() {
    let mut t = tab();
    t.select_send_mode('H');
    t.cfg.checksum = 'X';
    t.header = TextEdit::new("AA");
    t.history.push("01".into());
    t.input = TextEdit::new("02");
    assert!(t.recall(true));
    t.error = "前一帧无效".into();
    t.replace_payload("03\n04");
    assert_eq!(t.input.text, "03\n04");
    assert_eq!(t.encode().unwrap(), [0xaa, 3, 4, 7]);
    assert_eq!(t.history_pos, None);
    assert!(t.draft.is_empty());
    assert!(t.error.is_empty());
    assert_eq!(t.history, ["01"]);
}

#[test]
fn only_the_first_and_last_logical_lines_navigate_history() {
    let mut t = tab();
    t.input = TextEdit::new("一\n二\n三");
    t.history.push("AT".into());
    t.input.anchor = 4;
    t.input.focus = 4;
    assert!(!t.history_key(&Key::Up));
    assert!(!t.history_key(&Key::Down));
    t.input.anchor = 0;
    t.input.focus = 7;
    assert!(t.history_key(&Key::Up));
    assert_eq!(t.input.text, "AT");
    assert!(t.history_key(&Key::Down));
    assert_eq!(t.input.text, "一\n二\n三");
}
