use super::*;
use serialidea_core::highlight::HighlightColor;

fn rule_editor(m: &mut Model, index: Option<usize>) {
    let mut e = if let Some(i) = index {
        let Some(r) = m.rules.get(i) else { return };
        let mut e = Editor::new(
            index,
            &[
                &r.name,
                &r.match_pattern,
                &r.reply_payload,
                &r.delay_ms.to_string(),
            ],
        );
        e.mode = mode_number(&r.match_mode);
        e.option = r.enabled;
        e.wire = Some((r.reply_mode, r.reply_checksum, r.reply_ending));
        e
    } else {
        let mut e = Editor::new(None, &["", "", "", "10"]);
        e.option = true;
        e
    };
    e.wire.get_or_insert(('T', 'N', 1));
    m.open_library_form(e);
}

pub fn replies(m: &Model) -> El {
    if let Some(e) = active_form(m) {
        return form(
            m,
            e,
            &[
                "规则名称（可空）",
                "匹配条件",
                "回复内容",
                "回复延迟（0–10000 ms）",
            ],
            &MATCH,
            "启用规则",
            Action::SaveRule,
        );
    }
    let t = m.tab();
    let mut body = scroll_panel()
        .gap(6.)
        .child(
            check("auto-reply", "启用本会话自动应答", t.auto_reply)
                .on_press(|s: &mut Workbench| s.dispatch(Action::AutoReply)),
        )
        .child(toolbar(
            m,
            pill("add-rule", "＋  新建规则", true)
                .on_press(|s: &mut Workbench| rule_editor(&mut s.model, None)),
            "名称、匹配条件或回复",
        ))
        .child(
            line()
                .gap(1.)
                .child(
                    small(
                        format!(
                            "共 {} 条 · {} 次",
                            m.rules.len(),
                            m.rules
                                .iter()
                                .filter_map(|r| t.hits.get(&r.id))
                                .sum::<u64>()
                        ),
                        if t.auto_reply { GREEN } else { MUTED },
                    )
                    .min_w(0.)
                    .grow(1.),
                )
                .child(act("reset-hits", "重置次数", false, Action::ResetHits)),
        );
    let search = query(m);
    let indices: Vec<_> = m
        .rules
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            matches(
                &search,
                &[
                    &r.name,
                    &r.match_pattern,
                    &r.reply_payload,
                    &r.match_mode,
                    mode_name(r.reply_mode),
                ],
            )
            .then_some(i)
        })
        .collect();
    if indices.is_empty() {
        body = body.child(small(
            if search.is_empty() {
                "暂无规则，请先添加"
            } else {
                "没有匹配的规则"
            },
            MUTED,
        ));
    }
    for (pos, &i) in indices.iter().enumerate() {
        let r = &m.rules[i];
        let hits = t.hits.get(&r.id).copied().unwrap_or(0);
        let mode = match_label(&r.match_mode);
        let wire = wire_label(r.reply_mode, r.reply_checksum, r.reply_ending);
        let row_el = col()
            .key(format!("rule-row-{}", r.id))
            .gap(3.)
            .w_full()
            .child(
                line()
                    .child(
                        check(&format!("rule-{i}"), &r.name, r.enabled)
                            .grow(1.)
                            .min_w(0.)
                            .help(&r.name)
                            .on_press(move |s: &mut Workbench| s.dispatch(Action::Rule(i))),
                    )
                    .child(code(
                        format!("×{hits}"),
                        if hits == 0 { MUTED } else { GREEN },
                    )),
            )
            .child(
                line()
                    .child(small(format!("RX · {mode}"), ACCENT))
                    .child(preview(&r.match_pattern, SOFT).grow(1.)),
            )
            .child(
                line()
                    .child(code("TX", YELLOW))
                    .child(preview(&r.reply_payload, TEXT).grow(1.)),
            )
            .child(small(&wire, MUTED).w_full().help(wire))
            .child(
                line()
                    .gap(1.)
                    .child(code(format!("{} ms", r.delay_ms), SOFT).min_w(0.).grow(1.))
                    .child(drag_handle(m, "rule", &indices, pos, 98., Action::MoveRule))
                    .child(
                        tool(&format!("edit-rule-{i}"), "编辑规则", &PEN, false)
                            .on_press(move |s: &mut Workbench| rule_editor(&mut s.model, Some(i))),
                    )
                    .child(tool_action(
                        &format!("del-rule-{i}"),
                        "删除规则",
                        &CLEAR,
                        false,
                        Action::DeleteRule(i),
                    )),
            );
        body = body
            .child(hline().key(format!("rule-divider-{}", r.id)))
            .child(with_drop_bar(m, "rule", pos, row_el));
    }
    body
}

