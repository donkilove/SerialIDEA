use crate::Tab;
use rune::Key;
use serialidea_core::codec;

const HISTORY_LIMIT: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTask {
    Load,
    Send,
    Capture,
    /// Full TX/RX log from the core, independent of the terminal view.
    Text,
    RxText,
    Binary,
    /// A separate snapshot of exactly what the terminal would copy.
    ViewText,
    Csv,
}

impl Tab {
    /// An explicit mode click resets the ending. Presets and saved settings
    /// can still specify any of the four endings independently.
    pub(super) fn select_send_mode(&mut self, mode: char) {
        self.cfg.send_mode = mode;
        self.cfg.ending = usize::from(mode == 'T');
        self.error.clear();
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        codec::encode_with_options(
            &self.input.text,
            self.cfg.send_mode,
            self.cfg.checksum,
            self.cfg.ending,
            &self.header.text,
            &self.footer.text,
            self.cfg.escape_text,
        )
    }

    pub(super) fn has_wrap(&self) -> bool {
        self.cfg.escape_text
            || !self.header.text.trim().is_empty()
            || !self.footer.text.trim().is_empty()
    }

    pub(super) fn wire_preview(&self) -> Result<String, String> {
        use std::fmt::Write;
        let bytes = self.encode()?;
        let mut info = format!("帧长 {} B", bytes.len());
        if self.cfg.checksum != 'N' || self.cfg.ending != 0 || self.has_wrap() {
            info.push_str(" · 尾部 HEX");
            for b in &bytes[bytes.len().saturating_sub(6)..] {
                let _ = write!(info, " {b:02X}");
            }
        }
        Ok(info)
    }

    pub fn remember(&mut self) {
        if self.input.text.is_empty() || self.input.is_composing() {
            return;
        }
        let v = self.input.text.to_string();
        self.history.retain(|s| s != &v);
        self.history.insert(0, v);
        self.history.truncate(HISTORY_LIMIT);
        self.reset_recall();
    }

    /// Loading a file or a quick slot changes only the editor contents.
    /// Keep undo available and preserve the selected wire format.
    pub fn replace_payload(&mut self, text: impl Into<String>) {
        self.input.replace_text_recorded(text);
        self.reset_recall();
        self.error.clear();
    }

    pub(super) fn reset_recall(&mut self) {
        self.history_pos = None;
        self.draft.clear();
    }

    pub(super) fn history_key(&mut self, key: &Key) -> bool {
        if self.input.is_composing() {
            return false;
        }
        // Rune stores UTF-8 byte offsets. Use the ordered selection, including
        // when the user selected backwards, just like a textarea.
        let (start, end) = self.input.range();
        let text = self.input.text.as_str();
        match key {
            Key::Up if text.get(..start).is_some_and(|s| !s.contains('\n')) => self.recall(true),
            Key::Down if text.get(end..).is_some_and(|s| !s.contains('\n')) => self.recall(false),
            _ => false,
        }
    }

    pub fn recall(&mut self, prev: bool) -> bool {
        if self.input.is_composing() {
            return false;
        }
        if self.history_pos.is_some_and(|i| {
            self.history.get(i).map(String::as_str) != Some(self.input.text.as_str())
        }) {
            self.reset_recall();
        }
        if self.history.is_empty() {
            return false;
        }
        let next = match (self.history_pos, prev) {
            (None, true) => {
                self.draft = self.input.text.to_string();
                Some(0)
            }
            (None, false) => return false,
            (Some(i), true) => Some((i + 1).min(self.history.len() - 1)),
            (Some(i), false) => i.checked_sub(1),
        };
        if next != self.history_pos {
            self.history_pos = next;
            let text = next.map(|i| &self.history[i]).unwrap_or(&self.draft);
            // Keep the focused editor and its undo stack across recalls.
            self.input.replace_text_recorded(text);
            self.error.clear();
        }
        true
    }
}
