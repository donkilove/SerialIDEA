use super::*;
use crate::workbench::shell::Popup;
use rune::{Align, ScrollSpec, Side, TextEdit, text_input};
use serialidea_core::settings::{DEFAULT_COMMAND_GROUP, DEFAULT_RULE_GROUP};

const DATA_MODES: [(char, &str); 3] = [('T', "UTF-8"), ('H', "HEX"), ('D', "DEC")];

fn form_dropdown(key: &'static str, title: &str, text: &str, open: bool, popup: Popup) -> El {
    button(key, format!("{title} {text}"), open)
        .h(30.)
        .min_w(0.)
        .px(8.)
        .radius(5.)
        .fill(c(INPUT))
        .border(1., c(if open { ACCENT } else { BORDER }))
        .help(format!("选择{title}"))
        .child(label(text, TEXT).min_w(0.).shrink())
        .child(spacer())
        .child(glyph(&CHEVRON_DOWN, 13., if open { ACCENT } else { MUTED }))
        .on_press(move |s: &mut Workbench| {
            let same = matches!(
                (&s.model.shell.popup, &popup),
                (Some(Popup::FormGroup), Popup::FormGroup)
                    | (Some(Popup::FormWireMode), Popup::FormWireMode)
                    | (Some(Popup::FormWireEnding), Popup::FormWireEnding)
                    | (Some(Popup::FormWireCheck), Popup::FormWireCheck)
                    | (Some(Popup::FormShortcut), Popup::FormShortcut)
                    | (Some(Popup::FormChoice), Popup::FormChoice)
            );
            s.model.shell.popup = if same { None } else { Some(popup.clone()) };
        })
}

fn wire_controls(m: &Model, ed: &Editor, mode: char, checksum: char, ending: usize) -> El {
    let check = CHECKSUMS
        .iter()
        .find(|v| v.0 == checksum)
        .map_or("选择校验", |v| v.1);
    let end = ENDINGS.get(ending).copied().unwrap_or("选择结束符");
    let mut controls = col()
        .w_full()
        .gap(5.)
        .child(
            line()
                .gap(6.)
                .child(
                    form_dropdown(
                        "wire-mode",
                        "数据类型",
                        mode_name(mode),
                        matches!(m.shell.popup, Some(Popup::FormWireMode)),
                        Popup::FormWireMode,
                    )
                    .grow(1.),
                )
                .child(
                    form_dropdown(
                        "wire-ending",
                        "结束符",
                        end,
                        matches!(m.shell.popup, Some(Popup::FormWireEnding)),
                        Popup::FormWireEnding,
                    )
                    .grow(1.),
                ),
        )
        .child(
            form_dropdown(
                "wire-check",
                "校验方式",
                check,
                matches!(m.shell.popup, Some(Popup::FormWireCheck)),
                Popup::FormWireCheck,
            )
            .w_full(),
        );
    if ed.step && ed.index.is_none() {
        controls = controls.child(pill("step-from-input", "从发送器带入", false).on_press(
            |s: &mut Workbench| {
                let t = s.model.tab();
                let wire = (t.cfg.send_mode, t.cfg.checksum, t.cfg.ending);
                let text = t.input.text.to_string();
                let editor = s.model.editor.as_mut().unwrap();
                editor.fields[1].replace_text_recorded(text);
                editor.wire = Some(wire);
                editor.error.clear();
            },
        ));
    }
    controls
}

