use super::raw::RawText;
use regex::{Regex, RegexBuilder};
use serialidea_core::{
    codec::Packet,
    highlight::{format_ascii_preview, format_bytes_text},
    rx_stream::{MAX_REGEX_PATTERN_BYTES, TextEncoding, compile_safe_regex},
};

/// One compiled query per tab. The same expression drives incremental
/// admission, full refilters and the markers drawn in the viewport.
pub(super) struct Filter {
    text: String,
    regex: bool,
    direction: Option<bool>,
    mode: char,
    encoding: TextEncoding,
    matcher: Option<Result<Regex, String>>,
    overlap: usize,
}

impl Filter {
    pub fn new(
        text: &str,
        regex: bool,
        direction: Option<bool>,
        mode: char,
        encoding: TextEncoding,
    ) -> Self {
        let matcher = (!text.is_empty()).then(|| {
            if regex {
                compile_safe_regex(text)
            } else if text.len() > MAX_REGEX_PATTERN_BYTES {
                Err(format!(
                    "关键字不能超过 {MAX_REGEX_PATTERN_BYTES} 个 UTF-8 字节"
                ))
            } else {
                RegexBuilder::new(&regex::escape(text))
                    .case_insensitive(true)
                    .size_limit(256 * 1024)
                    .build()
                    .map_err(|_| "关键字过长，请缩短后重试".into())
            }
        });
        Self {
            overlap: if regex {
                0
            } else {
                text.chars().count().saturating_sub(1)
            },
            text: text.to_owned(),
            regex,
            direction,
            mode,
            encoding,
            matcher,
        }
    }

    pub fn unchanged(
        &self,
        text: &str,
        regex: bool,
        direction: Option<bool>,
        mode: char,
        encoding: TextEncoding,
    ) -> bool {
        self.text == text
            && self.regex == regex
            && self.direction == direction
            && self.mode == mode
            && self.encoding == encoding
    }

    pub fn active(&self) -> bool {
        self.direction.is_some() || self.matcher.is_some()
    }

    pub fn error(&self) -> Option<&str> {
        self.matcher.as_ref()?.as_ref().err().map(String::as_str)
    }

    pub fn expression(&self) -> Option<&Regex> {
        self.matcher.as_ref()?.as_ref().ok()
    }

    pub fn accepts(&self, p: &Packet, raw: Option<&mut RawText>) -> bool {
        if self.direction.is_some_and(|dir| dir != p.tx) {
            return false;
        }
        let Some(matcher) = &self.matcher else {
            return true;
        };
        let Ok(re) = matcher else { return false };
        // Search each displayed column independently, so anchors work on
        // data and metadata and no match straddles two unrelated fields.
        if re.is_match(p.direction()) || re.is_match(&p.time) {
            return true;
        }
        if let Some(raw) = raw {
            return raw.get(p.id).is_some_and(|body| re.is_match(body))
                || raw.crosses(p.id, re, self.overlap);
        }
        if self.mode == 'S' {
            re.is_match(&format_bytes_text(&p.bytes, 'H', self.encoding))
                || re.is_match(&format_ascii_preview(&p.bytes))
        } else {
            re.is_match(&format_bytes_text(&p.bytes, self.mode, self.encoding))
        }
    }
}
