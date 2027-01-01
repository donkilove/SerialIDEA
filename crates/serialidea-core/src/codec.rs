use crate::highlight;
use crate::rx_stream::TextEncoding;
use encoding_rs::{CoderResult, Decoder, GB18030, UTF_8};
use serde::Serialize;
use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::Arc;

pub const ENDINGS: [&str; 4] = ["", "\r\n", "\n", "\r"];
pub const LIMIT: usize = 4096;
const MAX_FRAME: usize = 64 * 1024;
const TOO_LONG: &str = "单次最多发送 64 KiB";

pub fn parse_hex_bytes(input: &str, err_msg: &str) -> Result<Vec<u8>, String> {
    parse_hex(input, err_msg, usize::MAX)
}

fn parse_hex(input: &str, err_msg: &str, limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((input.len() / 2).min(limit));
    let mut digits = input.chars().filter(|c| !c.is_whitespace());
    while let Some(hi) = digits.next() {
        let hi = hi.to_digit(16).ok_or(err_msg)?;
        let lo = digits.next().and_then(|c| c.to_digit(16)).ok_or(err_msg)?;
        if out.len() == limit {
            return Err(TOO_LONG.into());
        }
        out.push((hi * 16 + lo) as u8);
    }
    Ok(out)
}

pub fn unescape_text(input: &str) -> Result<Vec<u8>, String> {
    unescape(input, usize::MAX)
}

fn unescape(input: &str, limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len().min(limit));
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        if out.len() >= limit {
            return Err(TOO_LONG.into());
        }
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
                let (Some(hi), Some(lo)) = (h1.to_digit(16), h2.to_digit(16)) else {
                    return Err(format!("无效十六进制转义：\\x{h1}{h2}"));
                };
                out.push((hi * 16 + lo) as u8);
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
    let header = parse_hex(header_hex, "帧头 HEX 需成对输入，例如 AA 55", MAX_FRAME)?;
    let footer = parse_hex(footer_hex, "帧尾 HEX 需成对输入，例如 0D 0A", MAX_FRAME)?;

    let payload = match mode {
        'H' => parse_hex(input, "HEX 需成对输入，例如 01 03 FF", MAX_FRAME)?,
        'D' => {
            let mut values = Vec::new();
            for value in input
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|value| !value.is_empty())
            {
                if values.len() == MAX_FRAME {
                    return Err(TOO_LONG.into());
                }
                values.push(
                    value
                        .parse::<u8>()
                        .map_err(|_| format!("无效十进制字节（范围 0–255）：{value:.32}"))?,
                );
            }
            if values.is_empty() {
                return Err("请输入十进制字节，例如 0 13 255".into());
            }
            values
        }
        'T' if escape_text => unescape(input, MAX_FRAME)?,
        'T' if input.len() <= MAX_FRAME => input.as_bytes().to_vec(),
        'T' => return Err(TOO_LONG.into()),
        _ => return Err("不支持的发送模式".into()),
    };
    if payload.is_empty() {
        return Err("请输入发送内容".into());
    }
    if header.len() + payload.len() + footer.len() + ENDINGS[ending].len() > MAX_FRAME {
        return Err(TOO_LONG.into());
    }

    let mut data = Vec::with_capacity(header.len() + payload.len() + footer.len() + 8);
    data.extend_from_slice(&header);
    data.extend_from_slice(&payload);

    // Checksum covers the payload bytes (between optional frame header and footer/ending).
    match checksum {
        'N' => {}
        'X' => data.push(xor8(&payload)),
        'S' => data.push(sum8(&payload)),
        'L' => data.push(lrc(&payload)),
        '8' => data.push(crc8_maxim(&payload)),
        'C' => data.extend_from_slice(&crc16_modbus(&payload).to_le_bytes()),
        'M' => data.extend_from_slice(&crc16_modbus(&payload).to_be_bytes()),
        'K' => data.extend_from_slice(&crc16_ccitt_xmodem(&payload).to_be_bytes()),
        'k' => data.extend_from_slice(&crc16_ccitt_xmodem(&payload).to_le_bytes()),
        '3' => data.extend_from_slice(&crc32_ieee(&payload).to_le_bytes()),
        '4' => data.extend_from_slice(&crc32_ieee(&payload).to_be_bytes()),
        _ => return Err("不支持的校验方式".into()),
    }

    data.extend_from_slice(&footer);
    data.extend_from_slice(ENDINGS[ending].as_bytes());
    if data.len() > MAX_FRAME {
        return Err(TOO_LONG.into());
    }
    Ok(data)
}

