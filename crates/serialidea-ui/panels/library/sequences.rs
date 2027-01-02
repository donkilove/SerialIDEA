use super::*;
use serialidea_core::{
    automation::{SequenceRunState, StepRunResult, StepRunStatus},
    settings::CommandSequence,
};

fn edit_sequence(m: &mut Model, index: Option<usize>) {
    if m.sequence_locked(index.unwrap_or(m.sequences.len())) {
        return;
    }
    let mut editor = if let Some(i) = index {
        let Some(seq) = m.sequences.get(i) else {
            return;
        };
        let mut editor = Editor::new(index, &[&seq.name, &seq.loops.to_string()]);
        editor.option = seq.stop_on_fail;
        editor
    } else {
        Editor::new(None, &["", "1"])
    };
    if index.is_none() {
        editor.option = true;
    }
    m.open_library_form(editor);
}

fn edit_step(m: &mut Model, index: Option<usize>) {
    if m.sequence_locked(m.current_sequence) {
        return;
    }
    let mut e = if let Some(i) = index {
        let Some(step) = m
            .sequences
            .get(m.current_sequence)
            .and_then(|s| s.steps.get(i))
        else {
            return;
        };
        let mut e = Editor::new(
            index,
            &[
                &step.name,
                &step.payload,
                &step.expect_pattern,
                &step.delay_ms.to_string(),
                &step.timeout_ms.to_string(),
            ],
        );
        e.mode = mode_number(&step.expect_mode);
        e.wire = Some((step.mode, step.checksum, step.ending));
        e.option = step.enabled;
        e
    } else {
        let mut e = Editor::new(None, &["", "", "", "150", "1000"]);
        e.wire = Some(('T', 'N', 1));
        e.option = true;
        e
    };
    e.step = true;
    m.open_library_form(e);
}

