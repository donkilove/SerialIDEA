use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

pub const MAX_PLOT_SAMPLES: usize = 2000;
/// Bound both dimensions of a session, including streams that keep inventing
/// keys. These limits only affect the plot, never RX logging or capture.
pub const MAX_PLOT_CHANNELS: usize = 64;
pub const MAX_CHANNEL_NAME_BYTES: usize = 128;
const MAX_AUTO_BUFFER: usize = 64 * 1024;
const MAX_TEXT_LINE: usize = 64 * 1024;
const MAX_BINARY_BUFFER: usize = 64 * 1024;
const JUSTFLOAT_TAIL: [u8; 4] = [0x00, 0x00, 0x80, 0x7F];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlotProtocol {
    #[default]
    Auto,
    Text,
    JustFloat,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlotSample {
    pub seq: u64,
    pub time: String,
    pub values: Vec<Option<f64>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlotSeries {
    pub channels: Vec<String>,
    pub samples: Vec<PlotSample>,
}

// FireWater channel names come from the device and may include delimiters.
fn csv_text(out: &mut String, field: &str) {
    if !field.contains([',', '"', '\r', '\n']) {
        out.push_str(field);
        return;
    }
    out.push('"');
    for c in field.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
}

impl PlotSeries {
    pub fn to_csv(&self) -> String {
        let mut out = String::new();
        out.push_str("seq,time");
        for ch in &self.channels {
            out.push(',');
            csv_text(&mut out, ch);
        }
        out.push('\n');
        for sample in &self.samples {
            let _ = write!(out, "{},", sample.seq);
            csv_text(&mut out, &sample.time);
            for idx in 0..self.channels.len() {
                out.push(',');
                if let Some(Some(v)) = sample.values.get(idx)
                    && v.is_finite()
                {
                    let _ = write!(out, "{v}");
                }
            }
            out.push('\n');
        }
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlotterSnapshot {
    pub plot_epoch: u64,
    pub series: PlotSeries,
    #[serde(skip)]
    pub limited: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlotFrame {
    pub channels: Vec<String>,
    pub values: Vec<f64>,
    pub time: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedValues {
    pub channels: Vec<String>,
    pub values: Vec<f64>,
}

#[derive(Clone, Debug)]
struct ParsedJustFloatFrame {
    channels: Vec<String>,
    values: Vec<f64>,
    start: usize,
    end: usize,
}

impl ParsedJustFloatFrame {
    fn wire_channels(&self) -> usize {
        (self.end - self.start - JUSTFLOAT_TAIL.len()) / 4
    }
}

fn is_justfloat_tail(bytes: &[u8], offset: usize) -> bool {
    bytes.get(offset..offset + 4) == Some(JUSTFLOAT_TAIL.as_slice())
}

fn parse_justfloat_frames_from(bytes: &[u8], start: usize) -> Vec<ParsedJustFloatFrame> {
    let mut frames = Vec::new();
    let mut frame_start = start;
    let mut i = start;

    while i + 4 <= bytes.len() {
        if is_justfloat_tail(bytes, i) {
            let payload_len = i - frame_start;
            if payload_len >= 4 && payload_len.is_multiple_of(4) {
                let ch_count = payload_len / 4;
                // Validate the whole frame, including the omitted tail.
                let mut values = Vec::with_capacity(ch_count.min(MAX_PLOT_CHANNELS));
                let mut valid = true;
                for c in 0..ch_count {
                    let off = frame_start + c * 4;
                    let raw = [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]];
                    let v = f32::from_le_bytes(raw) as f64;
                    if !v.is_finite() {
                        valid = false;
                        break;
                    }
                    if values.len() < MAX_PLOT_CHANNELS {
                        values.push(v);
                    }
                }
                if valid && !values.is_empty() {
                    let channels = (1..=values.len()).map(|idx| format!("CH{idx}")).collect();
                    frames.push(ParsedJustFloatFrame {
                        channels,
                        values,
                        start: frame_start,
                        end: i + 4,
                    });
                }
            }
            frame_start = i + 4;
            i += 4;
        } else {
            i += 1;
        }
    }
    frames
}

fn is_printable_text(text: &str) -> bool {
    text.chars()
        .all(|c| c == '\r' || c == '\n' || c == '\t' || c >= ' ')
}

fn complete_non_numeric_line_prefix_len(bytes: &[u8]) -> usize {
    let Some(last_nl) = bytes.iter().rposition(|&b| b == b'\n') else {
        return 0;
    };
    let complete = &bytes[..=last_nl];
    let Ok(text) = std::str::from_utf8(complete) else {
        return 0;
    };
    if !is_printable_text(text) {
        return 0;
    }
    if text.split('\n').any(|line| parse_text_line(line).is_some()) {
        return 0;
    }
    complete.len()
}

fn printable_prefix_len(bytes: &[u8]) -> usize {
    let mut end = 0;
    while end < bytes.len() {
        let byte = bytes[end];
        if byte == b'\n' || byte == b'\r' || byte == b'\t' {
            end += 1;
            continue;
        }
        if byte < 0x20 {
            break;
        }
        if byte >= 0x80 {
            let width = if (byte & 0xE0) == 0xC0 {
                2
            } else if (byte & 0xF0) == 0xE0 {
                3
            } else if (byte & 0xF8) == 0xF0 {
                4
            } else {
                0
            };
            if width == 0 || end + width > bytes.len() {
                break;
            }
            if !bytes[end + 1..end + width]
                .iter()
                .all(|&b| (b & 0xC0) == 0x80)
            {
                break;
            }
            end += width;
            continue;
        }
        end += 1;
    }
    end
}

fn find_auto_justfloat_frames(bytes: &[u8]) -> Option<(Vec<ParsedJustFloatFrame>, usize)> {
    let line_prefix = complete_non_numeric_line_prefix_len(bytes);
    if line_prefix > 0 {
        let frames = parse_justfloat_frames_from(bytes, line_prefix);
        if frames.first().is_some_and(|f| f.start == line_prefix) {
            return Some((frames, line_prefix));
        }
    }

    // Prefer a validated frame at offset 0 before stripping anything. An all-zero
    // first float is ambiguous with leading padding, so require consecutive
    // consistent frames to confirm it.
    let direct = parse_justfloat_frames_from(bytes, 0);
    let starts_with_zero_float = bytes.len() >= 4 && bytes[..4] == [0, 0, 0, 0];
    if direct.first().is_some_and(|f| f.start == 0) {
        let direct_is_consistent = direct.len() >= 2
            && direct
                .iter()
                .all(|f| f.wire_channels() == direct[0].wire_channels());
        if !starts_with_zero_float || direct_is_consistent {
            return Some((direct, 0));
        }
    }

    let printable_prefix = printable_prefix_len(bytes);
    if printable_prefix > 0 {
        let frames = parse_justfloat_frames_from(bytes, printable_prefix);
        if frames.first().is_some_and(|f| f.start == printable_prefix) {
            return Some((frames, printable_prefix));
        }
    }

    // Resynchronize only when the frame boundary is unambiguous. With two or more
    // tails, the gap between consecutive tails uniquely defines the channel count
    // for both single- and multi-channel streams. With a single tail, accept only
    // when there is exactly one valid frame-start candidate.
    let mut tails = Vec::new();
    let mut i = 4usize;
    while i + 4 <= bytes.len() {
        if is_justfloat_tail(bytes, i) {
            tails.push(i);
            i += 4;
        } else {
            i += 1;
        }
    }
    if tails.is_empty() {
        return None;
    }

    if tails.len() >= 2 {
        for pair in tails.windows(2) {
            let first_tail = pair[0];
            let second_tail = pair[1];
            let Some(payload_len) = second_tail.checked_sub(first_tail + 4) else {
                continue;
            };
            if payload_len < 4 || !payload_len.is_multiple_of(4) {
                continue;
            }
            let expected_channels = payload_len / 4;

            if let Some(candidate_start) = first_tail.checked_sub(payload_len) {
                let frames = parse_justfloat_frames_from(bytes, candidate_start);
                if frames.len() >= 2
                    && frames[0].start == candidate_start
                    && frames
                        .iter()
                        .all(|f| f.wire_channels() == expected_channels)
                {
                    return Some((frames, candidate_start));
                }
            }

            let second_start = first_tail + 4;
            let frames_from_second = parse_justfloat_frames_from(bytes, second_start);
            if !frames_from_second.is_empty()
                && frames_from_second[0].start == second_start
                && frames_from_second
                    .iter()
                    .all(|f| f.wire_channels() == expected_channels)
            {
                return Some((frames_from_second, second_start));
            }
        }
        return None;
    }

    let tail = tails[0];
    let mut unique_match: Option<(Vec<ParsedJustFloatFrame>, usize)> = None;
    let mut start = tail - 4;
    loop {
        let frames = parse_justfloat_frames_from(bytes, start);
        if frames.first().is_some_and(|f| f.start == start) {
            if unique_match.is_some() {
                return None;
            }
            unique_match = Some((frames, start));
        }
        if start < 4 {
            break;
        }
        start -= 4;
    }
    unique_match
}

fn is_number_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut i = 0;
    if matches!(bytes[i], b'+' | b'-') {
        i += 1;
    }
    let int_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let has_int = i > int_start;
    let mut has_frac = false;
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        has_frac = i > frac_start;
    }
    if !has_int && !has_frac {
        return false;
    }
    if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
        i += 1;
        if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            return false;
        }
    }
    i == bytes.len()
}

fn parse_finite_number(token: &str) -> Option<f64> {
    if !is_number_token(token) {
        return None;
    }
    token.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn scan_number_prefix(s: &str) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut i = 0;
    if matches!(bytes[i], b'+' | b'-') {
        i += 1;
    }
    let int_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let has_int = i > int_start;
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let has_frac = i > frac_start;
        if !has_int && !has_frac {
            return None;
        }
    } else if !has_int {
        return None;
    }
    if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
        let exp_mark = i;
        i += 1;
        if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            // Backtrack exponent marker if not followed by digits
            i = exp_mark;
        }
    }
    let slice = &s[..i];
    slice
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| (v, i))
}

