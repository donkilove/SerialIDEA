use super::*;
use crate::codec::crc16_modbus;

fn open(bus: &Simulator, name: &str) -> Box<dyn SerialPort> {
    try_open(bus, name).unwrap()
}

fn try_open(bus: &Simulator, name: &str) -> Result<Box<dyn SerialPort>, String> {
    let cfg = Config {
        port: name.into(),
        baud: 921600,
        bits: 8,
        stop: 1,
        parity: 'N',
        flow: 'N',
        frame_mode: 'R',
        frame_timeout_ms: 20,
    };
    bus.open(
        &cfg,
        DataBits::Eight,
        StopBits::One,
        Parity::None,
        FlowControl::None,
        Duration::ZERO,
    )
}

fn rtu(pdu: &[u8]) -> Vec<u8> {
    let mut bytes = pdu.to_vec();
    bytes.extend_from_slice(&crc16_modbus(pdu).to_le_bytes());
    bytes
}

fn exchange(port: &mut dyn SerialPort, request: &[u8], response: &[u8]) {
    port.write_all(&rtu(request)).unwrap();
    let expected = rtu(response);
    assert_eq!(port.bytes_to_read().unwrap() as usize, expected.len());
    let mut actual = vec![0; expected.len()];
    port.read_exact(&mut actual).unwrap();
    assert_eq!(actual, expected);
}

