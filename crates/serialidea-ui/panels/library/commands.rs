use super::*;
use serialidea_core::settings::CommandPreset;

fn command_editor(m: &mut Model, i: Option<usize>) {
    let (name, group, payload, wire) = if let Some(i) = i {
        let Some(c) = m.commands.get(i) else { return };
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
            "常用指令",
            t.input.text.as_str(),
            (t.cfg.send_mode, t.cfg.checksum, t.cfg.ending),
        )
    };
    let mut e = Editor::new(i, &[name, group, payload]);
    e.wire = Some(wire);
    m.open_library_form(e);
}

fn groups<'a>(commands: &'a [CommandPreset], query: &str) -> Vec<(&'a str, Vec<usize>)> {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, c) in commands.iter().enumerate() {
        if !matches(query, &[&c.group, &c.name, &c.payload, mode_name(c.mode)]) {
            continue;
        }
        let group = if c.group.is_empty() {
            "未分组"
        } else {
            &c.group
        };
        if let Some((_, list)) = groups.iter_mut().find(|(name, _)| *name == group) {
            list.push(i);
        } else {
            groups.push((group, vec![i]));
        }
    }
    groups
}

pub fn commands(m: &Model) -> El {
    if let Some(e) = active_form(m) {
        return form(
            e,
            &["指令名称", "分组（可空）", "发送内容"],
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
        "名称、分组、内容或模式",
    ));
    let search = query(m);
    let groups = groups(&m.commands, &search);
    let first: Vec<_> = groups.iter().map(|(_, list)| list[0]).collect();
    if groups.is_empty() {
        body = body.child(small(
            if search.is_empty() {
                "尚未保存指令"
            } else {
                "没有匹配的指令"
            },
            MUTED,
        ));
    }
    for (pos, (group, list)) in groups.into_iter().enumerate() {
        let collapsed = search.is_empty()
            && m.editor
                .as_ref()
                .is_some_and(|e| e.collapsed_groups.contains(group));
        let name = group.to_owned();
        let mut header = button(format!("group-{}", first[pos]), group, false)
            .px(2.)
            .gap(4.)
            .min_w(0.)
            .grow(1.)
            .help(group)
            .child(glyph(
                if collapsed { &FOLDER } else { &CHEVRON_DOWN },
                14.,
                ACCENT,
            ))
            .child(small(group, TEXT).min_w(0.).grow(1.))
            .child(code(list.len().to_string(), MUTED));
        if search.is_empty() {
            header = header.on_press(move |s: &mut Workbench| {
                let set = &mut s.model.editor.get_or_insert_default().collapsed_groups;
                if !set.remove(&name) {
                    set.insert(name.clone());
                }
                s.model.close_library_form();
            });
        }
        body = body
            .child(hline().key(format!("group-divider-{}", first[pos])))
            .child(
                line()
                    .key(format!("group-row-{}", first[pos]))
                    .child(header)
                    .child(order("group", &first, pos, Action::MoveGroup)),
            );
        if collapsed {
            continue;
        }
        for (position, &i) in list.iter().enumerate() {
            let cmd = &m.commands[i];
            let load = button(format!("command-{i}"), &cmd.name, false)
                .px(3.)
                .gap(4.)
                .grow(1.)
                .min_w(0.)
                .child(small(&cmd.name, TEXT).min_w(0.).grow(1.))
                .child(code(mode_name(cmd.mode), ACCENT))
                .help(format!(
                    "{} · {}\n{}",
                    cmd.name,
                    wire_label(cmd.mode, cmd.checksum, cmd.ending),
                    cmd.payload
                ))
                .on_press(move |s: &mut Workbench| s.dispatch(Action::UseCommand(i, false)));
            body = body.child(
                col()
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
                            .child(order("command", &list, position, Action::MoveCommand))
                            .child(
                                tool(&format!("edit-command-{i}"), "编辑指令", &PEN, false)
                                    .on_press(move |s: &mut Workbench| {
                                        command_editor(&mut s.model, Some(i))
                                    }),
                            )
                            .child(tool_action(
                                &format!("del-command-{i}"),
                                "删除指令",
                                &CLEAR,
                                false,
                                Action::DeleteCommand(i),
                            )),
                    ),
            );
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
                .child(small("右键保存当前输入", MUTED)),
        )
        .child(small("Ctrl+数字载入 · 加 Shift 直发", MUTED));
    for (row, values) in m.tab().cfg.presets.chunks(4).enumerate() {
        let mut line = line().gap(3.);
        for (column, value) in values.iter().enumerate() {
            let i = row * 4 + column;
            let n = i + 1;
            let saved = !value.is_empty();
            let title = if saved { value } else { "空槽位" };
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
                            .help(format!("Ctrl+{n} 载入 · Ctrl+Shift+{n} 直发\n{title}"))
                            .child(code(format!("#{n}"), if saved { GREEN } else { MUTED }))
                            .on_press(move |s: &mut Workbench| s.dispatch(Action::Slot(i, false)))
                            .on_secondary_press(move |s: &mut Workbench, _, _| store_slot(s, i)),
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
