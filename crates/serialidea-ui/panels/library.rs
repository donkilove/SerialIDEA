use crate::{
    Action, Editor, Model, Workbench,
    components::{icons::*, *},
    composer::{CHECKSUMS, ENDINGS},
    theme::*,
};
use rune::El;

fn form(ed: &Editor, labels: &[&str], choices: &[&str], option: &str, save: Action) -> El {
    let mut form = scroll_panel().key("form");
    for (i, name) in labels.iter().enumerate() {
        form = form.child(small(*name, MUTED)).child(
            field(format!("field-{i}"), &ed.fields[i], name)
                .w_full()
                .on_edit(move |s: &mut Workbench| &mut s.model.editor.as_mut().unwrap().fields[i]),
        );
    }
    if !choices.is_empty() {
        let n = choices.len();
        form = form.child(pill("edit-mode", choices[ed.mode], true).w_full().on_press(
            move |s: &mut Workbench| {
                let e = s.model.editor.as_mut().unwrap();
                e.mode = (e.mode + 1) % n;
            },
        ));
    }
    if let Some((mode, checksum, ending)) = ed.wire {
        let index = CHECKSUMS
            .iter()
            .position(|v| v.0 == checksum)
            .unwrap_or_default();
        let mode_name = match mode {
            'D' => "DEC",
            'H' => "HEX",
            _ => "文本",
        };
        form = form
            .child(
                line()
                    .gap(2.)
                    .child(
                        pill("wire-mode", mode_name, true).on_press(|s: &mut Workbench| {
                            let w = s.model.editor.as_mut().unwrap().wire.as_mut().unwrap();
                            w.0 = match w.0 {
                                'T' => 'H',
                                'H' => 'D',
                                _ => 'T',
                            };
                        }),
                    )
                    .child(
                        pill(
                            "wire-ending",
                            ENDINGS.get(ending).copied().unwrap_or("选择结束符"),
                            false,
                        )
                        .on_press(|s: &mut Workbench| {
                            let w = s.model.editor.as_mut().unwrap().wire.as_mut().unwrap();
                            w.2 = w.2.wrapping_add(1) % ENDINGS.len();
                        }),
                    ),
            )
            .child(pill("wire-check", CHECKSUMS[index].1, false).on_press(
                move |s: &mut Workbench| {
                    s.model.editor.as_mut().unwrap().wire.as_mut().unwrap().1 =
                        CHECKSUMS[(index + 1) % CHECKSUMS.len()].0;
                },
            ));
    }
    if !option.is_empty() {
        form = form.child(
            check("edit-option", option, ed.option).on_press(|s: &mut Workbench| {
                let e = s.model.editor.as_mut().unwrap();
                e.option = !e.option;
            }),
        );
    }
    form.child(
        line()
            .child(primary("submit-edit", "保存", &CHECK, save, true).grow(1.))
            .child(
                pill("cancel-edit", "取消", false)
                    .on_press(|s: &mut Workbench| s.model.editor = None),
            ),
    )
}

fn mode_number(s: &str) -> usize {
    match s {
        "hex" => 1,
        "regex" => 2,
        _ => 0,
    }
}
const MATCH: &[&str] = &["匹配文本", "匹配 HEX", "正则表达式"];

fn command_editor(m: &mut Model, i: Option<usize>) {
    let (name, group, payload, wire) = if let Some(i) = i {
        let c = &m.commands[i];
        (
            c.name.as_str(),
            c.group.as_str(),
            c.payload.as_str(),
            (c.mode, c.checksum, c.ending),
        )
    } else {
        let t = m.tab();
        (
            "",
            "自定义",
            t.input.text.as_str(),
            (t.cfg.send_mode, t.cfg.checksum, t.cfg.ending),
        )
    };
    let mut e = Editor::new(i, &[name, group, payload]);
    e.wire = Some(wire);
    m.editor = Some(e);
}
pub fn commands(m: &Model) -> El {
    if let Some(e) = &m.editor {
        return form(
            e,
            &["指令名称", "分组", "发送内容"],
            &[],
            "",
            Action::SaveCommand,
        );
    }
    let mut body = scroll_panel().child(
        pill("add-command", "＋  新建指令", true)
            .on_press(|s: &mut Workbench| command_editor(&mut s.model, None)),
    );
    let mut groups = vec![];
    for c in &m.commands {
        if !groups.contains(&&c.group) {
            groups.push(&c.group);
        }
    }
    for group in groups {
        body = body.child(
            line()
                .child(glyph(&FOLDER, 14., MUTED))
                .child(small(group, MUTED)),
        );
        for (i, c) in m
            .commands
            .iter()
            .enumerate()
            .filter(|(_, c)| &c.group == group)
        {
            body = body.child(
                line()
                    .gap(2.)
                    .child(
                        pill(format!("command-{i}"), &c.name, false)
                            .grow(1.)
                            .min_w(0.)
                            .help(c.payload.clone())
                            .on_press(move |s: &mut Workbench| s.model.use_command(i)),
                    )
                    .child(
                        tool(&format!("edit-command-{i}"), "编辑", &PEN, false).on_press(
                            move |s: &mut Workbench| command_editor(&mut s.model, Some(i)),
                        ),
                    )
                    .child(tool_action(
                        &format!("del-command-{i}"),
                        "删除",
                        &CLEAR,
                        false,
                        Action::DeleteCommand(i),
                    )),
            );
        }
    }
    body = body
        .child(hline())
        .child(bold("快捷槽位"))
        .child(small("Ctrl+数字 载入，按住 Shift 直发", MUTED));
    for (i, v) in m.tab().cfg.presets.iter().enumerate() {
        body = body.child(
            line()
                .child(code(format!("{}", i + 1), MUTED))
                .child(
                    pill(
                        format!("slot-{i}"),
                        if v.is_empty() { "空槽位" } else { v },
                        false,
                    )
                    .grow(1.)
                    .min_w(0.)
                    .on_press(move |s: &mut Workbench| s.dispatch(Action::Slot(i, false))),
                )
                .child(tool_action(
                    &format!("store-{i}"),
                    "保存当前输入",
                    &SAVE,
                    false,
                    Action::StoreSlot(i),
                )),
        );
    }
    body
}

