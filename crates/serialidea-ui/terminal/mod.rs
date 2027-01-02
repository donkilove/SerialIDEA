mod clipboard;
mod filter;
mod interaction;
mod packet;
mod raw;
pub(crate) mod state;
#[cfg(test)]
mod tests;
use crate::{
    Action, FileTask, Model, Status, Workbench,
    components::{icons::*, *},
    theme::*,
};
pub(crate) use interaction::toggle_follow;
use interaction::{ROW_HEIGHT, navigate};
use rune::{DragAutoScroll, El, ScrollSpec, TextEdit, Tx, col};
use rune_kit::{Kit, ScrollBar};

pub fn search(s: &mut Workbench, tx: &mut Tx) {
    let t = s.model.tab_mut();
    t.interaction.expanded = None;
    t.search_open = !t.search_open;
    if t.search_open {
        tx.focus("filter", false);
    } else {
        clear_query(t);
        tx.blur();
    }
}

fn clear_query(t: &mut state::Tab) {
    t.search = TextEdit::default();
    t.regex = false;
    t.sync_filter(true);
}

fn restore_all() -> El {
    pill("restore-all", "恢复显示全部", true)
        .help("清空关键字、关闭正则并显示 RX 和 TX")
        .on_press(|s: &mut Workbench, tx: &mut Tx| {
            let t = s.model.tab_mut();
            t.direction = None;
            clear_query(t);
            // A frozen list remounts without sticky scrolling. Align the
            // snapshot once if following, just as on entering freeze.
            t.scroll_pending = t.following();
            tx.focus(if t.search_open { "filter" } else { "packets" }, false);
        })
}

// Reserve room for GB18030, 3-segment direction filter and bookmarks before adding shortcuts.
pub(crate) const FILE_TOOLS_WIDTH: f32 = 680.;
const DIRECTION_SEGMENT_WIDTH: f32 = 580.;

fn capture_button(t: &state::Tab) -> El {
    if t.capture {
        let session = t.file_session();
        tool("terminal-stop-capture", "停止 RX 写盘", &STOP, true).on_press(
            move |s: &mut Workbench| {
                if s.model.tab().file_session() == session && s.model.tab().capture {
                    s.dispatch(Action::StopCapture);
                }
            },
        )
    } else {
        let hint = if !t.connected() {
            "连接串口后可开启 RX 写盘"
        } else if t.capture_path.is_some() {
            "正在开启 RX 写盘…"
        } else {
            "开启 RX 持续写盘（原始 BIN）"
        };
        FileTask::Capture.bind(tool("terminal-capture", hint, &RECORD, false), t)
    }
}

fn direction_control(t: &state::Tab, width: f32, compact: bool) -> El {
    if width >= DIRECTION_SEGMENT_WIDTH {
        let mut group = segmented("direction");
        for (value, key, label, tint) in [
            (None, "direction-all", "全部", None),
            (Some(false), "direction-rx", "RX", Some(GREEN)),
            (Some(true), "direction-tx", "TX", Some(YELLOW)),
        ] {
            let active = t.direction == value;
            let mut item = button(key, format!("方向筛选 {label}"), active)
                .h(22.)
                .px(if compact { 5. } else { 7. })
                .radius(4.);
            if active && let Some(clr) = tint {
                item = item
                    .fill(c(clr).alpha(0.18))
                    .hover(c(clr).alpha(0.26))
                    .child(small(label, clr));
            } else {
                item = item.child(small(label, if active { TEXT } else { SOFT }));
            }
            let tip = match value {
                None => "显示全部 TX 和 RX 记录",
                Some(false) => "只看接收 (RX) 记录",
                Some(true) => "只看发送 (TX) 记录",
            };
            group = group.child(item.help(tip).on_press(move |s: &mut Workbench| {
                let t = s.model.tab_mut();
                if t.direction != value {
                    t.direction = value;
                    t.sync_filter(true);
                }
            }));
        }
        return group;
    }
    let (label, tint) = match t.direction {
        Some(false) => ("仅 RX", Some(GREEN)),
        Some(true) => ("仅 TX", Some(YELLOW)),
        None => ("全部", None),
    };
    let mut single = button(
        "direction",
        format!("方向筛选 {label}"),
        t.direction.is_some(),
    )
    .h(26.)
    .px(if compact { 5. } else { 7. })
    .border(1., c(tint.unwrap_or(BORDER)))
    .help("点击循环切换：全部 / 仅 RX / 仅 TX");
    if let Some(clr) = tint {
        single = single
            .fill(c(clr).alpha(0.16))
            .hover(c(clr).alpha(0.24))
            .child(small(label, clr));
    } else {
        single = single.fill(c(INPUT)).child(small(label, SOFT));
    }
    single.on_press(|s: &mut Workbench| {
        let t = s.model.tab_mut();
        t.direction = match t.direction {
            None => Some(false),
            Some(false) => Some(true),
            _ => None,
        };
        t.sync_filter(true);
    })
}

