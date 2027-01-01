//! Raw-mode text is a presentation of a byte stream. A code point belongs
//! to the packet completing it. Packet boundaries and byte counts never move.
use regex::Regex;
use serialidea_core::{
    codec::{Packet, Rows},
    rx_stream::{RxAnalysisStream, TextEncoding},
};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

// Keep discontinuities even when viewing HEX or receiving behind a frozen
// snapshot. Changing encoding must never join two different connections.
#[derive(Default)]
pub(super) struct Boundaries {
    last: Option<(u64, u64, u32)>,
    current: BTreeSet<u64>,
    snapshot: Option<BTreeSet<u64>>,
}

impl Boundaries {
    pub fn push(&mut self, id: u64, generation: u64, reconnects: u32) -> bool {
        let reset = self.last.is_some_and(|(last, old, count)| {
            last.checked_add(1) != Some(id) || old != generation || count != reconnects
        });
        if reset {
            self.current.insert(id);
        }
        self.last = Some((id, generation, reconnects));
        reset
    }

    pub fn evict(&mut self, id: u64) {
        self.current.remove(&id);
    }

    pub fn freeze(&mut self, frozen: bool) {
        self.snapshot = frozen.then(|| self.current.clone());
    }

    pub fn contains(&self, id: u64) -> bool {
        self.snapshot
            .as_ref()
            .unwrap_or(&self.current)
            .contains(&id)
    }
}

struct Piece {
    text: Arc<str>,
    previous: Option<u64>,
    prefix_hit: usize,
}

#[derive(Default)]
struct Channel {
    decoder: Option<RxAnalysisStream>,
    previous: Option<u64>,
}

pub(super) struct RawText {
    pub encoding: TextEncoding,
    channels: [Channel; 2],
    pieces: HashMap<u64, Piece>,
    // When the first contributing frame expires, a cross-packet match
    // depending on it is no longer part of the retained log.
    crossings: BTreeSet<(u64, u64)>,
}

impl RawText {
    pub fn new(encoding: TextEncoding) -> Self {
        Self {
            encoding,
            channels: Default::default(),
            pieces: HashMap::new(),
            crossings: BTreeSet::new(),
        }
    }

    pub fn append(&mut self, p: &Packet, reset: bool) {
        if reset {
            self.channels = Default::default();
        }
        let ch = &mut self.channels[usize::from(p.tx)];
        let decoded = if ch.decoder.is_none()
            && (self.encoding == TextEncoding::Utf8 || p.bytes.is_ascii())
            && let Ok(text) = std::str::from_utf8(&p.bytes)
        {
            // No pending lead byte and no need to start the analysis buffer.
            text.to_owned()
        } else {
            let stream = ch
                .decoder
                .get_or_insert_with(|| RxAnalysisStream::new(p.id, self.encoding));
            let mut text = String::new();
            // A large TX can exceed the core's sliding window. Read out new
            // characters in small chunks before that window advances.
            for bytes in p.bytes.chunks(4096) {
                let before = stream.text_end();
                stream.append(bytes);
                text.push_str(&stream.text()[before - stream.text_start()..]);
            }
            text
        };
        let text = if decoded.contains(['\r', '\n', '\0']) {
            decoded
                .replace('\r', "\\r")
                .replace('\n', "\\n")
                .replace('\0', "\\0")
        } else {
            decoded
        };
        let previous = ch.previous;
        if !text.is_empty() {
            ch.previous = Some(p.id);
        }
        self.pieces.insert(
            p.id,
            Piece {
                text: text.into(),
                previous,
                prefix_hit: 0,
            },
        );
    }

    pub fn get(&self, id: u64) -> Option<&str> {
        self.pieces.get(&id).map(|p| p.text.as_ref())
    }

    pub fn shared_text(&self, id: u64) -> Option<Arc<str>> {
        self.pieces.get(&id).map(|p| p.text.clone())
    }

    pub fn resume(&mut self, rows: &Rows, boundaries: &Boundaries) {
        let Some(first) = rows.front() else { return };
        // A retained suffix is already decoded and may start with the
        // continuation of a character whose first byte has since expired.
        if self.pieces.contains_key(&first.id) {
            self.pieces.retain(|&id, _| id >= first.id);
        } else {
            *self = Self::new(self.encoding);
        }
        let start = rows.partition_point(|p| self.pieces.contains_key(&p.id));
        for p in rows.range(start..) {
            self.append(p, boundaries.contains(p.id));
        }
    }

    pub fn prefix_hit(&self, id: u64) -> usize {
        self.pieces.get(&id).map_or(0, |p| p.prefix_hit)
    }

    pub fn reset_matches(&mut self) {
        for (_, id) in &self.crossings {
            if let Some(piece) = self.pieces.get_mut(id) {
                piece.prefix_hit = 0;
            }
        }
        self.crossings.clear();
    }

    pub fn evict(&mut self, id: u64) -> Vec<u64> {
        self.pieces.remove(&id);
        let mut invalid = Vec::new();
        while let Some(&(start, end)) = self.crossings.first() {
            if start > id {
                break;
            }
            self.crossings.pop_first();
            if let Some(piece) = self.pieces.get_mut(&end) {
                piece.prefix_hit = 0;
                invalid.push(end);
            }
        }
        invalid
    }

    // Only a literal's last N-1 characters can matter at a boundary. Keep
    // the rows independently addressable and emit one hit at its final row.
    pub fn crosses(&mut self, id: u64, re: &Regex, overlap: usize) -> bool {
        if overlap == 0 {
            return false;
        }
        let Some(piece) = self.pieces.get(&id) else {
            return false;
        };
        if piece.text.is_empty() || piece.previous.is_none() {
            return false;
        }
        let mut previous = piece.previous;
        let mut left = overlap;
        let mut parts = Vec::new();
        while let Some((key, part)) =
            previous.and_then(|key| self.pieces.get(&key).map(|p| (key, p)))
        {
            let mut start = part.text.len();
            for (index, _) in part.text.char_indices().rev().take(left) {
                start = index;
                left -= 1;
            }
            parts.push((key, &part.text[start..]));
            if left == 0 {
                break;
            }
            previous = part.previous;
        }
        let mut joined = String::new();
        for (_, part) in parts.iter().rev() {
            joined.push_str(part);
        }
        let boundary = joined.len();
        if boundary == 0 {
            return false;
        }
        joined.extend(piece.text.chars().take(overlap));
        let Some(hit) = re.find(&joined) else {
            return false;
        };
        if hit.start() >= boundary || hit.end() <= boundary {
            return false;
        }
        let mut offset = hit.start();
        for (key, part) in parts.into_iter().rev() {
            if offset < part.len() {
                self.crossings.insert((key, id));
                self.pieces.get_mut(&id).unwrap().prefix_hit = hit.end() - boundary;
                return true;
            }
            offset -= part.len();
        }
        false
    }
}
