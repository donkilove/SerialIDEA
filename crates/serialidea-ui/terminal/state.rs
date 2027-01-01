use super::filter::Filter;
use super::raw::{Boundaries, RawText};
use crate::{Counters, Highlights, Status, Trace};
use rune::TextEdit;
use serialidea_core::{
    automation::SequenceRunState,
    codec::{self, Packet, Rows},
    highlight::{ByteInspection, format_bytes_text, inspect_bytes},
    link::{Config, LineStates},
    rx_stream::TextEncoding,
    settings::{Settings, default_highlights},
};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

// A filtered or frozen list has its own sequence of visible rows. Its eviction
// count can differ from both the raw packet count and the backend's statistics.
fn new_stream_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn encoding(cfg: &Settings) -> TextEncoding {
    if cfg.text_encoding == "gb18030" {
        TextEncoding::Gb18030
    } else {
        TextEncoding::Utf8
    }
}

fn raw_encoding(cfg: &Settings) -> Option<TextEncoding> {
    (cfg.frame_mode == 'R' && cfg.view_mode == 'T').then(|| encoding(cfg))
}

// Driver::choose writes the new port before Workbench::dispatch syncs the
// active tab. Apply this simulator's defaults only on entry, so a later
// explicit choice of raw framing, encoding or display mode stays in effect.
fn sync_gbk_defaults(cfg: &mut Settings, saved: &mut Option<String>) {
    if cfg.port == "SIM:GBK" {
        if saved.is_none() {
            *saved = Some(std::mem::replace(&mut cfg.text_encoding, "gb18030".into()));
            cfg.frame_mode = 'N';
            cfg.view_mode = 'T';
        }
    } else if let Some(previous) = saved.take()
        && cfg.text_encoding == "gb18030"
    {
        cfg.text_encoding = previous;
    }
}

// Keep packet IDs rather than virtual row indices. The deque can roll over
// between two events of a single drag, even with an active filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Selection {
    pub anchor: u64,
    pub head: u64,
}

impl Selection {
    pub fn single(id: u64) -> Self {
        Self {
            anchor: id,
            head: id,
        }
    }

    pub fn contains(self, id: u64) -> bool {
        (self.anchor.min(self.head)..=self.anchor.max(self.head)).contains(&id)
    }
}

#[derive(Default)]
pub(super) struct Interaction {
    pub selection: Option<Selection>,
    pub drag: Option<DragStart>,
    pub bookmarks: BTreeSet<u64>,
    pub expanded: Option<u64>,
    pub paused: bool,
}

#[derive(Clone, Copy)]
pub(super) struct DragStart {
    pub id: u64,
    pub previous: Option<Selection>,
}

/// A filtered or frozen terminal at the moment the user confirmed export.
/// Keep references only. HEX and DEC expansion run on the writer thread.
pub struct ViewSnapshot {
    rows: Vec<(Arc<Packet>, Option<Arc<str>>)>,
    show_time: bool,
    mode: char,
    encoding: TextEncoding,
}

impl ViewSnapshot {
    pub fn lines(&self) -> impl Iterator<Item = String> + '_ {
        self.rows.iter().map(|(p, decoded)| {
            let formatted;
            let body = match decoded.as_deref() {
                Some(text) => text,
                None => {
                    formatted = format_bytes_text(&p.bytes, self.mode, self.encoding);
                    &formatted
                }
            };
            if self.show_time {
                format!("[{}] {}  {body}\n", p.time, p.direction())
            } else {
                format!("{}  {body}\n", p.direction())
            }
        })
    }
}

pub(crate) struct InspectedFrame {
    pub key: (u64, u64),
    pub info: ByteInspection,
}

