pub(crate) mod state;
use crate::{
    Action, Model, Status, Workbench,
    components::{icons::*, *},
    theme::*,
};
use rune::{Cursor, El, ScrollSpec, Span, TextEdit, Tx, col, el, row, text};
use rune_kit::{Kit, ScrollBar};
use serialidea_core::highlight::{self, format_bytes_text};

pub fn search(s: &mut Workbench, tx: &mut Tx) {
    let t = s.model.tab_mut();
    t.search_open = !t.search_open;
    if t.search_open {
        tx.focus("filter", false);
    } else {
        t.search = TextEdit::default();
        t.sync_filter(true);
        tx.blur();
    }
}

fn toolbar(m: &Model, width: f32) -> El {
    let t = m.tab();
    let mut bar = line().h(40.).px(9.).gap(3.).fill(c(HEADER));
    for (v, name) in [
        ('T', "文本"),
        ('H', "HEX"),
        ('S', "HEX + ASCII"),
        ('D', "DEC"),
    ] {
        if width < 490. && v != t.cfg.view_mode {
            continue;
        }
        let mut b = pill(format!("mode-{v}"), name, t.cfg.view_mode == v).px(7.);
        if width < 490. {
            b = b.help("切换显示模式");
        }
        bar = bar.child(b.on_press(move |s: &mut Workbench| {
            let t = s.model.tab_mut();
            t.cfg.view_mode = if width < 490. {
                match v {
                    'T' => 'H',
                    'H' => 'S',
                    'S' => 'D',
                    _ => 'T',
                }
            } else {
                v
            };
            t.sync_filter(false);
        }));
    }
    if width >= 575. || width < 490. {
        bar = bar.child(vline()).child(act(
            "encoding",
            if t.cfg.text_encoding == "utf-8" {
                "UTF-8"
            } else {
                "GB18030"
            },
            false,
            Action::Encoding,
        ));
    }
    if width >= 660. {
        let dir = match t.direction {
            Some(true) => "TX",
            Some(false) => "RX",
            _ => "全部",
        };
        bar = bar.child(
            pill("direction", dir, t.direction.is_some())
                .help("过滤接收或发送")
                .on_press(|s: &mut Workbench| {
                    let t = s.model.tab_mut();
                    t.direction = match t.direction {
                        None => Some(false),
                        Some(false) => Some(true),
                        _ => None,
                    };
                    t.sync_filter(true);
                }),
        );
    }
    bar = bar.child(spacer());
    if width > 790. {
        bar = bar
            .child(code(format!("{} 帧", t.visible().len()), MUTED))
            .child(vline());
    }
    if width >= 415. {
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
                tool(
                    "highlight",
                    "高亮规则",
                    &PEN,
                    m.layout.left_panel.as_deref() == Some("highlights"),
                )
                .on_press(|s: &mut Workbench| s.model.toggle_panel("highlights")),
            );
    }
    bar.child(tool("search", "筛选日志  Ctrl+F", &SEARCH, t.search_open).on_press(search))
        .child(
            tool("follow", "跟随最新数据", &FOLLOW, t.cfg.follow).on_press(|s: &mut Workbench| {
                let t = s.model.tab_mut();
                t.cfg.follow = !t.cfg.follow;
                t.scroll_pending = t.cfg.follow;
            }),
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
                tx.copy(s.model.tab().copy_log());
                s.model.note = format!("已复制 {} 帧", s.model.tab().visible().len());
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

fn packet_row(s: &Workbench, index: usize) -> El {
    let m = &s.model;
    let t = m.tab();
    let Some(pkt) = t.visible().get(index) else {
        return el().h(26.);
    };
    let selected = t.selected.as_ref().is_some_and(|x| x.id == pkt.id);
    let rev = (
        t.stream_id,
        selected,
        t.cfg.show_time,
        t.cfg.view_mode,
        m.highlighting,
        m.highlight_revision,
    );
    rune::memo(format!("packet-{}", pkt.id), rev, || {
        render_packet(m, pkt, selected)
    })
}

fn render_packet(m: &Model, pkt: &serialidea_core::codec::Packet, selected: bool) -> El {
    let t = m.tab();
    let id = pkt.id;
    let mut line = row()
        .h(26.)
        .w_full()
        .px(11.)
        .gap(10.)
        .center_y()
        .fill(c(if selected {
            ACTIVE
        } else if pkt.tx {
            0x292932
        } else {
            INPUT
        }))
        .hover(c(HOVER))
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut Workbench| {
            let t = s.model.tab_mut();
            t.selected = t.rows().iter().find(|p| p.id == id).cloned();
            s.model.layout.right_panel = Some("inspector".into());
        });
    if t.cfg.show_time {
        line = line.child(code(pkt.time.clone(), MUTED).w(90.));
    }
    line = line.child(code(pkt.direction(), if pkt.tx { YELLOW } else { GREEN }).w(20.));
    let split = t.cfg.view_mode == 'S';
    let content = format_bytes_text(
        &pkt.bytes,
        if split { 'H' } else { t.cfg.view_mode },
        t.encoding(),
    );
    let marked = |body: String| {
        let mut spans = vec![];
        if m.highlighting {
            let mut offset = 0;
            for part in highlight::split_highlighted_text(&body, &m.compiled).segments {
                let end = offset + part.text.len();
                if let Some(color) = part.color {
                    spans.push(Span::new(offset, end).color(c(highlight(color))).bold());
                }
                offset = end;
            }
        }
        text(body)
            .font(MONO)
            .color(c(if pkt.tx { 0xffd5a0 } else { 0xd6deec }))
            .spans(spans)
            .selectable(true)
            .truncate()
            .min_w(0.)
    };
    line = line.child(marked(content).w(0.).grow(1.));
    if split {
        line = line.child(vline()).child(
            marked(highlight::format_ascii_preview(&pkt.bytes))
                .w(0.)
                .grow(0.5),
        );
    }
    line.child(code(format!("{} B", pkt.bytes.len()), MUTED))
}