fn parse_kv_pairs(line: &str, limited: &mut bool) -> Option<ParsedValues> {
    let bytes = line.as_bytes();
    let mut channels = Vec::new();
    let mut values = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            i += 1;
            continue;
        }
        let key_start = i;
        i += 1;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric()
                || bytes[i] == b'_'
                || bytes[i] == b'.'
                || bytes[i] == b'-')
        {
            i += 1;
        }
        let key_end = i;
        let mut cursor = key_end;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= bytes.len() || !matches!(bytes[cursor], b':' | b'=') {
            continue;
        }
        cursor += 1;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if let Some((num, consumed)) = scan_number_prefix(&line[cursor..]) {
            i = cursor + consumed;
            if key_end - key_start > MAX_CHANNEL_NAME_BYTES || channels.len() >= MAX_PLOT_CHANNELS {
                *limited = true;
                continue;
            }
            channels.push(line[key_start..key_end].to_string());
            values.push(num);
        }
    }

    if values.is_empty() {
        None
    } else {
        Some(ParsedValues { channels, values })
    }
}

/// Parse text-based numeric telemetry:
/// - VOFA+ FireWater: `prefix: 1.2, 3.4, 5.6` or `1.2, 3.4, 5.6`
/// - Key-Value: `temp:25.4, hum=60.2` or `x=1.0 y=2.0 z=-0.5`
pub fn parse_text_line(raw_line: &str) -> Option<ParsedValues> {
    parse_bounded_line(raw_line, &mut false)
}