pub struct Tab {
    pub id: String,
    pub cfg: Settings,
    pub status: Status,
    pub generation: u64,
    pub epoch: u64,
    /// Port that actually produced the retained data. The picker may point
    /// at another device before its first successful open.
    pub log_port: String,
    pub reconnect_count: u32,
    pub counter: Counters,
    pub lines: LineStates,
    pub dtr: bool,
    pub rts: bool,
    pub packets: Rows,
    pub frozen: Option<Rows>,
    pub selected: Option<Arc<Packet>>,
    inspected: RefCell<Option<Arc<InspectedFrame>>>,
    pub highlights: Highlights,
    pub search: TextEdit,
    pub search_open: bool,
    pub direction: Option<bool>,
    pub scroll_pending: bool,
    pub(super) regex: bool,
    pub(super) filter: Filter,
    pub(super) raw: Option<RawText>,
    boundaries: Boundaries,
    before_gbk: Option<String>,
    pub(super) interaction: Interaction,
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
    pub hit_epoch: u64,
    pub running: bool,
    pub sequence: Option<SequenceRunState>,
    pub file: Option<(u64, u64)>,
    pub capture: bool,
    pub capture_path: Option<std::path::PathBuf>,
    pub pending_text: Option<u64>,
    pub device_revision: u64,
    pub error: String,
}
impl Tab {
    pub fn new(id: String, cfg: Settings) -> Self {
        Self::with_highlights(id, cfg, Highlights::new(default_highlights(), true))
    }
    pub fn with_highlights(id: String, mut cfg: Settings, highlights: Highlights) -> Self {
        let mut before_gbk = None;
        sync_gbk_defaults(&mut cfg, &mut before_gbk);
        let field = |value: &str| TextEdit::new(value);
        let filter = Filter::new("", false, None, cfg.view_mode, encoding(&cfg));
        Self {
            id,
            raw: raw_encoding(&cfg).map(RawText::new),
            boundaries: Boundaries::default(),
            before_gbk,
            baud: field(&cfg.baud),
            interval: field(&cfg.interval_ms.to_string()),
            timeout: field(&cfg.frame_timeout_ms.to_string()),
            header: field(&cfg.frame_header),
            footer: field(&cfg.frame_footer),
            cfg,
            status: Status::Closed,
            generation: 0,
            epoch: 0,
            log_port: String::new(),
            reconnect_count: 0,
            counter: Counters::default(),
            lines: LineStates::default(),
            dtr: false,
            rts: false,
            packets: Rows::new(),
            frozen: None,
            selected: None,
            inspected: RefCell::default(),
            highlights,
            search: field(""),
            search_open: false,
            direction: None,
            scroll_pending: false,
            regex: false,
            filter,
            interaction: Interaction::default(),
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
            hit_epoch: 0,
            running: false,
            sequence: None,
            file: None,
            capture: false,
            capture_path: None,
            pending_text: None,
            device_revision: new_stream_id(),
            error: String::new(),
        }
    }
    pub fn connected(&self) -> bool {
        self.status == Status::Open
    }
    pub fn virtual_port(&self) -> bool {
        self.cfg.port.starts_with("SIM:")
    }
    pub fn change_device(&mut self) {
        self.device_revision = new_stream_id();
        self.pending_text = None;
        self.capture_path = None;
    }
    pub fn restore_hardware_form(&mut self, mut cfg: Settings) {
        // Keep the old session readable. Never offer a simulator's pending
        // transmission, history, baud rate or framing on a physical device.
        self.before_gbk = None;
        sync_gbk_defaults(&mut cfg, &mut self.before_gbk);
        self.baud = TextEdit::new(&cfg.baud);
        self.interval = TextEdit::new(cfg.interval_ms.to_string());
        self.timeout = TextEdit::new(cfg.frame_timeout_ms.to_string());
        self.header = TextEdit::new(&cfg.frame_header);
        self.footer = TextEdit::new(&cfg.frame_footer);
        self.cfg = cfg;
        self.input = TextEdit::default();
        self.draft.clear();
        self.history.clear();
        self.history_pos = None;
        self.trace.protocol = serialidea_core::plotter::PlotProtocol::Auto;
        self.change_device();
    }
    pub fn encoding(&self) -> TextEncoding {
        encoding(&self.cfg)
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
        if self.filter.active() {
            &self.filtered
        } else {
            self.rows()
        }
    }
    // Only an open inspector requests this. Keep one decoded frame per tab,
    // independent of virtual row rebuilds, page changes and freeze/thaw.
    pub(crate) fn inspected_frame(&self) -> Option<(&Packet, Arc<InspectedFrame>)> {
        let mut cached = self.inspected.borrow_mut();
        let Some(p) = self.selected.as_ref().or_else(|| self.visible().back()) else {
            *cached = None;
            return None;
        };
        if let Some(frame) = cached.as_ref()
            && frame.key.1 == p.id
        {
            return Some((p, frame.clone()));
        }
        let frame = Arc::new(InspectedFrame {
            key: (new_stream_id(), p.id),
            info: inspect_bytes(&p.bytes),
        });
        *cached = Some(frame.clone());
        Some((p, frame))
    }

    pub(crate) fn following(&self) -> bool {
        self.cfg.follow && !self.interaction.paused
    }