pub fn sequences(m: &Model) -> El {
    let t = m.tab();
    let idx = m.sequence_index();
    if !t.running
        && let Some(e) = active_form(m)
    {
        return if e.step {
            form(
                m,
                e,
                &[
                    "步骤名称（可空）",
                    "发送内容",
                    "期望响应（留空只发送）",
                    "步后延迟（0–3600000 ms）",
                    "应答超时（50–3600000 ms）",
                ],
                &MATCH,
                "启用步骤",
                Action::AddStep,
            )
        } else {
            form(
                m,
                e,
                &[
                    "序列名称（留空自动命名）",
                    "循环次数（0 为无限，最多 9999）",
                ],
                &[],
                "失败时停止",
                Action::SaveSequence,
            )
        };
    }

    let mut body = scroll_panel().key("sequence-list").gap(6.);
    let mut selection_visible = true;
    if !t.running {
        body = body.child(toolbar(
            m,
            pill("new-sequence", "＋  新建序列", true)
                .on_press(|s: &mut Workbench| edit_sequence(&mut s.model, None)),
            "序列、步骤、内容或期望",
        ));
        let search = query(m);
        let indices: Vec<_> = m
            .sequences
            .iter()
            .enumerate()
            .filter_map(|(i, seq)| {
                (matches(&search, &[&seq.name])
                    || seq.steps.iter().any(|step| {
                        matches(&search, &[&step.name, &step.payload, &step.expect_pattern])
                    }))
                .then_some(i)
            })
            .collect();
        if indices.is_empty() {
            body = body.child(
                small(
                    if m.sequences.is_empty() {
                        "暂无序列，请先新建"
                    } else {
                        "没有匹配的序列"
                    },
                    MUTED,
                )
                .key("sequence-empty"),
            );
        } else if !indices.contains(&idx) {
            body = body.child(small("请先选择匹配的序列", MUTED).key("sequence-prompt"));
        }
        selection_visible = indices.contains(&idx);
        for (pos, &i) in indices.iter().enumerate() {
            let seq = &m.sequences[i];
            let mut row = line()
                .key(format!("sequence-row-{}", seq.id))
                .gap(3.)
                .child(
                    button(format!("sequence-{i}"), &seq.name, i == idx)
                        .px(5.)
                        .min_w(0.)
                        .grow(1.)
                        .help(&seq.name)
                        .child(small(&seq.name, TEXT).grow(1.).min_w(0.))
                        .child(code(format!("{} 步", seq.steps.len()), MUTED))
                        .on_press(move |s: &mut Workbench| s.dispatch(Action::SelectSequence(i))),
                );
            if indices.len() > 1 && !m.sequence_locked(i) {
                row = row.child(drag_handle(
                    m,
                    "sequence",
                    &indices,
                    pos,
                    34.,
                    Action::MoveSequence,
                ));
            }
            body = body.child(with_drop_bar(m, "sequence", pos, row));
        }
    }
    let sequence = m.sequences.get(idx).filter(|_| selection_visible);
    let mut footer = col().w_full().gap(5.).padding(10.).fill(c(HEADER));
    if let Some(seq) = sequence {
        let state = t.sequence.as_ref().filter(|r| r.sequence_id == seq.id);
        let locked = m.sequence_locked(idx);
        let loops = if seq.loops == 0 {
            "无限循环".into()
        } else {
            format!("循环 {} 次", seq.loops)
        };
        let policy = if seq.stop_on_fail {
            "失败即停"
        } else {
            "失败继续"
        };
        let mut config = line().key("sequence-config").gap(2.).child(
            small(format!("{loops} · {policy}"), SOFT)
                .min_w(0.)
                .grow(1.),
        );
        if !locked {
            config = config
                .child(
                    tool("edit-seq", "编辑序列", &PEN, false)
                        .on_press(move |s: &mut Workbench| edit_sequence(&mut s.model, Some(idx))),
                )
                .child(tool_action(
                    "del-seq",
                    "删除序列",
                    &CLEAR,
                    false,
                    Action::DeleteSequence(idx),
                ));
        } else if !t.running {
            body = body.child(small("其他会话正在执行，编辑已锁定", YELLOW).key("sequence-lock"));
        }
        if t.running || !query(m).is_empty() {
            body = body.child(
                bold(&seq.name)
                    .key("sequence-title")
                    .w_full()
                    .help(&seq.name),
            );
        }
        body = body.child(config);
        if !locked {
            body = body.child(
                pill("new-step", "＋  添加步骤", false)
                    .on_press(|s: &mut Workbench| edit_step(&mut s.model, None)),
            );
        }
        body = steps(m, body, seq, state, locked, t.running);
        if let Some(result) = state {
            footer = footer.child(summary(result, t.running).key("sequence-summary"));
        }
        if !t.running {
            let enabled = seq.steps.iter().any(|st| st.enabled);
            let reason = if !t.connected() {
                Some("请先连接串口")
            } else if t.file.is_some() {
                Some("文件发送期间无法运行序列")
            } else if !enabled {
                Some("请添加并启用至少一个步骤")
            } else {
                None
            };
            let mut run = primary(
                "run",
                "运行序列",
                &PLAY,
                Action::Sequence(idx),
                reason.is_none(),
            );
            if let Some(reason) = reason {
                footer = footer.child(small(reason, MUTED).key("sequence-unavailable"));
            } else {
                run = run.on_press(move |s: &mut Workbench| {
                    if !s.model.tab().running {
                        s.dispatch(Action::Sequence(idx));
                        if s.model.tab().running {
                            s.model.tab_mut().sequence = None;
                        }
                    }
                });
            }
            footer = footer.child(run.w_full());
        }
    }
    if t.running {
        // Never bury stop below the last step of a long sequence.
        footer =
            footer.child(primary("stop", "停止执行", &STOP, Action::StopSequence, true).w_full());
    }
    let mut panel = col().grow(1.).min_h(0.).w_full().child(body);
    if t.running || sequence.is_some() {
        panel = panel.child(footer);
    }
    panel
}

