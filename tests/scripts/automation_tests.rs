//! Include as a child module of tests/scripts/native.rs after the driver handles UseCommand.
use super::*;

#[test]
fn library_direct_send_uses_the_saved_wire_without_manual_wrapping_or_escapes() {
    let mut rt = app();
    choose(&mut rt, "SIM:LOOP");
    click(&mut rt, "connect");
    wait_for(&mut rt, Tab::connected);
    rt.update(|s, _| {
        let tab = s.model.tab_mut();
        tab.header.replace_text("AA 55");
        tab.footer.replace_text("FF");
        tab.cfg.escape_text = true;
        s.model.commands[0].payload = r"A\x42".into();
    });
    tick(&mut rt);
    click(&mut rt, "commands");
    click(&mut rt, "group-2");
    click(&mut rt, "command-2");
    let t = rt.state.model.tab();
    assert_eq!(
        (t.cfg.send_mode, t.cfg.checksum, t.cfg.ending),
        ('H', 'C', 0)
    );
    assert_eq!(t.input.text, "01 03 00 00 00 0A");
    assert_eq!(t.counter.tx, 0);
    click(&mut rt, "send-command-2");
    wait_for(&mut rt, |t| t.counter.rx >= 8);
    let modbus = [1, 3, 0, 0, 0, 10, 0xC5, 0xCD];
    assert_eq!(rt.state.model.tab().counter.tx, 8);
    click(&mut rt, "group-0");
    click(&mut rt, "send-command-0");
    wait_for(&mut rt, |t| t.counter.rx >= 15);
    let t = rt.state.model.tab();
    assert_eq!(t.input.text, r"A\x42");
    assert_eq!(
        (t.cfg.send_mode, t.cfg.checksum, t.cfg.ending),
        ('T', 'N', 1)
    );
    assert_eq!(t.counter.tx, 15);
    let stream: Vec<u8> = t
        .packets
        .iter()
        .filter(|p| p.tx)
        .flat_map(|p| p.bytes.iter().copied())
        .collect();
    assert_eq!(&stream[..8], &modbus);
    assert_eq!(&stream[8..], b"A\\x42\r\n");
    assert_eq!(t.header.text, "AA 55");
    assert_eq!(t.footer.text, "FF");
    assert!(t.cfg.escape_text);
}