    pub(super) fn body(&self, p: &Packet) -> String {
        if let Some(text) = self.raw.as_ref().and_then(|raw| raw.get(p.id)) {
            return text.to_owned();
        }
        format_bytes_text(&p.bytes, self.cfg.view_mode, self.encoding())
    }
    pub fn sync_filter(&mut self, force: bool) -> bool {
        sync_gbk_defaults(&mut self.cfg, &mut self.before_gbk);
        // Switching tabs requests a reveal. Respect a reader parked in history.
        self.scroll_pending &= self.following();
        let text = if self.regex {
            self.search.text.as_ref()
        } else {
            self.search.text.trim()
        };
        let mode = self.cfg.view_mode;
        let encoding = self.encoding();
        let raw = raw_encoding(&self.cfg);
        let reset_decoder = raw != self.raw.as_ref().map(|decoder| decoder.encoding);
        let changed = !self
            .filter
            .unchanged(text, self.regex, self.direction, mode, encoding);
        if !force && !changed && !reset_decoder {
            return false;
        }
        if changed {
            self.filter = Filter::new(text, self.regex, self.direction, mode, encoding);
        }
        if changed || reset_decoder {
            // A broader filter must never silently add packets to a selection.
            self.interaction.selection = None;
        }
        self.interaction.drag = None;
        self.stream_id = new_stream_id();
        self.evicted_rows = 0;
        self.filtered.clear();
        let rows = self.frozen.as_ref().unwrap_or(&self.packets);
        if reset_decoder {
            self.raw = raw.map(|encoding| {
                let mut decoder = RawText::new(encoding);
                for p in rows {
                    decoder.append(p, self.boundaries.contains(p.id));
                }
                decoder
            });
        } else if let Some(decoder) = &mut self.raw {
            decoder.reset_matches();
        }
        if self.filter.active() {
            self.filtered = rows
                .iter()
                .filter(|p| self.filter.accepts(p, self.raw.as_mut()))
                .cloned()
                .collect();
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|p| self.index_of(p.id).is_none())
        {
            self.selected = None;
        }
        if self
            .interaction
            .expanded
            .is_some_and(|id| self.index_of(id).is_none())
        {
            self.interaction.expanded = None;
        }
        self.trim_selection();
        self.scroll_pending = self.following() && self.frozen.is_none();
        true
    }
    fn remove_visible(&mut self, id: u64, index: usize) {
        if self.filter.active() {
            self.filtered.remove(index);
        }
        if index == 0 {
            self.evicted_rows += 1;
        } else {
            // A boundary-spanning match can expire after an unrelated TX
            // match. Removing a middle row breaks append-only indexing.
            self.stream_id = new_stream_id();
            self.evicted_rows = 0;
        }
        if self.selected.as_ref().is_some_and(|p| p.id == id) {
            self.selected = None;
        }
        if self.interaction.expanded == Some(id) {
            self.interaction.expanded = None;
        }
        if self
            .interaction
            .selection
            .is_some_and(|sel| sel.anchor == id || sel.head == id)
        {
            self.trim_selection();
        }
    }

    pub fn push(&mut self, packet: Packet) {
        if self.packets.len() == codec::LIMIT {
            let old = self.packets.pop_front().unwrap();
            self.boundaries.evict(old.id);
            if self.frozen.is_none() {
                self.interaction.bookmarks.remove(&old.id);
                if !self.filter.active() || self.filtered.front().is_some_and(|p| p.id == old.id) {
                    self.remove_visible(old.id, 0);
                }
                if let Some(raw) = &mut self.raw {
                    for end in raw.evict(old.id) {
                        if let Some(i) = self.index_of(end) {
                            // A later overlapping occurrence may still match.
                            if !self.filter.accepts(&self.filtered[i], self.raw.as_mut()) {
                                self.remove_visible(end, i);
                            }
                        }
                    }
                }
            }
        }
        let reset = self
            .boundaries
            .push(packet.id, self.generation, self.reconnect_count);
        let packet = Arc::new(packet);
        if self.frozen.is_none()
            && let Some(raw) = &mut self.raw
        {
            raw.append(&packet, reset);
        }
        // Rune's sticky viewport follows appends and front evictions itself.
        // A forced scroll here would override wheel input in the same poll.
        if self.frozen.is_none()
            && self.filter.active()
            && self.filter.accepts(&packet, self.raw.as_mut())
        {
            self.filtered.push_back(packet.clone());
        }
        self.packets.push_back(packet);
    }
    pub fn freeze(&mut self) {
        if self.frozen.take().is_some() {
            self.boundaries.freeze(false);
            if let Some(raw) = &mut self.raw {
                raw.resume(&self.packets, &self.boundaries);
            }
            self.interaction
                .bookmarks
                .retain(|id| self.packets.binary_search_by_key(id, |p| p.id).is_ok());
            self.sync_filter(true);
        } else {
            // The displayed rows and already filtered subset are unchanged.
            self.boundaries.freeze(true);
            self.frozen = Some(self.packets.clone());
            self.scroll_pending = self.following();
        }
    }
    pub fn clear(&mut self, epoch: u64) {
        self.stream_id = new_stream_id();
        self.log_port.clear();
        if self.connected() {
            self.log_port.clone_from(&self.cfg.port);
        }
        self.evicted_rows = 0;
        self.epoch = epoch;
        self.packets.clear();
        self.filtered.clear();
        self.frozen = None;
        self.selected = None;
        self.inspected.get_mut().take();
        self.interaction = Interaction::default();
        self.boundaries = Boundaries::default();
        self.raw = raw_encoding(&self.cfg).map(RawText::new);
        self.scroll_pending = false;
        self.counter = Counters::default();
    }

