use super::*;
use serialidea_core::settings::{CommandPreset, DEFAULT_COMMAND_GROUP};
use std::time::{Duration, Instant};

fn command_editor(m: &mut Model, i: Option<usize>) {
    let (name, group, payload, wire, shortcut_slot) = if let Some(i) = i {
        let Some(c) = m.commands.get(i) else { return };
        (
            c.name.as_str(),
            c.group.as_str(),
            c.payload.as_str(),
            (c.mode, c.checksum, c.ending),
            c.shortcut_slot,
        )
    } else {
        let t = m.tab();
        (
            "",
            "",
            t.input.text.as_str(),
            (t.cfg.send_mode, t.cfg.checksum, t.cfg.ending),
            None,
        )
    };
    let mut e = Editor::new(i, &[name, group, payload]);
    e.owner = "commands";
    e.wire = Some(wire);
    e.shortcut_slot = shortcut_slot;
    m.open_library_form(e);
}

fn groups<'a>(commands: &'a [CommandPreset], query: &str) -> Vec<(&'a str, Vec<usize>)> {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, c) in commands.iter().enumerate() {
        if !matches(query, &[&c.group, &c.name, &c.payload, mode_name(c.mode)]) {
            continue;
        }
        let group = if c.group.is_empty() {
            DEFAULT_COMMAND_GROUP
        } else {
            &c.group
        };
        if let Some((_, list)) = groups.iter_mut().find(|(name, _)| *name == group) {
            list.push(i);
        } else {
            groups.push((group, vec![i]));
        }
    }
    // Keep the built-in default command set permanently visible when not filtering.
    if query.is_empty()
        && !groups
            .iter()
            .any(|(name, _)| *name == DEFAULT_COMMAND_GROUP)
    {
        groups.insert(0, (DEFAULT_COMMAND_GROUP, Vec::new()));
    }
    groups
}