#[derive(Clone, Debug, Serialize)]
pub struct Packet {
    pub id: u64,
    pub time: String,
    pub tx: bool,
    pub bytes: Vec<u8>,
}

/// Local time in the legacy log and capture filename format.
pub fn export_timestamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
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

    fn log_line(&self, body: &str, show_time: bool) -> String {
        if show_time {
            format!("{}  {}  {body}\n", self.time, self.direction())
        } else {
            format!("{}  {body}\n", self.direction())
        }
    }
}

pub type Rows = VecDeque<Arc<Packet>>;

// Raw serial streams can split a code point at any byte. The completing
// packet owns the character, while each packet keeps its own direction,
// timestamp and original bytes. A final partial character remains pending.
fn decode_raw(decoder: &mut Decoder, mut bytes: &[u8]) -> String {
    let mut body = String::with_capacity(bytes.len());
    loop {
        let (result, used, _) = decoder.decode_to_string(bytes, &mut body, false);
        if result == CoderResult::InputEmpty {
            break;
        }
        bytes = &bytes[used..];
        body.reserve(bytes.len().max(64));
    }
    if body.contains(['\r', '\n', '\0']) {
        body = body
            .replace('\r', "\\r")
            .replace('\n', "\\n")
            .replace('\0', "\\0");
    }
    body
}

#[derive(Clone, Default)]
pub struct Log {
    pub rows: Rows,
    pub rx: u64,
    pub tx: u64,
    pub lost: u64,
    pub expired: u64,
    next_id: u64,
    clear_epoch: u64,
    connection_generation: u64,
    stream_breaks: VecDeque<u64>,
    previous_loss: u64,
}

impl Log {
    pub fn clear_epoch(&self) -> u64 {
        self.clear_epoch
    }

    /// Remains monotonic when terminal history is cleared.
    pub(crate) fn last_packet_id(&self) -> u64 {
        self.next_id
    }

    pub fn connection_generation(&self) -> u64 {
        self.connection_generation
    }

    pub fn set_connection_generation(&mut self, generation: u64) {
        if generation != self.connection_generation {
            self.mark_stream_boundary();
        }
        self.connection_generation = generation;
    }

    /// Start new RX and TX streams at the next packet, retaining older rows.
    pub fn mark_stream_boundary(&mut self) {
        let next = self.next_id + 1;
        if !self.rows.is_empty() && self.stream_breaks.back() != Some(&next) {
            self.stream_breaks.push_back(next);
        }
    }

    pub(crate) fn starts_new_stream(&self, id: u64) -> bool {
        self.stream_breaks.binary_search(&id).is_ok()
    }

