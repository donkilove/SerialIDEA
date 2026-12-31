use crate::highlight;
use crate::rx_stream::TextEncoding;
use serde::Serialize;
use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::Arc;

pub const ENDINGS: [&str; 4] = ["", "\r\n", "\n", "\r"];
pub const LIMIT: usize = 4096;

pub fn parse_hex_bytes(input: &str, err_msg: &str) -> Result<Vec<u8>, String> {
    let digits: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if !digits.len().is_multiple_of(2) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(err_msg.into());
    }
    Ok((0..digits.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).unwrap())
        .collect())
}

pub fn unescape_text(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        match chars.next() {
            Some('r') => out.push(b'\r'),
            Some('n') => out.push(b'\n'),
            Some('t') => out.push(b'\t'),
            Some('0') => out.push(0x00),
            Some('\\') => out.push(b'\\'),
            Some('x') => {
                let h1 = chars
                    .next()
                    .ok_or_else(|| "转义序列 \\x 后需要两位十六进制数字".to_string())?;
                let h2 = chars
                    .next()
                    .ok_or_else(|| "转义序列 \\x 后需要两位十六进制数字".to_string())?;
                let hex = format!("{h1}{h2}");
                let byte = u8::from_str_radix(&hex, 16)
                    .map_err(|_| format!("无效十六进制转义：\\x{hex}"))?;
                out.push(byte);
            }
            Some(other) => {
                out.push(b'\\');
                let mut buf = [0u8; 4];
                out.extend_from_slice(other.encode_utf8(&mut buf).as_bytes());
            }
            None => out.push(b'\\'),
        }
    }
    Ok(out)
}

pub fn xor8(data: &[u8]) -> u8 {
    data.iter().fold(0, |acc, byte| acc ^ *byte)
}

pub fn sum8(data: &[u8]) -> u8 {
    data.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte))
}

pub fn lrc(data: &[u8]) -> u8 {
    (!sum8(data)).wrapping_add(1)
}

pub fn crc8_maxim(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &byte in data {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0x8C
            } else {
                crc >> 1
            };
        }
    }
    crc
}