pub(super) fn form(
    m: &Model,
    ed: &Editor,
    labels: &[&str],
    choices: &[&str],
    option: &str,
    save: Action,
) -> El {
    let is_command = matches!(save, Action::SaveCommand);
    let has_group_combo = matches!(save, Action::SaveCommand | Action::SaveRule);
    let payload = match save {
        Action::SaveCommand => Some(2),
        Action::SaveRule => Some(3),
        Action::AddStep => Some(1),
        _ => None,
    };
    let mut fields = scroll_panel().key("form").gap(6.).padding(10.);
    for (i, name) in labels.iter().enumerate() {
        if has_group_combo && i == 1 {
            let open = matches!(m.shell.popup, Some(Popup::FormGroup));
            let default_group = if is_command {
                DEFAULT_COMMAND_GROUP
            } else {
                DEFAULT_RULE_GROUP
            };
            let combo_label = if is_command {
                "选择已有指令集"
            } else {
                "选择已有规则集"
            };
            let group_input = field("field-1", &ed.fields[1], default_group)
                .h(30.)
                .grow(1.)
                .min_w(0.)
                .label(*name)
                .on_edit(|s: &mut Workbench| {
                    let e = s.model.editor.as_mut().unwrap();
                    e.error.clear();
                    &mut e.fields[1]
                });
            let trigger = button("field-group-options", combo_label, open)
                .size(30., 30.)
                .px(0.)
                .center()
                .fill(c(INPUT))
                .border(1., c(if open { ACCENT } else { BORDER }))
                .help(if is_command {
                    "从已有指令集中快速选择"
                } else {
                    "从已有规则集中快速选择"
                })
                .child(glyph(&CHEVRON_DOWN, 13., if open { ACCENT } else { MUTED }))
                .on_press(|s: &mut Workbench| {
                    s.model.shell.popup = if matches!(s.model.shell.popup, Some(Popup::FormGroup)) {
                        None
                    } else {
                        Some(Popup::FormGroup)
                    };
                });
            fields = fields.child(small(*name, MUTED)).child(
                rune::row()
                    .key("field-group-row")
                    .center_y()
                    .gap(4.)
                    .w_full()
                    .child(group_input)
                    .child(trigger),
            );
            continue;
        }
        let input = if Some(i) == payload {
            text_input(&ed.fields[i], BODY)
                .key(format!("field-{i}"))
                .h(54.)
                .padding(7.)
                .indent_with_tab(false)
                .radius(5.)
                .color(c(TEXT))
                .fill(c(INPUT))
                .border(1., c(BORDER))
                .placeholder(*name, c(MUTED))
        } else {
            field(format!("field-{i}"), &ed.fields[i], name)
        };
        fields = fields
            .child(small(*name, MUTED))
            .child(
                input
                    .w_full()
                    .label(*name)
                    .on_edit(move |s: &mut Workbench| {
                        let e = s.model.editor.as_mut().unwrap();
                        e.error.clear();
                        &mut e.fields[i]
                    }),
            );
        if Some(i) == payload
            && let Some((mode, checksum, ending)) = ed.wire
        {
            fields = fields.child(wire_controls(m, ed, mode, checksum, ending));
            if is_command {
                let slot_text = match ed.shortcut_slot {
                    Some(n) => format!("#{n} · Ctrl+{n}"),
                    None => "不绑定".into(),
                };
                fields = fields.child(small("快捷键（可选）", MUTED)).child(
                    form_dropdown(
                        "wire-shortcut",
                        "快捷键",
                        &slot_text,
                        matches!(m.shell.popup, Some(Popup::FormShortcut)),
                        Popup::FormShortcut,
                    )
                    .w_full(),
                );
            }
        }
        let choice_field = match save {
            Action::SaveRule | Action::AddStep => 2,
            _ => 0,
        };
        if i == choice_field && !choices.is_empty() {
            let title = match save {
                Action::SaveRule => "接收匹配",
                Action::AddStep => "期望匹配",
                _ => "高亮颜色",
            };
            let value = choices.get(ed.mode).copied().unwrap_or("请选择");
            fields = fields.child(small(title, MUTED)).child(
                form_dropdown(
                    "edit-mode",
                    title,
                    value,
                    matches!(m.shell.popup, Some(Popup::FormChoice)),
                    Popup::FormChoice,
                )
                .w_full(),
            );
        }
    }
    if !option.is_empty() {
        fields = fields.child(check("edit-option", option, ed.option).on_press(
            |s: &mut Workbench| {
                let e = s.model.editor.as_mut().unwrap();
                e.option = !e.option;
            },
        ));
    }
    if !ed.error.is_empty() {
        fields = fields.child(
            rune::text(
                ed.error
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(90)
                    .collect::<String>(),
            )
            .key("edit-error")
            .font(SMALL)
            .color(c(RED))
            .w_full()
            .wrap()
            .wrap_anywhere()
            .help(ed.error.clone()),
        );
    }
    fields = fields.child(hline()).child(
        line()
            .gap(6.)
            .child(primary("submit-edit", "保存", &CHECK, save, true).grow(1.))
            .child(
                pill("cancel-edit", "取消", false)
                    .h(33.)
                    .on_press(|s: &mut Workbench| {
                        s.model.shell.dismiss_popup();
                        s.model.close_library_form();
                        s.model.note.clear();
                    }),
            ),
    );
    fields
}

