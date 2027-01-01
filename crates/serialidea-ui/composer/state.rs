use crate::Tab;
use serialidea_core::codec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTask {
    Load,
    Send,
    Capture,
    Text,
    Binary,
    Csv,
}

impl Tab {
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
    pub fn remember(&mut self) {
        let v = self.input.text.to_string();
        self.history.retain(|s| s != &v);
        self.history.insert(0, v);
        self.history.truncate(64);
        self.history_pos = None;
    }
    pub fn recall(&mut self, prev: bool) -> bool {
        if self
            .history_pos
            .is_some_and(|i| self.history[i] != self.input.text.as_str())
        {
            self.history_pos = None;
        }
        if self.history.is_empty() || self.input.is_composing() {
            return false;
        }
        self.history_pos = match (self.history_pos, prev) {
            (None, true) => {
                self.draft = self.input.text.to_string();
                Some(0)
            }
            (None, false) => return false,
            (Some(i), true) => Some((i + 1).min(self.history.len() - 1)),
            (Some(i), false) => i.checked_sub(1),
        };
        // Preserve Rune's focused editor identity while navigating history.
        self.input.replace_text_recorded(
            self.history_pos
                .map(|i| &self.history[i])
                .unwrap_or(&self.draft),
        );
        true
    }
}