fn parse_bounded_line(raw_line: &str, limited: &mut bool) -> Option<ParsedValues> {
    let line = raw_line.trim();
    if line.is_empty() {
        return None;
    }

    // 1) VOFA+ FireWater prefix `name: 1.2, 3.4, 5.6`
    let colon_idx = line.find(':');
    let eq_idx = line.find('=');
    if let Some(ci) = colon_idx
        && ci > 0
        && eq_idx.is_none_or(|ei| ci < ei)
    {
        let rest = line[ci + 1..].trim();
        let parts: Vec<&str> = rest
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() >= 2 {
            let parsed: Option<Vec<f64>> = parts.iter().map(|p| parse_finite_number(p)).collect();
            if let Some(mut values) = parsed {
                let prefix = line[..ci].trim();
                *limited |= values.len() > MAX_PLOT_CHANNELS;
                values.truncate(MAX_PLOT_CHANNELS);
                // Check before duplicating a long FireWater prefix per value.
                if prefix.len() + values.len().to_string().len() > MAX_CHANNEL_NAME_BYTES {
                    *limited = true;
                    return None;
                }
                let channels = (1..=values.len())
                    .map(|idx| {
                        if prefix.is_empty() {
                            format!("CH{idx}")
                        } else {
                            format!("{prefix}{idx}")
                        }
                    })
                    .collect();
                return Some(ParsedValues { channels, values });
            }
        }
    }

    // 2) Key-Value pairs (`temp:25.4, vol=3.3`)
    if let Some(kv) = parse_kv_pairs(line, limited) {
        return Some(kv);
    }

    // 3) Pure CSV / whitespace-separated numbers (`12.3, 45.6, 78.9`)
    let tokens: Vec<&str> = line
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter(|t| !t.is_empty())
        .collect();
    if !tokens.is_empty() {
        let parsed: Option<Vec<f64>> = tokens.iter().map(|t| parse_finite_number(t)).collect();
        if let Some(mut values) = parsed {
            *limited |= values.len() > MAX_PLOT_CHANNELS;
            values.truncate(MAX_PLOT_CHANNELS);
            let channels = (1..=values.len()).map(|idx| format!("CH{idx}")).collect();
            return Some(ParsedValues { channels, values });
        }
    }

    None
}

pub fn extract_plot_frames(bytes: &[u8], protocol: PlotProtocol) -> Vec<ParsedValues> {
    if bytes.is_empty() {
        return Vec::new();
    }
    if protocol == PlotProtocol::JustFloat {
        return parse_justfloat_frames_from(bytes, 0)
            .into_iter()
            .map(|f| ParsedValues {
                channels: f.channels,
                values: f.values,
            })
            .collect();
    }
    if protocol == PlotProtocol::Auto
        && let Some((frames, _)) = find_auto_justfloat_frames(bytes)
    {
        return frames
            .into_iter()
            .map(|f| ParsedValues {
                channels: f.channels,
                values: f.values,
            })
            .collect();
    }
    let text = String::from_utf8_lossy(bytes);
    text.split('\n')
        .filter_map(|line| parse_text_line(line.strip_suffix('\r').unwrap_or(line)))
        .collect()
}

/// Streaming UTF-8 decoder matching browser `TextDecoder("utf-8", { fatal: false }).decode(..., { stream: true })`.
#[derive(Default)]
struct StreamingUtf8Decoder {
    pending: Vec<u8>,
}

