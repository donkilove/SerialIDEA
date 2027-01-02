mod commands;
mod forms;
mod rules;
mod sequences;

pub use commands::commands;
pub(crate) use forms::form_menu;
pub use rules::{highlights, replies};
pub use sequences::sequences;

use crate::{
    Action, Editor, Model, Workbench,
    components::{icons::*, *},
    composer::{CHECKSUMS, ENDINGS},
    theme::*,
    workbench::shell::ListDrag,
};
use forms::form;
use rune::{Cursor, El, Phase, Tx, col};

const MATCH: [&str; 3] = ["文本", "HEX", "正则"];

fn mode_number(mode: &str) -> usize {
    Editor::MATCH_MODES
        .iter()
        .position(|m| *m == mode)
        .unwrap_or(MATCH.len())
}

fn match_label(mode: &str) -> &'static str {
    MATCH.get(mode_number(mode)).copied().unwrap_or("未知模式")
}
fn mode_name(mode: char) -> &'static str {
    match mode {
        'T' => "UTF-8",
        'H' => "HEX",
        'D' => "DEC",
        _ => "未知模式",
    }
}
fn wire_label(mode: char, checksum: char, ending: usize) -> String {
    let check = CHECKSUMS
        .iter()
        .find(|c| c.0 == checksum)
        .map_or("未知校验", |c| c.1);
    let end = ENDINGS.get(ending).copied().unwrap_or("未知结束符");
    format!("{} · {check} · {end}", mode_name(mode))
}

fn preview(value: &str, color: u32) -> El {
    let visible = value
        .chars()
        .take(120)
        .collect::<String>()
        .replace('\r', "␍")
        .replace('\n', "↵");
    code(visible, color).min_w(0.).help(value.to_owned())
}

fn active_form_for<'a>(m: &'a Model, owner: &str) -> Option<&'a Editor> {
    m.editor
        .as_ref()
        .filter(|e| e.is_form() && (e.owner == owner || e.owner.is_empty()))
}

pub(crate) fn editing(m: &Model, owner: &str) -> bool {
    active_form_for(m, owner).is_some()
}

fn query(m: &Model) -> String {
    m.editor
        .as_ref()
        .and_then(|e| e.filter.as_ref())
        .map_or_else(String::new, |f| f.text.trim().to_lowercase())
}

fn matches(needle: &str, values: &[&str]) -> bool {
    needle.is_empty() || values.iter().any(|v| v.to_lowercase().contains(needle))
}

fn toolbar(m: &Model, add: El, hint: &'static str) -> El {
    let filter = m.editor.as_ref().and_then(|e| e.filter.as_ref());
    let mut bar = col().key("library-toolbar").w_full().gap(5.).child(
        line().child(add).child(spacer()).child(
            tool("library-filter", "筛选", &SEARCH, filter.is_some()).on_press(
                |s: &mut Workbench, tx: &mut Tx| {
                    let editor = s.model.editor.get_or_insert_default();
                    if editor.filter.take().is_none() {
                        editor.filter = Some(Default::default());
                        tx.focus("library-query", false);
                    } else {
                        tx.blur();
                        s.model.close_library_form();
                    }
                },
            ),
        ),
    );
    if let Some(filter) = filter {
        bar = bar.child(field("library-query", filter, hint).w_full().on_edit(
            |s: &mut Workbench| s.model.editor.as_mut().unwrap().filter.as_mut().unwrap(),
        ));
    }
    bar
}

// Indices always refer to the full persisted list, even while filtering.
fn drag_handle(
    m: &Model,
    kind: &'static str,
    indices: &[usize],
    pos: usize,
    stride: f32,
    action: fn(usize, usize) -> Action,
) -> El {
    let i = indices[pos];
    let key = format!("drag-{kind}-{i}");
    if indices.len() <= 1 {
        return rune::el()
            .key(key)
            .size(22., 26.)
            .center()
            .child(glyph(&GRIP, 14., BORDER));
    }
    let dragging = m
        .shell
        .list_drag
        .is_some_and(|d| d.kind == kind && d.from == pos);
    let list = indices.to_vec();
    rune::el()
        .key(key)
        .role("button")
        .label("拖动排序")
        .help("按住上下拖动排序")
        .size(22., 26.)
        .radius(4.)
        .center()
        .cursor(if dragging {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        })
        .hover(c(HOVER))
        .child(glyph(&GRIP, 14., if dragging { ACCENT } else { MUTED }))
        .on_drag(move |s: &mut Workbench, d, tx| {
            let len = list.len();
            let target = (pos as isize + (d.dy / stride).round() as isize)
                .clamp(0, len.saturating_sub(1) as isize) as usize;
            match d.phase {
                Phase::Down => s.model.shell.list_drag = None,
                Phase::Move => {
                    if d.dy.abs() >= 6. {
                        s.model.shell.list_drag = Some(ListDrag {
                            kind,
                            from: pos,
                            to: target,
                        });
                    }
                }
                Phase::Up => {
                    s.model.shell.list_drag = None;
                    if !d.cancelled() && target != pos {
                        s.dispatch(action(list[pos], list[target]));
                        tx.instant();
                    }
                }
            }
        })
}

fn group_rename_bar(is_reply: bool, old: &str, edit: &rune::TextEdit) -> El {
    let old_submit = old.to_owned();
    let old_confirm = old.to_owned();
    let hint = if is_reply {
        "输入新规则集名称"
    } else {
        "输入新指令集名称"
    };
    line()
        .key("group-rename-bar")
        .gap(3.)
        .min_w(0.)
        .grow(1.)
        .child(
            field("group-rename-input", edit, hint)
                .h(26.)
                .min_w(0.)
                .grow(1.)
                .on_edit(|s: &mut Workbench| &mut s.model.group_rename.as_mut().unwrap().2)
                .on_submit(move |s: &mut Workbench, _: &mut Tx| {
                    let next = s
                        .model
                        .group_rename
                        .as_ref()
                        .map(|(_, _, e)| e.text.to_string())
                        .unwrap_or_default();
                    let action = if is_reply {
                        Action::RenameRuleGroup(old_submit.clone(), next)
                    } else {
                        Action::RenameCommandGroup(old_submit.clone(), next)
                    };
                    s.dispatch(action);
                }),
        )
        .child(
            tool("group-rename-ok", "确认重命名", &CHECK, true)
                .size(22., 24.)
                .on_press(move |s: &mut Workbench| {
                    let next = s
                        .model
                        .group_rename
                        .as_ref()
                        .map(|(_, _, e)| e.text.to_string())
                        .unwrap_or_default();
                    let action = if is_reply {
                        Action::RenameRuleGroup(old_confirm.clone(), next)
                    } else {
                        Action::RenameCommandGroup(old_confirm.clone(), next)
                    };
                    s.dispatch(action);
                }),
        )
        .child(
            tool("group-rename-cancel", "取消重命名", &CLOSE, false)
                .size(22., 24.)
                .on_press(|s: &mut Workbench| s.model.group_rename = None),
        )
}

fn with_drop_bar(m: &Model, kind: &'static str, pos: usize, item: El) -> El {
    let Some(drag) = m.shell.list_drag else {
        return item;
    };
    if drag.kind != kind || drag.to != pos || drag.from == pos {
        return item;
    }
    let bar = rune::el().w_full().h(2.).radius(1.).fill(c(BLUE));
    if drag.from > pos {
        col().w_full().gap(2.).child(bar).child(item)
    } else {
        col().w_full().gap(2.).child(item).child(bar)
    }
}