fn idle(port: &mut dyn SerialPort) {
    assert_eq!(
        port.read(&mut [0; 1]).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
}

#[test]
fn isolated_bus_rejects_unknown_names_and_excludes_a_second_owner() {
    let bus = Simulator::default();
    assert!(bus.isolated() && bus.routes("NON-SIM"));
    assert!(try_open(&bus, "NON-SIM").is_err());
    for name in Simulator::names() {
        assert!(bus.inject(name, b"offline").is_err());
        let port = open(&bus, name);
        assert!(try_open(&bus.clone(), name).is_err());
        assert_eq!(port.name().as_deref(), Some(name));
        drop(port);
        assert!(bus.inject(name, b"closed").is_err());
    }
}

#[test]
fn timed_sources_wait_for_queue_space_and_flaky_pending_replies_are_bounded() {
    let bus = Simulator::default();
    let full = vec![0x55; MAX_PENDING];
    for name in [
        "SIM:GBK",
        "SIM:NOISE",
        "SIM:BURST",
        "SIM:LONG",
        "SIM:REPLAY",
    ] {
        let port = open(&bus, name);
        bus.inject(name, &full).unwrap();
        assert_eq!(port.bytes_to_read().unwrap() as usize, MAX_PENDING);
        assert!(bus.inject(name, &[1]).is_err());
        port.clear(ClearBuffer::Input).unwrap();
        let ready = port.bytes_to_read().unwrap();
        assert!(ready > 0 && ready < MAX_PENDING as u32);
        assert_eq!(ready, port.bytes_to_read().unwrap());
    }
    let mut port = open(&bus, "SIM:FLAKY");
    for _ in 0..32 {
        port.write_all(b"PING").unwrap();
    }
    assert!(port.write_all(b"PING").is_err());
    port.clear(ClearBuffer::Output).unwrap();
    port.write_all(b"PING").unwrap();
}

#[test]
fn rtu_handles_split_and_combined_frames_including_binary_whitespace() {
    let bus = Simulator::default();
    let mut port = open(&bus, "SIM:MODBUS");
    // A valid request whose final CRC byte is LF.
    let read = [1, 3, 0, 0, 0, 1, 0x84, 0x0A];
    for &byte in &read[..7] {
        port.write_all(&[byte]).unwrap();
        idle(&mut *port);
    }
    let write = [1, 6, 0, 0, 0x12, 0x34, 0x84, 0xBD];
    port.write_all(&[&read[7..], &write, &read].concat())
        .unwrap();
    let mut result = [0; 22];
    port.read_exact(&mut result).unwrap();
    assert_eq!(result[..7], [1, 3, 2, 0, 100, 0xB9, 0xAF]);
    assert_eq!(result[7..15], write);
    assert_eq!(result[15..], [1, 3, 2, 0x12, 0x34, 0xB5, 0x33]);
    idle(&mut *port);
}

#[test]
fn rtu_drops_bad_crc_wrong_unit_and_broadcast_replies_without_corrupting_state() {
    let mut p = open(&Simulator::default(), "SIM:MODBUS");
    let port = &mut *p;
    let mut bad = rtu(&[1, 6, 0, 0, 0, 9]);
    bad[6] ^= 1;
    port.write_all(&bad).unwrap();
    port.write_all(&rtu(&[2, 6, 0, 0, 0, 7])).unwrap();
    port.write_all(&rtu(&[0, 3, 0, 0, 0, 1])).unwrap();
    idle(port);
    exchange(port, &[1, 3, 0, 0, 0, 1], &[1, 3, 2, 0, 100]);
    port.write_all(&rtu(&[0, 0x10, 0, 0, 0, 2, 4, 0, 42, 0, 43]))
        .unwrap();
    idle(port);
    exchange(port, &[1, 3, 0, 0, 0, 2], &[1, 3, 4, 0, 42, 0, 43]);
    exchange(port, &[1, 4, 0, 0, 0, 2], &[1, 4, 4, 3, 232, 3, 233]);
}

#[test]
fn rtu_exceptions_and_invalid_multi_writes_are_atomic() {
    let mut p = open(&Simulator::default(), "SIM:MODBUS");
    let port = &mut *p;
    exchange(port, &[1, 7], &[1, 0x87, 1]);
    exchange(port, &[1, 0x41], &[1, 0xC1, 1]);
    exchange(port, &[1, 0x41, 0, 0, 0, 0], &[1, 0xC1, 1]);
    exchange(port, &[1, 3, 0, 127, 0, 2], &[1, 0x83, 2]);
    exchange(port, &[1, 3, 0, 0, 0, 0], &[1, 0x83, 3]);
    exchange(port, &[1, 3, 0, 0, 0, 126], &[1, 0x83, 3]);
    exchange(port, &[1, 6, 255, 255, 0, 0], &[1, 0x86, 2]);
    exchange(port, &[1, 0x10, 0, 127, 0, 2, 4, 0, 1, 0, 2], &[1, 0x90, 2]);
    exchange(port, &[1, 0x10, 0, 127, 0, 1, 1, 0], &[1, 0x90, 3]);
    exchange(port, &[1, 3, 0, 127, 0, 1], &[1, 3, 2, 0, 227]);
}

#[test]
fn rtu_maximum_read_and_write_sizes_and_coil_bit_order() {
    let mut p = open(&Simulator::default(), "SIM:MODBUS");
    let port = &mut *p;
    let mut words = vec![1, 0x10, 0, 5, 0, 123, 246];
    words.extend(0..246);
    exchange(port, &words, &words[..6]);
    let mut response = vec![1, 3, 250, 0, 103, 0, 104];
    response.extend(0..246);
    exchange(port, &[1, 3, 0, 3, 0, 125], &response);

    let mut coils = vec![1, 0x0F, 0, 32, 7, 176, 246];
    coils.extend(0..246);
    exchange(port, &coils, &coils[..6]);
    let mut response = vec![1, 1, 250, 0, 0, 0, 0];
    response.extend(0..246);
    exchange(port, &[1, 1, 0, 0, 7, 208], &response);
    exchange(port, &[1, 5, 0, 0, 0xFF, 0], &[1, 5, 0, 0, 0xFF, 0]);
    exchange(port, &[1, 5, 0, 1, 0, 1], &[1, 0x85, 3]);
    exchange(
        port,
        &[1, 0x0F, 0, 1, 0, 9, 2, 0x81, 0xFF],
        &[1, 0x0F, 0, 1, 0, 9],
    );
    exchange(port, &[1, 1, 0, 0, 0, 10], &[1, 1, 2, 3, 3]);
    exchange(port, &[1, 2, 0, 0, 0, 9], &[1, 2, 2, 0x55, 1]);
}

#[test]
fn queue_pressure_does_not_partially_ack_or_commit_a_register_write() {
    let bus = Simulator::default();
    let mut port = open(&bus, "SIM:MODBUS");
    bus.inject("SIM:MODBUS", &vec![0xCC; MAX_PENDING - 7])
        .unwrap();
    assert!(bus.inject("SIM:MODBUS", &[1; 8]).is_err());
    assert!(port.write_all(&rtu(&[1, 6, 0, 0, 0, 42])).is_err());
    assert_eq!(port.bytes_to_read().unwrap() as usize, MAX_PENDING - 7);
    port.clear(ClearBuffer::Input).unwrap();
    exchange(&mut *port, &[1, 3, 0, 0, 0, 1], &[1, 3, 2, 0, 100]);
}

#[test]
fn rtu_resets_fragments_on_clear_or_close_and_banks_on_power_cycle() {
    let bus = Simulator::default();
    let mut port = open(&bus, "SIM:MODBUS");
    port.write_all(&[0xFF; 65536]).unwrap();
    port.write_all(&[1, 0x10, 0, 1, 0, 2, 255]).unwrap();
    port.clear(ClearBuffer::Output).unwrap();
    exchange(&mut *port, &[1, 6, 0, 0, 0, 42], &[1, 6, 0, 0, 0, 42]);
    port.write_all(&[1, 3]).unwrap();
    drop(port);
    let mut stale = open(&bus, "SIM:MODBUS");
    exchange(&mut *stale, &[1, 3, 0, 0, 0, 1], &[1, 3, 2, 0, 42]);
    bus.set_online("SIM:MODBUS", false).unwrap();
    bus.set_online("SIM:MODBUS", true).unwrap();
    let mut port = open(&bus, "SIM:MODBUS");
    assert_eq!(
        stale.write(&[1]).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    drop(stale);
    exchange(&mut *port, &[1, 3, 0, 0, 0, 1], &[1, 3, 2, 0, 100]);
}

#[test]
fn replay_validates_size_and_is_bus_local_single_pass_and_binary_clean() {
    let bus = Simulator::default();
    let capture = [0x00, 0xFF, b'\n', 0xCE, 0xC2, 0x00];
    let oversized = vec![0xAB; Simulator::MAX_REPLAY_BYTES + 1];
    bus.set_replay_bytes(&oversized[1..]).unwrap();
    bus.clone().set_replay_bytes(capture).unwrap();
    assert!(bus.set_replay_bytes([]).is_err());
    assert!(bus.set_replay_bytes(oversized).is_err());
    for _ in 0..2 {
        let mut port = open(&bus, "SIM:REPLAY");
        assert!(bus.set_replay_bytes(b"busy").is_err());
        port.write_all(b"PING").unwrap();
        let mut data = [0; 6];
        assert_eq!(port.bytes_to_read().unwrap(), 6);
        assert_eq!(port.bytes_to_read().unwrap(), 6);
        port.read_exact(&mut data[..1]).unwrap();
        assert_eq!(port.bytes_to_read().unwrap(), 5);
        port.read_exact(&mut data[1..]).unwrap();
        assert_eq!(data, capture);
        idle(&mut *port);
    }
    let mut default = open(&Simulator::default(), "SIM:REPLAY");
    let fixture = include_bytes!("../../../../tests/fixtures/sim-replay.bin");
    let mut data = [0; 298];
    default.read_exact(&mut data).unwrap();
    assert_eq!(data, *fixture);
    idle(&mut *default);
}
