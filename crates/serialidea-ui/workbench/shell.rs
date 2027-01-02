//! Window-only state. The application owns the persisted WorkbenchLayout.
use super::{Action, Model, Status, Workbench};
use rune::{ColorScheme, Key, KeyEvent, PointerPress, Tx};

#[derive(Default)]
pub struct Shell {
    pub light: bool,
    pub(super) recovery: Option<super::recovery::Suspension>,
    reconnect: Option<ReconnectNotice>,
    pub(crate) popup: Option<Popup>,
    pub(super) cursor: usize,
    pub(super) results: Vec<super::palette::Entry>,
    pub(super) drag: Option<TabDrag>,
    pub(crate) list_drag: Option<ListDrag>,
    pub(crate) last_slot_rclick: Option<(usize, std::time::Instant)>,
    pub(super) maximized: Option<Pane>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ListDrag {
    pub kind: &'static str,
    pub from: usize,
    pub to: usize,
}

struct ReconnectNotice {
    session: String,
    generation: u64,
    text: String,
    until: Option<f64>,
}

impl Shell {
    pub fn dismiss_popup(&mut self) {
        self.popup = None;
    }

    /// A passive, temporary notice. A background tab may reconnect while
    /// the user is composing a command or reading a different session.
    pub fn reconnected(&mut self, session: &str, generation: u64, port: &str) {
        self.reconnect = Some(ReconnectNotice {
            session: session.into(),
            generation,
            text: format!("{port} 已自动重连"),
            until: None,
        });
    }

    pub(super) fn reconnect_text(&self) -> Option<&str> {
        self.reconnect.as_ref().map(|notice| notice.text.as_str())
    }

