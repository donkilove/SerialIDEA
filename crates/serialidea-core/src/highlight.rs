use crate::codec;
use crate::rx_stream::{
    MAX_REGEX_PATTERN_BYTES, TextEncoding, compile_safe_regex, decode_bytes_lossy,
};
use crate::settings::HighlightRule;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

const MAX_SPANS_PER_RULE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HighlightColor {
    Red,
    Amber,
    Green,
    Blue,
    Purple,
}

impl HighlightColor {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "red" => Some(Self::Red),
            "amber" => Some(Self::Amber),
            "green" => Some(Self::Green),
            "blue" => Some(Self::Blue),
            "purple" => Some(Self::Purple),
            _ => None,
        }
    }
}

pub struct CompiledHighlightRule {
    pub id: String,
    pub color: HighlightColor,
    regex: Regex,
}

pub fn validate_highlight_pattern(pattern: &str, is_regex: bool) -> Result<(), String> {
    if pattern.trim().is_empty() {
        return Err("请输入关键字或正则表达式".into());
    }
    if pattern.len() > MAX_REGEX_PATTERN_BYTES {
        return Err(format!(
            "匹配条件不能超过 {MAX_REGEX_PATTERN_BYTES} 个 UTF-8 字节"
        ));
    }
    if is_regex {
        compile_safe_regex(pattern).map(|_| ())
    } else {
        let escaped = regex::escape(pattern);
        RegexBuilder::new(&escaped)
            .case_insensitive(true)
            .size_limit(256 * 1024)
            .build()
            .map(|_| ())
            .map_err(|_| "关键字转义后超出匹配引擎限制，请缩短关键字".to_string())
    }
}

pub fn compile_highlight_rules(rules: &[HighlightRule]) -> Vec<CompiledHighlightRule> {
    let mut out = Vec::new();
    for rule in rules {
        if !rule.enabled || rule.pattern.trim().is_empty() {
            continue;
        }
        let Some(color) = HighlightColor::parse(&rule.color) else {
            continue;
        };
        if rule.pattern.len() > MAX_REGEX_PATTERN_BYTES {
            continue;
        }
        let compiled = if rule.is_regex {
            compile_safe_regex(&rule.pattern).ok()
        } else {
            let escaped = regex::escape(&rule.pattern);
            RegexBuilder::new(&escaped)
                .case_insensitive(true)
                .size_limit(256 * 1024)
                .build()
                .ok()
        };
        if let Some(regex) = compiled {
            out.push(CompiledHighlightRule {
                id: rule.id.clone(),
                color,
                regex,
            });
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightSegment<'a> {
    pub text: &'a str,
    pub color: Option<HighlightColor>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightedLine<'a> {
    pub segments: Vec<HighlightSegment<'a>>,
    pub primary_color: Option<HighlightColor>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OwnedHighlightSegment {
    pub text: String,
    pub color: Option<HighlightColor>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnedHighlightedLine {
    pub segments: Vec<OwnedHighlightSegment>,
    pub primary_color: Option<HighlightColor>,
}

pub fn highlight_lines(
    texts: &[String],
    compiled: &[CompiledHighlightRule],
) -> Vec<OwnedHighlightedLine> {
    texts
        .iter()
        .map(|text| {
            let line = split_highlighted_text(text, compiled);
            OwnedHighlightedLine {
                segments: line
                    .segments
                    .into_iter()
                    .map(|seg| OwnedHighlightSegment {
                        text: seg.text.to_string(),
                        color: seg.color,
                    })
                    .collect(),
                primary_color: line.primary_color,
            }
        })
        .collect()
}

pub fn split_highlighted_text<'a>(
    text: &'a str,
    compiled: &[CompiledHighlightRule],
) -> HighlightedLine<'a> {
    if compiled.is_empty() || text.is_empty() {
        return HighlightedLine {
            segments: vec![HighlightSegment { text, color: None }],
            primary_color: None,
        };
    }

    struct MatchSpan {
        start: usize,
        end: usize,
        color: HighlightColor,
        priority: usize,
    }

    let mut spans = Vec::new();
    let mut primary_color = None;

    for (priority, rule) in compiled.iter().enumerate() {
        let mut count = 0usize;
        for m in rule.regex.find_iter(text) {
            if count >= MAX_SPANS_PER_RULE {
                break;
            }
            if m.end() <= m.start() {
                continue;
            }
            if primary_color.is_none() {
                primary_color = Some(rule.color);
            }
            spans.push(MatchSpan {
                start: m.start(),
                end: m.end(),
                color: rule.color,
                priority,
            });
            count += 1;
        }
    }

    if spans.is_empty() {
        return HighlightedLine {
            segments: vec![HighlightSegment { text, color: None }],
            primary_color: None,
        };
    }

    spans.sort_by(|a, b| a.start.cmp(&b.start).then(a.priority.cmp(&b.priority)));

    let mut segments = Vec::new();
    let mut cursor = 0usize;
    for span in spans {
        if span.start < cursor {
            continue;
        }
        if span.start > cursor {
            segments.push(HighlightSegment {
                text: &text[cursor..span.start],
                color: None,
            });
        }
        segments.push(HighlightSegment {
            text: &text[span.start..span.end],
            color: Some(span.color),
        });
        cursor = span.end;
    }
    if cursor < text.len() {
        segments.push(HighlightSegment {
            text: &text[cursor..],
            color: None,
        });
    }

    HighlightedLine {
        segments,
        primary_color,
    }
}

pub fn format_ascii_preview(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            }
        })
        .collect()
}

