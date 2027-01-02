use super::*;
use serialidea_core::{
    highlight::HighlightColor,
    settings::{AutoReplyRule, DEFAULT_RULE_GROUP},
};

fn rule_editor(m: &mut Model, index: Option<usize>) {
    let default_group = m.reply_group.clone().unwrap_or_default();
    let mut e = if let Some(i) = index {
        let Some(r) = m.rules.get(i) else { return };
        let mut e = Editor::new(
            index,
            &[
                &r.name,
                &r.group,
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
        let mut e = Editor::new(None, &["", &default_group, "", "", "10"]);
        e.option = true;
        e
    };
    e.owner = "autoreply";
    e.wire.get_or_insert(('T', 'N', 1));
    m.open_library_form(e);
}

fn reply_groups(rules: &[AutoReplyRule]) -> Vec<(&str, Vec<usize>)> {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, r) in rules.iter().enumerate() {
        let group = if r.group.is_empty() {
            DEFAULT_RULE_GROUP
        } else {
            &r.group
        };
        if let Some((_, list)) = groups.iter_mut().find(|(name, _)| *name == group) {
            list.push(i);
        } else {
            groups.push((group, vec![i]));
        }
    }
    if !groups.iter().any(|(name, _)| *name == DEFAULT_RULE_GROUP) {
        groups.insert(0, (DEFAULT_RULE_GROUP, Vec::new()));
    }
    groups
}

fn rule_card(m: &Model, i: usize, indices: &[usize], pos: usize, show_group_badge: bool) -> El {
    let t = m.tab();
    let r = &m.rules[i];
    let hits = t.hits.get(&r.id).copied().unwrap_or(0);
    let mode = match_label(&r.match_mode);
    let wire = wire_label(r.reply_mode, r.reply_checksum, r.reply_ending);
    let mut header = line().gap(2.).child(
        check(&format!("rule-{i}"), &r.name, r.enabled)
            .grow(1.)
            .min_w(0.)
            .help(if r.group_enabled {
                r.name.clone()
            } else {
                format!("{}（所属规则集已停用，开启规则集后生效）", r.name)
            })
            .on_press(move |s: &mut Workbench| s.dispatch(Action::Rule(i))),
    );
    if hits > 0 {
        header = header.child(code(format!("×{hits}"), GREEN));
    }
    header = header
        .child(drag_handle(m, "rule", indices, pos, 84., Action::MoveRule))
        .child(
            tool(&format!("edit-rule-{i}"), "编辑规则", &PEN, false)
                .size(22., 24.)
                .on_press(move |s: &mut Workbench| rule_editor(&mut s.model, Some(i))),
        )
        .child(
            tool_action(
                &format!("del-rule-{i}"),
                "删除规则",
                &CLEAR,
                false,
                Action::DeleteRule(i),
            )
            .size(22., 24.),
        );
    let mut meta = line().gap(5.).child(
        small(format!("{mode} → {wire} · {} ms", r.delay_ms), MUTED)
            .min_w(0.)
            .grow(1.)
            .help(format!("{mode} → {wire} · 延迟 {} ms", r.delay_ms)),
    );
    if show_group_badge {
        meta = meta.child(
            small(&r.group, SOFT)
                .px(5.)
                .py(1.)
                .radius(4.)
                .fill(c(HEADER)),
        );
    }
    col()
        .key(format!("rule-row-{}", r.id))
        .w_full()
        .padding(7.)
        .gap(4.)
        .radius(6.)
        .fill(c(INPUT))
        .border(1., c(if r.is_active() { BORDER } else { INPUT }))
        .child(header)
        .child(
            line()
                .gap(4.)
                .child(code("RX", ACCENT))
                .child(preview(&r.match_pattern, SOFT).grow(1.))
                .child(small("→", MUTED))
                .child(code("TX", YELLOW))
                .child(preview(&r.reply_payload, TEXT).grow(1.)),
        )
        .child(meta)
}

pub fn replies(m: &Model) -> El {
    if let Some(e) = active_form_for(m, "autoreply") {
        return form(
            m,
            e,
            &[
                "规则名称（可空）",
                "规则集（留空归入默认规则集）",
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
    let search = query(m);

    // Level 2 page: drilled into a specific rule set.
    if let Some(current_group) = m.reply_group.as_deref() {
        let group_indices: Vec<usize> = m
            .rules
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let g = if r.group.is_empty() {
                    DEFAULT_RULE_GROUP
                } else {
                    r.group.as_str()
                };
                if g != current_group {
                    return None;
                }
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
        let all_in_group: Vec<&AutoReplyRule> = m
            .rules
            .iter()
            .filter(|r| {
                let g = if r.group.is_empty() {
                    DEFAULT_RULE_GROUP
                } else {
                    r.group.as_str()
                };
                g == current_group
            })
            .collect();
        let group_enabled = all_in_group.first().is_none_or(|r| r.group_enabled);
        let enabled_count = all_in_group.iter().filter(|r| r.enabled).count();
        let group_hits: u64 = all_in_group.iter().filter_map(|r| t.hits.get(&r.id)).sum();
        let toggle_group_name = current_group.to_owned();
        let renaming = m
            .group_rename
            .as_ref()
            .filter(|(is_reply, old, _)| *is_reply && old == current_group);
        let mut back_bar = line().key("reply-detail-header").gap(4.).child(
            tool("reply-back", "返回规则集列表", &LEFT_ARROW, false).on_press(
                |s: &mut Workbench| {
                    s.model.reply_group = None;
                    s.model.group_rename = None;
                    if s.model
                        .editor
                        .as_ref()
                        .is_some_and(|e| e.owner == "autoreply")
                    {
                        s.model.editor = None;
                    }
                },
            ),
        );
        if let Some((_, _, edit)) = renaming {
            back_bar = back_bar.child(group_rename_bar(true, current_group, edit));
        } else {
            back_bar = back_bar.child(bold(current_group).min_w(0.).grow(1.).help(current_group));
            if current_group != DEFAULT_RULE_GROUP {
                let rename_target = current_group.to_owned();
                back_bar = back_bar.child(
                    tool("rename-reply-group-current", "重命名规则集", &PEN, false)
                        .size(22., 24.)
                        .on_press(move |s: &mut Workbench, tx: &mut Tx| {
                            s.model.group_rename = Some((
                                true,
                                rename_target.clone(),
                                rune::TextEdit::new(&rename_target),
                            ));
                            tx.focus("group-rename-input", true);
                        }),
                );
            }
            if !all_in_group.is_empty() {
                back_bar = back_bar.child(
                    pill(
                        "toggle-reply-group-current",
                        if group_enabled {
                            "已启用"
                        } else {
                            "已停用"
                        },
                        group_enabled,
                    )
                    .help("整组启用/停用（记忆组内单条开关状态）")
                    .on_press(move |s: &mut Workbench| {
                        s.dispatch(Action::ToggleRuleGroup(toggle_group_name.clone()))
                    }),
                );
            }
        }
        let mut body = scroll_panel()
            .key("reply-detail-list")
            .gap(6.)
            .child(back_bar)
            .child(hline())
            .child(
                check("auto-reply", "启用本会话自动应答", t.auto_reply)
                    .on_press(|s: &mut Workbench| s.dispatch(Action::AutoReply)),
            )
            .child(toolbar(
                m,
                pill("add-rule", "＋  添加规则", true)
                    .on_press(|s: &mut Workbench| rule_editor(&mut s.model, None)),
                "搜索本规则集内规则",
            ))
            .child(
                line()
                    .gap(4.)
                    .child(
                        small(
                            format!(
                                "{enabled_count}/{} 条勾选 · ×{group_hits}",
                                all_in_group.len()
                            ),
                            if t.auto_reply && group_enabled && enabled_count > 0 {
                                GREEN
                            } else {
                                MUTED
                            },
                        )
                        .min_w(0.)
                        .grow(1.),
                    )
                    .child(act("reset-hits", "重置次数", false, Action::ResetHits)),
            );
        if !group_enabled && !all_in_group.is_empty() {
            body = body.child(
                line()
                    .key("reply-group-paused-banner")
                    .px(8.)
                    .py(5.)
                    .radius(5.)
                    .fill(c(YELLOW).alpha(0.10))
                    .child(
                        small("本规则集已整组停用，单条勾选已记住，开启即恢复", YELLOW)
                            .min_w(0.)
                            .grow(1.),
                    ),
            );
        }
        if group_indices.is_empty() {
            body = body.child(small(
                if search.is_empty() {
                    "暂无规则，点击上方「添加规则」创建"
                } else {
                    "本规则集没有匹配的规则"
                },
                MUTED,
            ));
        }
        for (pos, &i) in group_indices.iter().enumerate() {
            body = body.child(with_drop_bar(
                m,
                "rule",
                pos,
                rule_card(m, i, &group_indices, pos, false),
            ));
        }
        return body;
    }

    // Level 1 page: rule sets overview (or cross-group search results).
    let active_rules = m.rules.iter().filter(|r| r.is_active()).count();
    let total_hits: u64 = m.rules.iter().filter_map(|r| t.hits.get(&r.id)).sum();
    let mut body = scroll_panel()
        .key("reply-groups-list")
        .gap(6.)
        .child(
            check("auto-reply", "启用本会话自动应答", t.auto_reply)
                .on_press(|s: &mut Workbench| s.dispatch(Action::AutoReply)),
        )
        .child(toolbar(
            m,
            pill("add-rule", "＋  新建规则", true)
                .on_press(|s: &mut Workbench| rule_editor(&mut s.model, None)),
            "名称、规则集、匹配条件或回复",
        ))
        .child(
            line()
                .gap(1.)
                .child(
                    small(
                        format!(
                            "已生效 {active_rules}/{} 条 · {} 次",
                            m.rules.len(),
                            total_hits
                        ),
                        if t.auto_reply && active_rules > 0 {
                            GREEN
                        } else {
                            MUTED
                        },
                    )
                    .min_w(0.)
                    .grow(1.),
                )
                .child(act("reset-hits", "重置次数", false, Action::ResetHits)),
        );
    if !search.is_empty() {
        let indices: Vec<_> = m
            .rules
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                matches(
                    &search,
                    &[
                        &r.group,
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
            body = body.child(small("没有匹配的规则", MUTED));
        }
        for (pos, &i) in indices.iter().enumerate() {
            body = body.child(rule_card(m, i, &indices, pos, true));
        }
        return body;
    }
    let groups = reply_groups(&m.rules);
    let sortable_first: Vec<usize> = groups
        .iter()
        .filter_map(|(_, list)| list.first().copied())
        .collect();
    let mut sortable_pos = 0usize;
    for (group, list) in groups {
        let first_idx = list.first().copied();
        let gkey = match first_idx {
            Some(i) => i.to_string(),
            None => "default".into(),
        };
        let total = list.len();
        let enabled_in_group = list.iter().filter(|&&i| m.rules[i].enabled).count();
        let group_enabled = first_idx.is_none_or(|i| m.rules[i].group_enabled);
        let hits: u64 = list
            .iter()
            .filter_map(|&i| t.hits.get(&m.rules[i].id))
            .sum();
        let (subtitle, sub_color) = if total == 0 {
            ("常驻规则集 · 暂无规则".into(), MUTED)
        } else if group_enabled {
            (
                format!("{enabled_in_group}/{total} 条启用"),
                if enabled_in_group > 0 { GREEN } else { MUTED },
            )
        } else {
            (
                format!("已停用 · 记住 {enabled_in_group}/{total} 条"),
                YELLOW,
            )
        };
        let open_name = group.to_owned();
        let toggle_name = group.to_owned();
        let left_ctrl = if total > 0 {
            button(
                format!("toggle-reply-group-{gkey}"),
                format!("启用规则集 {group}"),
                group_enabled,
            )
            .size(22., 22.)
            .px(0.)
            .center()
            .radius(5.)
            .fill(c(if group_enabled { PRIMARY } else { SURFACE }))
            .border(1., c(if group_enabled { PRIMARY } else { BORDER }))
            .help("启用/停用整组规则（保留组内单条开关记忆）")
            .child(if group_enabled {
                glyph(&CHECK, 13., ON_PRIMARY)
            } else {
                rune::el()
            })
            .on_press(move |s: &mut Workbench| {
                s.dispatch(Action::ToggleRuleGroup(toggle_name.clone()))
            })
        } else {
            rune::el()
                .size(22., 22.)
                .center()
                .child(glyph(&FOLDER, 14., MUTED))
        };
        let mut title_row = line().gap(4.).child(
            small(
                group,
                if group_enabled || total == 0 {
                    TEXT
                } else {
                    SOFT
                },
            )
            .font(TITLE)
            .min_w(0.)
            .grow(1.),
        );
        if hits > 0 {
            title_row = title_row.child(code(format!("×{hits}"), GREEN));
        }
        let open_btn = button(
            format!("reply-group-{gkey}"),
            format!("进入规则集 {group}"),
            false,
        )
        .h(42.)
        .px(4.)
        .min_w(0.)
        .grow(1.)
        .help(format!("点击进入「{group}」管理规则"))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .gap(2.)
                .child(title_row)
                .child(small(subtitle, sub_color).min_w(0.).w_full()),
        )
        .child(glyph(&RIGHT_ARROW, 13., MUTED))
        .on_press(move |s: &mut Workbench| {
            s.model.reply_group = Some(open_name.clone());
            s.model.group_rename = None;
            if s.model
                .editor
                .as_ref()
                .is_some_and(|e| e.owner == "autoreply")
            {
                s.model.editor = None;
            }
        });
        let renaming = m
            .group_rename
            .as_ref()
            .filter(|(is_reply, old, _)| *is_reply && old == group);
        let card_el = if let Some((_, _, edit)) = renaming {
            if first_idx.is_some() {
                sortable_pos += 1;
            }
            line()
                .key(format!("reply-group-row-{gkey}"))
                .w_full()
                .px(7.)
                .py(7.)
                .gap(6.)
                .radius(6.)
                .fill(c(INPUT))
                .border(1., c(ACCENT))
                .child(left_ctrl)
                .child(group_rename_bar(true, group, edit))
        } else {
            let mut card = line()
                .key(format!("reply-group-row-{gkey}"))
                .w_full()
                .px(7.)
                .py(4.)
                .gap(4.)
                .radius(6.)
                .fill(c(INPUT))
                .border(
                    1.,
                    c(if group_enabled && enabled_in_group > 0 {
                        BORDER
                    } else {
                        INPUT
                    }),
                )
                .child(left_ctrl)
                .child(open_btn);
            if let Some(first) = first_idx {
                if group != DEFAULT_RULE_GROUP {
                    let rename_target = group.to_owned();
                    card = card.child(
                        tool(
                            &format!("rename-reply-group-{first}"),
                            "重命名规则集",
                            &PEN,
                            false,
                        )
                        .size(22., 24.)
                        .on_press(move |s: &mut Workbench, tx: &mut Tx| {
                            s.model.group_rename = Some((
                                true,
                                rename_target.clone(),
                                rune::TextEdit::new(&rename_target),
                            ));
                            tx.focus("group-rename-input", true);
                        }),
                    );
                }
                let pos = sortable_pos;
                sortable_pos += 1;
                card = card.child(drag_handle(
                    m,
                    "reply-group",
                    &sortable_first,
                    pos,
                    54.,
                    Action::MoveRuleGroup,
                ));
                with_drop_bar(m, "reply-group", pos, card)
            } else {
                card
            }
        };
        body = body.child(card_el);
    }
    body
}

pub(super) const COLORS: [&str; 5] = ["红色", "橙色", "绿色", "蓝色", "紫色"];

fn highlight_editor(m: &mut Model, index: Option<usize>) {
    let mut e = if let Some(i) = index {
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
    e.owner = "highlights";
    m.open_library_form(e);
}

fn highlight_toolbar(m: &Model, add: El) -> El {
    let filter = m.highlight_filter.as_ref();
    let mut bar =
        col()
            .key("hl-toolbar")
            .w_full()
            .gap(5.)
            .child(line().child(add).child(spacer()).child(
                tool("hl-filter", "筛选高亮规则", &SEARCH, filter.is_some()).on_press(
                    |s: &mut Workbench, tx: &mut Tx| {
                        if s.model.highlight_filter.take().is_none() {
                            s.model.highlight_filter = Some(Default::default());
                            tx.focus("hl-query", false);
                        } else {
                            tx.blur();
                        }
                    },
                ),
            ));
    if let Some(filter) = filter {
        bar = bar.child(
            field("hl-query", filter, "表达式、关键词或颜色")
                .w_full()
                .on_edit(|s: &mut Workbench| s.model.highlight_filter.as_mut().unwrap()),
        );
    }
    bar
}

pub fn highlights(m: &Model) -> El {
    if let Some(e) = active_form_for(m, "highlights") {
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
        .child(highlight_toolbar(
            m,
            pill("add-highlight", "＋  新建高亮", true)
                .on_press(|s: &mut Workbench| highlight_editor(&mut s.model, None)),
        ));
    let search = m
        .highlight_filter
        .as_ref()
        .map_or_else(String::new, |f| f.text.trim().to_lowercase());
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
        let color_name = Editor::COLORS
            .iter()
            .position(|c| *c == r.color)
            .map_or("", |idx| COLORS[idx]);
        let kind_label = if r.is_regex { "正则" } else { "关键词" };
        let card = rune::row()
            .key(format!("hl-item-{}", r.id))
            .w_full()
            .center_y()
            .padding(7.)
            .gap(7.)
            .radius(6.)
            .fill(c(INPUT))
            .border(1., c(if r.enabled { BORDER } else { INPUT }))
            .child(rune::el().w(3.).h(42.).radius(2.).fill(if r.enabled {
                c(color)
            } else {
                c(color).alpha(0.30)
            }))
            .child(
                col()
                    .min_w(0.)
                    .grow(1.)
                    .gap(4.)
                    .child(
                        line()
                            .key(format!("hl-row-{}", r.id))
                            .gap(2.)
                            .child(
                                check(&format!("hl-{i}"), kind_label, r.enabled)
                                    .min_w(0.)
                                    .grow(1.)
                                    .help(format!("{kind_label} · {color_name}高亮"))
                                    .on_press(move |s: &mut Workbench| {
                                        s.dispatch(Action::ToggleHighlight(i))
                                    }),
                            )
                            .child(drag_handle(
                                m,
                                "hl",
                                &indices,
                                pos,
                                68.,
                                Action::MoveHighlight,
                            ))
                            .child(
                                tool(&format!("edit-hl-{i}"), "编辑高亮", &PEN, false)
                                    .size(22., 24.)
                                    .on_press(move |s: &mut Workbench| {
                                        highlight_editor(&mut s.model, Some(i))
                                    }),
                            )
                            .child(
                                tool_action(
                                    &format!("del-hl-{i}"),
                                    "删除高亮",
                                    &CLEAR,
                                    false,
                                    Action::DeleteHighlight(i),
                                )
                                .size(22., 24.),
                            ),
                    )
                    .child(
                        rune::row()
                            .w_full()
                            .px(6.)
                            .py(3.)
                            .radius(4.)
                            .fill(c(color).alpha(if r.enabled { 0.14 } else { 0.06 }))
                            .child(
                                preview(&r.pattern, if r.enabled { color } else { MUTED })
                                    .key(format!("hl-preview-{}", r.id))
                                    .grow(1.),
                            ),
                    ),
            );
        body = body.child(with_drop_bar(m, "hl", pos, card));
    }
    body
}
