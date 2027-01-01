use super::*;
use rune::{ScrollSpec, TextEdit};
use shell::PANELS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Connect,
    New,
    Panel(usize),
    Preset(usize),
    Clear,
    Export(bool),
    Direction(Option<bool>),
    Search,
    Save,
    Theme,
    Maximize,
    Close,
    Cycle(bool),
}

pub(super) struct Entry {
    key: String,
    name: String,
    group: String,
    detail: String,
    icon: &'static Icon,
    command: Command,
}

// Rank whole names and contiguous text ahead of subsequences. Iterate Unicode
// scalars, not byte offsets. Whitespace lets a query span multiple fields.
fn score(term: &str, value: &str) -> Option<usize> {
    if value == term {
        return Some(0);
    }
    if value.starts_with(term) {
        return Some(1);
    }
    if value.contains(term) {
        return Some(2);
    }
    let mut letters = value.chars();
    let mut skipped = 0usize;
    for ch in term.chars() {
        skipped += letters.position(|candidate| candidate == ch)?;
    }
    Some(10 + skipped.min(100))
}

fn rank(query: &str, name: &str, group: &str, detail: &str, preset: bool) -> Option<usize> {
    if query.is_empty() {
        return Some(0);
    }
    let name = name.to_lowercase();
    let group = group.to_lowercase();
    let detail = detail.to_lowercase();
    query.split_whitespace().try_fold(0, |total, term| {
        // In particular, "AT" should not fuzzy-match every Alt shortcut.
        let extra = if preset {
            score(term, &detail)
        } else {
            detail.contains(term).then_some(usize::from(detail != term))
        };
        let best = [
            score(term, &name),
            score(term, &group).map(|n| n + 4),
            extra.map(|n| n + 1),
        ]
        .into_iter()
        .flatten()
        .min()?;
        Some(total + best)
    })
}

fn matches(m: &Model) -> Vec<Entry> {
    use Command::*;
    let query = m
        .palette
        .as_ref()
        .map(|v| v.text.trim().to_lowercase())
        .unwrap_or_default();
    let mut entries = Vec::new();
    let mut add =
        |id: &str, name: &str, group: &str, detail: &str, icon: &'static Icon, command| {
            if let Some(score) = rank(&query, name, group, detail, matches!(command, Preset(_))) {
                entries.push((
                    score,
                    Entry {
                        key: format!("result-{id}"),
                        name: name.into(),
                        group: group.into(),
                        detail: detail.chars().take(96).collect(),
                        icon,
                        command,
                    },
                ));
            }
        };
    add(
        "0",
        &format!("{}当前串口", shell::connect_title(m)),
        "操作",
        "F5",
        if m.tab().status == Status::Closed {
            &PLAY
        } else {
            &STOP
        },
        Connect,
    );
    add("1", "新建会话", "操作", "Ctrl+T", &PLUS, New);
    for (i, panel) in PANELS.iter().enumerate() {
        let name = match panel.pane {
            Pane::Plot => "实时波形示波器",
            Pane::Right => "帧检查器 · 字节检查",
            _ => panel.name,
        };
        add(
            &(i + 2).to_string(),
            name,
            "面板",
            &format!("Alt+{}", i + 1),
            panel.icon,
            Panel(i),
        );
    }
    add("clear", "清空当前会话终端记录", "操作", "", &CLEAR, Clear);
    add(
        "export-txt",
        "导出完整 TX/RX 记录",
        "操作",
        "TXT",
        &DOWNLOAD,
        Export(false),
    );
    add(
        "export-bin",
        "导出 RX 原始二进制",
        "操作",
        "BIN",
        &DOWNLOAD,
        Export(true),
    );
    add(
        "all",
        "终端显示全部方向",
        "视图",
        "TX + RX",
        &CMD,
        Direction(None),
    );
    add(
        "rx",
        "终端只看接收（仅 RX）",
        "视图",
        "RX",
        &LEFT_ARROW,
        Direction(Some(false)),
    );
    add(
        "tx",
        "终端只看发送（仅 TX）",
        "视图",
        "TX",
        &RIGHT_ARROW,
        Direction(Some(true)),
    );
    add("filter", "筛选终端日志", "视图", "Ctrl+F", &SEARCH, Search);
    add(
        "theme",
        "切换深色 / 浅色主题",
        "外观",
        "",
        if m.shell.light { &MOON } else { &SUN },
        Theme,
    );
    add(
        "maximize",
        if shell::maximized(m).is_some() {
            "还原工作台布局"
        } else {
            "最大化终端"
        },
        "视图",
        "F11",
        &EXPAND,
        Maximize,
    );
    add("save", "保存参数与布局", "操作", "Ctrl+S", &SAVE, Save);
    add(
        "next",
        "下一个会话",
        "会话",
        "Ctrl+Tab",
        &RIGHT_ARROW,
        Cycle(false),
    );
    add(
        "prev",
        "上一个会话",
        "会话",
        "Ctrl+Shift+Tab",
        &LEFT_ARROW,
        Cycle(true),
    );
    add("close", "关闭当前会话", "会话", "Ctrl+W", &CLOSE, Close);
    for (i, preset) in m.commands.iter().enumerate() {
        add(
            &(10 + i).to_string(),
            &preset.name,
            &format!("指令 · {}", preset.group),
            &preset.payload,
            &CMD,
            Preset(i),
        );
    }
    entries.sort_by_key(|(score, _)| *score);
    entries.into_iter().map(|(_, entry)| entry).collect()
}