pub(super) const COLORS: [&str; 5] = ["红色", "橙色", "绿色", "蓝色", "紫色"];

fn highlight_editor(m: &mut Model, index: Option<usize>) {
    let e = if let Some(i) = index {
        let Some(r) = m.tab().highlights.rules.get(i) else {
            return;
        };
        let mut e = Editor::new(index, &[&r.pattern]);
        e.mode = Editor::COLORS
            .iter()
            .position(|color| *color == r.color)
            .unwrap_or(3);
        e.option = r.is_regex;
        e
    } else {
        let mut e = Editor::new(None, &[""]);
        e.mode = 3;
        e
    };
    m.open_library_form(e);
}

pub fn highlights(m: &Model) -> El {
    if let Some(e) = active_form(m) {
        return form(
            m,
            e,
            &["高亮表达式"],
            &COLORS,
            "正则表达式",
            Action::SaveHighlight,
        );
    }
    let highlights = &m.tab().highlights;
    let mut body = scroll_panel()
        .gap(6.)
        .child(
            line()
                .gap(2.)
                .child(
                    check("toggle-highlights", "启用高亮", highlights.enabled)
                        .help("仅更改当前标签页，新标签页沿用最近的设置")
                        .on_press(|s: &mut Workbench| {
                            s.model.set_highlighting(!s.model.tab().highlights.enabled)
                        }),
                )
                .child(spacer())
                .child(
                    act(
                        "reset-highlights",
                        "恢复默认",
                        false,
                        Action::ResetHighlights,
                    )
                    .help("恢复三条内置规则并开启高亮"),
                ),
        )
        .child(toolbar(
            m,
            pill("add-highlight", "＋  新建高亮", true)
                .on_press(|s: &mut Workbench| highlight_editor(&mut s.model, None)),
            "表达式、关键词或颜色",
        ));
    let search = query(m);
    let indices: Vec<_> = highlights
        .rules
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let color = Editor::COLORS
                .iter()
                .position(|c| *c == r.color)
                .map_or("", |i| COLORS[i]);
            matches(
                &search,
                &[
                    &r.pattern,
                    &r.color,
                    color,
                    if r.is_regex { "正则" } else { "关键词" },
                ],
            )
            .then_some(i)
        })
        .collect();
    if indices.is_empty() {
        body = body.child(small(
            if search.is_empty() {
                "暂无高亮规则"
            } else {
                "没有匹配的高亮规则"
            },
            MUTED,
        ));
    }
    for (pos, &i) in indices.iter().enumerate() {
        let r = &highlights.rules[i];
        let color = HighlightColor::parse(&r.color)
            .map(highlight)
            .unwrap_or(MUTED);
        let row_el = col()
            .key(format!("hl-item-{}", r.id))
            .w_full()
            .gap(3.)
            .child(
                line()
                    .key(format!("hl-row-{}", r.id))
                    .gap(1.)
                    .child(dot(color))
                    .child(
                        check(
                            &format!("hl-{i}"),
                            if r.is_regex { "正则" } else { "关键词" },
                            r.enabled,
                        )
                        .grow(1.)
                        .min_w(0.)
                        .on_press(move |s: &mut Workbench| s.dispatch(Action::ToggleHighlight(i))),
                    )
                    .child(drag_handle(
                        m,
                        "hl",
                        &indices,
                        pos,
                        56.,
                        Action::MoveHighlight,
                    ))
                    .child(
                        tool(&format!("edit-hl-{i}"), "编辑高亮", &PEN, false).on_press(
                            move |s: &mut Workbench| highlight_editor(&mut s.model, Some(i)),
                        ),
                    )
                    .child(tool_action(
                        &format!("del-hl-{i}"),
                        "删除高亮",
                        &CLEAR,
                        false,
                        Action::DeleteHighlight(i),
                    )),
            )
            .child(
                preview(&r.pattern, color)
                    .key(format!("hl-preview-{}", r.id))
                    .w_full(),
            );
        body = body
            .child(hline().key(format!("hl-divider-{}", r.id)))
            .child(with_drop_bar(m, "hl", pos, row_el));
    }
    body
}
