pub use crate::{composer::state::FileTask, plotter::state::Trace, terminal::state::Tab};
use rune::{TextEdit, Tx, Waker};
use serialidea_core::{
    highlight::{CompiledHighlightRule, compile_highlight_rules},
    link::PortInfo,
    plotter::PlotProtocol,
    settings::{AutoReplyRule, CommandPreset, CommandSequence, HighlightRule, WorkbenchLayout},
};
use std::{path::PathBuf, sync::Arc};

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

#[derive(Clone, Debug)]
pub enum Action {
    LoadReplay(String, PathBuf, bool),
    PlotImage(String, u64, PathBuf),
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
    Baud,
    Frame(char),
    Encoding,
    Clear,
    ClearPlot,
    Protocol(PlotProtocol),
    CancelFile,
    StopCapture,
    File(FileTask, String, u64, PathBuf),
    Save,
    UseCommand(usize, bool),
    SaveCommand,
    DeleteCommand(usize),
    MoveCommand(usize, usize),
    MoveGroup(usize, usize),
    RenameCommandGroup(String, String),
    SaveRule,
    DeleteRule(usize),
    MoveRule(usize, usize),
    ToggleRuleGroup(String),
    MoveRuleGroup(usize, usize),
    RenameRuleGroup(String, String),
    SaveHighlight,
    ToggleHighlight(usize),
    DeleteHighlight(usize),
    MoveHighlight(usize, usize),
    ResetHighlights,
    SelectSequence(usize),
    SaveSequence,
    DeleteSequence(usize),
    MoveSequence(usize, usize),
    AddStep,
    DeleteStep(usize),
    ToggleStep(usize),
    MoveStep(usize, usize),
    Slot(usize, bool),
    StoreSlot(usize),
    ClearSlot(usize),
    SetPlot(bool),
}

