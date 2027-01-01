use crate::codec;
use encoding_rs::{Decoder, GB18030, UTF_8};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

pub const MAX_STREAM_BYTES: usize = 64 * 1024;
pub const MAX_STREAM_TEXT: usize = 64 * 1024;
pub const MAX_REGEX_PATTERN_BYTES: usize = 4096;
pub const MAX_REGEX_REPEAT: usize = 128;
pub const MAX_REGEX_REPEAT_BUDGET: usize = 128;

static STREAM_TOKEN_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextEncoding {
    #[default]
    #[serde(rename = "utf-8")]
    Utf8,
    #[serde(rename = "gb18030")]
    Gb18030,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchMode {
    Text,
    Hex,
    Regex,
}

impl MatchMode {
    pub fn parse(mode: &str) -> Option<Self> {
        match mode {
            "text" => Some(Self::Text),
            "hex" => Some(Self::Hex),
            "regex" => Some(Self::Regex),
            _ => None,
        }
    }
}

pub fn supported_regex_subset(pattern: &str) -> bool {
    let chars: Vec<char> = pattern.chars().collect();
    let mut in_class = false;
    let mut class_has_content = false;
    let mut class_after_caret = false;
    let mut repeat_budget = 0usize;
    let mut index = 0usize;

    while index < chars.len() {
        let ch = chars[index];
        if ch == '\\' {
            let Some(escaped) = chars.get(index + 1).copied() else {
                return false;
            };
            if escaped.is_ascii_digit() || matches!(escaped, 'Q' | 'E' | 'p' | 'P') {
                return false;
            }
            if matches!(escaped, 'b' | 'B') && chars.get(index + 2) == Some(&'{') {
                return false;
            }
            if in_class {
                class_has_content = true;
                class_after_caret = false;
            }
            index += 2;
            continue;
        }

        if in_class {
            if !class_has_content && !class_after_caret && ch == '^' {
                class_after_caret = true;
                index += 1;
                continue;
            }
            if ch == ']' && class_has_content {
                in_class = false;
                class_has_content = false;
                class_after_caret = false;
                index += 1;
                continue;
            }
            if ch == '[' {
                return false;
            }
            if matches!(
                (ch, chars.get(index + 1).copied()),
                ('&', Some('&')) | ('-', Some('-')) | ('~', Some('~'))
            ) {
                return false;
            }
            class_has_content = true;
            class_after_caret = false;
            index += 1;
            continue;
        }

        if ch == '[' {
            in_class = true;
            class_has_content = false;
            class_after_caret = false;
            index += 1;
            continue;
        }
        if ch == '{' {
            let mut cursor = index + 1;
            let min_start = cursor;
            while chars
                .get(cursor)
                .is_some_and(|character| character.is_ascii_digit())
            {
                cursor += 1;
            }
            if cursor > min_start {
                let min = chars[min_start..cursor]
                    .iter()
                    .collect::<String>()
                    .parse::<usize>()
                    .unwrap_or(usize::MAX);
                let mut max = min;
                let mut has_max = false;
                if chars.get(cursor) == Some(&',') {
                    cursor += 1;
                    let max_start = cursor;
                    while chars
                        .get(cursor)
                        .is_some_and(|character| character.is_ascii_digit())
                    {
                        cursor += 1;
                    }
                    if cursor > max_start {
                        max = chars[max_start..cursor]
                            .iter()
                            .collect::<String>()
                            .parse::<usize>()
                            .unwrap_or(usize::MAX);
                        has_max = true;
                    }
                }
                if chars.get(cursor) == Some(&'}') {
                    if min > MAX_REGEX_REPEAT || (has_max && max > MAX_REGEX_REPEAT) {
                        return false;
                    }
                    repeat_budget = repeat_budget.saturating_add(if has_max { max } else { min });
                    if repeat_budget > MAX_REGEX_REPEAT_BUDGET {
                        return false;
                    }
                }
            }
        }
        if ch == '('
            && chars.get(index + 1) == Some(&'?')
            && chars
                .get(index + 2)
                .is_some_and(|flag| matches!(flag, 'i' | 'm' | 's' | 'U' | 'x' | '-'))
        {
            return false;
        }
        index += 1;
    }
    true
}

pub fn validate_match_pattern(mode: &str, pattern: &str) -> Result<(), String> {
    if pattern.trim().is_empty() {
        return Err("请输入匹配条件".into());
    }
    let Some(parsed) = MatchMode::parse(mode) else {
        return Err(format!("不支持的匹配模式：{mode}"));
    };
    match parsed {
        MatchMode::Text => Ok(()),
        MatchMode::Hex => {
            let bytes = codec::parse_hex_bytes(pattern, "HEX 匹配需成对十六进制字符，例如 01 03")?;
            if bytes.is_empty() {
                return Err("HEX 匹配需成对十六进制字符，例如 01 03".into());
            }
            Ok(())
        }
        MatchMode::Regex => compile_safe_regex(pattern).map(|_| ()),
    }
}

pub fn compile_safe_regex(pattern: &str) -> Result<Regex, String> {
    if pattern.is_empty() {
        return Err("请输入匹配条件".into());
    }
    if pattern.len() > MAX_REGEX_PATTERN_BYTES {
        return Err(format!(
            "正则表达式不能超过 {MAX_REGEX_PATTERN_BYTES} 个 UTF-8 字节"
        ));
    }
    if !supported_regex_subset(pattern) {
        return Err("正则表达式包含不受支持的语法或超大重复次数".into());
    }
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .size_limit(256 * 1024)
        .build()
        .map_err(|err| format!("正则表达式无效或不受支持：{err}"))
}

pub fn is_valid_safe_regex(pattern: &str) -> bool {
    compile_safe_regex(pattern).is_ok()
}

pub fn decode_bytes_lossy(bytes: &[u8], encoding: TextEncoding) -> String {
    match encoding {
        TextEncoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        TextEncoding::Gb18030 => {
            let (cow, _, _) = GB18030.decode(bytes);
            cow.into_owned()
        }
    }
}

fn create_decoder(encoding: TextEncoding) -> Decoder {
    match encoding {
        TextEncoding::Utf8 => UTF_8.new_decoder_without_bom_handling(),
        TextEncoding::Gb18030 => GB18030.new_decoder_without_bom_handling(),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StreamCursor {
    pub byte: usize,
    pub text: usize,
}

pub struct RxAnalysisStream {
    token: u64,
    generation: u64,
    encoding: TextEncoding,
    decoder: Decoder,
    byte_data: Vec<u8>,
    byte_base: usize,
    byte_end: usize,
    text_data: String,
    text_prefix: String,
    text_base: usize,
    text_end: usize,
}

impl RxAnalysisStream {
    pub fn new(generation: u64, encoding: TextEncoding) -> Self {
        Self {
            token: STREAM_TOKEN_SEQ.fetch_add(1, Ordering::Relaxed),
            generation,
            encoding,
            decoder: create_decoder(encoding),
            byte_data: Vec::new(),
            byte_base: 0,
            byte_end: 0,
            text_data: String::new(),
            text_prefix: String::new(),
            text_base: 0,
            text_end: 0,
        }
    }

    pub fn token(&self) -> u64 {
        self.token
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    pub fn cursor(&self) -> StreamCursor {
        StreamCursor {
            byte: self.byte_end,
            text: self.text_end,
        }
    }

    pub fn text(&self) -> &str {
        &self.text_data
    }

    pub fn text_start(&self) -> usize {
        self.text_base
    }

    pub fn text_end(&self) -> usize {
        self.text_end
    }

    pub(crate) fn ends_with_since(&self, start: usize, suffix: &[u8]) -> bool {
        self.byte_end.saturating_sub(start) >= suffix.len() && self.byte_data.ends_with(suffix)
    }

    pub fn append(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }

        if chunk.len() >= MAX_STREAM_BYTES {
            let start = chunk.len() - MAX_STREAM_BYTES;
            self.byte_data.clear();
            self.byte_data.extend_from_slice(&chunk[start..]);
            self.byte_end += chunk.len();
            self.byte_base = self.byte_end - self.byte_data.len();
        } else {
            self.byte_data.extend_from_slice(chunk);
            self.byte_end += chunk.len();
            if self.byte_data.len() > MAX_STREAM_BYTES {
                let dropped = self.byte_data.len() - MAX_STREAM_BYTES;
                self.byte_data.drain(..dropped);
                self.byte_base += dropped;
            }
        }

        // Streaming decode with encoding_rs (supports UTF-8 & GB18030 multi-byte splits).
        let mut decoded = String::with_capacity(
            self.decoder
                .max_utf8_buffer_length(chunk.len())
                .unwrap_or(chunk.len() * 4),
        );
        let mut src = chunk;
        loop {
            let (result, read, _) = self.decoder.decode_to_string(src, &mut decoded, false);
            src = &src[read..];
            match result {
                encoding_rs::CoderResult::InputEmpty => break,
                encoding_rs::CoderResult::OutputFull => {
                    decoded.reserve(src.len().saturating_mul(4).max(64));
                }
            }
        }

        self.text_data.push_str(&decoded);
        self.text_end = self.text_base + self.text_data.len();
        if self.text_data.len() > MAX_STREAM_TEXT {
            let mut dropped = self.text_data.len() - MAX_STREAM_TEXT;
            while dropped < self.text_data.len() && !self.text_data.is_char_boundary(dropped) {
                dropped += 1;
            }
            if let Some(last_ch) = self.text_data[..dropped].chars().next_back() {
                self.text_prefix.clear();
                self.text_prefix.push(last_ch);
            }
            self.text_data.drain(..dropped);
            self.text_base += dropped;
            self.text_end = self.text_base + self.text_data.len();
        }
    }
}

pub struct StreamPatternState {
    token: u64,
    mode: MatchMode,
    pattern: String,
    // Overlap is allowed across packets, never across the point where this
    // rule was enabled or this particular sequence step started listening.
    armed_at: StreamCursor,
    skip_partial_char: bool,
    byte_cursor: usize,
    text_cursor: usize,
    regex_resume: usize,
    regex: Option<Regex>,
    hex_needle: Option<Vec<u8>>,
}

impl StreamPatternState {
    pub fn create(stream: &RxAnalysisStream, mode: &str, pattern: &str) -> Result<Self, String> {
        let parsed_mode = MatchMode::parse(mode).ok_or_else(|| "不支持的匹配模式".to_string())?;
        if pattern.is_empty() {
            return Err("请输入匹配条件".into());
        }
        let cursor = stream.cursor();
        let regex = if parsed_mode == MatchMode::Regex {
            Some(compile_safe_regex(pattern)?)
        } else {
            None
        };
        let hex_needle = if parsed_mode == MatchMode::Hex {
            let parsed = codec::parse_hex_bytes(pattern, "HEX 匹配需成对十六进制字符，例如 01 03")?;
            if parsed.is_empty() {
                return Err("HEX 匹配需成对十六进制字符，例如 01 03".into());
            }
            Some(parsed)
        } else {
            None
        };
        Ok(Self {
            token: stream.token(),
            mode: parsed_mode,
            pattern: pattern.to_string(),
            armed_at: cursor,
            // For both supported encodings (without BOM sniffing), a
            // non-neutral decoder is waiting for the rest of a character.
            skip_partial_char: parsed_mode != MatchMode::Hex
                && stream.decoder.latin1_byte_compatible_up_to(&[]).is_none(),
            byte_cursor: cursor.byte,
            text_cursor: cursor.text,
            regex_resume: cursor.text,
            regex,
            hex_needle,
        })
    }

    pub fn token(&self) -> u64 {
        self.token
    }

    pub fn mode(&self) -> MatchMode {
        self.mode
    }

    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    fn reset_for_stream(&mut self, stream: &RxAnalysisStream) {
        self.token = stream.token();
        self.armed_at = StreamCursor { byte: 0, text: 0 };
        self.skip_partial_char = false;
        self.byte_cursor = stream.byte_base;
        self.text_cursor = stream.text_base;
        self.regex_resume = stream.text_base;
    }

    pub fn find_new_match(&mut self, stream: &RxAnalysisStream) -> bool {
        if self.token != stream.token() {
            self.reset_for_stream(stream);
        }
        if self.skip_partial_char {
            if self.armed_at.text >= stream.text_base {
                let tail = &stream.text_data[self.armed_at.text - stream.text_base..];
                let Some(ch) = tail.chars().next() else {
                    return false;
                };
                self.armed_at.text += ch.len_utf8();
                self.text_cursor = self.armed_at.text;
            }
            self.skip_partial_char = false;
        }
        match self.mode {
            MatchMode::Hex => self.match_hex(stream),
            MatchMode::Text => self.match_text(stream),
            MatchMode::Regex => self.match_regex(stream),
        }
    }

    fn match_hex(&mut self, stream: &RxAnalysisStream) -> bool {
        let Some(needle) = self.hex_needle.as_deref() else {
            return false;
        };
        if needle.is_empty() || stream.byte_data.len() < needle.len() {
            return false;
        }
        let overlap = needle.len() - 1;
        let search_start = self
            .byte_cursor
            .saturating_sub(overlap)
            .max(self.armed_at.byte)
            .max(stream.byte_base);
        let local_start = search_start.saturating_sub(stream.byte_base);
        let last_start = stream.byte_data.len() - needle.len();

        for i in local_start..=last_start {
            if &stream.byte_data[i..i + needle.len()] != needle {
                continue;
            }
            let abs_start = stream.byte_base + i;
            let abs_end = abs_start + needle.len();
            if abs_end <= self.byte_cursor {
                continue;
            }
            self.byte_cursor = stream.byte_end;
            return true;
        }

        self.byte_cursor = self
            .byte_cursor
            .max(stream.byte_end.saturating_sub(overlap));
        false
    }

    fn match_text(&mut self, stream: &RxAnalysisStream) -> bool {
        if self.pattern.is_empty() || stream.text_data.len() < self.pattern.len() {
            return false;
        }
        let overlap = self.pattern.len().saturating_sub(1);
        let search_start = self
            .text_cursor
            .saturating_sub(overlap)
            .max(self.armed_at.text)
            .max(stream.text_base);
        let mut local_start = search_start.saturating_sub(stream.text_base);
        while local_start > 0 && !stream.text_data.is_char_boundary(local_start) {
            local_start -= 1;
        }

        let mut scan_from = local_start;
        while let Some(rel) = stream.text_data[scan_from..].find(&self.pattern) {
            let found = scan_from + rel;
            let abs_start = stream.text_base + found;
            let abs_end = abs_start + self.pattern.len();
            if abs_end > self.text_cursor {
                self.text_cursor = stream.text_end;
                return true;
            }
            let next_step = stream.text_data[found..]
                .chars()
                .next()
                .map_or(1, char::len_utf8);
            scan_from = found + next_step;
            if scan_from > stream.text_data.len() {
                break;
            }
        }

        self.text_cursor = self
            .text_cursor
            .max(stream.text_end.saturating_sub(overlap));
        false
    }

    fn match_regex(&mut self, stream: &RxAnalysisStream) -> bool {
        let Some(regex) = self.regex.as_ref() else {
            return false;
        };
        if self.pattern.is_empty() {
            return false;
        }

        // Keep preceding char as context when trimmed so start anchors cannot hit
        // a synthetic start and \b / \B still observe the true adjacent char.
        // A freshly armed sequence step has its own start for ^ and \b.
        // Old bytes from a previous step must not invalidate an anchored reply.
        let base = stream.text_base.max(self.armed_at.text);
        let data = &stream.text_data[base - stream.text_base..];
        let prefix = if stream.text_base > self.armed_at.text {
            stream.text_prefix.as_str()
        } else {
            ""
        };
        let text_offset = prefix.len();
        let mut match_buf = String::new();
        let match_text: &str = if prefix.is_empty() {
            data
        } else {
            match_buf.reserve(prefix.len() + data.len());
            match_buf.push_str(prefix);
            match_buf.push_str(data);
            &match_buf
        };

        // A packet can contain a complete reply followed by the start of
        // another. Resume just after the match, but don't report a second
        // hit unless it extends beyond the already consumed snapshot.
        let mut from = text_offset + self.regex_resume.saturating_sub(base);
        while from < match_text.len() && !match_text.is_char_boundary(from) {
            from += 1;
        }

        while from <= match_text.len() {
            let Some(m) = regex.find_at(match_text, from) else {
                break;
            };
            let start = m.start();
            let end = m.end();
            if start >= text_offset && end >= text_offset {
                let abs_start = base + (start - text_offset);
                let abs_end = base + (end - text_offset);
                let is_new = if end == start {
                    abs_start >= self.text_cursor
                } else {
                    abs_end > self.text_cursor
                };
                self.regex_resume = abs_end.saturating_add(usize::from(start == end));
                if is_new {
                    self.text_cursor = stream.text_end;
                    return true;
                }
            }
            if end > start {
                from = end;
            } else if start < match_text.len() {
                let step = match_text[start..].chars().next().map_or(1, char::len_utf8);
                from = start + step;
            } else {
                break;
            }
        }

        self.text_cursor = self.text_cursor.max(stream.text_base);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_text_split_at_every_byte_boundary() {
        let payload = b"AT+READY";
        for split in 1..payload.len() {
            let mut stream = RxAnalysisStream::new(1, TextEncoding::Utf8);
            let mut state = StreamPatternState::create(&stream, "text", "AT+READY").unwrap();
            stream.append(&payload[..split]);
            assert!(!state.find_new_match(&stream));
            stream.append(&payload[split..]);
            assert!(state.find_new_match(&stream));
        }
    }

    #[test]
    fn matches_hex_and_regex_across_packet_boundaries() {
        let mut hex_stream = RxAnalysisStream::new(1, TextEncoding::Utf8);
        let mut hex_state = StreamPatternState::create(&hex_stream, "hex", "AA 55 01").unwrap();
        hex_stream.append(&[0xAA, 0x55]);
        assert!(!hex_state.find_new_match(&hex_stream));
        hex_stream.append(&[0x01]);
        assert!(hex_state.find_new_match(&hex_stream));

        let mut re_stream = RxAnalysisStream::new(2, TextEncoding::Utf8);
        let mut re_state = StreamPatternState::create(&re_stream, "regex", r"TEMP=\d+").unwrap();
        re_stream.append(b"TEMP=");
        assert!(!re_state.find_new_match(&re_stream));
        re_stream.append(b"42");
        assert!(re_state.find_new_match(&re_stream));
    }

    #[test]
    fn overlapping_search_never_borrows_a_prefix_from_before_arming() {
        for (mode, pattern) in [("text", "PING"), ("hex", "50 49 4E 47"), ("regex", "P.NG")] {
            let mut stream = RxAnalysisStream::new(1, TextEncoding::Utf8);
            stream.append(b"PI");
            let mut matcher = StreamPatternState::create(&stream, mode, pattern).unwrap();
            stream.append(b"NG");
            assert!(!matcher.find_new_match(&stream), "{mode}");
            stream.append(b"PI");
            assert!(!matcher.find_new_match(&stream));
            stream.append(b"NG");
            assert!(matcher.find_new_match(&stream));
        }
    }

    #[test]
    fn each_new_expectation_can_anchor_its_own_split_response() {
        let mut stream = RxAnalysisStream::new(1, TextEncoding::Utf8);
        stream.append("旧应答".as_bytes());
        for _ in 0..3 {
            let mut matcher = StreamPatternState::create(&stream, "regex", "^OK$").unwrap();
            stream.append(b"O");
            assert!(!matcher.find_new_match(&stream));
            stream.append(b"K");
            assert!(matcher.find_new_match(&stream));
            stream.append(b"OK");
            assert!(!matcher.find_new_match(&stream));
        }
    }

    #[test]
    fn successful_match_keeps_the_next_packets_partial_prefix() {
        for (mode, pattern) in [("text", "OK"), ("hex", "4F 4B"), ("regex", "O[K]")] {
            let mut stream = RxAnalysisStream::new(1, TextEncoding::Utf8);
            let mut matcher = StreamPatternState::create(&stream, mode, pattern).unwrap();
            stream.append(b"OK OK O");
            assert!(matcher.find_new_match(&stream), "{mode}");
            assert!(!matcher.find_new_match(&stream), "{mode}");
            stream.append(b"K");
            assert!(matcher.find_new_match(&stream), "{mode}");
        }
    }

    #[test]
    fn arming_mid_character_excludes_only_that_character_from_the_new_matcher() {
        for (encoding, bytes) in [
            (TextEncoding::Utf8, "温".as_bytes()),
            (TextEncoding::Gb18030, &[0xCE, 0xC2]),
        ] {
            let mut stream = RxAnalysisStream::new(1, encoding);
            let mut original = StreamPatternState::create(&stream, "text", "温").unwrap();
            stream.append(&bytes[..1]);
            let mut fresh = StreamPatternState::create(&stream, "text", "温").unwrap();
            let mut expect = StreamPatternState::create(&stream, "regex", "^OK$").unwrap();
            stream.append(&bytes[1..]);
            assert!(original.find_new_match(&stream));
            assert!(!fresh.find_new_match(&stream), "{encoding:?}");
            stream.append(b"OK");
            assert!(expect.find_new_match(&stream), "{encoding:?}");
            stream.append(bytes);
            assert!(fresh.find_new_match(&stream));
        }
    }

    #[test]
    fn consumes_snapshot_and_avoids_replaying_old_hits() {
        for (mode, pattern, data) in [
            ("text", "OK", b"OK OK".as_slice()),
            ("hex", "4F 4B", &[0x4F, 0x4B, 0x4F, 0x4B]),
            ("regex", "OK", b"OK OK"),
        ] {
            let mut stream = RxAnalysisStream::new(1, TextEncoding::Utf8);
            let mut state = StreamPatternState::create(&stream, mode, pattern).unwrap();
            stream.append(data);
            assert!(state.find_new_match(&stream));
            stream.append(b"X");
            assert!(!state.find_new_match(&stream));
        }
    }

    #[test]
    fn decodes_utf8_and_gb18030_split_across_packets() {
        let utf8_bytes = "温度".as_bytes();
        let mut u_stream = RxAnalysisStream::new(1, TextEncoding::Utf8);
        u_stream.append(&utf8_bytes[..2]);
        u_stream.append(&utf8_bytes[2..]);
        assert_eq!(u_stream.text(), "温度");

        // GB18030 for "温度": CE C2 B6 C8
        let mut gb_stream = RxAnalysisStream::new(1, TextEncoding::Gb18030);
        let mut gb_state = StreamPatternState::create(&gb_stream, "text", "温度").unwrap();
        gb_stream.append(&[0xCE]);
        assert!(!gb_state.find_new_match(&gb_stream));
        gb_stream.append(&[0xC2, 0xB6, 0xC8]);
        assert_eq!(gb_stream.text(), "温度");
        assert!(gb_state.find_new_match(&gb_stream));
    }

    #[test]
    fn preserves_word_boundary_and_blocks_fake_start_anchor_after_trim() {
        let mut anchor_stream = RxAnalysisStream::new(1, TextEncoding::Utf8);
        let mut anchor_state =
            StreamPatternState::create(&anchor_stream, "regex", "^A.*B$").unwrap();
        anchor_stream.append(b"X");
        anchor_stream.append(&vec![b'A'; 65_536]);
        assert!(!anchor_state.find_new_match(&anchor_stream));
        anchor_stream.append(b"B");
        assert!(!anchor_state.find_new_match(&anchor_stream));

        let mut boundary_stream = RxAnalysisStream::new(2, TextEncoding::Utf8);
        let mut boundary_state =
            StreamPatternState::create(&boundary_stream, "regex", r"\bOK\b").unwrap();
        let mut payload = b"XOK ".to_vec();
        payload.extend(std::iter::repeat_n(b'a', 65_533));
        boundary_stream.append(&payload);
        assert_eq!(boundary_stream.text_start(), 1);
        assert!(!boundary_state.find_new_match(&boundary_stream));

        let mut non_boundary_stream = RxAnalysisStream::new(3, TextEncoding::Utf8);
        let mut non_boundary_state =
            StreamPatternState::create(&non_boundary_stream, "regex", r"\BOK").unwrap();
        non_boundary_stream.append(&payload);
        assert!(non_boundary_state.find_new_match(&non_boundary_stream));
    }

    #[test]
    fn supports_sequence_baseline_and_safe_zero_width_anchors() {
        let mut stream = RxAnalysisStream::new(1, TextEncoding::Utf8);
        stream.append(b"OK old response");
        let mut state = StreamPatternState::create(&stream, "text", "OK").unwrap();
        assert!(!state.find_new_match(&stream));
        stream.append(b" OK new response");
        assert!(state.find_new_match(&stream));

        let mut z_stream = RxAnalysisStream::new(2, TextEncoding::Utf8);
        assert!(StreamPatternState::create(&z_stream, "regex", "(?=OK)").is_err());
        let mut z_state = StreamPatternState::create(&z_stream, "regex", "^OK$").unwrap();
        z_stream.append(b"OK");
        assert!(z_state.find_new_match(&z_stream));
        z_stream.append(b"X");
        assert!(!z_state.find_new_match(&z_stream));
    }
}