    pub(super) fn poll_notice(m: &mut Model, tx: &mut Tx) -> bool {
        let Some(notice) = &mut m.shell.reconnect else {
            return false;
        };
        let now = tx.clock();
        if notice.until.is_some_and(|due| due <= now)
            || !m.tabs.iter().any(|t| {
                t.id == notice.session && t.generation == notice.generation && t.connected()
            })
        {
            m.shell.reconnect = None;
            return true;
        }
        if notice.until.is_none() {
            let due = now + 2.5;
            notice.until = Some(due);
            tx.wake_at(due);
            return true;
        }
        false
    }
}

#[derive(Clone)]
pub(crate) enum Popup {
    Ports,
    Layout,
    Tab { id: String, at: PointerPress },
    Exports(crate::composer::files::FileSession),
    Notice,
    Ending,
    Checksum,
    Interval,
    Timeout,
    PortPicker,
    PortParam(&'static str),
    PlotProtocol,
    PlotWindow,
    FormGroup,
    FormWireMode,
    FormWireEnding,
    FormWireCheck,
    FormShortcut,
    FormChoice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TabDrag {
    pub from: usize,
    pub to: usize,
}

impl TabDrag {
    pub fn at(from: usize, len: usize, dx: f32, stride: f32) -> Self {
        let to = from.saturating_add_signed((dx / stride).round() as isize);
        Self {
            from,
            to: to.min(len.saturating_sub(1)),
        }
    }

    pub fn commit(self, m: &mut Model) {
        let Self { from, to } = self;
        if from == to || from >= m.tabs.len() || to >= m.tabs.len() {
            return;
        }
        // Driver queues, automation, scroll state and editors belong to the
        // session id. Reordering must never dispatch Close or Switch.
        let active = m.tab().id.clone();
        let tab = m.tabs.remove(from);
        m.tabs.insert(to, tab);
        m.active = m.tabs.iter().position(|t| t.id == active).unwrap();
        m.reveal_tab = true;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pane {
    Terminal,
    Left,
    Right,
    Plot,
    Composer,
}

impl Pane {
    pub fn open(self, m: &Model) -> bool {
        match self {
            Self::Terminal => true,
            Self::Left => m.layout.left_panel.is_some(),
            Self::Right => m.layout.right_panel.is_some(),
            Self::Plot => m.layout.plotter_open,
            Self::Composer => m.layout.composer_open,
        }
    }

    pub fn maximize(self, m: &mut Model) {
        m.shell.popup = None;
        m.shell.maximized = (m.shell.maximized != Some(self) && self.open(m)).then_some(self);
        m.reveal_tab = true;
        if m.tab().cfg.follow {
            m.tab_mut().scroll_pending = true;
        }
    }
}

pub(super) fn maximized(m: &Model) -> Option<Pane> {
    m.shell.maximized.filter(|pane| pane.open(m))
}

pub(super) fn change_theme(s: &mut Workbench, tx: &mut Tx) {
    let light = &mut s.model.shell.light;
    *light = !*light;
    tx.set_color_scheme(if *light {
        ColorScheme::Light
    } else {
        ColorScheme::Dark
    });
    tx.instant();
}

pub(super) fn save(s: &mut Workbench) {
    s.dispatch(Action::Save);
    if s.model.note.is_empty() {
        s.model.note = if s.model.isolated {
            "模拟环境仅在本次运行中保存"
        } else {
            "已保存参数与布局"
        }
        .into();
    }
}

pub(super) fn connect_title(m: &Model) -> &'static str {
    match m.tab().status {
        Status::Closed => "连接",
        Status::Open => "断开",
        Status::Opening => "取消连接",
        Status::Waiting => "取消重连",
    }
}

pub(super) fn connectable(m: &Model) -> bool {
    m.tab().status != Status::Closed || !m.tab().cfg.port.is_empty()
}

/// The order here defines Alt+1 through Alt+8 and the original result-2..9 keys.
#[derive(Clone, Copy)]
pub(super) struct Panel {
    pub key: &'static str,
    pub name: &'static str,
    pub pane: Pane,
    pub icon: &'static rune::Icon,
}

use crate::components::icons::{CMD, COMPOSE, FILE, FRAME, PEN, PORT, REPLY, STEPS, WAVE};
pub(super) const PANELS: [Panel; 9] = [
    Panel {
        key: "ports",
        name: "串口与参数",
        pane: Pane::Left,
        icon: &PORT,
    },
    Panel {
        key: "commands",
        name: "指令库",
        pane: Pane::Left,
        icon: &CMD,
    },
    Panel {
        key: "transfer",
        name: "文件与抓包",
        pane: Pane::Left,
        icon: &FILE,
    },
    Panel {
        key: "toggle-compose",
        name: "发送器",
        pane: Pane::Composer,
        icon: &COMPOSE,
    },
    Panel {
        key: "inspector",
        name: "帧检查器",
        pane: Pane::Right,
        icon: &FRAME,
    },
    Panel {
        key: "scope",
        name: "实时波形",
        pane: Pane::Plot,
        icon: &WAVE,
    },
    Panel {
        key: "autoreply",
        name: "自动应答",
        pane: Pane::Left,
        icon: &REPLY,
    },
    Panel {
        key: "sequence",
        name: "指令序列",
        pane: Pane::Left,
        icon: &STEPS,
    },
    Panel {
        key: "highlights",
        name: "终端高亮",
        pane: Pane::Right,
        icon: &PEN,
    },
];

impl Panel {
    pub fn active(self, m: &Model) -> bool {
        match self.pane {
            Pane::Left => m.layout.left_panel.as_deref() == Some(self.key),
            Pane::Right => m.layout.right_panel.as_deref() == Some(self.key),
            _ => self.pane.open(m),
        }
    }

    pub fn toggle(self, s: &mut Workbench) {
        let m = &mut s.model;
        let hidden = maximized(m).is_some_and(|pane| pane != self.pane);
        m.shell.maximized = None;
        m.shell.popup = None;
        m.reveal_tab = true;
        if hidden && self.active(m) {
            return;
        }
        match self.pane {
            Pane::Left | Pane::Right => m.toggle_panel(self.key),
            Pane::Plot => s.dispatch(Action::SetPlot(!s.model.layout.plotter_open)),
            Pane::Composer => m.layout.composer_open = !m.layout.composer_open,
            Pane::Terminal => unreachable!("the terminal has no toggle"),
        }
    }
}

pub(super) fn cycle(s: &mut Workbench, reverse: bool) {
    let n = s.model.tabs.len();
    let offset = if reverse { n - 1 } else { 1 };
    s.dispatch(Action::Switch((s.model.active + offset) % n));
}

// Windows layouts can report Ctrl+Shift+1 as either Command('1') or
// Command('!'). Never interpret an AltGr character as a send shortcut.
pub(super) fn slot_key(e: &KeyEvent) -> Option<usize> {
    if e.mods.alt {
        return None;
    }
    let ch = match &e.key {
        Key::Command(ch) => *ch,
        Key::Text(text) if (e.mods.ctrl || e.mods.cmd) && text.len() == 1 => {
            text.as_bytes()[0] as char
        }
        _ => return None,
    };
    "12345678".find(ch).or_else(|| {
        if e.mods.shift {
            "!@#$%^&*".find(ch)
        } else {
            None
        }
    })
}

pub(super) fn panel_key(e: &KeyEvent) -> Option<Panel> {
    if !e.mods.alt || e.mods.ctrl || e.mods.cmd || e.mods.shift || e.mods.logo {
        return None;
    }
    let Key::Text(text) = &e.key else { return None };
    let [digit @ b'1'..=b'9'] = text.as_bytes() else {
        return None;
    };
    Some(PANELS[usize::from(*digit - b'1')])
}

/// All lengths are logical points. Clamping a restored layout to a smaller
/// window changes only this frame's geometry, never the saved preference.
pub(super) const RAIL: f32 = 44.;
pub(super) const SPLIT: f32 = 6.;
pub(super) const TITLE_HEIGHT: f32 = 44.;
pub(super) const STATUS_HEIGHT: f32 = 29.;
pub(super) const TABS_HEIGHT: f32 = 38.;

#[derive(Debug)]
pub(super) struct Geometry {
    pub left: f32,
    pub panel_height: f32,
    pub right: f32,
    pub width: f32,
    pub terminal: f32,
    pub plot: f32,
    pub composer: f32,
}

impl Geometry {
    pub fn fit(m: &Model, w: f32, h: f32) -> Self {
        let l = &m.layout;
        let visible = |pane: Pane| pane.open(m) && maximized(m).is_none_or(|p| p == pane);
        let full = maximized(m);
        let side = matches!(full, Some(Pane::Left | Pane::Right));
        let body = (w - 2. * RAIL).max(0.);
        let height = (h - TITLE_HEIGHT - STATUS_HEIGHT - TABS_HEIGHT).max(0.);
        if side {
            return Self {
                left: if visible(Pane::Left) { body } else { 0. },
                panel_height: height,
                right: if visible(Pane::Right) { body } else { 0. },
                width: body,
                terminal: 0.,
                plot: 0.,
                composer: 0.,
            };
        }
        let left = visible(Pane::Left);
        let right = visible(Pane::Right);
        let splits = SPLIT * (u8::from(left) + u8::from(right)) as f32;
        let budget = (body - splits - 380.).max(0.);
        let lw = if left {
            (l.left_width as f32)
                .clamp(220., 440.)
                .min((budget - if right { 230. } else { 0. }).max(0.))
        } else {
            0.
        };
        let rw = if right {
            (l.right_width as f32).clamp(230., 460.).min(budget - lw)
        } else {
            0.
        };
        let plot = visible(Pane::Plot);
        let composer = visible(Pane::Composer);
        let splits_y = if full.is_none() {
            SPLIT * (u8::from(plot) + u8::from(composer)) as f32
        } else {
            0.
        };
        let free = (height - splits_y - 174.).max(0.);
        let ch = if full == Some(Pane::Composer) {
            height
        } else if composer {
            (l.composer_height as f32)
                .clamp(if m.advanced { 162. } else { 125. }, 360.)
                .min((free - if plot { 150. } else { 0. }).max(0.))
        } else {
            0.
        };
        let ph = if full == Some(Pane::Plot) {
            height
        } else if plot {
            (l.plotter_height as f32).clamp(150., 480.).min(free - ch)
        } else {
            0.
        };
        Self {
            left: lw,
            panel_height: height + TABS_HEIGHT,
            right: rw,
            width: body - lw - rw - splits,
            terminal: height - ch - ph - splits_y,
            composer: ch,
            plot: ph,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    #[test]
    fn shifted_numbers_support_both_windows_key_encodings_without_altgr() {
        let ctrl = Mods {
            ctrl: true,
            cmd: true,
            ..Mods::NONE
        };
        let shift = Mods {
            shift: true,
            ..ctrl
        };
        let altgr = Mods { alt: true, ..ctrl };
        let alt = Mods {
            alt: true,
            ..Mods::NONE
        };
        for (i, symbol) in "!@#$%^&*".chars().enumerate() {
            let number = char::from(b'1' + i as u8);
            let event = |key, mods| KeyEvent { key, mods };
            for key in [Key::Command(number), Key::Command(symbol)] {
                assert_eq!(slot_key(&event(key, shift)), Some(i));
            }
            assert_eq!(slot_key(&event(Key::Command(symbol), ctrl)), None);
            for key in [
                Key::Text(number.to_string()),
                Key::Text(symbol.to_string()),
                Key::Command(number),
                Key::Command(symbol),
            ] {
                for mods in [
                    altgr,
                    Mods {
                        shift: true,
                        ..altgr
                    },
                ] {
                    let e = event(key.clone(), mods);
                    assert_eq!(slot_key(&e), None);
                    assert!(panel_key(&e).is_none());
                }
            }
            let e = event(Key::Text(number.to_string()), alt);
            assert_eq!(panel_key(&e).unwrap().key, PANELS[i].key);
            assert_eq!(slot_key(&e), None);
        }
    }

    #[test]
    fn drag_threshold_and_endpoints_are_bounded() {
        for (offset, dest) in [
            (-900., 0),
            (-70., 0),
            (-63., 1),
            (63., 1),
            (70., 2),
            (900., 3),
        ] {
            assert_eq!(TabDrag::at(1, 4, offset, 129.).to, dest);
        }
    }
}
