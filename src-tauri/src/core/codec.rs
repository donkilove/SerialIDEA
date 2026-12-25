use serde::Serialize;
use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::Arc;

pub const ENDINGS: [&str; 4] = ["", "\r\n", "\n", "\r"];
pub const LIMIT: usize = 4096;

pub fn encode(input: &str, mode: char, checksum: char, ending: usize) -> Result<Vec<u8>, String> {
    if ending >= ENDINGS.len() {
        return Err("不支持的行结束符".into());
    }
    let mut data = match mode {
        'H' => {
            let digits: String = input.chars().filter(|c| !c.is_whitespace()).collect();
            if !digits.len().is_multiple_of(2) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("HEX 需成对输入，例如 01 03 FF".into());
            }
            (0..digits.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).unwrap())
                .collect()
        }
        'D' => {
            let values: Vec<_> = input
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|value| !value.is_empty())
                .map(|value| {
                    value
                        .parse::<u16>()
                        .ok()
                        .filter(|number| *number <= u8::MAX as u16)
                        .map(|number| number as u8)
                        .ok_or_else(|| format!("无效十进制字节：{value}（范围 0–255）"))
                })
                .collect::<Result<_, _>>()?;
            if values.is_empty() {
                return Err("请输入十进制字节，例如 0 13 255".into());
            }
            values
        }
        _ => input.as_bytes().to_vec(),
    };
    if data.is_empty() {
        return Err("请输入发送内容".into());
    }
    match checksum {
        'X' => data.push(data.iter().fold(0, |acc, byte| acc ^ *byte)),
        'S' => data.push(data.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte))),
        'C' => {
            let crc = data.iter().fold(0xFFFFu16, |mut crc, byte| {
                crc ^= *byte as u16;
                for _ in 0..8 {
                    crc = if crc & 1 == 1 {
                        (crc >> 1) ^ 0xA001
                    } else {
                        crc >> 1
                    };
                }
                crc
            });
            data.extend_from_slice(&crc.to_le_bytes());
        }
        _ => {}
    }
    data.extend_from_slice(ENDINGS[ending].as_bytes());
    match data.len() {
        0 => Err("请输入发送内容".into()),
        1..=65536 => Ok(data),
        _ => Err("单次最多发送 64 KiB".into()),
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Packet {
    pub id: u64,
    pub time: String,
    pub tx: bool,
    pub bytes: Vec<u8>,
}

impl Packet {
    pub fn text(&self, mode: char) -> String {
        match mode {
            'H' => {
                let mut s = String::with_capacity(self.bytes.len() * 3);
                for byte in &self.bytes {
                    write!(s, "{byte:02X} ").unwrap();
                }
                s.pop();
                s
            }
            'S' => {
                let mut hex = String::with_capacity(self.bytes.len() * 3);
                let mut ascii = String::with_capacity(self.bytes.len());
                for &byte in &self.bytes {
                    write!(hex, "{byte:02X} ").unwrap();
                    ascii.push(if (0x20..=0x7E).contains(&byte) {
                        byte as char
                    } else {
                        '.'
                    });
                }
                hex.pop();
                format!("{hex}  |  {ascii}")
            }
            'D' => self
                .bytes
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(" "),
            _ => String::from_utf8_lossy(&self.bytes)
                .replace('\r', "\\r")
                .replace('\n', "\\n")
                .replace('\0', "\\0"),
        }
    }

    pub fn direction(&self) -> &'static str {
        if self.tx { "TX" } else { "RX" }
    }
}

pub type Rows = VecDeque<Arc<Packet>>;

#[derive(Default)]
pub struct Log {
    pub rows: Rows,
    pub rx: u64,
    pub tx: u64,
    pub lost: u64,
    pub expired: u64,
    next_id: u64,
}

impl Log {
    pub fn push(&mut self, time: String, tx: bool, bytes: Vec<u8>) -> Arc<Packet> {
        let count = bytes.len() as u64;
        if tx {
            self.tx += count;
        } else {
            self.rx += count;
        }
        if self.rows.len() == LIMIT {
            self.rows.pop_front();
            self.expired += 1;
        }
        self.next_id += 1;
        let packet = Arc::new(Packet {
            id: self.next_id,
            time,
            tx,
            bytes,
        });
        self.rows.push_back(packet.clone());
        packet
    }

    pub fn clear(&mut self) {
        self.rows.clear();
        self.rx = 0;
        self.tx = 0;
        self.lost = 0;
        self.expired = 0;
    }

    pub fn snapshot(&self, mode: char, show_time: bool) -> String {
        let mut out = String::new();
        for packet in &self.rows {
            if show_time {
                writeln!(
                    out,
                    "{}  {}  {}",
                    packet.time,
                    packet.direction(),
                    packet.text(mode)
                )
                .unwrap();
            } else {
                writeln!(out, "{}  {}", packet.direction(), packet.text(mode)).unwrap();
            }
        }
        out
    }