pub fn crc16_modbus(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &byte in data {
        crc ^= byte as u16;
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

pub fn crc16_ccitt_xmodem(data: &[u8]) -> u16 {
    let mut crc = 0x0000u16;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

pub fn encode(input: &str, mode: char, checksum: char, ending: usize) -> Result<Vec<u8>, String> {
    encode_with_options(input, mode, checksum, ending, "", "", false)
}

pub fn encode_with_options(
    input: &str,
    mode: char,
    checksum: char,
    ending: usize,
    header_hex: &str,
    footer_hex: &str,
    escape_text: bool,
) -> Result<Vec<u8>, String> {
    if ending >= ENDINGS.len() {
        return Err("不支持的行结束符".into());
    }
    let header = if header_hex.trim().is_empty() {
        Vec::new()
    } else {
        parse_hex_bytes(header_hex, "帧头 HEX 需成对输入，例如 AA 55")?
    };
    let footer = if footer_hex.trim().is_empty() {
        Vec::new()
    } else {
        parse_hex_bytes(footer_hex, "帧尾 HEX 需成对输入，例如 0D 0A")?
    };

    let payload = match mode {
        'H' => parse_hex_bytes(input, "HEX 需成对输入，例如 01 03 FF")?,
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
        _ => {
            if escape_text {
                unescape_text(input)?
            } else {
                input.as_bytes().to_vec()
            }
        }
    };
    if payload.is_empty() {
        return Err("请输入发送内容".into());
    }

    let mut data = Vec::with_capacity(header.len() + payload.len() + footer.len() + 8);
    data.extend_from_slice(&header);
    data.extend_from_slice(&payload);

    // Checksum covers the payload bytes (between optional frame header and footer/ending).
    match checksum {
        'X' => data.push(payload.iter().fold(0, |acc, byte| acc ^ *byte)),
        'S' => data.push(
            payload
                .iter()
                .fold(0u8, |sum, byte| sum.wrapping_add(*byte)),
        ),
        'L' => {
            let sum = payload
                .iter()
                .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
            data.push((!sum).wrapping_add(1));
        }
        '8' => data.push(crc8_maxim(&payload)),
        'C' => data.extend_from_slice(&crc16_modbus(&payload).to_le_bytes()),
        'M' => data.extend_from_slice(&crc16_modbus(&payload).to_be_bytes()),
        'K' => data.extend_from_slice(&crc16_ccitt_xmodem(&payload).to_be_bytes()),
        'k' => data.extend_from_slice(&crc16_ccitt_xmodem(&payload).to_le_bytes()),
        '3' => data.extend_from_slice(&crc32_ieee(&payload).to_le_bytes()),
        '4' => data.extend_from_slice(&crc32_ieee(&payload).to_be_bytes()),
        _ => {}
    }

    data.extend_from_slice(&footer);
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
    clear_epoch: u64,
    connection_generation: u64,
}

impl Log {
    pub fn clear_epoch(&self) -> u64 {
        self.clear_epoch
    }

    pub fn connection_generation(&self) -> u64 {
        self.connection_generation
    }

    pub fn set_connection_generation(&mut self, generation: u64) {
        self.connection_generation = generation;
    }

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
        self.clear_epoch = self.clear_epoch.wrapping_add(1);
    }

    pub fn snapshot(&self, mode: char, show_time: bool) -> String {
        self.snapshot_with_encoding(mode, show_time, TextEncoding::Utf8)
    }

    pub fn snapshot_with_encoding(
        &self,
        mode: char,
        show_time: bool,
        encoding: TextEncoding,
    ) -> String {
        let mut out = String::new();
        for packet in &self.rows {
            let body = highlight::format_bytes_text(&packet.bytes, mode, encoding);
            if show_time {
                writeln!(out, "{}  {}  {}", packet.time, packet.direction(), body).unwrap();
            } else {
                writeln!(out, "{}  {}", packet.direction(), body).unwrap();
            }
        }
        out
    }

    pub fn received_snapshot(&self, mode: char, show_time: bool) -> String {
        self.received_snapshot_with_encoding(mode, show_time, TextEncoding::Utf8)
    }

    pub fn received_snapshot_with_encoding(
        &self,
        mode: char,
        show_time: bool,
        encoding: TextEncoding,
    ) -> String {
        let mut out = String::new();
        for packet in &self.rows {
            if !packet.tx {
                let body = highlight::format_bytes_text(&packet.bytes, mode, encoding);
                if show_time {
                    writeln!(out, "{}  RX  {}", packet.time, body).unwrap();
                } else {
                    writeln!(out, "RX  {}", body).unwrap();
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
    fn checksums_cover_standard_vectors_and_endianness() {
        let request = [0x01, 0x03, 0x00, 0x00, 0x00, 0x0A];
        assert_eq!(
            encode("01 03 00 00 00 0A", 'H', 'X', 0).unwrap(),
            [&request[..], &[0x08]].concat()
        );
        assert_eq!(
            encode("1, 3, 0, 0, 0, 10", 'D', 'S', 0).unwrap(),
            [&request[..], &[0x0E]].concat()
        );
        // LRC: two's complement of sum (0x0E + 0xF2 == 0x00 mod 256)
        assert_eq!(
            encode("01 03 00 00 00 0A", 'H', 'L', 0).unwrap(),
            [&request[..], &[0xF2]].concat()
        );
        // CRC-16/MODBUS LE & BE
        assert_eq!(
            encode("01 03 00 00 00 0A", 'H', 'C', 0).unwrap(),
            [&request[..], &[0xC5, 0xCD]].concat()
        );
        assert_eq!(
            encode("01 03 00 00 00 0A", 'H', 'M', 0).unwrap(),
            [&request[..], &[0xCD, 0xC5]].concat()
        );
        // Standard "123456789" check vectors
        assert_eq!(
            encode("123456789", 'T', '8', 0).unwrap(),
            [b"123456789".as_slice(), &[0xA1]].concat()
        );
        assert_eq!(
            encode("123456789", 'T', 'C', 0).unwrap(),
            [b"123456789".as_slice(), &[0x37, 0x4B]].concat()
        );
        assert_eq!(
            encode("123456789", 'T', 'K', 0).unwrap(),
            [b"123456789".as_slice(), &[0x31, 0xC3]].concat()
        );
        assert_eq!(
            encode("123456789", 'T', 'k', 0).unwrap(),
            [b"123456789".as_slice(), &[0xC3, 0x31]].concat()
        );
        assert_eq!(
            encode("123456789", 'T', '3', 0).unwrap(),
            [b"123456789".as_slice(), &[0x26, 0x39, 0xF4, 0xCB]].concat()
        );
        assert_eq!(
            encode("123456789", 'T', '4', 0).unwrap(),
            [b"123456789".as_slice(), &[0xCB, 0xF4, 0x39, 0x26]].concat()
        );
    }

    #[test]
    fn frame_wrapping_and_text_escaping_work() {
        let framed = encode_with_options("01 02", 'H', 'S', 0, "AA 55", "EE FF", false).unwrap();
        assert_eq!(framed, [0xAA, 0x55, 0x01, 0x02, 0x03, 0xEE, 0xFF]);

        let escaped = encode_with_options(r"AT\r\n\t\x1A\\", 'T', 'N', 0, "", "", true).unwrap();
        assert_eq!(escaped, b"AT\r\n\t\x1A\\");

        assert!(encode_with_options("AT", 'T', 'N', 0, "ZZ", "", false).is_err());
        assert!(encode_with_options(r"\x1", 'T', 'N', 0, "", "", true).is_err());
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