pub fn format_bytes_text(bytes: &[u8], mode: char, encoding: TextEncoding) -> String {
    match mode {
        'H' => {
            let mut s = String::with_capacity(bytes.len() * 3);
            for &byte in bytes {
                let _ = write!(s, "{byte:02X} ");
            }
            s.pop();
            s
        }
        'S' => {
            format!(
                "{}  |  {}",
                format_bytes_text(bytes, 'H', encoding),
                format_ascii_preview(bytes)
            )
        }
        'D' => bytes
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(" "),
        _ => decode_bytes_lossy(bytes, encoding)
            .replace('\r', "\\r")
            .replace('\n', "\\n")
            .replace('\0', "\\0"),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ByteInspection {
    pub length: usize,
    pub utf8: String,
    pub gb18030: String,
    pub hex: String,
    pub dec: String,
    pub xor8: String,
    pub sum8: String,
    pub lrc: String,
    pub crc8_maxim: String,
    pub crc16_le: String,
    pub crc16_ccitt: String,
    pub crc32: String,
    pub u16_le: Option<u16>,
    pub u16_be: Option<u16>,
    pub i16_le: Option<i16>,
    pub u32_le: Option<u32>,
    pub u32_be: Option<u32>,
    pub f32_le: Option<f32>,
    pub f32_be: Option<f32>,
}

pub fn inspect_bytes(bytes: &[u8]) -> ByteInspection {
    let crc = codec::crc16_modbus(bytes);
    let [crc_lo, crc_hi] = crc.to_le_bytes();
    let ccitt = codec::crc16_ccitt_xmodem(bytes);
    let crc32 = codec::crc32_ieee(bytes);

    let (u16_le, u16_be, i16_le) = if bytes.len() >= 2 {
        let pair = [bytes[0], bytes[1]];
        (
            Some(u16::from_le_bytes(pair)),
            Some(u16::from_be_bytes(pair)),
            Some(i16::from_le_bytes(pair)),
        )
    } else {
        (None, None, None)
    };

    let (u32_le, u32_be, f32_le, f32_be) = if bytes.len() >= 4 {
        let quad = [bytes[0], bytes[1], bytes[2], bytes[3]];
        let le_float = f32::from_le_bytes(quad);
        let be_float = f32::from_be_bytes(quad);
        (
            Some(u32::from_le_bytes(quad)),
            Some(u32::from_be_bytes(quad)),
            le_float.is_finite().then_some(le_float),
            be_float.is_finite().then_some(be_float),
        )
    } else {
        (None, None, None, None)
    };

    ByteInspection {
        length: bytes.len(),
        utf8: format_bytes_text(bytes, 'T', TextEncoding::Utf8),
        gb18030: format_bytes_text(bytes, 'T', TextEncoding::Gb18030),
        hex: format_bytes_text(bytes, 'H', TextEncoding::Utf8),
        dec: format_bytes_text(bytes, 'D', TextEncoding::Utf8),
        xor8: format!("0x{:02X}", codec::xor8(bytes)),
        sum8: format!("0x{:02X}", codec::sum8(bytes)),
        lrc: format!("0x{:02X}", codec::lrc(bytes)),
        crc8_maxim: format!("0x{:02X}", codec::crc8_maxim(bytes)),
        crc16_le: format!("{crc_lo:02X} {crc_hi:02X} (0x{crc:04X})"),
        crc16_ccitt: format!("0x{ccitt:04X}"),
        crc32: format!("0x{crc32:08X}"),
        u16_le,
        u16_be,
        i16_le,
        u32_le,
        u32_be,
        f32_le,
        f32_be,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: &str, pattern: &str, is_regex: bool, color: &str) -> HighlightRule {
        HighlightRule {
            id: id.into(),
            pattern: pattern.into(),
            is_regex,
            color: color.into(),
            enabled: true,
        }
    }

    #[test]
    fn compiles_valid_rules_and_splits_with_priority() {
        let compiled = compile_highlight_rules(&[
            rule("err", "ERROR", false, "red"),
            rule("ok", "OK", false, "green"),
            rule("bad", "(", true, "amber"),
        ]);
        assert_eq!(compiled.len(), 2);

        let line = split_highlighted_text("error then OK", &compiled);
        assert_eq!(line.primary_color, Some(HighlightColor::Red));
        assert_eq!(
            line.segments,
            vec![
                HighlightSegment {
                    text: "error",
                    color: Some(HighlightColor::Red),
                },
                HighlightSegment {
                    text: " then ",
                    color: None,
                },
                HighlightSegment {
                    text: "OK",
                    color: Some(HighlightColor::Green),
                },
            ]
        );
    }

    #[test]
    fn escapes_literal_metacharacters() {
        let compiled = compile_highlight_rules(&[rule("dot", "A.B", false, "blue")]);
        let line = split_highlighted_text("A.B AXB", &compiled);
        assert_eq!(
            line.segments,
            vec![
                HighlightSegment {
                    text: "A.B",
                    color: Some(HighlightColor::Blue),
                },
                HighlightSegment {
                    text: " AXB",
                    color: None,
                },
            ]
        );
    }

    #[test]
    fn formats_views_and_inspects_standard_vectors() {
        assert_eq!(
            format_bytes_text(&[0xCE, 0xC2, 0xB6, 0xC8], 'T', TextEncoding::Gb18030),
            "温度"
        );
        assert_eq!(
            format_bytes_text(&[0x41, 0x0D, 0x0A], 'S', TextEncoding::Utf8),
            "41 0D 0A  |  A.."
        );

        let vec_info = inspect_bytes(b"123456789");
        assert_eq!(vec_info.xor8, "0x31");
        assert_eq!(vec_info.sum8, "0xDD");
        assert_eq!(vec_info.lrc, "0x23");
        assert_eq!(vec_info.crc8_maxim, "0xA1");
        assert_eq!(vec_info.crc16_le, "37 4B (0x4B37)");
        assert_eq!(vec_info.crc16_ccitt, "0x31C3");
        assert_eq!(vec_info.crc32, "0xCBF43926");

        let num_info = inspect_bytes(&[0x01, 0x02, 0x03, 0x04]);
        assert_eq!(num_info.u16_le, Some(0x0201));
        assert_eq!(num_info.u16_be, Some(0x0102));
        assert_eq!(num_info.u32_le, Some(0x0403_0201));
        assert_eq!(num_info.u32_be, Some(0x0102_0304));

        // Non-finite float bytes (NaN) normalize cleanly to None for JSON serialization.
        let nan_info = inspect_bytes(&[0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(nan_info.f32_le, None);
        assert_eq!(nan_info.f32_be, None);

        assert!(validate_highlight_pattern("ERROR", false).is_ok());
        assert!(validate_highlight_pattern("   ", false).is_err());
        assert!(validate_highlight_pattern("(", true).is_err());
        assert!(crate::rx_stream::validate_match_pattern("hex", "01 03").is_ok());
        assert!(crate::rx_stream::validate_match_pattern("hex", "01 0").is_err());
        assert!(crate::rx_stream::validate_match_pattern("regex", "\\bOK\\b").is_ok());
        assert!(crate::rx_stream::validate_match_pattern("regex", "(unclosed").is_err());
    }

    #[test]
    fn benchmark_highlight_viewport_and_full_buffer() {
        use std::time::Instant;

        let compiled = compile_highlight_rules(&[
            rule("err", r"\b(ERROR|FAIL|FAILED|FATAL|ERR)\b", true, "red"),
            rule("warn", r"\b(WARN|WARNING|TIMEOUT)\b", true, "amber"),
            rule("ok", r"\b(OK|PASS|SUCCESS|READY)\b", true, "green"),
            rule("hex", "AA 55", false, "blue"),
        ]);
        let sample_lines: Vec<String> = (0..4096)
            .map(|i| match i % 4 {
                0 => format!("[{i:04}] SYS READY temp=25.4 hum=60.1 status=OK"),
                1 => format!("[{i:04}] WARN sensor timeout retry=2 payload=AA 55 01 03"),
                2 => format!("[{i:04}] ERROR crc mismatch FAILED code=0x8F"),
                _ => format!("[{i:04}] TELEM ch1=1.234 ch2=5.678 ch3=9.012"),
            })
            .collect();

        let t0 = Instant::now();
        let viewport = highlight_lines(&sample_lines[..65], &compiled);
        let viewport_json = serde_json::to_string(&viewport).unwrap();
        let viewport_us = t0.elapsed().as_micros();

        let t1 = Instant::now();
        let full = highlight_lines(&sample_lines, &compiled);
        let full_json = serde_json::to_string(&full).unwrap();
        let full_us = t1.elapsed().as_micros();

        assert_eq!(viewport.len(), 65);
        assert_eq!(full.len(), 4096);
        assert!(full[2].primary_color == Some(HighlightColor::Red));
        eprintln!(
            "[bench] 65 viewport rows: {} us ({} bytes JSON) | 4096 full rows: {} us ({} bytes JSON)",
            viewport_us,
            viewport_json.len(),
            full_us,
            full_json.len()
        );
    }
}