fn rule_editor(m: &mut Model, i: Option<usize>) {
    let mut e = if let Some(i) = i {
        let r = &m.rules[i];
        let mut ed = Editor::new(
            Some(i),
            &[
                &r.name,
                &r.match_pattern,
                &r.reply_payload,
                &r.delay_ms.to_string(),
            ],
        );
        ed.mode = mode_number(&r.match_mode);
        ed.option = r.enabled;
        ed.wire = Some((r.reply_mode, r.reply_checksum, r.reply_ending));
        ed
    } else {
        Editor::new(None, &["", "AT", "OK", "10"])
    };
    e.wire.get_or_insert(('T', 'N', 1));
    m.editor = Some(e);
}
pub fn replies(m: &Model) -> El {
    if let Some(e) = &m.editor {
        return form(
            e,
            &["规则名称", "匹配条件", "回复内容", "延迟 (ms)"],
            MATCH,
            "启用规则",
            Action::SaveRule,
        );
    }
    let t = m.tab();
    let mut body = scroll_panel()
        .child(
            check("auto-reply", "启用本会话自动应答", t.auto_reply)
                .on_press(|s: &mut Workbench| s.dispatch(Action::AutoReply)),
        )
        .child(
            line()
                .child(
                    pill("add-rule", "＋  新建规则", true)
                        .on_press(|s: &mut Workbench| rule_editor(&mut s.model, None)),
                )
                .child(spacer())
                .child(act("reset-hits", "重置次数", false, Action::ResetHits)),
        );
    for (i, r) in m.rules.iter().enumerate() {
        let hits = t.hits.get(&r.id).copied().unwrap_or(0);
        body = body
            .child(hline())
            .child(
                check(&format!("rule-{i}"), &r.name, r.enabled)
                    .w_full()
                    .on_press(move |s: &mut Workbench| s.dispatch(Action::Rule(i))),
            )
            .child(code(format!("{}  →  {}", r.match_pattern, r.reply_payload), SOFT).w_full())
            .child(
                line()
                    .gap(3.)
                    .child(code(format!("{} ms   ×{hits}", r.delay_ms), GREEN))
                    .child(spacer())
                    .child(
                        tool(&format!("edit-rule-{i}"), "编辑", &PEN, false)
                            .on_press(move |s: &mut Workbench| rule_editor(&mut s.model, Some(i))),
                    )
                    .child(tool_action(
                        &format!("del-rule-{i}"),
                        "删除",
                        &CLEAR,
                        false,
                        Action::DeleteRule(i),
                    )),
            );
    }
    body
}

pub fn highlights(m: &Model) -> El {
    if let Some(e) = &m.editor {
        return form(
            e,
            &["高亮表达式"],
            &["红色", "橙色", "绿色", "蓝色", "紫色"],
            "正则表达式",
            Action::SaveHighlight,
        );
    }
    let mut body = scroll_panel()
        .child(
            check("toggle-highlights", "启用高亮", m.highlighting)
                .on_press(|s: &mut Workbench| s.model.highlighting = !s.model.highlighting),
        )
        .child(
            pill("add-highlight", "＋  新建高亮", true)
                .on_press(|s: &mut Workbench| s.model.editor = Some(Editor::new(None, &[""]))),
        );
    for (i, r) in m.highlights.iter().enumerate() {
        let color = serialidea_core::highlight::HighlightColor::parse(&r.color)
            .map(highlight)
            .unwrap_or(MUTED);
        body = body
            .child(hline())
            .child(
                line()
                    .child(dot(color))
                    .child(
                        check(
                            &format!("hl-{i}"),
                            if r.is_regex { "正则" } else { "关键词" },
                            r.enabled,
                        )
                        .on_press(move |s: &mut Workbench| s.dispatch(Action::ToggleHighlight(i))),
                    )
                    .child(spacer())
                    .child(tool_action(
                        &format!("del-hl-{i}"),
                        "删除",
                        &CLEAR,
                        false,
                        Action::DeleteHighlight(i),
                    )),
            )
            .child(code(&r.pattern, color).w_full().help(r.pattern.clone()));
    }
    body
}