    pub(super) fn index_of(&self, id: u64) -> Option<usize> {
        self.visible().binary_search_by_key(&id, |p| p.id).ok()
    }

    pub(super) fn selection(&self) -> Option<Selection> {
        self.interaction
            .selection
            .or_else(|| self.selected.as_ref().map(|p| Selection::single(p.id)))
    }

    fn trim_selection(&mut self) {
        let Some(mut range) = self.interaction.selection else {
            return;
        };
        let rows = self.visible();
        let start = rows.partition_point(|p| p.id < range.anchor.min(range.head));
        let end = rows.partition_point(|p| p.id <= range.anchor.max(range.head));
        if start < end {
            let lo = rows[start].id;
            let hi = rows[end - 1].id;
            range.anchor = range.anchor.clamp(lo, hi);
            range.head = range.head.clamp(lo, hi);
            self.interaction.selection = Some(range);
        } else {
            self.interaction.selection = None;
        }
    }

    pub(super) fn cancel_drag(&mut self, previous: Option<Selection>) {
        self.interaction.selection = previous;
        self.trim_selection();
    }

    pub(super) fn selected_rows(&self) -> Rows {
        let Some(range) = self.selection() else {
            return Rows::new();
        };
        let rows = self.visible();
        let start = rows.partition_point(|p| p.id < range.anchor.min(range.head));
        let end = rows.partition_point(|p| p.id <= range.anchor.max(range.head));
        rows.range(start..end).cloned().collect()
    }

    pub(super) fn select(&mut self, id: u64) {
        if let Some(i) = self.index_of(id) {
            self.selected = self.visible().get(i).cloned();
            self.interaction.selection = Some(Selection::single(id));
        }
    }

    pub(super) fn toggle_bookmark(&mut self, id: u64) {
        if self.index_of(id).is_some() && !self.interaction.bookmarks.remove(&id) {
            self.interaction.bookmarks.insert(id);
        }
    }

    pub(super) fn neighbor(&self, previous: bool, bookmarks: bool) -> Option<u64> {
        let rows = self.visible();
        let current = self.selection().and_then(|sel| self.index_of(sel.head));
        let n = rows.len();
        (0..n)
            .map(|step| {
                let index = if previous {
                    (current.unwrap_or(n) + n - 1 - step) % n
                } else {
                    (current.map_or(0, |i| i + 1) + step) % n
                };
                rows[index].id
            })
            .find(|id| !bookmarks || self.interaction.bookmarks.contains(id))
    }
    pub fn copy_log(&self) -> String {
        self.format_rows(self.visible())
    }

    pub fn view_snapshot(&self) -> ViewSnapshot {
        self.snapshot_rows(self.visible())
    }

    pub(super) fn snapshot_rows(&self, rows: &Rows) -> ViewSnapshot {
        let rows = rows
            .iter()
            .map(|p| {
                let decoded = self.raw.as_ref().and_then(|raw| raw.shared_text(p.id));
                (p.clone(), decoded)
            })
            .collect();
        ViewSnapshot {
            rows,
            show_time: self.cfg.show_time,
            mode: self.cfg.view_mode,
            encoding: self.encoding(),
        }
    }

    pub(super) fn format_rows(&self, rows: &Rows) -> String {
        self.snapshot_rows(rows).lines().collect()
    }
}