fn refresh(s: &mut Workbench, tx: &mut Tx) {
    let m = &mut s.model;
    m.shell.results = matches(m);
    m.shell.cursor = 0;
    tx.scroll_to_instant("palette-list", 0., 0.);
}

pub(super) fn toggle(s: &mut Workbench, tx: &mut Tx) {
    if s.model.palette.is_some() {
        close(s, tx);
    } else {
        s.model.shell.popup = None;
        s.model.palette = Some(TextEdit::default());
        refresh(s, tx);
        tx.focus("palette-input", false);
    }
}

fn close(s: &mut Workbench, tx: &mut Tx) {
    s.model.palette = None;
    s.model.shell.results.clear();
    s.model.shell.cursor = 0;
    tx.instant();
}

fn pick(s: &mut Workbench, i: usize, tx: &mut Tx) {
    let Some(entry) = s.model.shell.results.get(i) else {
        return;
    };
    let command = entry.command;
    if command == Command::Connect && !shell::connectable(&s.model) {
        return;
    }
    close(s, tx);
    match command {
        Command::Connect => s.dispatch(Action::Connect),
        Command::New => s.dispatch(Action::New),
        Command::Panel(i) => PANELS[i].toggle(s),
        Command::Preset(index) => {
            let direct = s.model.tab().connected();
            s.model.shell.maximized = None;
            s.dispatch(Action::UseCommand(index, direct));
            if !direct {
                tx.focus("payload", false);
            }
        }
        Command::Clear => s.dispatch(Action::Clear),
        Command::Export(binary) => crate::panels::export(tx, s, binary),
        Command::Direction(direction) => {
            s.model.shell.maximized = None;
            let t = s.model.tab_mut();
            t.direction = direction;
            t.sync_filter(true);
        }
        Command::Search => show_search(s, tx),
        Command::Theme => shell::change_theme(s, tx),
        Command::Save => shell::save(s),
        Command::Maximize => toggle_maximize(&mut s.model),
        Command::Close => s.dispatch(Action::Close(s.model.active)),
        Command::Cycle(reverse) => shell::cycle(s, reverse),
    }
}

pub(super) fn input_key(s: &mut Workbench, e: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(edit) = &s.model.palette else {
        return false;
    };
    if edit.is_composing() || e.mods.alt {
        return false;
    }
    if e.is_command('k') || e.key == Key::Escape {
        close(s, tx);
        return true;
    }
    let state = &mut s.model.shell;
    let last = state.results.len().saturating_sub(1);
    match e.key {
        Key::Up => state.cursor = state.cursor.saturating_sub(1),
        Key::Down => state.cursor = (state.cursor + 1).min(last),
        Key::Enter => {
            let cursor = state.cursor;
            pick(s, cursor, tx);
            return true;
        }
        _ => return false,
    }
    if let Some(item) = state.results.get(state.cursor) {
        tx.scroll_into_view_in("palette-list", item.key.clone());
    }
    true
}

fn result(s: &Workbench, i: usize) -> El {
    let m = &s.model;
    let Some(item) = m.shell.results.get(i) else {
        return el();
    };
    let active = i == m.shell.cursor;
    let preset = matches!(item.command, Command::Preset(_));
    let disabled = item.command == Command::Connect && !shell::connectable(m);
    let mut row = button(&item.key, &item.name, active)
        .role("option")
        .focusable(false)
        .h(36.)
        .w_full()
        .gap(10.)
        .child(glyph(
            item.icon,
            16.,
            if disabled {
                MUTED
            } else if preset {
                GREEN
            } else {
                ACCENT
            },
        ))
        .child(
            label(&item.name, if disabled { MUTED } else { TEXT })
                .min_w(0.)
                .shrink(),
        )
        .child(small(&item.group, if active { SOFT } else { MUTED }).max_w(116.))
        .child(spacer())
        .child(code(&item.detail, if active { TEXT } else { SOFT }).max_w(175.));
    if disabled {
        row = unavailable(row, "请先选择串口");
    } else {
        row = row
            .on_pointer_move(move |s: &mut Workbench, _| s.model.shell.cursor = i)
            .on_press(move |s: &mut Workbench, tx: &mut Tx| pick(s, i, tx));
    }
    col().w_full().h(38.).child(row)
}

