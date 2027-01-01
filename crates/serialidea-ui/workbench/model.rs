use rune::{TextEdit, Tx, Waker};
use serialidea_core::{
    automation::SequenceRunState,
    codec::{self, Packet, Rows},
    highlight::{CompiledHighlightRule, format_bytes_text},
    link::{Config, LineStates, PortInfo},
    plotter::{PlotProtocol, PlotSeries},
    rx_stream::TextEncoding,
    settings::{
        AutoReplyRule, CommandPreset, CommandSequence, HighlightRule, Settings, WorkbenchLayout,
    },
};
use std::{collections::HashMap, path::PathBuf, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Closed,
    Opening,
    Open,
    Waiting,
}
impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Closed => "未连接",
            Self::Opening => "连接中",
            Self::Open => "已连接",
            Self::Waiting => "等待重连",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTask {
    Load,
    Send,
    Capture,
    Text,
    Binary,
    Csv,
}

#[derive(Clone, Debug)]
pub enum Action {
    New,
    Switch(usize),
    Close(usize),
    Choose(String),
    Refresh,
    Connect,
    Plug,
    Restore(&'static str),
    Send,
    AutoSend,
    AutoReply,
    ResetHits,
    Rule(usize),
    Sequence(usize),
    StopSequence,
    Reconnect,
    Line(bool),
    Frame(char),
    Encoding,
    Clear,
    ClearPlot,
    Protocol(PlotProtocol),
    CancelFile,
    StopCapture,
    File(FileTask, String, u64, PathBuf),
    Save,
    SaveCommand,
    DeleteCommand(usize),
    SaveRule,
    DeleteRule(usize),
    SaveHighlight,
    ToggleHighlight(usize),
    DeleteHighlight(usize),
    SaveSequence,
    DeleteSequence(usize),
    AddStep,
    DeleteStep(usize),
    Slot(usize, bool),
    StoreSlot(usize),
    SetPlot(bool),
}

pub trait Controller {
    fn setup(&mut self, model: &mut Model, wake: Waker) -> Result<(), String>;
    fn poll(&mut self, model: &mut Model, tx: &mut Tx) -> bool;
    fn handle(&mut self, model: &mut Model, action: Action) -> Result<(), String>;
}

pub struct Workbench {
    pub model: Model,
    pub driver: Box<dyn Controller>,
}
impl Workbench {
    pub fn setup(&mut self, wake: Waker) {
        if let Err(e) = self.driver.setup(&mut self.model, wake) {
            self.model.note = e;
        }
    }
    pub fn dispatch(&mut self, action: Action) {
        self.model.note.clear();
        if let Err(e) = self.driver.handle(&mut self.model, action) {
            self.model.note = e;
        }
        self.model.sync_filter();
    }
    pub fn poll(&mut self, _: f64, tx: &mut Tx) -> bool {
        // Reflow must be atomic. Animating inserted rows or the port menu shifts
        // unrelated hit targets while a serial batch or the next click arrives.
        tx.instant();
        let dirty = self.driver.poll(&mut self.model, tx);
        let filtered = self.model.sync_filter();
        if std::mem::take(&mut self.model.reveal_tab) {
            tx.scroll_into_view_in("tab-strip", format!("tab-{}", self.model.active));
        }
        let tab = self.model.tab_mut();
        // Freezing inserts a compact status bar. Align the snapshot once after
        // that resize. Incoming packets never request scrolling while frozen.
        if tab.scroll_pending && tab.cfg.follow {
            tx.scroll_to_bottom_instant(format!("log-{}", tab.id));
            tab.scroll_pending = false;
        }
        dirty || filtered
    }
}

#[derive(Default)]
pub struct Counters {
    pub rx: u64,
    pub tx: u64,
    pub lost: u64,
    pub expired: u64,
    pub rx_rate: u64,
    pub tx_rate: u64,
}
#[derive(Default)]
pub struct Trace {
    pub series: PlotSeries,
    pub frozen: Option<PlotSeries>,
    pub epoch: u64,
    pub protocol: PlotProtocol,
    pub hidden: Vec<usize>,
    pub zoom: usize,
    pub cursor: Option<f32>,
}
impl Trace {
    pub fn visible(&self) -> &PlotSeries {
        self.frozen.as_ref().unwrap_or(&self.series)
    }
}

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

#[derive(Default)]
pub struct Editor {
    pub index: Option<usize>,
    pub fields: Vec<TextEdit>,
    pub mode: usize,
    pub option: bool,
    pub wire: Option<(char, char, usize)>,
    pub step: bool,
}
impl Editor {
    pub fn new(index: Option<usize>, fields: &[&str]) -> Self {
        Self {
            index,
            fields: fields.iter().map(|s| TextEdit::new(*s)).collect(),
            ..Self::default()
        }
    }
    pub fn value(&self, i: usize) -> String {
        self.fields[i].text.to_string()
    }
}

pub struct Model {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub reveal_tab: bool,
    pub ports: Vec<PortInfo>,
    pub isolated: bool,
    pub layout: WorkbenchLayout,
    pub commands: Vec<CommandPreset>,
    pub rules: Vec<AutoReplyRule>,
    pub sequences: Vec<CommandSequence>,
    pub highlights: Vec<HighlightRule>,
    pub compiled: Vec<CompiledHighlightRule>,
    pub highlighting: bool,
    pub highlight_revision: u64,
    pub note: String,
    pub palette: Option<TextEdit>,
    pub picker: Option<&'static str>,
    pub editor: Option<Editor>,
    pub current_sequence: usize,
    pub advanced: bool,
}
impl Model {
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
    pub fn sync_filter(&mut self) -> bool {
        self.tab_mut().sync_filter(false)
    }
    pub fn toggle_panel(&mut self, panel: &str) {
        self.editor = None;
        self.picker = None;
        self.layout.left_panel = if self.layout.left_panel.as_deref() == Some(panel) {
            None
        } else {
            Some(panel.into())
        };
    }
    pub fn use_command(&mut self, index: usize) {
        let c = &self.commands[index];
        let t = &mut self.tabs[self.active];
        t.input.replace_text_recorded(&c.payload);
        t.cfg.send_mode = c.mode;
        t.cfg.ending = c.ending;
        t.cfg.checksum = c.checksum;
        t.history_pos = None;
        self.layout.composer_open = true;
    }
}
