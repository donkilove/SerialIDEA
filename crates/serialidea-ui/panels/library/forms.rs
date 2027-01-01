use super::*;
use rune::text_input;

fn wire_controls(ed: &Editor, mode: char, checksum: char, ending: usize) -> El {
    let check = CHECKSUMS.iter().position(|v| v.0 == checksum);
    let mut controls = col()
        .w_full()
        .gap(3.)
        .child(
            line()
                .gap(3.)
                .child(
                    pill("wire-mode", mode_name(mode), true)
                        .help("切换发送模式")
                        .on_press(|s: &mut Workbench| {
                            let editor = s.model.editor.as_mut().unwrap();
                            let wire = editor.wire.as_mut().unwrap();
                            wire.0 = match wire.0 {
                                'T' => 'H',
                                'H' => 'D',
                                _ => 'T',
                            };
                            wire.2 = usize::from(wire.0 == 'T');
                            editor.error.clear();
                        }),
                )
                .child(
                    pill(
                        "wire-ending",
                        ENDINGS.get(ending).copied().unwrap_or("选择结束符"),
                        false,
                    )
                    .help("切换结束符")
                    .on_press(|s: &mut Workbench| {
                        let editor = s.model.editor.as_mut().unwrap();
                        let wire = editor.wire.as_mut().unwrap();
                        wire.2 = if wire.2 >= ENDINGS.len() - 1 {
                            0
                        } else {
                            wire.2 + 1
                        };
                        editor.error.clear();
                    }),
                ),
        )
        .child(
            pill(
                "wire-check",
                check.map_or("选择校验", |i| CHECKSUMS[i].1),
                checksum != 'N',
            )
            .help("切换校验方式")
            .on_press(move |s: &mut Workbench| {
                let editor = s.model.editor.as_mut().unwrap();
                let next = check.map_or(0, |i| (i + 1) % CHECKSUMS.len());
                editor.wire.as_mut().unwrap().1 = CHECKSUMS[next].0;
                editor.error.clear();
            }),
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
    ed: &Editor,
    labels: &[&str],
    choices: &[&str],
    option: &str,
    save: Action,
) -> El {
    let payload = match save {
        Action::SaveCommand | Action::SaveRule => Some(2),
        Action::AddStep => Some(1),
        _ => None,
    };
    let mut fields = scroll_panel().key("form").gap(5.).padding(10.);
    for (i, name) in labels.iter().enumerate() {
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
            fields = fields.child(wire_controls(ed, mode, checksum, ending));
        }
        let choice_field = match save {
            Action::SaveRule => 1,
            Action::AddStep => 2,
            _ => 0,
        };
        if i == choice_field && !choices.is_empty() {
            let count = choices.len();
            let title = match save {
                Action::SaveRule => "接收匹配",
                Action::AddStep => "期望匹配",
                _ => "高亮颜色",
            };
            let value = choices.get(ed.mode).copied().unwrap_or("请选择");
            fields = fields.child(
                pill("edit-mode", format!("{title} · {value}"), true)
                    .help("点击切换")
                    .on_press(move |s: &mut Workbench| {
                        let e = s.model.editor.as_mut().unwrap();
                        e.mode = if e.mode >= count - 1 { 0 } else { e.mode + 1 };
                        e.error.clear();
                    }),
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

    // Keep errors and save/cancel reachable even on a short workbench.
    let mut footer = col().w_full().padding(9.).gap(5.).fill(c(HEADER));
    if !ed.error.is_empty() {
        footer = footer.child(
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
    col().grow(1.).min_h(0.).w_full().child(fields).child(
        footer.child(
            line()
                .child(primary("submit-edit", "保存", &CHECK, save, true).grow(1.))
                .child(
                    pill("cancel-edit", "取消", false).on_press(|s: &mut Workbench| {
                        s.model.close_library_form();
                        s.model.note.clear();
                    }),
                ),
        ),
    )
}