fn steps(
    m: &Model,
    mut body: El,
    seq: &CommandSequence,
    state: Option<&SequenceRunState>,
    locked: bool,
    running: bool,
) -> El {
    let indices: Vec<_> = (0..seq.steps.len()).collect();
    for (i, step) in seq.steps.iter().enumerate() {
        let title = format!("{}. {}", i + 1, step.name);
        let header = if locked {
            small(&title, if step.enabled { TEXT } else { MUTED })
        } else {
            check(&format!("toggle-step-{i}"), &title, step.enabled)
                .on_press(move |s: &mut Workbench| s.dispatch(Action::ToggleStep(i)))
        };
        let wire = wire_label(step.mode, step.checksum, step.ending);
        let mut card = col()
            .key(format!("step-row-{}", step.id))
            .w_full()
            .gap(3.)
            .child(
                line()
                    .key(format!("step-{}", step.id))
                    .child(header.w_full().help(title)),
            );
        if let Some(out) = state.and_then(|r| r.step_statuses.get(&step.id)) {
            card = card
                .child(status_label(out, step.enabled, running).key(format!("status-{}", step.id)));
        }
        card = card
            .child(
                small(&wire, MUTED)
                    .key(format!("wire-{}", step.id))
                    .w_full()
                    .help(wire),
            )
            .child(
                preview(&step.payload, ACCENT)
                    .key(format!("payload-{}", step.id))
                    .w_full(),
            );
        if !step.expect_pattern.is_empty() {
            let label = format!(
                "期望 {} · {} ms",
                match_label(&step.expect_mode),
                step.timeout_ms
            );
            card = card
                .child(
                    small(label, MUTED)
                        .key(format!("expect-label-{}", step.id))
                        .w_full(),
                )
                .child(
                    preview(&step.expect_pattern, SOFT)
                        .key(format!("expect-{}", step.id))
                        .w_full(),
                );
        }
        let mut controls = line()
            .key(format!("step-controls-{}", step.id))
            .gap(1.)
            .child(
                code(format!("+{} ms", step.delay_ms), MUTED)
                    .min_w(0.)
                    .grow(1.),
            );
        if !locked {
            controls = controls
                .child(drag_handle(m, "step", &indices, i, 96., Action::MoveStep))
                .child(
                    tool(&format!("edit-step-{i}"), "编辑步骤", &PEN, false)
                        .on_press(move |s: &mut Workbench| edit_step(&mut s.model, Some(i))),
                )
                .child(tool_action(
                    &format!("delete-step-{i}"),
                    "删除步骤",
                    &CLEAR,
                    false,
                    Action::DeleteStep(i),
                ));
        }
        card = card.child(controls);
        body = body
            .child(hline().key(format!("divider-{}", step.id)))
            .child(with_drop_bar(m, "step", i, card));
    }
    body
}

fn status_label(out: &StepRunResult, enabled: bool, running: bool) -> El {
    let (text, color) = match out.status {
        StepRunStatus::Idle if !enabled => ("未启用", MUTED),
        StepRunStatus::Idle if out.detail.is_some() => ("已停止", YELLOW),
        StepRunStatus::Idle => ("未执行", MUTED),
        StepRunStatus::Running if !running => ("已中断", YELLOW),
        StepRunStatus::Running => ("执行中", ACCENT),
        StepRunStatus::Pass => ("通过", GREEN),
        StepRunStatus::Fail => ("失败", RED),
    };
    let detail = out
        .detail
        .as_deref()
        .filter(|v| *v != text)
        .unwrap_or_default();
    let label = format!("{text}  {detail}");
    small(&label, color).help(label).w_full()
}

fn summary(result: &SequenceRunState, running: bool) -> El {
    let loops = if result.total_loops == 0 {
        "∞".into()
    } else {
        result.total_loops.to_string()
    };
    let interrupted = !running && result.summary.starts_with("执行中");
    let summary = if interrupted {
        "连接中断，序列已停止"
    } else {
        &result.summary
    };
    col()
        .w_full()
        .gap(3.)
        .child(
            line()
                .child(
                    code(
                        format!("PASS {}   FAIL {}", result.pass_count, result.fail_count),
                        if result.fail_count > 0 { RED } else { GREEN },
                    )
                    .key("sequence-stats")
                    .min_w(0.)
                    .grow(1.),
                )
                .child(
                    code(format!("{}/{loops}", result.current_loop), SOFT).key("sequence-loops"),
                ),
        )
        .child(
            small(summary, if interrupted { YELLOW } else { SOFT })
                .key("sequence-result")
                .w_full()
                .help(summary),
        )
}
