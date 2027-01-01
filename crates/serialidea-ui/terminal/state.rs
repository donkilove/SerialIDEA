use crate::{Counters, Status, Trace};
use rune::TextEdit;
use serialidea_core::{
    automation::SequenceRunState,
    codec::{self, Packet, Rows},
    highlight::format_bytes_text,
    link::{Config, LineStates},
    rx_stream::TextEncoding,
    settings::Settings,
};
use std::{collections::HashMap, sync::Arc};

// A filtered or frozen list has its own sequence of visible rows. Its eviction
// count can differ from both the raw packet count and the backend's statistics.
fn new_stream_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub struct Tab {
    pub id: String,
    pub cfg: Settings,
    pub status: Status,
    pub generation: u64,
    pub epoch: u64,
    pub reconnect_count: u32,
    pub counter: Counters,
    pub lines: LineStates,
    pub dtr: bool,
    pub rts: bool,
    pub packets: Rows,
    pub frozen: Option<Rows>,
    pub selected: Option<Arc<Packet>>,
    pub search: TextEdit,
    pub search_open: bool,
    pub direction: Option<bool>,
    pub scroll_pending: bool,
    filter: (String, Option<bool>, char, TextEncoding),
    filtered: Rows,
    pub(crate) stream_id: u64,
    pub(crate) evicted_rows: u64,
    pub trace: Trace,
    pub input: TextEdit,
    pub baud: TextEdit,
    pub interval: TextEdit,
    pub timeout: TextEdit,
    pub header: TextEdit,
    pub footer: TextEdit,
    pub history: Vec<String>,
    pub history_pos: Option<usize>,
    pub draft: String,
    pub auto_send: bool,
    pub auto_reply: bool,
    pub hits: HashMap<String, u64>,
    pub running: bool,
    pub sequence: Option<SequenceRunState>,
    pub file: Option<(u64, u64)>,
    pub capture: bool,
    pub error: String,
}
impl Tab {
    pub fn new(id: String, cfg: Settings) -> Self {
        let field = |value: &str| TextEdit::new(value);
        Self {
            id,
            baud: field(&cfg.baud),
            interval: field(&cfg.interval_ms.to_string()),
            timeout: field(&cfg.frame_timeout_ms.to_string()),
            header: field(&cfg.frame_header),
            footer: field(&cfg.frame_footer),
            cfg,
            status: Status::Closed,
            generation: 0,
            epoch: 0,
            reconnect_count: 0,
            counter: Counters::default(),
            lines: LineStates::default(),
            dtr: false,
            rts: false,
            packets: Rows::new(),
            frozen: None,
            selected: None,
            search: field(""),
            search_open: false,
            direction: None,
            scroll_pending: false,
            filter: (String::new(), None, 'T', TextEncoding::Utf8),
            filtered: Rows::new(),
            stream_id: new_stream_id(),
            evicted_rows: 0,
            trace: Trace {
                zoom: 2,
                ..Trace::default()
            },
            input: field(""),
            history: Vec::new(),
            history_pos: None,
            draft: String::new(),
            auto_send: false,
            auto_reply: false,
            hits: HashMap::new(),
            running: false,
            sequence: None,
            file: None,
            capture: false,
            error: String::new(),
        }
    }
    pub fn connected(&self) -> bool {
        self.status == Status::Open
    }
    pub fn virtual_port(&self) -> bool {
        self.cfg.port.starts_with("SIM:")
    }
    pub fn encoding(&self) -> TextEncoding {
        if self.cfg.text_encoding == "gb18030" {
            TextEncoding::Gb18030
        } else {
            TextEncoding::Utf8
        }
    }
    pub fn config(&self) -> Result<Config, String> {
        Ok(Config {
            port: self.cfg.port.clone(),
            baud: self
                .baud
                .text
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|v| *v > 0)
                .ok_or("请输入有效波特率")?,
            bits: self.cfg.bits.parse().map_err(|_| "数据位无效")?,
            stop: self.cfg.stop.parse().map_err(|_| "停止位无效")?,
            flow: self.cfg.flow,
            parity: self.cfg.parity,
            frame_mode: self.cfg.frame_mode,
            frame_timeout_ms: self.timeout_ms()?,
        })
    }
    pub fn timeout_ms(&self) -> Result<u64, String> {
        self.timeout
            .text
            .trim()
            .parse()
            .ok()
            .filter(|t| *t <= 5000)
            .ok_or_else(|| "分帧超时应在 0 到 5000 ms 之间".into())
    }
    pub fn rows(&self) -> &Rows {
        self.frozen.as_ref().unwrap_or(&self.packets)
    }
    pub fn visible(&self) -> &Rows {
        if self.direction.is_none() && self.filter.0.is_empty() {
            self.rows()
        } else {
            &self.filtered
        }
    }
    fn accepts(&self, packet: &Packet) -> bool {
        self.direction.is_none_or(|dir| packet.tx == dir)
            && (self.filter.0.is_empty()
                || format_bytes_text(&packet.bytes, self.cfg.view_mode, self.encoding())
                    .to_lowercase()
                    .contains(&self.filter.0))
    }
    pub fn sync_filter(&mut self, force: bool) -> bool {
        let next = (
            self.search.text.trim().to_lowercase(),
            self.direction,
            self.cfg.view_mode,
            self.encoding(),
        );
        if !force && next == self.filter {
            return false;
        }
        self.filter = next;
        self.stream_id = new_stream_id();
        self.evicted_rows = 0;
        self.filtered.clear();
        if self.direction.is_some() || !self.filter.0.is_empty() {
            self.filtered = self
                .rows()
                .iter()
                .filter(|p| self.accepts(p))
                .cloned()
                .collect();
        }
        self.scroll_pending = true;
        true
    }
    pub fn push(&mut self, packet: Packet) {
        if self.packets.len() == codec::LIMIT {
            let old = self.packets.pop_front().unwrap();
            if self.frozen.is_none() {
                if self.direction.is_none() && self.filter.0.is_empty() {
                    self.evicted_rows += 1;
                } else if self.filtered.front().is_some_and(|p| p.id == old.id) {
                    self.filtered.pop_front();
                    self.evicted_rows += 1;
                }
            }
        }
        let packet = Arc::new(packet);
        if self.frozen.is_none() {
            if (self.direction.is_some() || !self.filter.0.is_empty()) && self.accepts(&packet) {
                self.filtered.push_back(packet.clone());
            }
            self.scroll_pending = true;
        }
        self.packets.push_back(packet);
    }
    pub fn freeze(&mut self) {
        self.frozen = if self.frozen.is_some() {
            None
        } else {
            Some(self.packets.clone())
        };
        self.sync_filter(true);
    }
    pub fn clear(&mut self, epoch: u64) {
        self.stream_id = new_stream_id();
        self.evicted_rows = 0;
        self.epoch = epoch;
        self.packets.clear();
        self.filtered.clear();
        self.frozen = None;
        self.selected = None;
        self.counter = Counters::default();
    }
    pub fn copy_log(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        for p in self.visible() {
            if self.cfg.show_time {
                let _ = write!(out, "[{}] ", p.time);
            }
            let _ = writeln!(
                out,
                "{}  {}",
                p.direction(),
                format_bytes_text(&p.bytes, self.cfg.view_mode, self.encoding())
            );
        }
        out
    }
}