fn toolbar(m: &Model, width: f32) -> El {
    let t = m.tab();
    // Preserve all four mode keys at the original 490 point breakpoint.
    // Below it the active mode cycles, leaving the filter and clock in reach.
    let cycle = width < 490.;
    let compact = width < 760.;
    let mut bar = line()
        .h(40.)
        .px(if compact { 4. } else { 9. })
        .gap(if compact { 2. } else { 4. })
        .fill(c(HEADER));
    if cycle {
        let v = t.cfg.view_mode;
        let name = match v {
            'H' => "HEX",
            'S' => "H+A",
            'D' => "DEC",
            _ => "文本",
        };
        bar = bar.child(
            pill(format!("mode-{v}"), name, true)
                .h(26.)
                .px(5.)
                .border(1., c(BORDER))
                .help("切换显示模式")
                .on_press(move |s: &mut Workbench| {
                    let t = s.model.tab_mut();
                    t.cfg.view_mode = match v {
                        'T' => 'H',
                        'H' => 'S',
                        'S' => 'D',
                        _ => 'T',
                    };
                    t.sync_filter(false);
                }),
        );
    } else {
        let mut modes = segmented("view-modes");
        for (v, name) in [
            ('T', "文本"),
            ('H', "HEX"),
            ('S', "HEX + ASCII"),
            ('D', "DEC"),
        ] {
            let name = if compact && v == 'S' { "H+A" } else { name };
            let mut b = pill(format!("mode-{v}"), name, t.cfg.view_mode == v)
                .h(22.)
                .px(if compact { 4. } else { 7. })
                .radius(4.);
            if compact && v == 'S' {
                b = b.help("HEX + ASCII");
            }
            modes = modes.child(b.on_press(move |s: &mut Workbench| {
                let t = s.model.tab_mut();
                t.cfg.view_mode = v;
                t.sync_filter(false);
            }));
        }
        bar = bar.child(modes);
    }
    if width >= 375. {
        bar = bar.child(
            act(
                "encoding",
                if t.cfg.text_encoding == "utf-8" {
                    "UTF-8"
                } else if width < 620. {
                    "GBK"
                } else {
                    "GB18030"
                },
                false,
                Action::Encoding,
            )
            .h(26.)
            .px(if compact { 5. } else { 7. })
            .fill(c(INPUT))
            .border(1., c(BORDER))
            .help("切换 UTF-8 / GB18030（兼容 GBK）"),
        );
    }
    if width >= 310. {
        bar = bar.child(direction_control(t, width, compact));
    }
    bar = bar.child(spacer());
    if width > 860. {
        bar = bar
            .child(code(format!("{} 帧", t.visible().len()), MUTED))
            .child(vline());
    }
    if width >= FILE_TOOLS_WIDTH {
        // Rune resolves a held press by path on release. Remount just these
        // controls if Ctrl+Tab or a connection change replaces their target.
        let files = rune::row()
            .key(t.file_session().controls_key())
            .gap(if compact { 2. } else { 3. })
            .child(capture_button(t))
            .child(crate::workbench::export_button(m));
        bar = bar.child(files).child(vline());
    }
    if width >= 375. {
        let hl_open = m.layout.left_panel.as_deref() == Some("highlights");
        let hl_active = t.highlights.enabled && !t.highlights.compiled.is_empty();
        let hl_tip = if hl_active {
            "高亮规则（已开启）· 左键管理规则，右键快速关闭"
        } else {
            "高亮规则（已关闭）· 左键管理规则，右键快速开启"
        };
        bar = bar
            .child(
                tool("time", "显示时间戳", &CLOCK, t.cfg.show_time).on_press(
                    |s: &mut Workbench| {
                        let t = s.model.tab_mut();
                        t.cfg.show_time = !t.cfg.show_time;
                    },
                ),
            )
            .child(
                tool("highlight", hl_tip, &PEN, hl_open || hl_active)
                    .on_press(|s: &mut Workbench| s.model.toggle_panel("highlights"))
                    .on_secondary_press(|s: &mut Workbench, _, _| {
                        s.model.set_highlighting(!s.model.tab().highlights.enabled);
                    }),
            );
    }
    if !t.interaction.bookmarks.is_empty() {
        if width >= FILE_TOOLS_WIDTH {
            bar = bar.child(
                pill("prev-bookmark", "↑", false)
                    .px(4.)
                    .help("上一书签  Shift+F2")
                    .on_press(|s: &mut Workbench, tx: &mut Tx| navigate(s, true, true, tx)),
            );
        }
        bar = bar.child(
            tool(
                "next-bookmark",
                "下一书签  F2 · 上一书签  Shift+F2",
                &packet::BOOKMARK,
                true,
            )
            .on_press(|s: &mut Workbench, tx: &mut Tx| navigate(s, tx.mods().shift, true, tx)),
        );
    }
    bar.child(tool("search", "筛选日志  Ctrl+F", &SEARCH, t.search_open).on_press(search))
        .child(
            tool(
                "follow",
                if t.following() {
                    "暂停跟随"
                } else {
                    "回到最新并恢复跟随"
                },
                &FOLLOW,
                t.following(),
            )
            .on_press(interaction::toggle_follow),
        )
        .child(
            tool(
                "freeze",
                if t.frozen.is_some() {
                    "恢复显示"
                } else {
                    "冻结显示"
                },
                if t.frozen.is_some() { &PLAY } else { &PAUSE },
                t.frozen.is_some(),
            )
            .on_press(|s: &mut Workbench| s.model.tab_mut().freeze()),
        )
        .child(tool("copy-log", "复制当前筛选结果", &COPY, false).on_press(
            |s: &mut Workbench, tx: &mut Tx| {
                let t = s.model.tab();
                clipboard::copy_text(tx, t.copy_log(), t.visible().len());
            },
        ))
        .child(tool_action(
            "clear",
            "清空日志",
            &CLEAR,
            false,
            Action::Clear,
        ))
}