pub trait Controller {
    /// Quiet active links while the window is not responding to normal controls.
    fn suspend(&mut self, _: &mut Model) -> bool {
        false
    }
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
        // Native close and async callbacks can arrive while the fallback is
        // visible. Do not persist incomplete state or deliver commands then.
        if self.model.shell.recovery.is_some() {
            return;
        }
        self.model.note.clear();
        if let Err(e) = self.driver.handle(&mut self.model, action) {
            self.model.note = e;
        }
        self.model.sync_filter();
    }
    pub fn poll(&mut self, _: f64, tx: &mut Tx) -> bool {
        if self.model.shell.recovery.is_some() {
            return false;
        }
        // Reflow must be atomic. Animating inserted rows or the port menu shifts
        // unrelated hit targets while a serial batch or the next click arrives.
        tx.instant();
        let dirty = self.driver.poll(&mut self.model, tx);
        let notice_changed = super::shell::Shell::poll_notice(&mut self.model, tx);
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
        dirty || filtered || notice_changed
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
pub struct Editor {
    pub owner: &'static str,
    pub index: Option<usize>,
    pub fields: Vec<TextEdit>,
    pub mode: usize,
    pub option: bool,
    pub wire: Option<(char, char, usize)>,
    pub shortcut_slot: Option<u8>,
    pub step: bool,
    pub error: String,
    // The list and its form share one panel lifetime. Esc, switching tabs
    // and closing the panel already drop the editor, including this state.
    pub filter: Option<TextEdit>,
    pub expanded_groups: std::collections::HashSet<String>,
}
impl Editor {
    pub const MATCH_MODES: [&'static str; 3] = ["text", "hex", "regex"];
    pub const COLORS: [&'static str; 5] = ["red", "amber", "green", "blue", "purple"];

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

    pub fn is_form(&self) -> bool {
        !self.fields.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Inspection {
    pub frame: (u64, u64),
    pub pages: [usize; 4],
}

// Tabs share immutable snapshots until an edit replaces the active tab's pair.
#[derive(Clone)]
pub struct Highlights {
    pub rules: Arc<[HighlightRule]>,
    pub compiled: Arc<[CompiledHighlightRule]>,
    pub enabled: bool,
    pub revision: u64,
}

impl Highlights {
    pub fn new(rules: Vec<HighlightRule>, enabled: bool) -> Self {
        Self {
            compiled: compile_highlight_rules(&rules).into(),
            rules: rules.into(),
            enabled,
            revision: 0,
        }
    }
}

pub struct Model {
    pub replay_name: Option<String>,
    pub replay_loading: bool,
    pub inspection: Inspection,
    pub shell: super::shell::Shell,
    /// Display batches discarded since startup, across all sessions. This is
    /// independent of the serial driver's lost bytes and normal log eviction.
    pub skipped_batches: u64,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub reveal_tab: bool,
    pub ports: Vec<PortInfo>,
    pub isolated: bool,
    pub layout: WorkbenchLayout,
    pub commands: Vec<CommandPreset>,
    pub rules: Vec<AutoReplyRule>,
    pub sequences: Vec<CommandSequence>,
    pub highlight_defaults: Highlights,
    pub note: String,
    pub palette: Option<TextEdit>,
    pub picker: Option<&'static str>,
    pub editor: Option<Editor>,
    pub highlight_filter: Option<TextEdit>,
    pub group_rename: Option<(bool, String, TextEdit)>,
    pub reply_group: Option<String>,
    pub current_sequence: usize,
    pub sequence_detail: bool,
    pub advanced: bool,
}
impl Model {
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
    // Rules and the master switch are saved separately. Editing one on a
    // previously opened tab must not restore that tab's older value of the other.
    pub fn set_highlighting(&mut self, enabled: bool) {
        self.tab_mut().highlights.enabled = enabled;
        self.highlight_defaults.enabled = enabled;
    }
    pub fn set_highlight_rules(&mut self, rules: Vec<HighlightRule>) {
        self.highlight_defaults = Highlights::new(rules, self.highlight_defaults.enabled);
        let current = &mut self.tabs[self.active].highlights;
        *current = Highlights {
            enabled: current.enabled,
            revision: current.revision.wrapping_add(1),
            ..self.highlight_defaults.clone()
        };
    }
    pub fn sync_filter(&mut self) -> bool {
        self.tab_mut().sync_filter(false)
    }
    pub fn toggle_panel(&mut self, panel: &str) {
        self.picker = None;
        if matches!(panel, "inspector" | "highlights") {
            if self
                .editor
                .as_ref()
                .is_some_and(|e| e.owner == "highlights")
            {
                self.editor = None;
            }
            if panel != "highlights" || self.layout.right_panel.as_deref() == Some("highlights") {
                self.highlight_filter = None;
            }
            self.layout.right_panel = if self.layout.right_panel.as_deref() == Some(panel) {
                None
            } else {
                Some(panel.into())
            };
            return;
        }
        self.group_rename = None;
        if self
            .editor
            .as_ref()
            .is_some_and(|e| e.owner != "highlights")
        {
            self.editor = None;
        }
        if panel != "autoreply" || self.layout.left_panel.as_deref() == Some("autoreply") {
            self.reply_group = None;
        }
        if panel != "sequence" || self.layout.left_panel.as_deref() == Some("sequence") {
            self.sequence_detail = false;
        }
        self.layout.left_panel = if self.layout.left_panel.as_deref() == Some(panel) {
            None
        } else {
            Some(panel.into())
        };
    }
    pub fn use_command(&mut self, index: usize) {
        let Some(c) = self.commands.get(index) else {
            self.note = "指令不存在".into();
            return;
        };
        let t = &mut self.tabs[self.active];
        t.input.cancel_composition();
        t.replace_payload(c.payload.clone());
        t.cfg.send_mode = c.mode;
        t.cfg.ending = c.ending;
        t.cfg.checksum = c.checksum;
        self.layout.composer_open = true;
    }

    pub fn bound_command_for_slot(&self, slot_index: usize) -> Option<(usize, &CommandPreset)> {
        let target = slot_index
            .checked_add(1)
            .and_then(|n| u8::try_from(n).ok())?;
        self.commands
            .iter()
            .enumerate()
            .find(|(_, c)| c.shortcut_slot == Some(target))
    }

    pub fn open_library_form(&mut self, mut form: Editor) {
        if let Some(list) = self.editor.take() {
            form.filter = list.filter;
            form.expanded_groups = list.expanded_groups;
        }
        self.editor = Some(form);
        self.note.clear();
    }

    pub fn close_library_form(&mut self) {
        if let Some(editor) = self.editor.take()
            && (editor.filter.is_some() || !editor.expanded_groups.is_empty())
        {
            self.editor = Some(Editor {
                filter: editor.filter,
                expanded_groups: editor.expanded_groups,
                ..Editor::default()
            });
        }
    }

    pub fn sequence_index(&self) -> usize {
        let t = self.tab();
        if t.running
            && let Some(state) = &t.sequence
            && let Some(index) = self
                .sequences
                .iter()
                .position(|s| s.id == state.sequence_id)
        {
            return index;
        }
        self.current_sequence
    }

    pub fn sequence_locked(&self, index: usize) -> bool {
        self.tab().running
            || self.tabs.iter().any(|t| {
                t.running
                    && t.sequence.as_ref().is_none_or(|state| {
                        self.sequences
                            .get(index)
                            .is_some_and(|s| state.sequence_id == s.id)
                    })
            })
    }
}