    pub fn received_snapshot(&self, mode: char, show_time: bool) -> String {
        let mut out = String::new();
        for packet in &self.rows {
            if !packet.tx {
                if show_time {
                    writeln!(out, "{}  RX  {}", packet.time, packet.text(mode)).unwrap();
                } else {
                    writeln!(out, "RX  {}", packet.text(mode)).unwrap();
                }
            }
        }
        out
    }

    pub fn received_bytes(&self) -> Vec<u8> {
        self.rows
            .iter()
            .filter(|packet| !packet.tx)
            .flat_map(|packet| packet.bytes.iter().copied())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_bytes() {
        assert_eq!(encode("00 fF 0a", 'H', 'N', 0).unwrap(), [0, 255, 10]);
        assert_eq!(encode("你好", 'T', 'N', 1).unwrap(), "你好\r\n".as_bytes());
        assert_eq!(encode("0, 13 255", 'D', 'N', 0).unwrap(), [0, 13, 255]);
        let packet = Packet {
            id: 1,
            time: "now".into(),
            tx: false,
            bytes: vec![0, 13, 255],
        };
        assert_eq!(packet.text('D'), "0 13 255");
        for bad in ["f", "z0", "中文", " "] {
            assert!(encode(bad, 'H', 'N', 0).is_err());
        }
        for bad in ["", "256", "-1", "1, nope"] {
            assert!(encode(bad, 'D', 'N', 0).is_err());
        }
    }

    #[test]
    fn checksums_cover_modbus_vectors_and_packet_order() {
        let request = [0x01, 0x03, 0x00, 0x00, 0x00, 0x0A];
        assert_eq!(
            encode("01 03 00 00 00 0A", 'H', 'X', 0).unwrap(),
            [&request[..], &[0x08]].concat()
        );
        assert_eq!(
            encode("1, 3, 0, 0, 0, 10", 'D', 'S', 0).unwrap(),
            [&request[..], &[0x0E]].concat()
        );
        assert_eq!(
            encode("01 03 00 00 00 0A", 'H', 'C', 0).unwrap(),
            [&request[..], &[0xC5, 0xCD]].concat()
        );
        assert_eq!(
            encode("01 03 00 00 00 0A", 'H', 'C', 1).unwrap(),
            [&request[..], &[0xC5, 0xCD], b"\r\n"].concat()
        );
        assert_eq!(
            encode("123456789", 'T', 'C', 0).unwrap(),
            [b"123456789".as_slice(), &[0x37, 0x4B]].concat()
        );
        assert_eq!(encode("FF 02", 'H', 'S', 0).unwrap(), [0xFF, 0x02, 0x01]);
        assert_eq!(encode("FF 02", 'H', 'X', 0).unwrap(), [0xFF, 0x02, 0xFD]);
        for checksum in ['N', 'X', 'S', 'C'] {
            assert!(encode("", 'T', checksum, 0).is_err());
        }
    }

    #[test]
    fn snapshot_includes_transmitted_and_received_packets() {
        let mut log = Log::default();
        log.push("one".into(), true, vec![0x41]);
        log.push("two".into(), false, vec![0x42]);
        assert_eq!(log.snapshot('T', true), "one  TX  A\ntwo  RX  B\n");
        assert_eq!(log.snapshot('T', false), "TX  A\nRX  B\n");
        assert_eq!(log.snapshot('H', false), "TX  41\nRX  42\n");
        let split_pkt = Packet {
            id: 3,
            time: "t".into(),
            tx: false,
            bytes: vec![0x41, 0x54, 0x0D, 0x0A],
        };
        assert_eq!(split_pkt.text('S'), "41 54 0D 0A  |  AT..");
    }

    #[test]
    fn received_export_excludes_transmitted_packets() {
        let mut log = Log::default();
        log.push("one".into(), true, vec![0xA0]);
        log.push("two".into(), false, vec![0x00, 0xFF]);
        log.push("three".into(), true, vec![0xB0]);
        log.push("four".into(), false, vec![0x41]);

        assert_eq!(
            log.received_snapshot('H', true),
            "two  RX  00 FF\nfour  RX  41\n"
        );
        assert_eq!(log.received_snapshot('H', false), "RX  00 FF\nRX  41\n");
        assert_eq!(log.received_bytes(), [0x00, 0xFF, 0x41]);
    }

    #[test]
    fn ring_buffer_caps_at_limit() {
        let mut log = Log::default();
        for _ in 0..=LIMIT {
            log.push("next".into(), false, vec![65]);
        }
        assert_eq!(log.rows.len(), LIMIT);
        assert_eq!(log.expired, 1);
        assert_eq!(log.rx, (LIMIT + 1) as u64);
    }
}