fn search_bar(m: &Model, width: f32) -> El {
    let t = m.tab();
    let mut bar = line()
        .key("search-bar")
        .h(39.)
        .px(6.)
        .gap(3.)
        .fill(c(SURFACE))
        .child(
            field("filter", &t.search, "正文、时间戳或 RX/TX")
                .w(0.)
                .min_w(0.)
                .grow(1.)
                .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().search),
        )
        .child(
            pill("search-regex", ".*", t.regex)
                .help(if t.raw.is_some() {
                    "正则按帧匹配。普通关键字可跨同向连续包，结果定位到末帧。"
                } else {
                    "正则表达式（忽略大小写）"
                })
                .on_press(|s: &mut Workbench| {
                    let t = s.model.tab_mut();
                    t.regex = !t.regex;
                    t.sync_filter(false);
                }),
        );
    let count = if width < 310. {
        t.visible().len().to_string()
    } else {
        format!("{} / {}", t.visible().len(), t.rows().len())
    };
    if let Some(err) = t.filter.error() {
        bar = bar.child(small("无效", RED).help(err.to_owned()));
    } else {
        if width >= 455.
            && let Some(index) = t.selection().and_then(|sel| t.index_of(sel.head))
        {
            bar = bar.child(code(format!("第 {} 条", index + 1), ACCENT));
        }
        bar = bar.child(code(count, MUTED));
    }
    bar.child(
        pill("search-prev", "↑", false)
            .px(6.)
            .help("上一条  Shift+Enter")
            .on_press(|s: &mut Workbench, tx: &mut Tx| navigate(s, true, false, tx)),
    )
    .child(
        pill("search-next", "↓", false)
            .px(6.)
            .help("下一条  Enter")
            .on_press(|s: &mut Workbench, tx: &mut Tx| navigate(s, false, false, tx)),
    )
    .child(tool("end-search", "结束筛选", &CLOSE, false).on_press(search))
}

