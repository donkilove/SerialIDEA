use super::*;

#[test]
fn slot_and_command_direct_send_preserve_legacy_wire_bytes() {
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    dispatch(&mut rt, Action::Connect);
    wait_for(&mut rt, Tab::connected);
    rt.update(|s, _| {
        let t = s.model.tab_mut();
        t.input.replace_text(r"HI\x01");
        t.header.replace_text("AA 55");
        t.footer.replace_text("0D 0A");
        t.cfg.escape_text = true;
        t.cfg.send_mode = 'T';
        t.cfg.ending = 0;
        t.cfg.checksum = 'N';
    });
    dispatch(&mut rt, Action::StoreSlot(0));
    assert_eq!(rt.state.model.tab().cfg.presets[0], r"HI\x01");
    rt.update(|s, _| s.model.tab_mut().input.replace_text("draft"));
    event(
        &mut rt,
        Key::Command('1'),
        Mods {
            ctrl: true,
            cmd: true,
            shift: true,
            ..Mods::NONE
        },
    );
    wait_for(&mut rt, |t| t.counter.rx >= 6);
    let tx = |rt: &Runtime<Workbench>| {
        rt.state
            .model
            .tab()
            .packets
            .iter()
            .filter(|p| p.tx)
            .flat_map(|p| p.bytes.iter().copied())
            .collect::<Vec<_>>()
    };
    assert_eq!(tx(&rt), br"HI\x01");
    dispatch(&mut rt, Action::Send);
    wait_for(&mut rt, |t| t.counter.rx >= 13);
    let mut expected = br"HI\x01".to_vec();
    expected.extend_from_slice(&[0xaa, 0x55, b'H', b'I', 1, 13, 10]);
    assert_eq!(tx(&rt), expected);
    let index = rt
        .state
        .model
        .commands
        .iter()
        .position(|c| c.payload == "01 03 00 00 00 0A")
        .unwrap();
    dispatch(&mut rt, Action::UseCommand(index, true));
    wait_for(&mut rt, |t| t.counter.rx >= 21);
    expected.extend_from_slice(&[1, 3, 0, 0, 0, 10, 0xc5, 0xcd]);
    assert_eq!(tx(&rt), expected);
    assert_eq!(rt.state.model.tab().header.text, "AA 55");
    assert_eq!(rt.state.model.tab().footer.text, "0D 0A");
}

#[test]
fn empty_and_invalid_slots_cannot_change_other_tabs_or_send() {
    let mut rt = app();
    rt.update(|s, _| s.model.tab_mut().input.replace_text("AT+GMR"));
    dispatch(&mut rt, Action::StoreSlot(7));
    dispatch(&mut rt, Action::New);
    dispatch(&mut rt, Action::StoreSlot(7));
    assert!(rt.state.model.note.contains("内容为空"));
    dispatch(&mut rt, Action::Slot(7, false));
    assert_eq!(rt.state.model.tab().input.text, "AT+GMR");
    dispatch(&mut rt, Action::StoreSlot(8));
    assert!(rt.state.model.note.contains("无效"));
    dispatch(&mut rt, Action::Slot(usize::MAX, true));
    assert!(rt.state.model.note.contains("无效"));
    dispatch(&mut rt, Action::UseCommand(usize::MAX, true));
    assert!(rt.state.model.note.contains("不存在"));
    for tab in &rt.state.model.tabs {
        assert_eq!(tab.cfg.presets[7], "AT+GMR");
        assert_eq!(tab.counter.tx, 0);
    }
}
