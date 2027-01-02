use super::validation::*;
use serialidea_core::settings::{self, CommandSequence, SequenceStep};
use serialidea_ui::{Action, Editor, Model};

const MAX_STEPS: usize = 256;
const LOCKED: &str = "序列正在执行，请先停止再修改";

pub(super) fn change(m: &mut Model, action: Action) -> Result<(), String> {
    use Action::*;
    if let SelectSequence(index) = action {
        item(&m.sequences, index)?;
        if m.tab().running || m.tabs.iter().any(|t| t.running && t.sequence.is_none()) {
            return Err("执行期间不能切换序列".into());
        }
        m.current_sequence = index;
        m.sequence_detail = true;
        m.close_library_form();
        return Ok(());
    }
    let mut selected = m.current_sequence;
    let target = match action {
        SaveSequence => editor(m, 2)?.index.unwrap_or(m.sequences.len()),
        DeleteSequence(i) | MoveSequence(i, _) => i,
        _ => selected,
    };
    if m.sequence_locked(target) {
        return Err(LOCKED.into());
    }
    let mut sequences = m.sequences.clone();
    let mut invalidate = sequences.get(target).map(|s| s.id.clone());
    match action {
        DeleteSequence(i) => {
            remove(&mut sequences, i)?;
            selected = if i == selected {
                0
            } else if i < selected {
                selected - 1
            } else {
                selected
            };
        }
        MoveSequence(i, j) => {
            if m.sequence_locked(j) {
                return Err(LOCKED.into());
            }
            move_item(&mut sequences, i, j)?;
            if selected == i {
                selected = j;
            } else if i < selected && selected <= j {
                selected -= 1;
            } else if j <= selected && selected < i {
                selected += 1;
            }
            invalidate = None;
        }
        SaveSequence => {
            let e = editor(m, 2)?;
            let id = id_for(&sequences, e.index, "seq", |s| &s.id)?;
            let steps = e
                .index
                .map(|i| std::mem::take(&mut sequences[i].steps))
                .unwrap_or_default();
            let sequence = CommandSequence {
                id,
                name: name(&e.value(0), &format!("测试序列 {}", target + 1))?,
                loops: number(e, 1, "循环次数", 0, 9999)? as u32,
                stop_on_fail: e.option,
                steps,
            };
            upsert(&mut sequences, e.index, sequence);
            selected = target;
        }
        _ => {
            let steps = &mut sequences
                .get_mut(selected)
                .ok_or("请先新建或选择序列")?
                .steps;
            match action {
                DeleteStep(i) => remove(steps, i)?,
                MoveStep(i, j) => move_item(steps, i, j)?,
                ToggleStep(i) => {
                    let step = steps.get_mut(i).ok_or(STALE)?;
                    if !step.enabled {
                        validate_wire(&step.payload, (step.mode, step.checksum, step.ending))?;
                        validate_expect(&step.expect_mode, &step.expect_pattern)?;
                    }
                    step.enabled = !step.enabled;
                }
                AddStep => save_step(steps, editor(m, 5)?)?,
                _ => unreachable!(),
            }
        }
    }
    if !m.isolated {
        settings::save_sequences(&sequences).map_err(|e| format!("保存序列失败：{e}"))?;
    }
    // A previous verdict must not be shown against a modified test plan.
    if let Some(id) = invalidate {
        for tab in &mut m.tabs {
            if !tab.running && tab.sequence.as_ref().is_some_and(|r| r.sequence_id == id) {
                tab.sequence = None;
            }
        }
    }
    m.sequences = sequences;
    m.current_sequence = selected;
    match action {
        SaveSequence => m.sequence_detail = true,
        DeleteSequence(_) => m.sequence_detail = false,
        _ => {}
    }
    Ok(())
}

fn validate_expect(mode: &str, input: &str) -> Result<(), String> {
    if !Editor::MATCH_MODES.contains(&mode) {
        return Err("请重新选择期望匹配方式".into());
    }
    if !input.is_empty() {
        pattern(mode, input).map_err(|err| format!("期望应答无效：{err}"))?;
    }
    Ok(())
}

fn save_step(steps: &mut Vec<SequenceStep>, e: &Editor) -> Result<(), String> {
    if e.index.is_none() && steps.len() >= MAX_STEPS {
        return Err(format!("每个序列最多 {MAX_STEPS} 步"));
    }
    let id = id_for(steps, e.index, "step", |s| &s.id)?;
    let payload = content(e, 1);
    let (mode, checksum, ending) = wire(e, &payload)?;
    let expect_mode = match_mode(e)?;
    let mut expect_pattern = content(e, 2);
    if expect_pattern.trim().is_empty() {
        expect_pattern.clear();
    }
    validate_expect(expect_mode, &expect_pattern)?;
    let step = SequenceStep {
        id,
        name: name(
            &e.value(0),
            &format!("步骤 {}", e.index.unwrap_or(steps.len()) + 1),
        )?,
        enabled: e.option,
        mode,
        checksum,
        ending,
        payload,
        expect_mode: expect_mode.into(),
        expect_pattern,
        delay_ms: number(e, 3, "步骤延迟", 0, 3_600_000)?,
        timeout_ms: number(e, 4, "应答超时", 50, 3_600_000)?,
    };
    upsert(steps, e.index, step);
    Ok(())
}