pub fn view(m: &Model, width: f32, height: f32) -> El {
    let t = m.tab();
    let mut pane = col()
        .key("terminal")
        .on_key_preview(interaction::key)
        .w_full()
        .min_h(0.)
        .grow(1.)
        .fill(c(INPUT))
        .clip_rounded(8.)
        .child(toolbar(m, width))
        .child(hline());
    if t.search_open {
        pane = pane.child(search_bar(m, width));
    }
    if t.frozen.is_some() {
        pane = pane.child(
            line()
                .key("frozen-bar")
                .px(14.)
                .h(26.)
                .fill(c(HEADER))
                .child(small("已冻结显示，后台继续接收", YELLOW).min_w(0.).shrink())
                .child(spacer())
                .child(
                    pill("resume", "恢复显示", false)
                        .on_press(|s: &mut Workbench| s.model.tab_mut().freeze()),
                ),
        );
    }
    if let Some(i) = t.interaction.expanded.and_then(|id| t.index_of(id)) {
        return pane.child(packet::reader(m, &t.visible()[i], width));
    }
    if t.visible().is_empty() {
        let space = height
            - 41.
            - if t.search_open { 39. } else { 0. }
            - if t.frozen.is_some() { 26. } else { 0. };
        let mut empty = col().grow(1.).min_h(0.).w_full().center().gap(8.);
        if !t.rows().is_empty() {
            if let Some(error) = t.filter.error() {
                empty = empty.key("search-error").px(10.).child(
                    small(error.lines().next().unwrap_or("匹配条件无效"), RED)
                        .w_full()
                        .help(error.to_owned()),
                );
            } else {
                empty = empty.key("empty");
                if space >= 128. {
                    empty = empty.child(glyph(&SEARCH, 28., MUTED));
                }
                empty = empty.child(bold("没有匹配的数据"));
                if space >= 92. {
                    let direction = match t.direction {
                        Some(true) => "，仅看 TX",
                        Some(false) => "，仅看 RX",
                        None => "",
                    };
                    empty = empty.child(small(
                        format!("已隐藏 {} 帧{direction}", t.rows().len()),
                        MUTED,
                    ));
                }
            }
            return pane.child(empty.child(restore_all()));
        }
        empty = empty.key("empty");
        if t.frozen.is_some() {
            return pane.child(empty.child(bold("冻结时没有数据帧")));
        }
        let title = match t.status {
            Status::Closed => "准备连接串口",
            Status::Opening => "正在打开串口",
            Status::Waiting => "等待设备回归",
            Status::Open => "等待接收数据",
        };
        if space >= 128. {
            empty = empty.child(glyph(&PORT, 28., MUTED));
        }
        if space >= 65. || t.status != Status::Closed {
            empty = empty.child(bold(title));
        }
        if t.status == Status::Closed {
            if space >= 92. {
                empty = empty.child(small(
                    if t.virtual_port() {
                        "使用模拟设备调试，无需连接硬件"
                    } else {
                        "在左侧选择串口，按 F5 连接"
                    },
                    MUTED,
                ));
            }
            empty = empty.child(
                primary(
                    "open-empty",
                    "连接串口   F5",
                    &PLAY,
                    Action::Connect,
                    !t.cfg.port.is_empty(),
                )
                .h(30.),
            );
        }
        return pane.child(empty);
    }
    let rows = col()
        .key("packets")
        .w_full()
        .virtual_rows(
            t.visible().len(),
            ROW_HEIGHT,
            |s: &Workbench, i| {
                s.model
                    .tab()
                    .visible()
                    .get(i)
                    .map(|p| format!("packet-{}", p.id))
                    .unwrap_or_default()
                    .into()
            },
            move |s: &Workbench, i| packet::packet_row(s, i, width < 480.),
        )
        .focusable(true)
        .on_drag(interaction::drag)
        .virtual_rows_version((t.stream_id, t.evicted_rows))
        .virtual_rows_append_only()
        .virtual_rows_evicted(t.stream_id, t.evicted_rows)
        .virtual_overscan(0.65, 0.25);
    pane.child(
        col()
            .key(format!("log-{}", t.id))
            .w_full()
            .min_h(0.)
            .grow(1.)
            .scroll(ScrollSpec {
                stick_bottom: t.following() && t.frozen.is_none(),
            })
            .scroll_drag_auto_scroll(DragAutoScroll::new(32., 780.).on_pointer_drag(true))
            .on_scroll_offset_state(interaction::scrolled)
            .child(rows)
            .scroll_bar(&Kit::neutral(!m.shell.light)),
    )
}
