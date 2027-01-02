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
    editor.owner = "sequence";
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
    e.owner = "sequence";
    e.step = true;
    m.open_library_form(e);
}

fn sequence_meta(seq: &CommandSequence) -> String {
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
    format!("{loops} · {policy}")
}

pub fn sequences(m: &Model) -> El {
    let t = m.tab();
    let idx = m.sequence_index();
    if !t.running
        && let Some(e) = active_form_for(m, "sequence")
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

    // Level 2 page: drilled into a sequence (or actively running one).
    if (m.sequence_detail || t.running)
        && let Some(seq) = m.sequences.get(idx)
    {
        let state = t.sequence.as_ref().filter(|r| r.sequence_id == seq.id);
        let locked = m.sequence_locked(idx);
        let mut back_bar = line().key("sequence-detail-header").gap(4.);
        if !t.running {
            back_bar = back_bar.child(
                tool("sequence-back", "返回序列列表", &LEFT_ARROW, false).on_press(
                    |s: &mut Workbench| {
                        s.model.sequence_detail = false;
                        s.model.editor = None;
                    },
                ),
            );
        }
        back_bar = back_bar.child(
            bold(&seq.name)
                .key("sequence-title")
                .min_w(0.)
                .grow(1.)
                .help(&seq.name),
        );
        if !locked {
            back_bar = back_bar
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
        }
        let mut config = line().key("sequence-config").gap(4.).child(
            small(
                format!("{} 步 · {}", seq.steps.len(), sequence_meta(seq)),
                SOFT,
            )
            .min_w(0.)
            .grow(1.),
        );
        if !locked {
            config = config.child(
                pill("new-step", "＋  添加步骤", true)
                    .on_press(|s: &mut Workbench| edit_step(&mut s.model, None)),
            );
        }
        let mut body = scroll_panel()
            .key("sequence-list")
            .gap(6.)
            .child(back_bar)
            .child(hline())
            .child(config);
        if locked && !t.running {
            body = body.child(
                line()
                    .key("sequence-lock")
                    .px(8.)
                    .py(5.)
                    .radius(5.)
                    .fill(c(YELLOW).alpha(0.10))
                    .child(
                        small("其他会话正在执行，编辑已锁定", YELLOW)
                            .min_w(0.)
                            .grow(1.),
                    ),
            );
        }
        if seq.steps.is_empty() {
            body = body.child(small("暂无步骤，点击上方「添加步骤」创建", MUTED));
        }
        body = steps(m, body, seq, state, locked, t.running);

        let mut footer = col().w_full().gap(5.).padding(10.).fill(c(HEADER));
        if let Some(result) = state {
            footer = footer.child(summary(result, t.running).key("sequence-summary"));
        }
        if t.running {
            // Never bury stop below the last step of a long sequence.
            footer = footer
                .child(primary("stop", "停止执行", &STOP, Action::StopSequence, true).w_full());
        } else {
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
        return col().grow(1.).min_h(0.).w_full().child(body).child(footer);
    }

    // Level 1 page: sequence overview cards.
    let mut body = scroll_panel().key("sequence-list").gap(6.).child(toolbar(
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
    }
    for (pos, &i) in indices.iter().enumerate() {
        let seq = &m.sequences[i];
        let locked = m.sequence_locked(i);
        let state = t.sequence.as_ref().filter(|r| r.sequence_id == seq.id);
        let can_run = t.connected() && t.file.is_none() && seq.steps.iter().any(|s| s.enabled);
        let mut title_row = line()
            .gap(4.)
            .child(small(&seq.name, TEXT).font(TITLE).min_w(0.).grow(1.));
        if let Some(res) = state {
            let color = if res.fail_count > 0 { RED } else { GREEN };
            title_row = title_row.child(code(
                format!("{}/{}", res.pass_count, res.pass_count + res.fail_count),
                color,
            ));
        }
        let open_btn = button(
            format!("sequence-{i}"),
            format!("进入序列 {}", seq.name),
            false,
        )
        .h(42.)
        .px(4.)
        .min_w(0.)
        .grow(1.)
        .help(format!("点击进入「{}」管理步骤与执行", seq.name))
        .child(
            col().min_w(0.).grow(1.).gap(2.).child(title_row).child(
                small(
                    format!("{} 步 · {}", seq.steps.len(), sequence_meta(seq)),
                    MUTED,
                )
                .min_w(0.)
                .w_full(),
            ),
        )
        .child(glyph(&RIGHT_ARROW, 13., MUTED))
        .on_press(move |s: &mut Workbench| s.dispatch(Action::SelectSequence(i)));
        let run_btn = if can_run {
            tool(&format!("quick-run-{i}"), "运行序列", &PLAY, true)
                .size(24., 26.)
                .on_press(move |s: &mut Workbench| {
                    if !s.model.tab().running {
                        s.dispatch(Action::Sequence(i));
                        if s.model.tab().running {
                            s.model.tab_mut().sequence = None;
                        }
                    }
                })
        } else {
            unavailable(
                tool(&format!("quick-run-{i}"), "运行序列", &PLAY, false).size(24., 26.),
                if !t.connected() {
                    "请先连接串口"
                } else if t.file.is_some() {
                    "文件发送期间无法运行"
                } else {
                    "请先启用至少一个步骤"
                },
            )
        };
        let mut card = line()
            .key(format!("sequence-row-{}", seq.id))
            .w_full()
            .px(7.)
            .py(4.)
            .gap(4.)
            .radius(6.)
            .fill(c(INPUT))
            .border(1., c(BORDER))
            .child(open_btn)
            .child(run_btn);
        if indices.len() > 1 && !locked {
            card = card.child(drag_handle(
                m,
                "sequence",
                &indices,
                pos,
                54.,
                Action::MoveSequence,
            ));
        }
        body = body.child(with_drop_bar(m, "sequence", pos, card));
    }
    body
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
        let header_ctrl = if locked {
            small(&title, if step.enabled { TEXT } else { MUTED })
                .min_w(0.)
                .grow(1.)
        } else {
            check(&format!("toggle-step-{i}"), &title, step.enabled)
                .min_w(0.)
                .grow(1.)
                .on_press(move |s: &mut Workbench| s.dispatch(Action::ToggleStep(i)))
        };
        let wire = wire_label(step.mode, step.checksum, step.ending);
        let mut header = line()
            .key(format!("step-{}", step.id))
            .gap(2.)
            .child(header_ctrl.help(&title));
        if !locked {
            header = header
                .child(drag_handle(m, "step", &indices, i, 86., Action::MoveStep))
                .child(
                    tool(&format!("edit-step-{i}"), "编辑步骤", &PEN, false)
                        .size(22., 24.)
                        .on_press(move |s: &mut Workbench| edit_step(&mut s.model, Some(i))),
                )
                .child(
                    tool_action(
                        &format!("delete-step-{i}"),
                        "删除步骤",
                        &CLEAR,
                        false,
                        Action::DeleteStep(i),
                    )
                    .size(22., 24.),
                );
        }
        let mut flow = line().gap(4.).child(code("TX", ACCENT)).child(
            preview(&step.payload, TEXT)
                .key(format!("payload-{}", step.id))
                .grow(1.),
        );
        if !step.expect_pattern.is_empty() {
            flow = flow
                .child(small("→", MUTED))
                .child(code(match_label(&step.expect_mode), YELLOW))
                .child(
                    preview(&step.expect_pattern, SOFT)
                        .key(format!("expect-{}", step.id))
                        .grow(1.),
                );
        }
        let meta = if step.expect_pattern.is_empty() {
            format!("{wire} · +{} ms", step.delay_ms)
        } else {
            format!(
                "{wire} · +{} ms · 超时 {} ms",
                step.delay_ms, step.timeout_ms
            )
        };
        let mut card = col()
            .key(format!("step-row-{}", step.id))
            .w_full()
            .padding(7.)
            .gap(4.)
            .radius(6.)
            .fill(c(INPUT))
            .border(1., c(if step.enabled { BORDER } else { INPUT }))
            .child(header);
        if let Some(out) = state.and_then(|r| r.step_statuses.get(&step.id)) {
            card = card
                .child(status_label(out, step.enabled, running).key(format!("status-{}", step.id)));
        }
        card = card.child(flow).child(
            small(&meta, MUTED)
                .key(format!("wire-{}", step.id))
                .w_full()
                .help(meta),
        );
        body = body.child(with_drop_bar(m, "step", i, card));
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
        "无限循环".into()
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