pub(super) fn view(m: &Model, w: f32, h: f32) -> El {
    let state = &m.shell;
    let current = state.results.get(state.cursor);
    let mut field = field(
        "palette-input",
        m.palette.as_ref().unwrap(),
        "搜索操作、快捷键、分组或指令内容",
    )
    .label("搜索命令")
    .min_w(0.)
    .grow(1.)
    .h(38.)
    .autofocus()
    .on_edit_opt(|s: &mut Workbench| s.model.palette.as_mut())
    .on_input_change(refresh)
    .on_key_preview(input_key)
    .on_submit(|s: &mut Workbench, tx| pick(s, s.model.shell.cursor, tx));
    if let Some(item) = current {
        field = field.active_descendant(&item.key);
    }
    let mut list = col()
        .key("palette-list")
        .role("listbox")
        .label("搜索结果")
        .w_full()
        .min_h(0.)
        .grow(1.)
        .scroll(ScrollSpec::default());
    if state.results.is_empty() {
        list = list.child(
            col()
                .w_full()
                .h(146.)
                .center()
                .gap(10.)
                .child(glyph(&SEARCH, 24., MUTED))
                .child(bold("没有匹配命令"))
                .child(small("试试端口、快捷键或指令分组", MUTED)),
        );
    } else {
        list = list.child(col().w_full().virtual_rows(
            state.results.len(),
            38.,
            |s: &Workbench, i| {
                s.model
                    .shell
                    .results
                    .get(i)
                    .map(|entry| entry.key.clone())
                    .unwrap_or_default()
                    .into()
            },
            result,
        ));
    }
    let action = match current.map(|item| item.command) {
        Some(Command::Preset(_)) if m.tab().connected() => "Enter 立即发送",
        Some(Command::Preset(_)) => "Enter 载入发送器",
        Some(Command::Connect) if !shell::connectable(m) => "请先选择串口",
        Some(_) => "Enter 执行",
        None => "Esc 关闭",
    };
    let width = 580_f32.min((w - 36.).max(0.));
    // Keep the field stationary while tightening the list around short results.
    let maximum = 456_f32.min((h - 52.).max(0.));
    let rows = if state.results.is_empty() {
        146.
    } else {
        state.results.len() as f32 * 38.
    };
    let height = maximum.min(114. + rows);
    let panel = popover("command-palette", "快捷命令")
        .size(width, height)
        .absolute((w - width) / 2., ((h - maximum) * 0.34).max(0.))
        .modal_tx(true, close)
        .padding(12.)
        .gap(9.)
        .child(
            line()
                .gap(10.)
                .child(glyph(&SEARCH, 18., ACCENT))
                .child(field)
                .child(
                    pill("palette-escape", "Esc", false)
                        .focusable(false)
                        .on_press(close),
                ),
        )
        .child(list)
        .child(hline())
        .child(
            line()
                .h(22.)
                .gap(14.)
                .child(code(
                    format!(
                        "{} / {}",
                        if current.is_some() {
                            state.cursor + 1
                        } else {
                            0
                        },
                        state.results.len()
                    ),
                    MUTED,
                ))
                .child(spacer())
                .child(small("↑ ↓ 选择", MUTED))
                .child(small(action, ACCENT)),
        );
    col()
        .size(w, h)
        .absolute(0., 0.)
        .fill(c(0x050a13).alpha(if state.light { 0.30 } else { 0.55 }))
        .child(panel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_search_matches_unicode_groups_payloads_and_shortcuts() {
        assert!(score("口参", "串口与参数").is_some());
        assert!(score("数口", "串口与参数").is_none());
        assert!(rank("modbus rtu", "读取", "指令 · Modbus RTU", "01 03", true).is_some());
        assert!(rank("读取 0103", "读取", "指令", "01 03", true).is_some());
        assert!(rank("at", "面板", "视图", "Alt+2", false).is_none());
        assert!(rank("alt+2", "面板", "视图", "Alt+2", false).is_some());
        assert!(score("at", "at").unwrap() < score("at", "abtest").unwrap());
    }
}