fn edit_step(m: &mut Model, index: Option<usize>) {
    let mut e = if let Some(i) = index {
        let st = &m.sequences[m.current_sequence].steps[i];
        let mut e = Editor::new(
            Some(i),
            &[
                &st.name,
                &st.payload,
                &st.expect_pattern,
                &st.delay_ms.to_string(),
                &st.timeout_ms.to_string(),
            ],
        );
        e.mode = mode_number(&st.expect_mode);
        e.wire = Some((st.mode, st.checksum, st.ending));
        e.option = st.enabled;
        e
    } else {
        let t = m.tab();
        let mut e = Editor::new(None, &["", &t.input.text, "", "100", "1000"]);
        e.wire = Some((t.cfg.send_mode, t.cfg.checksum, t.cfg.ending));
        e.option = true;
        e
    };
    e.step = true;
    m.editor = Some(e);
}
pub fn sequences(m: &Model) -> El {
    if let Some(e) = &m.editor {
        return if e.step {
            form(
                e,
                &[
                    "步骤名称",
                    "发送内容",
                    "期望响应（可空）",
                    "延迟 (ms)",
                    "超时 (ms)",
                ],
                MATCH,
                "启用步骤",
                Action::AddStep,
            )
        } else {
            form(
                e,
                &["序列名称", "循环次数（0 为无限）"],
                &[],
                "失败时停止",
                Action::SaveSequence,
            )
        };
    }
    let mut body = scroll_panel().child(
        pill("new-sequence", "＋  新建序列", true)
            .on_press(|s: &mut Workbench| s.model.editor = Some(Editor::new(None, &["", "1"]))),
    );
    for (i, seq) in m.sequences.iter().enumerate() {
        body = body.child(
            pill(format!("sequence-{i}"), &seq.name, m.current_sequence == i)
                .on_press(move |s: &mut Workbench| s.model.current_sequence = i),
        );
    }
    let t = m.tab();
    let idx = m.current_sequence;
    if let Some(seq) = m.sequences.get(idx) {
        body = body.child(
            line()
                .child(small(format!("循环 {} 次", seq.loops), MUTED))
                .child(spacer())
                .child(tool("edit-seq", "编辑序列", &PEN, false).on_press(
                    move |s: &mut Workbench| {
                        let seq = &s.model.sequences[idx];
                        let mut e = Editor::new(Some(idx), &[&seq.name, &seq.loops.to_string()]);
                        e.option = seq.stop_on_fail;
                        s.model.editor = Some(e);
                    },
                ))
                .child(tool_action(
                    "del-seq",
                    "删除序列",
                    &CLEAR,
                    false,
                    Action::DeleteSequence(idx),
                )),
        );
        for (i, st) in seq.steps.iter().enumerate() {
            body = body
                .child(hline().key(format!("divider-{}", st.id)))
                .child(
                    line()
                        .key(format!("step-{}", st.id))
                        .gap(3.)
                        .child(
                            small(
                                format!("{}. {}", i + 1, st.name),
                                if st.enabled { TEXT } else { MUTED },
                            )
                            .min_w(0.)
                            .grow(1.),
                        )
                        .child(
                            tool(&format!("edit-step-{i}"), "编辑步骤", &PEN, false).on_press(
                                move |s: &mut Workbench| edit_step(&mut s.model, Some(i)),
                            ),
                        )
                        .child(tool_action(
                            &format!("delete-step-{i}"),
                            "删除",
                            &CLEAR,
                            false,
                            Action::DeleteStep(i),
                        )),
                )
                .child(
                    code(&st.payload, ACCENT)
                        .key(format!("payload-{}", st.id))
                        .w_full(),
                );
            if let Some(out) = t
                .sequence
                .as_ref()
                .filter(|r| r.sequence_id == seq.id)
                .and_then(|r| r.step_statuses.get(&st.id))
            {
                body = body.child(
                    small(
                        format!("{:?}   {}", out.status, out.detail.as_deref().unwrap_or("")),
                        SOFT,
                    )
                    .key(format!("status-{}", st.id))
                    .w_full(),
                );
            }
        }
        body = body.child(
            pill("new-step", "＋  添加步骤", false)
                .on_press(|s: &mut Workbench| edit_step(&mut s.model, None)),
        );
        if !t.running {
            body = body.child(primary(
                "run",
                "运行序列",
                &PLAY,
                Action::Sequence(idx),
                t.connected() && !seq.steps.is_empty(),
            ));
        }
    }
    if t.running {
        body = body.child(primary(
            "stop",
            "停止执行",
            &STOP,
            Action::StopSequence,
            true,
        ));
    }
    if let Some(state) = &t.sequence {
        body = body
            .child(
                code(
                    format!("PASS {}   FAIL {}", state.pass_count, state.fail_count),
                    if state.fail_count > 0 { RED } else { GREEN },
                )
                .key("sequence-stats"),
            )
            .child(small(&state.summary, SOFT).key("sequence-result").w_full());
    }
    body
}
