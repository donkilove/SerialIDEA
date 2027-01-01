mod commands;
mod forms;
mod rules;
mod sequences;

pub use commands::commands;
pub use rules::{highlights, replies};
pub use sequences::sequences;

use crate::{
    Action, Editor, Model, Workbench,
    components::{icons::*, *},
    composer::{CHECKSUMS, ENDINGS},
    theme::*,
};
use forms::form;
use rune::{El, Tx, col};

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

fn active_form(m: &Model) -> Option<&Editor> {
    m.editor.as_ref().filter(|e| e.is_form())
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
fn order(kind: &str, indices: &[usize], pos: usize, action: fn(usize, usize) -> Action) -> El {
    let i = indices[pos];
    let mut controls = rune::row().gap(1.);
    for (key, arrow, label, target) in [
        ("up", "↑", "上移", pos.checked_sub(1)),
        ("down", "↓", "下移", Some(pos + 1)),
    ] {
        let control = if let Some(&j) = target.and_then(|p| indices.get(p)) {
            act(&format!("{key}-{kind}-{i}"), arrow, false, action(i, j))
                .label(label)
                .help(label)
                .px(0.)
                .size(24., 26.)
        } else {
            rune::el()
                .size(24., 26.)
                .center()
                .child(small(arrow, BORDER))
        };
        controls = controls.child(control);
    }
    controls
}