impl StreamingUtf8Decoder {
    fn decode(&mut self, chunk: &[u8]) -> (String, bool) {
        if chunk.is_empty() {
            return (String::new(), !self.pending.is_empty());
        }
        let mut combined = Vec::with_capacity(self.pending.len() + chunk.len());
        combined.extend_from_slice(&self.pending);
        combined.extend_from_slice(chunk);
        self.pending.clear();

        let mut out = String::new();
        let mut offset = 0;
        while offset < combined.len() {
            match std::str::from_utf8(&combined[offset..]) {
                Ok(valid) => {
                    out.push_str(valid);
                    break;
                }
                Err(err) => {
                    let valid_up_to = err.valid_up_to();
                    if valid_up_to > 0 {
                        out.push_str(
                            std::str::from_utf8(&combined[offset..offset + valid_up_to])
                                .unwrap_or_default(),
                        );
                    }
                    offset += valid_up_to;
                    match err.error_len() {
                        Some(bad_len) => {
                            out.push('\u{FFFD}');
                            offset += bad_len;
                        }
                        None => {
                            // Incomplete UTF-8 sequence at end of chunk: retain for next packet.
                            self.pending.extend_from_slice(&combined[offset..]);
                            break;
                        }
                    }
                }
            }
        }
        let has_incomplete_tail = !self.pending.is_empty();
        (out, has_incomplete_tail)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DecoderMode {
    Unknown,
    Text,
    JustFloat,
}

struct AutoSegment {
    bytes: Vec<u8>,
    time: String,
}

pub struct PlotStreamDecoder {
    limited: bool,
    protocol: PlotProtocol,
    mode: DecoderMode,
    utf8: StreamingUtf8Decoder,
    text_line: String,
    text_line_time: String,
    pending_decoder_time: String,
    binary_buffer: Vec<u8>,
    binary_time: String,
    auto_buffer: Vec<u8>,
    auto_segments: Vec<AutoSegment>,
}

impl PlotStreamDecoder {
    pub fn new(protocol: PlotProtocol) -> Self {
        let mode = match protocol {
            PlotProtocol::Auto => DecoderMode::Unknown,
            PlotProtocol::Text => DecoderMode::Text,
            PlotProtocol::JustFloat => DecoderMode::JustFloat,
        };
        Self {
            limited: false,
            protocol,
            mode,
            utf8: StreamingUtf8Decoder::default(),
            text_line: String::new(),
            text_line_time: String::new(),
            pending_decoder_time: String::new(),
            binary_buffer: Vec::new(),
            binary_time: String::new(),
            auto_buffer: Vec::new(),
            auto_segments: Vec::new(),
        }
    }

    pub fn protocol(&self) -> PlotProtocol {
        self.protocol
    }

    pub fn append(&mut self, time: &str, bytes: &[u8]) -> Vec<PlotFrame> {
        if self.protocol != PlotProtocol::Auto {
            return match self.mode {
                DecoderMode::JustFloat => self.append_binary(time, bytes),
                _ => self.append_text(time, bytes),
            };
        }

        match self.mode {
            DecoderMode::Text => return self.append_text(time, bytes),
            DecoderMode::JustFloat => return self.append_binary(time, bytes),
            DecoderMode::Unknown => {}
        }

        self.auto_buffer.extend_from_slice(bytes);
        self.auto_segments.push(AutoSegment {
            bytes: bytes.to_vec(),
            time: time.to_string(),
        });

        while !self.auto_buffer.is_empty() {
            if let Some((_, start)) = find_auto_justfloat_frames(&self.auto_buffer) {
                if start > 0 {
                    self.drop_auto_prefix(start);
                }
                self.mode = DecoderMode::JustFloat;
                let segments = self.take_auto_segments();
                let mut frames = Vec::new();
                for seg in segments {
                    frames.extend(self.append_binary(&seg.time, &seg.bytes));
                }
                return frames;
            }

            if let Some(last_nl) = self.auto_buffer.iter().rposition(|&b| b == b'\n') {
                let complete = &self.auto_buffer[..=last_nl];
                if let Ok(complete_text) = std::str::from_utf8(complete)
                    && is_printable_text(complete_text)
                    && !complete_text.is_empty()
                {
                    if complete_text
                        .split('\n')
                        .any(|line| parse_bounded_line(line, &mut self.limited).is_some())
                    {
                        self.mode = DecoderMode::Text;
                        let segments = self.take_auto_segments();
                        let mut frames = Vec::new();
                        for seg in segments {
                            frames.extend(self.append_text(&seg.time, &seg.bytes));
                        }
                        return frames;
                    }
                    let drop_len = complete.len();
                    self.drop_auto_prefix(drop_len);
                    continue;
                }
            }

            let printable = std::str::from_utf8(&self.auto_buffer).is_ok_and(is_printable_text);
            if !printable {
                if self.auto_buffer.len() < 256 {
                    return Vec::new();
                }
                self.mode = DecoderMode::JustFloat;
                let segments = self.take_auto_segments();
                let mut frames = Vec::new();
                for seg in segments {
                    frames.extend(self.append_binary(&seg.time, &seg.bytes));
                }
                return frames;
            }

            if self.auto_buffer.len() < MAX_AUTO_BUFFER {
                return Vec::new();
            }

            self.auto_buffer.clear();
            self.auto_segments.clear();
            return Vec::new();
        }

        Vec::new()
    }

    fn take_auto_segments(&mut self) -> Vec<AutoSegment> {
        self.auto_buffer.clear();
        std::mem::take(&mut self.auto_segments)
    }

    fn drop_auto_prefix(&mut self, count: usize) {
        self.auto_buffer.drain(..count);
        let mut remaining = count;
        while remaining > 0 && !self.auto_segments.is_empty() {
            if self.auto_segments[0].bytes.len() <= remaining {
                remaining -= self.auto_segments[0].bytes.len();
                self.auto_segments.remove(0);
            } else {
                self.auto_segments[0].bytes.drain(..remaining);
                remaining = 0;
            }
        }
    }

    fn append_text(&mut self, time: &str, bytes: &[u8]) -> Vec<PlotFrame> {
        if bytes.is_empty() {
            return Vec::new();
        }
        let had_full_partial = !self.text_line.is_empty();
        let had_pending_decoder = !had_full_partial && !self.pending_decoder_time.is_empty();
        let line_start_time = if !self.text_line_time.is_empty() {
            self.text_line_time.clone()
        } else if !self.pending_decoder_time.is_empty() {
            self.pending_decoder_time.clone()
        } else {
            time.to_string()
        };

        let (decoded, ended_with_incomplete_utf8) = self.utf8.decode(bytes);
        if decoded.is_empty() {
            if !had_full_partial && self.pending_decoder_time.is_empty() {
                self.pending_decoder_time = time.to_string();
            }
            return Vec::new();
        }
        self.pending_decoder_time.clear();

        let mut combined = String::with_capacity(self.text_line.len() + decoded.len());
        combined.push_str(&self.text_line);
        combined.push_str(&decoded);

        let mut parts: Vec<&str> = combined.split('\n').collect();
        let tail = parts.pop().unwrap_or_default().to_string();

        let mut frames = Vec::new();
        let mut complete_len = 0usize;
        for (index, line) in parts.iter().enumerate() {
            complete_len += line.len() + 1;
            if let Some(parsed) = parse_bounded_line(line, &mut self.limited) {
                let frame_time = if index == 0 && (had_full_partial || had_pending_decoder) {
                    line_start_time.clone()
                } else {
                    time.to_string()
                };
                frames.push(PlotFrame {
                    channels: parsed.channels,
                    values: parsed.values,
                    time: frame_time,
                });
            }
        }

        self.text_line = tail;
        if !self.text_line.is_empty() {
            let remaining_len = combined.len().saturating_sub(complete_len);
            if !had_full_partial && complete_len == 0 {
                self.text_line_time = if had_pending_decoder {
                    line_start_time
                } else {
                    time.to_string()
                };
            } else if remaining_len == decoded.len() || !parts.is_empty() {
                self.text_line_time = time.to_string();
            }
        } else {
            self.text_line_time.clear();
        }

        if self.text_line.len() > MAX_TEXT_LINE {
            let mut start = self.text_line.len() - MAX_TEXT_LINE;
            while start < self.text_line.len() && !self.text_line.is_char_boundary(start) {
                start += 1;
            }
            self.text_line.drain(..start);
            self.text_line_time = time.to_string();
        }
        if self.text_line.is_empty() && ended_with_incomplete_utf8 {
            self.pending_decoder_time = time.to_string();
        }
        frames
    }

    fn append_binary(&mut self, time: &str, bytes: &[u8]) -> Vec<PlotFrame> {
        if bytes.is_empty() {
            return Vec::new();
        }
        if self.binary_time.is_empty() {
            self.binary_time = time.to_string();
        }
        let mut previous_len = self.binary_buffer.len();
        self.binary_buffer.extend_from_slice(bytes);
        if self.binary_buffer.len() > MAX_BINARY_BUFFER {
            let drop_count = self.binary_buffer.len() - MAX_BINARY_BUFFER;
            self.binary_buffer.drain(..drop_count);
            self.binary_time = time.to_string();
            previous_len = 0;
        }

        let parsed = parse_justfloat_frames_from(&self.binary_buffer, 0);
        self.limited |= parsed
            .iter()
            .any(|frame| frame.wire_channels() > MAX_PLOT_CHANNELS);
        let frames: Vec<PlotFrame> = parsed
            .iter()
            .map(|frame| PlotFrame {
                channels: frame.channels.clone(),
                values: frame.values.clone(),
                time: if frame.start < previous_len {
                    self.binary_time.clone()
                } else {
                    time.to_string()
                },
            })
            .collect();
        let consumed = parsed.last().map_or(0, |f| f.end);
        if consumed > 0 {
            self.binary_buffer.drain(..consumed);
            if self.binary_buffer.is_empty() {
                self.binary_time.clear();
            } else {
                self.binary_time = time.to_string();
            }
        }
        frames
    }
}

/// Stateful per-session plotter controller embedded inside `SessionManager`.
pub struct PlotterState {
    enabled: bool,
    protocol: PlotProtocol,
    decoder: PlotStreamDecoder,
    series: PlotSeries,
    next_seq: u64,
    plot_epoch: u64,
    last_packet: Option<u64>,
    cleared_through: Option<u64>,
    pending_gap: bool,
    limited: bool,
}

impl Default for PlotterState {
    fn default() -> Self {
        Self::new(false, PlotProtocol::Auto)
    }
}

impl PlotterState {
    pub fn new(enabled: bool, protocol: PlotProtocol) -> Self {
        Self {
            enabled,
            protocol,
            decoder: PlotStreamDecoder::new(protocol),
            series: PlotSeries::default(),
            next_seq: 0,
            plot_epoch: 0,
            last_packet: None,
            cleared_through: None,
            pending_gap: false,
            limited: false,
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn protocol(&self) -> PlotProtocol {
        self.protocol
    }

    pub fn epoch(&self) -> u64 {
        self.plot_epoch
    }

    pub fn limited(&self) -> bool {
        self.limited
    }

    pub fn series(&self) -> &PlotSeries {
        &self.series
    }

    pub fn snapshot(&self) -> PlotterSnapshot {
        PlotterSnapshot {
            plot_epoch: self.plot_epoch,
            series: self.series.clone(),
            limited: self.limited,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn reset(&mut self, protocol: PlotProtocol) {
        self.protocol = protocol;
        self.decoder = PlotStreamDecoder::new(protocol);
        self.last_packet = self.cleared_through;
        self.pending_gap = false;
        self.limited = false;
        self.series = PlotSeries::default();
        self.next_seq = 0;
        self.plot_epoch = self.plot_epoch.wrapping_add(1);
    }

    pub fn clear(&mut self) {
        self.cleared_through = self.last_packet;
        self.reset(self.protocol);
    }

    pub(crate) fn clear_through(&mut self, packet_id: u64) {
        self.last_packet = Some(packet_id);
        self.clear();
    }

    /// Keep complete samples, channel alignment and cursors. An incomplete
    /// text line, binary value or auto-detection buffer cannot span a gap.
    pub(crate) fn restart_stream(&mut self) {
        self.decoder = PlotStreamDecoder::new(self.protocol);
        self.pending_gap = !self.series.samples.is_empty();
    }

    pub(crate) fn push_packet(
        &mut self,
        packet: &crate::codec::Packet,
        discontinuity: bool,
    ) -> Vec<PlotSample> {
        // A panel opening between log insertion and live delivery may have
        // already replayed this packet. Packet ids survive log clears.
        if !self.enabled || self.last_packet.is_some_and(|id| packet.id <= id) {
            return Vec::new();
        }
        self.last_packet = Some(packet.id);
        if discontinuity {
            self.restart_stream();
        }
        if packet.tx {
            Vec::new()
        } else {
            self.push_rx(&packet.time, &packet.bytes)
        }
    }

    /// Feed a received RX packet into the plotter when enabled, returning newly
    /// appended samples for incremental UI delivery.
    pub fn push_rx(&mut self, time: &str, bytes: &[u8]) -> Vec<PlotSample> {
        if !self.enabled || bytes.is_empty() {
            return Vec::new();
        }
        let frames = self.decoder.append(time, bytes);
        self.limited |= self.decoder.limited;
        self.append_frames(frames)
    }

    pub fn append_frames(&mut self, frames: Vec<PlotFrame>) -> Vec<PlotSample> {
        if frames.is_empty() {
            return Vec::new();
        }
        let mut added =
            std::collections::VecDeque::with_capacity(frames.len().min(MAX_PLOT_SAMPLES));
        for frame in frames {
            // Sparse frames should not allocate a dense row until one
            // accepted value actually needs its column.
            let mut row = Vec::new();
            for (idx, val) in frame.values.into_iter().enumerate() {
                if idx >= MAX_PLOT_CHANNELS {
                    self.limited = true;
                    break;
                }
                let fallback;
                let name = if let Some(name) = frame.channels.get(idx).filter(|s| !s.is_empty()) {
                    name
                } else {
                    fallback = format!("CH{}", idx + 1);
                    &fallback
                };
                let column = if let Some(ch) = self.series.channels.iter().position(|c| c == name) {
                    ch
                } else if self.series.channels.len() < MAX_PLOT_CHANNELS
                    && name.len() <= MAX_CHANNEL_NAME_BYTES
                {
                    self.series.channels.push(name.clone());
                    self.series.channels.len() - 1
                } else {
                    self.limited = true;
                    continue;
                };
                if row.len() <= column {
                    row.resize(column + 1, None);
                }
                row[column] = Some(val);
            }
            if row.is_empty() {
                continue;
            }
            // Reserve a sequence number at a real discontinuity. This breaks
            // connected lines without inventing a zero-valued measurement.
            self.next_seq += 1 + u64::from(std::mem::take(&mut self.pending_gap));
            let sample = PlotSample {
                seq: self.next_seq,
                time: frame.time,
                values: row,
            };
            if added.len() == MAX_PLOT_SAMPLES {
                added.pop_front();
            }
            added.push_back(sample);
        }
        let excess = (self.series.samples.len() + added.len()).saturating_sub(MAX_PLOT_SAMPLES);
        self.series.samples.drain(..excess);
        self.series.samples.extend(added.iter().cloned());
        added.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn justfloat_bytes(values: &[f32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(values.len() * 4 + 4);
        for v in values {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&JUSTFLOAT_TAIL);
        out
    }

    #[test]
    fn replay_live_overlap_and_tx_boundaries_never_duplicate_or_join_samples() {
        use crate::codec::Packet;
        let f = |id, tx, bytes: &[u8]| Packet {
            id,
            tx,
            time: format!("T{id}"),
            bytes: bytes.to_vec(),
        };
        for protocol in [PlotProtocol::Auto, PlotProtocol::Text] {
            let mut plot = PlotterState::new(true, protocol);
            let first = f(10, false, b"a=1\na=9");
            plot.push_packet(&first, false);
            assert!(plot.push_packet(&first, false).is_empty());
            assert!(plot.push_packet(&f(11, true, b"QUERY"), true).is_empty());
            plot.push_packet(&f(12, false, b"8\na=2\n"), false);
            let ix = plot
                .series()
                .channels
                .iter()
                .position(|k| k == "a")
                .unwrap();
            let values: Vec<_> = plot
                .series()
                .samples
                .iter()
                .filter_map(|p| p.values.get(ix).copied().flatten())
                .collect();
            assert_eq!(values, [1., 2.]);
            assert_eq!(plot.epoch(), 0);
        }
        let mut plot = PlotterState::new(true, PlotProtocol::JustFloat);
        let bytes = justfloat_bytes(&[42.]);
        plot.push_packet(&f(1, false, &bytes), false);
        plot.push_packet(&f(2, false, &bytes[..4]), false);
        plot.push_packet(&f(3, false, &bytes[4..]), true);
        plot.push_packet(&f(4, false, &justfloat_bytes(&[64.])), false);
        assert_eq!(plot.series().samples.len(), 2);
        assert_eq!(plot.series().samples[0].values, [Some(42.)]);
        assert_eq!(plot.series().samples[1].values, [Some(64.)]);
        // Sequence 2 is deliberately absent at the link break.
        assert_eq!(plot.series().samples[1].seq, 3);
    }

    #[test]
    fn rotating_channel_names_are_bounded_and_existing_values_stay_aligned() {
        let mut state = PlotterState::new(true, PlotProtocol::Text);
        let mut telemetry = String::new();
        for i in 0..10_000 {
            writeln!(telemetry, "sensor{i}=9,temp={i}").unwrap();
        }
        let added = state.push_rx("start", telemetry.as_bytes());
        assert!(state.limited());
        assert_eq!(state.series().channels.len(), MAX_PLOT_CHANNELS);
        assert_eq!(state.series().channels[1], "temp");
        assert_eq!(state.series().samples.len(), MAX_PLOT_SAMPLES);
        assert_eq!(added.len(), MAX_PLOT_SAMPLES);
        assert_eq!(added.last().unwrap().seq, 10_000);
        assert_eq!(added.last().unwrap().values[1], Some(9999.));
        assert!(state.push_rx("new", b"other=1\n").is_empty());
        assert!(state.snapshot().limited);
        state.clear();
        assert!(!state.limited());
        state.push_rx("new", b"other=1\n");
        assert_eq!(state.series().channels, ["other"]);
    }

    #[test]
    fn wide_firewater_csv_and_justfloat_keep_first_columns_and_next_frame() {
        let wide = (0..90).map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        for prefix in ["", "温度:"] {
            let data = format!("{prefix}{wide}\n{prefix}5,6\n");
            for protocol in [PlotProtocol::Text, PlotProtocol::Auto] {
                let mut state = PlotterState::new(true, protocol);
                let added = state.push_rx("T", data.as_bytes());
                assert!(state.limited());
                assert_eq!(state.series().channels.len(), MAX_PLOT_CHANNELS);
                assert_eq!(added[0].values.last(), Some(&Some(63.)));
                assert_eq!(added[1].values[1], Some(6.));
            }
        }
        for protocol in [PlotProtocol::JustFloat, PlotProtocol::Auto] {
            let mut state = PlotterState::new(true, protocol);
            let wire = justfloat_bytes(&[9.0; 90]);
            let first = state.push_rx("F", &wire);
            assert!(state.limited());
            assert_eq!(first[0].values.len(), MAX_PLOT_CHANNELS);
            let next = state.push_rx("F2", &justfloat_bytes(&[7.0]));
            assert_eq!(next[0].values[0], Some(7.));
        }
    }

    #[test]
    fn long_names_are_rejected_before_firewater_expansion_and_never_alias() {
        let huge = "A".repeat(30_000);
        let wire = format!("{huge}:{}\n{huge}=42,good=1\n", "7,".repeat(12_000));
        for protocol in [PlotProtocol::Text, PlotProtocol::Auto] {
            let mut state = PlotterState::new(true, protocol);
            let frames = state.push_rx("T", wire.as_bytes());
            assert_eq!(frames.len(), 1);
            assert!(state.limited());
            assert_eq!(state.series().channels, ["good"]);
            assert_eq!(frames[0].values, [Some(1.)]);
        }
    }

    #[test]
    fn parses_key_value_firewater_and_csv_lines() {
        assert_eq!(
            extract_plot_frames(b"temp:25.4,hum=60.2\n", PlotProtocol::Auto),
            vec![ParsedValues {
                channels: vec!["temp".into(), "hum".into()],
                values: vec![25.4, 60.2],
            }]
        );
        assert_eq!(
            extract_plot_frames(b"telemetry: 1.0, 2.5, -3\n", PlotProtocol::Text),
            vec![ParsedValues {
                channels: vec![
                    "telemetry1".into(),
                    "telemetry2".into(),
                    "telemetry3".into()
                ],
                values: vec![1.0, 2.5, -3.0],
            }]
        );
        assert_eq!(
            extract_plot_frames(b"12.5, -4, 3.25\n", PlotProtocol::Text),
            vec![ParsedValues {
                channels: vec!["CH1".into(), "CH2".into(), "CH3".into()],
                values: vec![12.5, -4.0, 3.25],
            }]
        );
    }

    #[test]
    fn parses_justfloat_and_splits_across_byte_boundaries() {
        assert_eq!(
            extract_plot_frames(&justfloat_bytes(&[1.25, -2.5]), PlotProtocol::JustFloat),
            vec![ParsedValues {
                channels: vec!["CH1".into(), "CH2".into()],
                values: vec![1.25, -2.5],
            }]
        );

        let payload = justfloat_bytes(&[1.25]);
        for split in 1..payload.len() {
            let mut decoder = PlotStreamDecoder::new(PlotProtocol::JustFloat);
            let mut out = decoder.append("t1", &payload[..split]);
            out.extend(decoder.append("t2", &payload[split..]));
            assert_eq!(
                out,
                vec![PlotFrame {
                    channels: vec!["CH1".into()],
                    values: vec![1.25],
                    time: "t1".into(),
                }]
            );
        }
    }

    #[test]
    fn text_decoder_preserves_first_fragment_and_partial_utf8_timestamps() {
        let payload = "温度:1,2\n".as_bytes();
        let mut decoder = PlotStreamDecoder::new(PlotProtocol::Text);
        assert!(decoder.append("t1", &payload[..1]).is_empty());
        assert_eq!(
            decoder.append("t2", &payload[1..]),
            vec![PlotFrame {
                channels: vec!["温度1".into(), "温度2".into()],
                values: vec![1.0, 2.0],
                time: "t1".into(),
            }]
        );

        // Partial UTF-8 line starting after a complete line retains current packet timestamp
        let mut decoder2 = PlotStreamDecoder::new(PlotProtocol::Text);
        let mut first_pkt = b"1\n".to_vec();
        first_pkt.push(payload[0]);
        assert_eq!(
            decoder2.append("t1", &first_pkt),
            vec![PlotFrame {
                channels: vec!["CH1".into()],
                values: vec![1.0],
                time: "t1".into(),
            }]
        );
        assert_eq!(
            decoder2.append("t2", &payload[1..]),
            vec![PlotFrame {
                channels: vec!["温度1".into(), "温度2".into()],
                values: vec![1.0, 2.0],
                time: "t1".into(),
            }]
        );
    }

    #[test]
    fn separates_completed_partial_frame_timestamp_from_new_frame_timestamp() {
        let mut text = PlotStreamDecoder::new(PlotProtocol::Text);
        assert_eq!(
            text.append("t1", b"1\n2"),
            vec![PlotFrame {
                channels: vec!["CH1".into()],
                values: vec![1.0],
                time: "t1".into(),
            }]
        );
        assert_eq!(
            text.append("t2", b"3\n4\n"),
            vec![
                PlotFrame {
                    channels: vec!["CH1".into()],
                    values: vec![23.0],
                    time: "t1".into(),
                },
                PlotFrame {
                    channels: vec!["CH1".into()],
                    values: vec![4.0],
                    time: "t2".into(),
                },
            ]
        );

        let f1 = justfloat_bytes(&[1.0]);
        let f2 = justfloat_bytes(&[2.0]);
        let mut bin = PlotStreamDecoder::new(PlotProtocol::JustFloat);
        assert!(bin.append("t1", &f1[..3]).is_empty());
        let mut second = f1[3..].to_vec();
        second.extend_from_slice(&f2);
        assert_eq!(
            bin.append("t2", &second),
            vec![
                PlotFrame {
                    channels: vec!["CH1".into()],
                    values: vec![1.0],
                    time: "t1".into(),
                },
                PlotFrame {
                    channels: vec!["CH1".into()],
                    values: vec![2.0],
                    time: "t2".into(),
                },
            ]
        );
    }

    #[test]
    fn auto_mode_handles_banners_printable_payloads_and_leading_zeros() {
        // Banner line followed by JustFloat
        let mut payload = b"ABC\n".to_vec();
        payload.extend_from_slice(&justfloat_bytes(&[1.25, -2.5]));
        let mut decoder = PlotStreamDecoder::new(PlotProtocol::Auto);
        assert_eq!(
            decoder.append("t1", &payload),
            vec![PlotFrame {
                channels: vec!["CH1".into(), "CH2".into()],
                values: vec![1.25, -2.5],
                time: "t1".into(),
            }]
        );

        // Printable payload containing newline byte 0x0A inside float32
        let nl_float = [0x41u8, 0x42, 0x43, 0x0A, 0x00, 0x00, 0x80, 0x7F];
        let expected = f32::from_le_bytes([0x41, 0x42, 0x43, 0x0A]) as f64;
        let mut nl_dec = PlotStreamDecoder::new(PlotProtocol::Auto);
        let frames = nl_dec.append("t1", &nl_float);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].values[0], expected);

        // Ambiguous leading zero padding waits until second frame confirms channel count
        let mut padded = vec![0u8; 5];
        padded.extend_from_slice(&justfloat_bytes(&[1.0]));
        assert!(extract_plot_frames(&padded, PlotProtocol::Auto).is_empty());

        let mut pad_dec = PlotStreamDecoder::new(PlotProtocol::Auto);
        assert!(pad_dec.append("t1", &padded).is_empty());
        assert_eq!(
            pad_dec.append("t2", &justfloat_bytes(&[2.0])),
            vec![
                PlotFrame {
                    channels: vec!["CH1".into()],
                    values: vec![1.0],
                    time: "t1".into(),
                },
                PlotFrame {
                    channels: vec!["CH1".into()],
                    values: vec![2.0],
                    time: "t2".into(),
                },
            ]
        );
    }

    #[test]
    fn auto_mode_resynchronizes_multi_channel_justfloat_and_truncated_first_frame() {
        let f1 = justfloat_bytes(&[1.5, -2.25]);
        let f2 = justfloat_bytes(&[3.0, 4.5]);

        let mut with_zeros = vec![0, 0, 0, 0];
        with_zeros.extend_from_slice(&f1);
        with_zeros.extend_from_slice(&f2);
        assert_eq!(
            extract_plot_frames(&with_zeros, PlotProtocol::Auto),
            vec![
                ParsedValues {
                    channels: vec!["CH1".into(), "CH2".into()],
                    values: vec![1.5, -2.25],
                },
                ParsedValues {
                    channels: vec!["CH1".into(), "CH2".into()],
                    values: vec![3.0, 4.5],
                },
            ]
        );

        let mut with_noise = vec![0xFF];
        with_noise.extend_from_slice(&f1);
        with_noise.extend_from_slice(&f2);
        assert_eq!(
            extract_plot_frames(&with_noise, PlotProtocol::Auto),
            vec![
                ParsedValues {
                    channels: vec!["CH1".into(), "CH2".into()],
                    values: vec![1.5, -2.25],
                },
                ParsedValues {
                    channels: vec!["CH1".into(), "CH2".into()],
                    values: vec![3.0, 4.5],
                },
            ]
        );

        let mut truncated = vec![0xAA, 0xBB, 0x00, 0x00, 0x80, 0x7F];
        truncated.extend_from_slice(&f1);
        truncated.extend_from_slice(&f2);
        assert_eq!(
            extract_plot_frames(&truncated, PlotProtocol::Auto),
            vec![
                ParsedValues {
                    channels: vec!["CH1".into(), "CH2".into()],
                    values: vec![1.5, -2.25],
                },
                ParsedValues {
                    channels: vec!["CH1".into(), "CH2".into()],
                    values: vec![3.0, 4.5],
                },
            ]
        );
    }

    #[test]
    fn firewater_csv_keeps_embedded_delimiters_inside_their_column() {
        let frame = parse_text_line("电机,\"左\": 1, 2").unwrap();
        let series = PlotSeries {
            channels: frame.channels,
            samples: vec![PlotSample {
                seq: 3,
                time: "t1\r\nt2".to_string(),
                values: vec![Some(1.0), Some(2.0)],
            }],
        };
        assert_eq!(
            series.to_csv(),
            "seq,time,\"电机,\"\"左\"\"1\",\"电机,\"\"左\"\"2\"\n3,\"t1\r\nt2\",1,2\n"
        );
    }

    #[test]
    fn plotter_state_aligns_channels_caps_samples_and_exports_csv() {
        let mut state = PlotterState::new(true, PlotProtocol::Text);
        let s1 = state.push_rx("t1", b"A:1\n");
        let s2 = state.push_rx("t2", b"A:2,B:3\n");
        assert_eq!(s1.len(), 1);
        assert_eq!(s2.len(), 1);
        assert_eq!(state.series().channels, vec!["A", "B"]);
        assert_eq!(state.series().to_csv(), "seq,time,A,B\n1,t1,1,\n2,t2,2,3\n");

        // Cap at MAX_PLOT_SAMPLES
        for i in 0..(MAX_PLOT_SAMPLES + 10) {
            state.push_rx("t", format!("A:{i}\n").as_bytes());
        }
        assert_eq!(state.series().samples.len(), MAX_PLOT_SAMPLES);
    }

    #[test]
    fn bounds_unterminated_text_line() {
        let mut decoder = PlotStreamDecoder::new(PlotProtocol::Text);
        let huge = vec![b'A'; 70_000];
        assert!(decoder.append("t1", &huge).is_empty());
        assert!(decoder.text_line.len() <= MAX_TEXT_LINE);
    }
}