pub fn commands(m: &Model) -> El {
    if let Some(e) = active_form_for(m, "commands") {
        return form(
            m,
            e,
            &["指令名称", "指令集（留空归入默认指令集）", "发送内容"],
            &[],
            "",
            Action::SaveCommand,
        );
    }
    let mut body = scroll_panel().gap(5.).child(toolbar(
        m,
        pill("add-command", "＋  新建指令", true)
            .help("带入发送器的内容、模式、校验及结束符")
            .on_press(|s: &mut Workbench| command_editor(&mut s.model, None)),
        "名称、指令集、内容或模式",
    ));
    let search = query(m);
    let groups = groups(&m.commands, &search);
    let sortable_first: Vec<usize> = groups
        .iter()
        .filter_map(|(_, list)| list.first().copied())
        .collect();
    if groups.is_empty() {
        body = body.child(small("没有匹配的指令", MUTED));
    }
    let mut sortable_pos = 0usize;
    for (group, list) in groups {
        let first_idx = list.first().copied();
        let group_key = match first_idx {
            Some(i) => format!("group-{i}"),
            None => "group-default".into(),
        };
        let collapsed = search.is_empty()
            && !m
                .editor
                .as_ref()
                .is_some_and(|e| e.expanded_groups.contains(group));
        let name = group.to_owned();
        let mut header = button(&group_key, group, false)
            .px(2.)
            .gap(4.)
            .min_w(0.)
            .grow(1.)
            .help(if group == DEFAULT_COMMAND_GROUP {
                "默认指令集（常驻，不可删除）"
            } else {
                group
            })
            .child(glyph(
                if collapsed { &FOLDER } else { &CHEVRON_DOWN },
                14.,
                ACCENT,
            ))
            .child(small(group, TEXT).min_w(0.).grow(1.))
            .child(code(list.len().to_string(), MUTED));
        if search.is_empty() {
            header = header.on_press(move |s: &mut Workbench| {
                let set = &mut s.model.editor.get_or_insert_default().expanded_groups;
                if !set.remove(&name) {
                    set.insert(name.clone());
                }
                s.model.close_library_form();
            });
        }
        let renaming = m
            .group_rename
            .as_ref()
            .filter(|(is_reply, old, _)| !*is_reply && old == group);
        let group_el = if let Some((_, _, edit)) = renaming {
            if first_idx.is_some() {
                sortable_pos += 1;
            }
            line()
                .key(format!("group-row-{group_key}"))
                .child(group_rename_bar(false, group, edit))
        } else {
            let mut group_row = line().key(format!("group-row-{group_key}")).child(header);
            if let Some(first) = first_idx {
                if group != DEFAULT_COMMAND_GROUP {
                    let rename_target = group.to_owned();
                    group_row = group_row.child(
                        tool(
                            &format!("rename-group-{first}"),
                            "重命名指令集",
                            &PEN,
                            false,
                        )
                        .size(22., 24.)
                        .on_press(move |s: &mut Workbench, tx: &mut Tx| {
                            s.model.group_rename = Some((
                                false,
                                rename_target.clone(),
                                rune::TextEdit::new(&rename_target),
                            ));
                            tx.focus("group-rename-input", true);
                        }),
                    );
                }
                let pos = sortable_pos;
                sortable_pos += 1;
                group_row = group_row.child(drag_handle(
                    m,
                    "group",
                    &sortable_first,
                    pos,
                    34.,
                    Action::MoveGroup,
                ));
                with_drop_bar(m, "group", pos, group_row)
            } else {
                group_row
            }
        };
        body = body
            .child(hline().key(format!("group-divider-{group_key}")))
            .child(group_el);
        if collapsed {
            continue;
        }
        if list.is_empty() {
            body = body.child(
                small("暂无指令，新建指令留空指令集即归入此处", MUTED)
                    .key("default-group-empty")
                    .px(6.)
                    .py(2.),
            );
            continue;
        }
        for (position, &i) in list.iter().enumerate() {
            let cmd = &m.commands[i];
            let mut load = button(format!("command-{i}"), &cmd.name, false)
                .px(3.)
                .gap(4.)
                .grow(1.)
                .min_w(0.)
                .child(small(&cmd.name, TEXT).min_w(0.).grow(1.));
            if let Some(slot) = cmd.shortcut_slot {
                load = load.child(
                    code(format!("Ctrl+{slot}"), GREEN)
                        .px(4.)
                        .radius(3.)
                        .fill(c(GREEN).alpha(0.14)),
                );
            }
            load = load
                .child(code(mode_name(cmd.mode), ACCENT))
                .help(format!(
                    "{} · {}{}\n{}",
                    cmd.name,
                    wire_label(cmd.mode, cmd.checksum, cmd.ending),
                    cmd.shortcut_slot
                        .map_or(String::new(), |n| format!(" · Ctrl+{n}")),
                    cmd.payload
                ))
                .on_press(move |s: &mut Workbench| s.dispatch(Action::UseCommand(i, false)));
            let row_el = col()
                .key(format!("command-row-{}", cmd.id))
                .w_full()
                .child(line().gap(1.).child(load).child(tool_action(
                    &format!("send-command-{i}"),
                    "直接发送",
                    &PLAY,
                    true,
                    Action::UseCommand(i, true),
                )))
                .child(
                    line()
                        .gap(1.)
                        .child(preview(&cmd.payload, MUTED).grow(1.))
                        .child(drag_handle(
                            m,
                            "command",
                            &list,
                            position,
                            54.,
                            Action::MoveCommand,
                        ))
                        .child(
                            tool(&format!("edit-command-{i}"), "编辑指令", &PEN, false).on_press(
                                move |s: &mut Workbench| command_editor(&mut s.model, Some(i)),
                            ),
                        )
                        .child(tool_action(
                            &format!("del-command-{i}"),
                            "删除指令",
                            &CLEAR,
                            false,
                            Action::DeleteCommand(i),
                        )),
                );
            body = body.child(with_drop_bar(m, "command", position, row_el));
        }
    }
    col()
        .w_full()
        .min_h(0.)
        .grow(1.)
        .child(body.key("commands-list"))
        .child(slots(m))
}

