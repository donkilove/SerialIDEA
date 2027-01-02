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
        SaveCommand
        | DeleteCommand(_)
        | MoveCommand(..)
        | MoveGroup(..)
        | RenameCommandGroup(..) => commands(m, action),
        Rule(_) | SaveRule | DeleteRule(_) | MoveRule(..) | ToggleRuleGroup(_)
        | MoveRuleGroup(..) | RenameRuleGroup(..) => replies(manager, m, action),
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
    let mut renamed_group: Option<(String, String)> = None;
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
        Action::RenameCommandGroup(old, new) => {
            if old == settings::DEFAULT_COMMAND_GROUP {
                return Err("默认指令集不可重命名".into());
            }
            let target = name(&new, "")?;
            if target == old {
                m.group_rename = None;
                return Ok(());
            }
            let mut found = false;
            for command in &mut commands {
                if command.group == old {
                    command.group = target.clone();
                    found = true;
                }
            }
            if !found {
                return Err(STALE.into());
            }
            renamed_group = Some((old, target));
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
    if let Some((old, target)) = renamed_group {
        m.group_rename = None;
        if let Some(editor) = &mut m.editor
            && editor.expanded_groups.remove(&old)
        {
            editor.expanded_groups.insert(target);
        }
    }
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
    let mut open_group: Option<String> = None;
    let mut renamed_group: Option<(String, String)> = None;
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
        Action::ToggleRuleGroup(group) => {
            let any_in_group = rules.iter().any(|r| r.group == group);
            if !any_in_group {
                return Ok(());
            }
            let currently_enabled = rules
                .iter()
                .find(|r| r.group == group)
                .is_none_or(|r| r.group_enabled);
            let next_enabled = !currently_enabled;
            for r in &mut rules {
                if r.group == group {
                    r.group_enabled = next_enabled;
                }
            }
        }
        Action::DeleteRule(i) => remove(&mut rules, i)?,
        Action::MoveRule(i, j) => {
            if item(&rules, i)?.group != item(&rules, j)?.group {
                return Err("请在编辑规则时修改规则集".into());
            }
            move_item(&mut rules, i, j)?;
        }
        Action::MoveRuleGroup(i, j) => {
            let a = item(&rules, i)?.group.clone();
            let b = item(&rules, j)?.group.clone();
            let mut groups = Vec::new();
            for rule in &rules {
                if !groups.contains(&rule.group) {
                    groups.push(rule.group.clone());
                }
            }
            let from = groups.iter().position(|g| g == &a).ok_or(STALE)?;
            let to = groups.iter().position(|g| g == &b).ok_or(STALE)?;
            if from != to {
                let moved = groups.remove(from);
                groups.insert(to, moved);
                rules.sort_by_cached_key(|r| groups.iter().position(|g| g == &r.group));
            }
        }
        Action::RenameRuleGroup(old, new) => {
            if old == settings::DEFAULT_RULE_GROUP {
                return Err("默认规则集不可重命名".into());
            }
            let target = name(&new, "")?;
            if target == old {
                m.group_rename = None;
                return Ok(());
            }
            let target_enabled = rules
                .iter()
                .find(|r| r.group == target)
                .map(|r| r.group_enabled);
            let mut found = false;
            for rule in &mut rules {
                if rule.group == old {
                    rule.group = target.clone();
                    if let Some(enabled) = target_enabled {
                        rule.group_enabled = enabled;
                    }
                    found = true;
                }
            }
            if !found {
                return Err(STALE.into());
            }
            renamed_group = Some((old, target));
        }
        Action::SaveRule => {
            let e = editor(m, 5)?;
            let id = id_for(&rules, e.index, "ar", |r| &r.id)?;
            let group = name(&e.value(1), settings::DEFAULT_RULE_GROUP)?;
            let group_enabled = rules
                .iter()
                .find(|r| r.group == group)
                .is_none_or(|r| r.group_enabled);
            let match_mode = match_mode(e)?;
            let match_pattern = content(e, 2);
            pattern(match_mode, &match_pattern)?;
            let reply_payload = content(e, 3);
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
            open_group = Some(group.clone());
            let rule = AutoReplyRule {
                id,
                group,
                group_enabled,
                name: name(&e.value(0), &fallback)?,
                enabled: e.option,
                match_mode: match_mode.into(),
                match_pattern,
                reply_payload,
                reply_mode,
                reply_checksum,
                reply_ending,
                delay_ms: number(e, 4, "回复延迟", 0, 10_000)?,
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
    if let Some((old, target)) = renamed_group {
        m.group_rename = None;
        if m.reply_group.as_deref() == Some(old.as_str()) {
            m.reply_group = Some(target);
        }
    }
    if let Some(group) = open_group {
        m.reply_group = Some(group);
    } else if let Some(current) = &m.reply_group
        && current != settings::DEFAULT_RULE_GROUP
        && !m.rules.iter().any(|r| &r.group == current)
    {
        // Deleted the last rule of a custom rule set: return to overview cleanly.
        m.reply_group = None;
    }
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
