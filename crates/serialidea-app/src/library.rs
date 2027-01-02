//! Prepare and validate a candidate library before replacing the live copy.
mod sequences;
mod validation;

use serialidea_core::{
    highlight,
    session::SessionManager,
    settings::{self, AutoReplyRule, CommandPreset, HighlightRule},
};
use serialidea_ui::{Action, Editor, Model};
use validation::*;

pub fn handle(manager: &SessionManager, m: &mut Model, action: Action) -> Result<(), String> {
    use Action::*;
    let saving = matches!(
        action,
        SaveCommand | SaveRule | SaveHighlight | SaveSequence | AddStep
    );
    let result = match action {
        UseCommand(i, false) => {
            m.use_command(i);
            Ok(())
        }
        SaveCommand | DeleteCommand(_) | MoveCommand(..) | MoveGroup(..) => commands(m, action),
        Rule(_) | SaveRule | DeleteRule(_) | MoveRule(..) => replies(manager, m, action),
        ToggleHighlight(_) | SaveHighlight | DeleteHighlight(_) | MoveHighlight(..)
        | ResetHighlights => highlights(m, action),
        SelectSequence(_) | SaveSequence | DeleteSequence(_) | MoveSequence(..) | AddStep
        | DeleteStep(_) | ToggleStep(_) | MoveStep(..) => sequences::change(m, action),
        _ => Err("未知操作".into()),
    };
    if saving {
        match &result {
            Ok(()) => m.close_library_form(),
            Err(err) => {
                if let Some(editor) = &mut m.editor {
                    editor.error = err.clone();
                }
            }
        }
    }
    result
}

fn commands(m: &mut Model, action: Action) -> Result<(), String> {
    let mut commands = m.commands.clone();
    let mut expand_group: Option<String> = None;
    match action {
        Action::DeleteCommand(i) => remove(&mut commands, i)?,
        Action::MoveCommand(i, j) => {
            if item(&commands, i)?.group != item(&commands, j)?.group {
                return Err("请在编辑指令时修改指令集".into());
            }
            move_item(&mut commands, i, j)?;
        }
        Action::MoveGroup(i, j) => {
            let a = item(&commands, i)?.group.clone();
            let b = item(&commands, j)?.group.clone();
            // Legacy libraries may interleave groups. Preserve the original
            // order inside each group while moving the dragged command set rank.
            let mut groups = Vec::new();
            for command in &commands {
                if !groups.contains(&command.group) {
                    groups.push(command.group.clone());
                }
            }
            let from = groups.iter().position(|g| g == &a).ok_or(STALE)?;
            let to = groups.iter().position(|g| g == &b).ok_or(STALE)?;
            if from != to {
                let moved = groups.remove(from);
                groups.insert(to, moved);
                commands.sort_by_cached_key(|c| groups.iter().position(|g| g == &c.group));
            }
        }
        Action::SaveCommand => {
            let e = editor(m, 3)?;
            let id = id_for(&commands, e.index, "cmd", |c| &c.id)?;
            let payload = e.value(2);
            let (mode, checksum, ending) = wire(e, &payload)?;
            let group = name(&e.value(1), settings::DEFAULT_COMMAND_GROUP)?;
            let shortcut_slot = e.shortcut_slot.filter(|s| (1..=8).contains(s));
            if let Some(slot) = shortcut_slot {
                for existing in &mut commands {
                    if existing.id != id && existing.shortcut_slot == Some(slot) {
                        existing.shortcut_slot = None;
                    }
                }
            }
            expand_group = Some(group.clone());
            let command = CommandPreset {
                id,
                name: name(&e.value(0), "")?,
                group,
                payload,
                mode,
                checksum,
                ending,
                shortcut_slot,
            };
            upsert(&mut commands, e.index, command);
        }
        _ => unreachable!(),
    }
    if !m.isolated {
        settings::save_commands(&commands).map_err(|e| format!("保存指令库失败：{e}"))?;
    }
    m.commands = commands;
    if let Some(editor) = &mut m.editor {
        editor.expanded_groups.retain(|g| {
            g == settings::DEFAULT_COMMAND_GROUP || m.commands.iter().any(|c| &c.group == g)
        });
        if let Some(group) = expand_group {
            editor.expanded_groups.insert(group);
        }
    }
    Ok(())
}

