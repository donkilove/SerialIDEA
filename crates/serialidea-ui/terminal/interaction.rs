use super::{
    clipboard,
    state::{DragStart, Selection, Tab},
};
use crate::Workbench;
use rune::{Drag, Key, KeyEvent, Phase, ScrollPos, ScrollSource, Tx};

pub(super) const ROW_HEIGHT: f32 = 26.;

fn pause(t: &mut Tab, tx: &mut Tx) {
    if t.following() {
        t.interaction.paused = true;
        t.scroll_pending = false;
        tx.release_stick_bottom(format!("log-{}", t.id));
    }
}

pub(super) fn toggle_follow(s: &mut Workbench, tx: &mut Tx) {
    let t = s.model.tab_mut();
    t.cfg.follow = !t.following();
    t.interaction.paused = false;
    t.scroll_pending = false;
    if t.cfg.follow {
        tx.scroll_to_bottom_instant(format!("log-{}", t.id));
    }
}

pub(super) fn scrolled(s: &mut Workbench, pos: ScrollPos, tx: &mut Tx) {
    let t = s.model.tab_mut();
    // Layout changes, thaw and explicit reveals are not user scrolls.
    if t.cfg.follow && matches!(pos.source, ScrollSource::Direct | ScrollSource::Momentum) {
        let away = pos.max[1] - pos.offset[1] > 2.;
        if t.interaction.paused != away && (away || t.interaction.drag.is_none()) {
            t.interaction.paused = away;
            t.scroll_pending = false;
            return;
        }
    }
    tx.live_only();
}

pub(super) fn navigate(s: &mut Workbench, previous: bool, bookmarks: bool, tx: &mut Tx) {
    let t = s.model.tab_mut();
    t.sync_filter(false);
    let Some(id) = t.neighbor(previous, bookmarks) else {
        s.model.note = if bookmarks {
            "当前筛选范围内没有书签"
        } else {
            "没有匹配的数据"
        }
        .into();
        return;
    };
    pause(t, tx);
    t.select(id);
    t.interaction.expanded = None;
    tx.scroll_center_in_instant(format!("log-{}", t.id), format!("packet-{id}"));
}

pub(super) fn expand(t: &mut Tab, id: u64, tx: &mut Tx) {
    if t.index_of(id).is_some() {
        t.select(id);
        t.interaction.expanded = Some(id);
        tx.focus("frame-reader", false);
        tx.scroll_to_instant("frame-reader", 0., 0.);
    }
}

pub(super) fn collapse(s: &mut Workbench, tx: &mut Tx) {
    let t = s.model.tab_mut();
    let Some(id) = t.interaction.expanded.take() else {
        return;
    };
    tx.focus("packets", false);
    if t.following() && t.frozen.is_none() {
        tx.scroll_to_bottom_instant(format!("log-{}", t.id));
    } else {
        tx.scroll_center_in_instant(format!("log-{}", t.id), format!("packet-{id}"));
    }
}

// Capture on the stable virtual column. Individual rows can unmount as soon
// as a drag scrolls. Rune refreshes local y for a stationary pointer too.
pub(super) fn drag(s: &mut Workbench, d: &mut Drag, tx: &mut Tx) {
    let t = s.model.tab_mut();
    if d.phase == Phase::Up && d.cancelled() {
        if let Some(start) = t.interaction.drag.take() {
            t.cancel_drag(start.previous);
        }
        return;
    }
    let rows = t.visible();
    let index = ((d.y / ROW_HEIGHT) as usize).min(rows.len().saturating_sub(1));
    let Some(id) = rows.get(index).map(|p| p.id) else {
        return;
    };
    if d.phase == Phase::Down {
        let previous = t.selection();
        t.interaction.drag = Some(DragStart { id, previous });
        let anchor = previous
            .filter(|_| d.press_mods().shift)
            .map_or(id, |sel| sel.anchor);
        t.interaction.selection = Some(Selection { anchor, head: id });
        tx.focus("packets", false);
        return;
    }
    let Some(start) = t.interaction.drag else {
        return;
    };
    let Some(mut sel) = t.interaction.selection else {
        t.interaction.drag = None;
        return;
    };
    sel.head = id;
    t.interaction.selection = Some(sel);
    if sel.anchor != id {
        pause(t, tx);
    }
    if d.phase == Phase::Up {
        t.interaction.drag = None;
        // Keep an already open inspector on the selection head. Otherwise
        // an unrelated old click can reappear after this range expires.
        t.selected = t.visible().get(index).cloned();
        if id == start.id && d.dx.abs() < 4. && d.dy.abs() < 4. && !d.press_mods().shift {
            if d.clicks == 2 {
                expand(t, id, tx);
            } else {
                s.model.layout.right_panel = Some("inspector".into());
            }
        }
    }
}

// Scoped to terminal descendants so the sender, palette and editors retain
// their native key handling, including text selection and IME composition.
pub(super) fn key(s: &mut Workbench, e: &KeyEvent, tx: &mut Tx) -> bool {
    let t = s.model.tab_mut();
    if t.interaction.expanded.is_some() {
        if e.key == Key::Escape {
            collapse(s, tx);
            return true;
        }
        return false;
    }
    if e.key == Key::Function(2) {
        navigate(s, e.mods.shift, true, tx);
    } else if (t.search_open && e.key == Key::Function(3))
        || (e.key == Key::Enter && tx.focused() == Some("filter"))
    {
        navigate(s, e.mods.shift, false, tx);
    } else if tx.focused() != Some("packets") {
        return false;
    } else if e.is_command('c') {
        let rows = t.selected_rows();
        if rows.is_empty() {
            return false;
        }
        clipboard::copy_text(tx, t.format_rows(&rows), rows.len());
    } else if e.is_command('a') {
        if let (Some(first), Some(last)) = (t.visible().front(), t.visible().back()) {
            let selected = last.clone();
            t.interaction.selection = Some(Selection {
                anchor: first.id,
                head: last.id,
            });
            t.selected = Some(selected);
        }
    } else if e.is_command('b') {
        if let Some(sel) = t.selection() {
            t.toggle_bookmark(sel.head);
        }
    } else if e.key == Key::Enter {
        if let Some(sel) = t.selection() {
            expand(t, sel.head, tx);
        }
    } else {
        return false;
    }
    true
}