pub fn view(m: &Model, width: f32, height: f32) -> El {
    let t = m.tab();
    let mut pane = col()
        .key("terminal")
        .w_full()
        .min_h(0.)
        .grow(1.)
        .fill(c(INPUT))
        .radius(8.)
        .child(toolbar(m, width))
        .child(hline());
    if t.search_open {
        pane = pane.child(
            line()
                .key("search-bar")
                .h(39.)
                .px(10.)
                .fill(c(SURFACE))
                .child(
                    field("filter", &t.search, "筛选当前视图中的数据")
                        .grow(1.)
                        .on_edit(|s: &mut Workbench| &mut s.model.tab_mut().search),
                )
                .child(code(
                    format!("{} / {}", t.visible().len(), t.rows().len()),
                    MUTED,
                ))
                .child(tool("end-search", "结束筛选", &CLOSE, false).on_press(search)),
        );
    }
    if t.frozen.is_some() {
        pane = pane.child(
            line()
                .key("frozen-bar")
                .px(14.)
                .h(26.)
                .fill(c(0x3b3228))
                .child(small("已冻结显示，后台继续接收", YELLOW))
                .child(spacer())
                .child(
                    pill("resume", "恢复显示", false)
                        .on_press(|s: &mut Workbench| s.model.tab_mut().freeze()),
                ),
        );
    }
    if t.visible().is_empty() {
        let title = if !t.rows().is_empty() {
            "没有匹配的数据"
        } else {
            match t.status {
                Status::Closed => "准备连接串口",
                Status::Opening => "正在打开串口",
                Status::Waiting => "等待设备回归",
                Status::Open => "等待接收数据",
            }
        };
        let space = height
            - 41.
            - if t.search_open { 39. } else { 0. }
            - if t.frozen.is_some() { 26. } else { 0. };
        let mut empty = col().key("empty").grow(1.).w_full().center().gap(8.);
        if space >= 128. {
            empty = empty.child(glyph(&PORT, 28., MUTED));
        }
        empty = empty.child(bold(title));
        if t.status == Status::Closed && t.rows().is_empty() {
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
            26.,
            |s: &Workbench, i| {
                s.model
                    .tab()
                    .visible()
                    .get(i)
                    .map(|p| format!("packet-{}", p.id))
                    .unwrap_or_default()
                    .into()
            },
            packet_row,
        )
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
                stick_bottom: t.cfg.follow && t.frozen.is_none(),
            })
            .child(rows)
            .scroll_bar(&Kit::neutral(true)),
    )
}