fn replies(manager: &SessionManager, m: &mut Model, action: Action) -> Result<(), String> {
    let mut rules = m.rules.clone();
    match action {
        Action::Rule(i) => {
            let r = rules.get_mut(i).ok_or(STALE)?;
            if !r.enabled {
                pattern(&r.match_mode, &r.match_pattern)?;
                validate_wire(
                    &r.reply_payload,
                    (r.reply_mode, r.reply_checksum, r.reply_ending),
                )?;
            }
            r.enabled = !r.enabled;
        }
        Action::DeleteRule(i) => remove(&mut rules, i)?,
        Action::MoveRule(i, j) => move_item(&mut rules, i, j)?,
        Action::SaveRule => {
            let e = editor(m, 4)?;
            let id = id_for(&rules, e.index, "ar", |r| &r.id)?;
            let match_mode = match_mode(e)?;
            let match_pattern = content(e, 1);
            pattern(match_mode, &match_pattern)?;
            let reply_payload = content(e, 2);
            let (reply_mode, reply_checksum, reply_ending) =
                wire(e, &reply_payload).map_err(|err| format!("回复内容无效：{err}"))?;
            let label = ["文本", "HEX", "正则"][e.mode];
            let fallback = format!(
                "{label}: {}",
                match_pattern
                    .chars()
                    .take(14)
                    .collect::<String>()
                    .replace(['\r', '\n'], " ")
            );
            let rule = AutoReplyRule {
                id,
                name: name(&e.value(0), &fallback)?,
                enabled: e.option,
                match_mode: match_mode.into(),
                match_pattern,
                reply_payload,
                reply_mode,
                reply_checksum,
                reply_ending,
                delay_ms: number(e, 3, "回复延迟", 0, 10_000)?,
            };
            upsert(&mut rules, e.index, rule);
        }
        _ => unreachable!(),
    }
    if !m.isolated {
        settings::save_auto_replies(&rules).map_err(|e| format!("保存自动应答失败：{e}"))?;
    }
    manager.set_auto_reply_rules(rules.clone())?;
    for tab in &mut m.tabs {
        tab.hits.retain(|id, _| rules.iter().any(|r| &r.id == id));
    }
    m.rules = rules;
    Ok(())
}

fn highlights(m: &mut Model, action: Action) -> Result<(), String> {
    let mut rules = m.tab().highlights.rules.to_vec();
    match action {
        Action::ToggleHighlight(i) => {
            let r = rules.get_mut(i).ok_or(STALE)?;
            if !r.enabled {
                highlight::validate_highlight_pattern(&r.pattern, r.is_regex)?;
            }
            r.enabled = !r.enabled;
        }
        Action::DeleteHighlight(i) => remove(&mut rules, i)?,
        Action::MoveHighlight(i, j) => move_item(&mut rules, i, j)?,
        Action::ResetHighlights => rules = settings::default_highlights(),
        Action::SaveHighlight => {
            let e = editor(m, 1)?;
            let id = id_for(&rules, e.index, "hl", |r| &r.id)?;
            let pattern = e.value(0);
            highlight::validate_highlight_pattern(&pattern, e.option)?;
            let rule = HighlightRule {
                id,
                pattern,
                is_regex: e.option,
                color: (*Editor::COLORS.get(e.mode).ok_or("请选择高亮颜色")?).into(),
                enabled: e.index.is_none_or(|i| rules[i].enabled),
            };
            upsert(&mut rules, e.index, rule);
        }
        _ => unreachable!(),
    }
    if !m.isolated {
        settings::save_highlights(&rules).map_err(|e| format!("保存高亮规则失败：{e}"))?;
    }
    if matches!(action, Action::ResetHighlights) {
        m.set_highlighting(true);
        m.editor = None;
    }
    m.set_highlight_rules(rules);
    Ok(())
}

#[cfg(test)]
mod tests;