fn store_slot(s: &mut Workbench, i: usize) {
    if s.model.tab().input.text.is_empty() {
        s.model.note = "发送内容为空，无法保存预设".into();
    } else {
        s.dispatch(Action::StoreSlot(i));
    }
}

fn slot_secondary_click(s: &mut Workbench, i: usize) {
    let now = Instant::now();
    let occupied = s.model.bound_command_for_slot(i).is_some()
        || !s
            .model
            .tab()
            .cfg
            .presets
            .get(i)
            .is_none_or(String::is_empty);
    let is_double = s.model.shell.last_slot_rclick.is_some_and(|(last_i, at)| {
        last_i == i && now.saturating_duration_since(at) <= Duration::from_millis(450)
    });
    if is_double && occupied {
        s.model.shell.last_slot_rclick = None;
        s.dispatch(Action::ClearSlot(i));
        return;
    }
    s.model.shell.last_slot_rclick = Some((i, now));
    if !s.model.tab().input.text.is_empty() {
        s.dispatch(Action::StoreSlot(i));
    } else if occupied {
        s.model.note = format!("再次右键可清除槽位 #{}（或输入内容后右键保存）", i + 1);
    } else {
        s.model.note = "发送内容为空，无法保存预设".into();
    }
}

fn slots(m: &Model) -> El {
    let mut footer = col()
        .key("quick-slots")
        .w_full()
        .padding(8.)
        .gap(4.)
        .fill(c(HEADER))
        .child(
            line()
                .gap(3.)
                .child(bold("快捷槽位"))
                .child(spacer())
                .child(small("右键存 · 右键双击清", MUTED)),
        )
        .child(small("Ctrl+数字载入 · 加 Shift 直发", MUTED));
    for (row, values) in m.tab().cfg.presets.chunks(4).enumerate() {
        let mut line = line().gap(3.);
        for (column, value) in values.iter().enumerate() {
            let i = row * 4 + column;
            let n = i + 1;
            let bound = m.bound_command_for_slot(i).map(|(_, c)| c);
            let saved = bound.is_some() || !value.is_empty();
            let help_body = if let Some(cmd) = bound {
                format!(
                    "已绑定指令：{}\n{} · {}",
                    cmd.name,
                    wire_label(cmd.mode, cmd.checksum, cmd.ending),
                    cmd.payload
                )
            } else if !value.is_empty() {
                value.clone()
            } else {
                "空槽位（可在指令编辑中绑定或右键保存当前输入）".into()
            };
            let badge_color = if bound.is_some() {
                ACCENT
            } else if !value.is_empty() {
                GREEN
            } else {
                MUTED
            };
            line = line.child(
                rune::row()
                    .key(format!("slot-cell-{i}"))
                    .grow(1.)
                    .min_w(0.)
                    .gap(1.)
                    .radius(5.)
                    .fill(c(INPUT))
                    .child(
                        button(format!("slot-{i}"), format!("载入槽位 {n}"), saved)
                            .px(0.)
                            .min_w(0.)
                            .grow(1.)
                            .help(format!(
                                "Ctrl+{n} 载入 · Ctrl+Shift+{n} 直发 · 右键双击清除\n{help_body}"
                            ))
                            .child(code(format!("#{n}"), badge_color))
                            .on_press(move |s: &mut Workbench| s.dispatch(Action::Slot(i, false)))
                            .on_secondary_press(move |s: &mut Workbench, _, _| {
                                slot_secondary_click(s, i)
                            }),
                    )
                    .child(
                        tool(
                            &format!("store-{i}"),
                            &format!("保存到槽位 {n}"),
                            &SAVE,
                            false,
                        )
                        .size(21., 27.)
                        .on_press(move |s: &mut Workbench| store_slot(s, i)),
                    ),
            );
        }
        footer = footer.child(line);
    }
    footer
}
