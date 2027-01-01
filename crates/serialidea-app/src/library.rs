//! Validate edits before replacing a live rule or touching the persisted library.
use serialidea_core::{
    codec, highlight,
    rx_stream::validate_match_pattern,
    session::SessionManager,
    settings::{self, AutoReplyRule, CommandPreset, CommandSequence, HighlightRule, SequenceStep},
};
use serialidea_ui::{Action, Editor, Model};

fn next_id<'a>(kind: &str, ids: impl Iterator<Item = &'a String>) -> String {
    let taken = ids.collect::<std::collections::HashSet<_>>();
    (1..)
        .map(|i| format!("rune-{kind}-{i}"))
        .find(|id| !taken.contains(id))
        .unwrap()
}
fn required(e: &Editor, i: usize) -> Result<String, String> {
    let v = e.value(i);
    if v.trim().is_empty() {
        return Err("请填写完整内容".into());
    }
    Ok(v.trim().into())
}
fn number(e: &Editor, i: usize, min: u64, max: u64) -> Result<u64, String> {
    e.value(i)
        .trim()
        .parse()
        .ok()
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| format!("请输入 {min} 至 {max} 范围内的整数"))
}
fn upsert<T>(list: &mut Vec<T>, index: Option<usize>, item: T) {
    if let Some(i) = index {
        list[i] = item;
    } else {
        list.push(item);
    }
}
fn wire(e: &Editor, index: usize) -> Result<(char, char, usize), String> {
    let (mode, checksum, ending) = e.wire.ok_or("请选择发送模式")?;
    codec::encode(&e.value(index), mode, checksum, ending)?;
    Ok((mode, checksum, ending))
}

pub fn handle(manager: &SessionManager, m: &mut Model, action: Action) -> Result<(), String> {
    use Action::*;
    let editor = || {
        m.editor
            .as_ref()
            .ok_or_else(|| "请先打开编辑器".to_string())
    };
    let modes = ["text", "hex", "regex"];
    match action {
        SaveCommand | DeleteCommand(_) => {
            let mut commands = m.commands.clone();
            if let DeleteCommand(i) = action {
                commands.remove(i);
            } else {
                let e = editor()?;
                let (mode, checksum, ending) = wire(e, 2)?;
                let id = e
                    .index
                    .map(|i| commands[i].id.clone())
                    .unwrap_or_else(|| next_id("cmd", commands.iter().map(|c| &c.id)));
                upsert(
                    &mut commands,
                    e.index,
                    CommandPreset {
                        id,
                        name: required(e, 0)?,
                        group: required(e, 1)?,
                        payload: e.value(2),
                        mode,
                        checksum,
                        ending,
                    },
                );
            }
            if !m.isolated {
                settings::save_commands(&commands).map_err(|e| e.to_string())?;
            }
            m.commands = commands;
        }
        Rule(_) | SaveRule | DeleteRule(_) => {
            let mut rules = m.rules.clone();
            match action {
                Rule(i) => rules[i].enabled = !rules[i].enabled,
                DeleteRule(i) => {
                    rules.remove(i);
                }
                _ => {
                    let e = editor()?;
                    let (reply_mode, reply_checksum, reply_ending) = wire(e, 2)?;
                    let match_mode = modes[e.mode];
                    validate_match_pattern(match_mode, &e.value(1))?;
                    let id = e
                        .index
                        .map(|i| rules[i].id.clone())
                        .unwrap_or_else(|| next_id("ar", rules.iter().map(|r| &r.id)));
                    upsert(
                        &mut rules,
                        e.index,
                        AutoReplyRule {
                            id,
                            name: required(e, 0)?,
                            enabled: e.option,
                            match_mode: match_mode.into(),
                            match_pattern: e.value(1),
                            reply_payload: e.value(2),
                            reply_mode,
                            reply_checksum,
                            reply_ending,
                            delay_ms: number(e, 3, 0, 10000)?,
                        },
                    );
                }
            }
            if !m.isolated {
                settings::save_auto_replies(&rules).map_err(|e| e.to_string())?;
            }
            manager.set_auto_reply_rules(rules.clone())?;
            m.rules = rules;
        }
        ToggleHighlight(_) | SaveHighlight | DeleteHighlight(_) => {
            let mut rules = m.highlights.clone();
            match action {
                ToggleHighlight(i) => rules[i].enabled = !rules[i].enabled,
                DeleteHighlight(i) => {
                    rules.remove(i);
                }
                _ => {
                    let e = editor()?;
                    let pattern = e.value(0);
                    highlight::validate_highlight_pattern(&pattern, e.option)?;
                    let id = next_id("hl", rules.iter().map(|r| &r.id));
                    let color = ["red", "amber", "green", "blue", "purple"][e.mode].into();
                    rules.push(HighlightRule {
                        id,
                        pattern,
                        is_regex: e.option,
                        color,
                        enabled: true,
                    });
                }
            }
            if !m.isolated {
                settings::save_highlights(&rules).map_err(|e| e.to_string())?;
            }
            m.compiled = highlight::compile_highlight_rules(&rules);
            m.highlight_revision = m.highlight_revision.wrapping_add(1);
            m.highlights = rules;
        }
        SaveSequence | DeleteSequence(_) | AddStep | DeleteStep(_) => {
            let mut seq = m.sequences.clone();
            let mut selected = m.current_sequence;
            match action {
                DeleteSequence(i) => {
                    seq.remove(i);
                    selected = i.min(seq.len().saturating_sub(1));
                }
                SaveSequence => {
                    let e = editor()?;
                    let mut sequence = if let Some(i) = e.index {
                        seq[i].clone()
                    } else {
                        selected = seq.len();
                        CommandSequence {
                            id: next_id("seq", seq.iter().map(|s| &s.id)),
                            name: String::new(),
                            steps: vec![],
                            loops: 1,
                            stop_on_fail: false,
                        }
                    };
                    sequence.name = required(e, 0)?;
                    sequence.loops = number(e, 1, 0, 9999)? as u32;
                    sequence.stop_on_fail = e.option;
                    upsert(&mut seq, e.index, sequence);
                }
                DeleteStep(i) => {
                    seq[selected].steps.remove(i);
                }
                _ => {
                    let e = editor()?;
                    let (mode, checksum, ending) = wire(e, 1)?;
                    let steps = &mut seq[selected].steps;
                    let id = e
                        .index
                        .map(|i| steps[i].id.clone())
                        .unwrap_or_else(|| next_id("step", steps.iter().map(|s| &s.id)));
                    let expect_mode = modes[e.mode];
                    let expect_pattern = e.value(2);
                    if !expect_pattern.is_empty() {
                        validate_match_pattern(expect_mode, &expect_pattern)?;
                    }
                    upsert(
                        steps,
                        e.index,
                        SequenceStep {
                            id,
                            name: required(e, 0)?,
                            enabled: e.option,
                            mode,
                            checksum,
                            ending,
                            payload: e.value(1),
                            expect_mode: expect_mode.into(),
                            expect_pattern,
                            delay_ms: number(e, 3, 0, 3_600_000)?,
                            timeout_ms: number(e, 4, 50, 3_600_000)?,
                        },
                    );
                }
            }
            if !m.isolated {
                settings::save_sequences(&seq).map_err(|e| e.to_string())?;
            }
            m.sequences = seq;
            m.current_sequence = selected;
        }
        _ => return Err("未知操作".into()),
    }
    m.editor = None;
    Ok(())
}