pub(crate) fn form_menu(m: &Model, popup: &Popup) -> El {
    let dismiss = |s: &mut Workbench| s.model.shell.dismiss_popup();
    let Some(ed) = m.editor.as_ref().filter(|e| e.is_form()) else {
        return rune::el();
    };
    match popup {
        Popup::FormGroup => {
            let is_reply = m.layout.left_panel.as_deref() == Some("autoreply");
            let default_group = if is_reply {
                DEFAULT_RULE_GROUP
            } else {
                DEFAULT_COMMAND_GROUP
            };
            let title = if is_reply {
                "选择规则集"
            } else {
                "选择指令集"
            };
            let current = ed.fields.get(1).map(|f| f.text.trim()).unwrap_or("");
            let mut names = vec![default_group.to_owned()];
            if is_reply {
                for r in &m.rules {
                    if !r.group.is_empty() && !names.iter().any(|n| n == &r.group) {
                        names.push(r.group.clone());
                    }
                }
            } else {
                for c in &m.commands {
                    if !c.group.is_empty() && !names.iter().any(|n| n == &c.group) {
                        names.push(c.group.clone());
                    }
                }
            }
            let mut list = col()
                .key("form-group-list")
                .w_full()
                .max_h(220.)
                .gap(2.)
                .scroll(ScrollSpec::default());
            for (idx, group) in names.into_iter().enumerate() {
                let active = (current.is_empty() && group == default_group) || current == group;
                let value = group.clone();
                let mut item = button(format!("form-group-{idx}"), &group, active)
                    .w_full()
                    .h(28.)
                    .child(
                        small(&group, if active { TEXT } else { SOFT })
                            .min_w(0.)
                            .grow(1.),
                    )
                    .child(spacer());
                if active {
                    item = item.child(glyph(&CHECK, 14., ACCENT));
                }
                list = list.child(item.on_press(move |s: &mut Workbench| {
                    if let Some(e) = s.model.editor.as_mut()
                        && let Some(field) = e.fields.get_mut(1)
                    {
                        *field = TextEdit::new(&value);
                        e.error.clear();
                    }
                    s.model.shell.dismiss_popup();
                }));
            }
            popover("form-group-menu", title)
                .anchored("field-group-row", Side::Bottom, Align::End, 4.)
                .w(210.)
                .modal(true, dismiss)
                .child(line().h(26.).px(8.).child(bold(title)))
                .child(hline())
                .child(list)
        }
        Popup::FormWireMode => {
            let current = ed.wire.map(|w| w.0).unwrap_or('T');
            let mut menu = popover("form-wire-mode-menu", "数据类型")
                .anchored("wire-mode", Side::Bottom, Align::Start, 4.)
                .w(136.)
                .modal(true, dismiss)
                .child(line().h(26.).px(8.).child(bold("数据类型")))
                .child(hline());
            for (code_ch, name) in DATA_MODES {
                let active = current == code_ch;
                let mut item = button(format!("wire-mode-{code_ch}"), name, active)
                    .w_full()
                    .h(28.)
                    .child(small(name, if active { TEXT } else { SOFT }))
                    .child(spacer());
                if active {
                    item = item.child(glyph(&CHECK, 14., ACCENT));
                }
                menu = menu.child(item.on_press(move |s: &mut Workbench| {
                    if let Some(e) = s.model.editor.as_mut()
                        && let Some(wire) = e.wire.as_mut()
                    {
                        if wire.0 != code_ch {
                            wire.0 = code_ch;
                            wire.2 = usize::from(code_ch == 'T');
                        }
                        e.error.clear();
                    }
                    s.model.shell.dismiss_popup();
                }));
            }
            menu
        }
        Popup::FormWireEnding => {
            let current = ed.wire.map(|w| w.2).unwrap_or(0);
            let mut menu = popover("form-wire-ending-menu", "结束符")
                .anchored("wire-ending", Side::Bottom, Align::End, 4.)
                .w(148.)
                .modal(true, dismiss)
                .child(line().h(26.).px(8.).child(bold("行结束符")))
                .child(hline());
            for (idx, &name) in ENDINGS.iter().enumerate() {
                let active = current == idx;
                let mut item = button(format!("wire-ending-{idx}"), name, active)
                    .w_full()
                    .h(28.)
                    .child(small(name, if active { TEXT } else { SOFT }))
                    .child(spacer());
                if active {
                    item = item.child(glyph(&CHECK, 14., ACCENT));
                }
                menu = menu.child(item.on_press(move |s: &mut Workbench| {
                    if let Some(e) = s.model.editor.as_mut()
                        && let Some(wire) = e.wire.as_mut()
                    {
                        wire.2 = idx;
                        e.error.clear();
                    }
                    s.model.shell.dismiss_popup();
                }));
            }
            menu
        }
        Popup::FormWireCheck => {
            let current = ed.wire.map(|w| w.1).unwrap_or('N');
            let mut list = col()
                .key("form-wire-check-list")
                .w_full()
                .max_h(240.)
                .gap(2.)
                .scroll(ScrollSpec::default());
            for (id, name) in CHECKSUMS {
                let active = current == id;
                let mut item = button(format!("wire-check-{id}"), name, active)
                    .w_full()
                    .h(28.)
                    .child(small(name, if active { TEXT } else { SOFT }))
                    .child(spacer());
                if active {
                    item = item.child(glyph(&CHECK, 14., ACCENT));
                }
                list = list.child(item.on_press(move |s: &mut Workbench| {
                    if let Some(e) = s.model.editor.as_mut()
                        && let Some(wire) = e.wire.as_mut()
                    {
                        wire.1 = id;
                        e.error.clear();
                    }
                    s.model.shell.dismiss_popup();
                }));
            }
            popover("form-wire-check-menu", "校验方式")
                .anchored("wire-check", Side::Bottom, Align::Start, 4.)
                .w(188.)
                .modal(true, dismiss)
                .child(line().h(26.).px(8.).child(bold("校验方式")))
                .child(hline())
                .child(list)
        }
        Popup::FormShortcut => {
            let current = ed.shortcut_slot;
            let editing_id = ed
                .index
                .and_then(|i| m.commands.get(i))
                .map(|c| c.id.as_str());
            let mut list = col()
                .key("form-shortcut-list")
                .w_full()
                .max_h(250.)
                .gap(2.)
                .scroll(ScrollSpec::default());
            let mut none_item = button("wire-shortcut-none", "不绑定", current.is_none())
                .w_full()
                .h(28.)
                .child(small("不绑定", if current.is_none() { TEXT } else { SOFT }))
                .child(spacer());
            if current.is_none() {
                none_item = none_item.child(glyph(&CHECK, 14., ACCENT));
            }
            list = list.child(none_item.on_press(|s: &mut Workbench| {
                if let Some(e) = s.model.editor.as_mut() {
                    e.shortcut_slot = None;
                }
                s.model.shell.dismiss_popup();
            }));
            for slot in 1u8..=8 {
                let active = current == Some(slot);
                let occupant = m
                    .commands
                    .iter()
                    .find(|c| c.shortcut_slot == Some(slot) && Some(c.id.as_str()) != editing_id)
                    .map(|c| c.name.as_str());
                let title = format!("#{slot} · Ctrl+{slot}");
                let mut item = button(format!("wire-shortcut-{slot}"), &title, active)
                    .w_full()
                    .h(28.)
                    .gap(6.)
                    .child(small(&title, if active { TEXT } else { SOFT }));
                if let Some(name) = occupant {
                    item = item.child(small(name, MUTED).min_w(0.).grow(1.));
                } else {
                    item = item.child(spacer());
                }
                if active {
                    item = item.child(glyph(&CHECK, 14., ACCENT));
                }
                list = list.child(item.on_press(move |s: &mut Workbench| {
                    if let Some(e) = s.model.editor.as_mut() {
                        e.shortcut_slot = Some(slot);
                    }
                    s.model.shell.dismiss_popup();
                }));
            }
            popover("form-shortcut-menu", "绑定快捷槽位")
                .anchored("wire-shortcut", Side::Bottom, Align::Start, 4.)
                .w(214.)
                .modal(true, dismiss)
                .child(line().h(26.).px(8.).child(bold("绑定快捷槽位")))
                .child(hline())
                .child(list)
        }
        Popup::FormChoice => {
            let is_hl = ed.owner == "highlights" || (ed.owner.is_empty() && ed.fields.len() == 1);
            let (title, choices): (&str, &[&str]) = if is_hl {
                ("高亮颜色", &rules::COLORS)
            } else {
                ("匹配方式", &MATCH)
            };
            let mut menu = popover("form-choice-menu", title)
                .anchored("edit-mode", Side::Bottom, Align::Start, 4.)
                .w(156.)
                .modal(true, dismiss)
                .child(line().h(26.).px(8.).child(bold(title)))
                .child(hline());
            for (idx, &name) in choices.iter().enumerate() {
                let active = ed.mode == idx;
                let mut item = button(format!("edit-mode-{idx}"), name, active)
                    .w_full()
                    .h(28.);
                if is_hl
                    && let Some(color_key) = Editor::COLORS.get(idx)
                    && let Some(hc) = serialidea_core::highlight::HighlightColor::parse(color_key)
                {
                    item = item.child(dot(highlight(hc)));
                }
                item = item
                    .child(small(name, if active { TEXT } else { SOFT }))
                    .child(spacer());
                if active {
                    item = item.child(glyph(&CHECK, 14., ACCENT));
                }
                menu = menu.child(item.on_press(move |s: &mut Workbench| {
                    if let Some(e) = s.model.editor.as_mut() {
                        e.mode = idx;
                        e.error.clear();
                    }
                    s.model.shell.dismiss_popup();
                }));
            }
            menu
        }
        _ => rune::el(),
    }
}