    pub fn push(&mut self, time: String, tx: bool, bytes: Vec<u8>) -> Arc<Packet> {
        let count = bytes.len() as u64;
        if tx {
            self.tx += count;
        } else {
            self.rx += count;
        }
        if self.previous_loss != self.lost {
            self.mark_stream_boundary();
            self.previous_loss = self.lost;
        }
        if self.rows.len() == LIMIT {
            if let Some(old) = self.rows.pop_front() {
                while self.stream_breaks.front().is_some_and(|&id| id <= old.id) {
                    self.stream_breaks.pop_front();
                }
            }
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
        self.stream_breaks.clear();
        self.previous_loss = 0;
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
        self.text_lines(mode, show_time, encoding, false, false)
            .collect()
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
        self.text_lines(mode, show_time, encoding, false, true)
            .collect()
    }

    /// Format the retained history one packet at a time, independently of
    /// terminal filters. Binary/decimal views always use the original bytes.
    pub fn text_lines(
        &self,
        mode: char,
        show_time: bool,
        encoding: TextEncoding,
        raw: bool,
        rx_only: bool,
    ) -> impl Iterator<Item = String> + '_ {
        let mut streams: [Option<Decoder>; 2] = [None, None];
        let mut expected = None;
        let streaming = raw && mode == 'T';
        self.rows.iter().filter_map(move |p| {
            if streaming {
                // Inspect IDs before filtering TX. Interleaved TX packets
                // leave the pending RX character intact and vice versa.
                if expected != Some(p.id) || self.starts_new_stream(p.id) {
                    streams = [None, None];
                }
                expected = p.id.checked_add(1);
            }
            if rx_only && p.tx {
                return None;
            }
            let body = if streaming {
                let decoder = streams[usize::from(p.tx)].get_or_insert_with(|| {
                    match encoding {
                        TextEncoding::Utf8 => UTF_8,
                        TextEncoding::Gb18030 => GB18030,
                    }
                    .new_decoder_without_bom_handling()
                });
                decode_raw(decoder, &p.bytes)
            } else {
                highlight::format_bytes_text(&p.bytes, mode, encoding)
            };
            Some(p.log_line(&body, show_time))
        })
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
    fn malformed_wire_options_never_fall_back_to_a_different_frame() {
        assert!(encode("AT", '?', 'N', 0).is_err());
        assert!(encode("AT", 'T', '?', 0).is_err());
        assert!(encode("AT", 'T', 'N', usize::MAX).is_err());
        for bad in [r"\x", r"\xF", r"\x+1", r"\xＦ０", r"\xé1", r"\x1z"] {
            assert!(unescape_text(bad).is_err(), "{bad}");
        }
        assert_eq!(unescape_text(r"温度\q\").unwrap(), "温度\\q\\".as_bytes());
        assert_eq!(unescape_text(r"\xFF\0\\").unwrap(), [255, 0, 92]);
        for bad in [", ,", "-1", "1.0", "1e2", "0x10", "256", "１", "1,2,x"] {
            assert!(encode(bad, 'D', 'N', 0).is_err(), "{bad}");
        }
        for bad in ["1 0 F", "ZZ", "é", "ＡＡ"] {
            assert!(encode_with_options("A", 'T', 'N', 0, bad, "", false).is_err());
            assert!(encode_with_options("A", 'T', 'N', 0, "", bad, false).is_err());
        }
    }

    #[test]
    fn wire_limit_counts_decoded_payload_checksum_wrap_and_ending() {
        for (mode, item) in [('H', "A5 "), ('D', "165,"), ('T', r"\xA5")] {
            let input = item.repeat(MAX_FRAME);
            let wire = encode_with_options(&input, mode, 'N', 0, "", "", true).unwrap();
            assert_eq!(wire, vec![0xa5; MAX_FRAME]);
            assert!(encode_with_options(&input, mode, 'X', 0, "", "", true).is_err());
            assert!(encode_with_options(&(input + item), mode, 'N', 0, "", "", true).is_err());
        }
        let input = "A".repeat(MAX_FRAME - 6);
        let frame = encode_with_options(&input, 'T', 'C', 1, "AA", "55", false).unwrap();
        assert_eq!(frame.len(), MAX_FRAME);
        assert_eq!(&frame[MAX_FRAME - 3..], &[0x55, 13, 10]);
        assert!(encode_with_options(&input, 'T', 'C', 1, "AA BB", "55", false).is_err());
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
    fn raw_text_never_joins_across_gaps_loss_or_connections() {
        for gap in 0..4 {
            let mut log = Log::default();
            log.set_connection_generation(1);
            log.push("a".into(), false, vec![0xe6]);
            log.push("b".into(), true, vec![0xe5]);
            match gap {
                0 => log.next_id += 1,
                1 => log.lost += 10,
                2 => log.set_connection_generation(2),
                _ => log.mark_stream_boundary(),
            }
            log.push("c".into(), true, vec![0xba, 0xa6]);
            log.push("d".into(), false, vec![0xb8, 0xa9]);
            for rx_only in [false, true] {
                let text: String = log
                    .text_lines('T', false, TextEncoding::Utf8, true, rx_only)
                    .collect();
                assert!(!text.contains(['温', '度']), "{text}");
                assert_eq!(text.lines().count(), if rx_only { 2 } else { 4 });
            }
        }
        let mut log = Log::default();
        for _ in 0..LIMIT * 2 {
            log.mark_stream_boundary();
            log.push("next".into(), false, vec![b'A']);
        }
        assert_eq!(log.stream_breaks.len(), LIMIT);
        log.clear();
        assert!(log.stream_breaks.is_empty());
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
