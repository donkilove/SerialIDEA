use super::{
    clipboard,
    interaction::{self, ROW_HEIGHT},
};
use crate::{
    Model, Workbench,
    components::{icons::*, *},
    theme::*,
};
use rune::{Cursor, El, Icon, ScrollSpec, Span, Tx, col, el, row, text};
use rune_kit::{Kit, ScrollBar};
use serialidea_core::{
    codec::Packet,
    highlight::{self, HighlightColor, format_ascii_preview, format_bytes_text},
};

pub(super) static BOOKMARK: Icon = Icon {
    name: "terminal-bookmark",
    view: 24.,
    body: r#"<path d="M6 4h12v17l-6-4-6 4z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>"#,
};

fn marked_with_primary(
    m: &Model,
    mut body: String,
    color: u32,
    packet: Option<u64>,
    full: bool,
) -> (El, Option<HighlightColor>) {
    let mut spans = Vec::new();
    let mut primary = None;
    let data = packet.is_some();
    // Match against the original column. Truncating first creates spurious
    // matches for end anchors and may split a UTF-8 character.
    let limit = if full {
        body.len()
    } else {
        body.floor_char_boundary(512)
    };
    let highlights = &m.tab().highlights;
    if data && highlights.enabled && !highlights.compiled.is_empty() {
        let split = highlight::split_highlighted_text(&body, &highlights.compiled);
        primary = split.primary_color;
        let mut offset = 0;
        for part in split.segments {
            if offset >= limit {
                break;
            }
            let end = offset + part.text.len();
            if let Some(color) = part.color {
                let ink = highlight(color);
                spans.push(
                    Span::new(offset, end.min(limit))
                        .color(c(ink))
                        .bg(c(ink).alpha(0.20), 3.)
                        .bold(),
                );
            }
            offset = end;
        }
    }
    if let Some(re) = m.tab().filter.expression() {
        if let (Some(raw), Some(id)) = (&m.tab().raw, packet) {
            let prefix = raw.prefix_hit(id).min(limit);
            if prefix != 0 {
                spans.push(
                    Span::new(0, prefix)
                        .bg(c(YELLOW).alpha(0.18), 0.)
                        .underline(c(YELLOW)),
                );
            }
        }
        for hit in re.find_iter(&body).take(64) {
            if hit.start() >= limit {
                break;
            }
            if !hit.is_empty() {
                spans.push(
                    Span::new(hit.start(), hit.end().min(limit))
                        .bg(c(YELLOW).alpha(0.18), 0.)
                        .underline(c(YELLOW)),
                );
            }
        }
    }
    if body.len() > limit {
        body.truncate(limit);
        body.push('…');
    }
    let item = text(body)
        .font(if data { MONO } else { CODE })
        .color(c(color))
        .spans(spans)
        .min_w(0.);
    let el = if full {
        item.w_full()
            .wrap_anywhere()
            .wrap_trailing_spaces()
            .selectable(true)
    } else {
        item.truncate()
    };
    (el, primary)
}

fn marked(m: &Model, body: String, color: u32, packet: Option<u64>, full: bool) -> El {
    marked_with_primary(m, body, color, packet, full).0
}

fn main_column(m: &Model, pkt: &Packet, color: u32, full: bool) -> (El, Option<HighlightColor>) {
    let t = m.tab();
    let body = if t.cfg.view_mode == 'S' {
        format_bytes_text(&pkt.bytes, 'H', t.encoding())
    } else {
        t.body(pkt)
    };
    if body.is_empty() && !pkt.bytes.is_empty() && t.raw.is_some() {
        if full {
            return (
                text(format_bytes_text(&pkt.bytes, 'H', t.encoding()))
                    .font(MONO)
                    .color(c(color))
                    .w_full()
                    .wrap_anywhere()
                    .selectable(true),
                None,
            );
        }
        return (
            small("〔多字节字符片段〕", MUTED)
                .min_w(0.)
                .truncate()
                .help("字符显示在收齐字节的帧。切换到 HEX 可查看本帧的原始字节。"),
            None,
        );
    }
    marked_with_primary(m, body, color, Some(pkt.id), full)
}

pub(super) fn packet_row(s: &Workbench, index: usize, narrow: bool) -> El {
    let m = &s.model;
    let t = m.tab();
    let Some(pkt) = t.visible().get(index) else {
        return el().h(ROW_HEIGHT);
    };
    let selected = t.selection().is_some_and(|range| range.contains(pkt.id));
    let bookmarked = t.interaction.bookmarks.contains(&pkt.id);
    let rev = (
        t.stream_id,
        selected,
        bookmarked,
        t.cfg.show_time,
        t.cfg.view_mode,
        t.highlights.enabled,
        t.highlights.revision,
        m.shell.light,
        narrow,
        t.raw.as_ref().map(|raw| raw.prefix_hit(pkt.id)),
    );
    rune::memo(format!("packet-{}", pkt.id), rev, || {
        render_packet(m, pkt, selected, bookmarked, narrow)
    })
}

fn render_packet(m: &Model, pkt: &Packet, selected: bool, bookmarked: bool, narrow: bool) -> El {
    let t = m.tab();
    let id = pkt.id;
    let split = t.cfg.view_mode == 'S';
    let ink = if pkt.tx { YELLOW } else { TEXT };
    let (main_el, body_hl) = main_column(m, pkt, ink, false);
    let (ascii_el, ascii_hl) = if split {
        let (el, hl) =
            marked_with_primary(m, format_ascii_preview(&pkt.bytes), SOFT, Some(id), false);
        (Some(el), hl)
    } else {
        (None, None)
    };
    let row_hl = body_hl.or(ascii_hl);

    let mut bm = tool(
        &format!("bookmark-{id}"),
        if bookmarked {
            "移除书签"
        } else {
            "添加书签"
        },
        &BOOKMARK,
        bookmarked,
    )
    .size(19., 21.)
    .on_press(move |s: &mut Workbench| s.model.tab_mut().toggle_bookmark(id));
    if !bookmarked {
        bm = bm.opacity(0.28);
    }

    let mut line = row()
        .h(ROW_HEIGHT)
        .w_full()
        .px(if narrow { 3. } else { 7. })
        .gap(if narrow { 4. } else { 8. })
        .center_y()
        .fill(c(if selected {
            ACTIVE
        } else if pkt.tx {
            SURFACE
        } else {
            INPUT
        }))
        .hover(c(if selected { ACTIVE } else { HOVER }))
        .cursor(Cursor::Pointer)
        .on_secondary_press(move |s: &mut Workbench, pos, tx| clipboard::context(s, id, pos, tx));
    if let Some(hl) = row_hl {
        line = line.child(
            el().absolute(0., 2.)
                .size(2.5, ROW_HEIGHT - 4.)
                .radius(1.)
                .fill(c(highlight(hl)))
                .inert(),
        );
    }
    line = line.child(bm);
    if t.cfg.show_time {
        line = line.child(marked(m, pkt.time.clone(), MUTED, None, false).w(90.));
    }
    line = line.child(
        marked(
            m,
            pkt.direction().into(),
            if pkt.tx { YELLOW } else { GREEN },
            None,
            false,
        )
        .w(20.),
    );
    line = line.child(main_el.w(0.).grow(1.));
    if let Some(ascii) = ascii_el {
        line = line.child(vline()).child(ascii.w(0.).grow(0.5));
    }
    line.child(
        button(format!("expand-{id}"), "展开整帧", false)
            .h(23.)
            .px(3.)
            .gap(2.)
            .help("展开整帧，查看并选择完整内容")
            .child(code(format!("{} B", pkt.bytes.len()), MUTED))
            .child(glyph(&CHEVRON_DOWN, 12., MUTED))
            .on_press(move |s: &mut Workbench, tx: &mut Tx| {
                interaction::expand(s.model.tab_mut(), id, tx)
            }),
    )
}

// A separate scroll viewport keeps the main virtual column at a fixed row
// height. The full, selectable representation is built only on demand.
pub(super) fn reader(m: &Model, pkt: &Packet, width: f32) -> El {
    let t = m.tab();
    let id = pkt.id;
    let fragment = !pkt.bytes.is_empty() && t.raw.as_ref().and_then(|raw| raw.get(id)) == Some("");
    let mut header = line().h(34.).px(6.).fill(c(HEADER)).child(code(
        format!("#{id}  {}", pkt.direction()),
        if pkt.tx { YELLOW } else { GREEN },
    ));
    if fragment {
        header = header.child(small("字符片段 · HEX", MUTED).min_w(0.).shrink());
    } else if width > 325. && t.cfg.show_time {
        header = header.child(code(&pkt.time, MUTED));
    }
    header = header
        .child(code(format!("{} B", pkt.bytes.len()), SOFT))
        .child(spacer())
        .child(
            tool(
                "copy-frame",
                if fragment {
                    "复制原始字节（文本为 HEX）"
                } else {
                    "复制完整帧"
                },
                &COPY,
                false,
            )
            .on_press(move |s: &mut Workbench, tx: &mut Tx| {
                let t = s.model.tab();
                if let Some(i) = t.index_of(id) {
                    let p = &t.visible()[i];
                    if fragment {
                        clipboard::copy_raw(tx, p.bytes.clone());
                    } else {
                        clipboard::copy_text(tx, t.body(p), 1);
                    }
                }
            }),
        )
        .child(
            tool("collapse-frame", "收起整帧  Esc", &CLOSE, false).on_press(interaction::collapse),
        );
    let body = rune::memo(
        "frame-content",
        (
            t.stream_id,
            id,
            t.highlights.enabled,
            t.highlights.revision,
            m.shell.light,
            t.raw.as_ref().map(|raw| raw.prefix_hit(id)),
        ),
        || {
            let split = t.cfg.view_mode == 'S';
            let mut body = col()
                .w_full()
                .padding(10.)
                .gap(7.)
                .selection_group(true)
                .child(main_column(m, pkt, TEXT, true).0.key("frame-body"));
            if split {
                body = body.child(hline()).child(
                    marked(m, format_ascii_preview(&pkt.bytes), SOFT, Some(id), true)
                        .key("frame-ascii"),
                );
            }
            body
        },
    );
    col()
        .key("expanded-frame")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(header)
        .child(
            col()
                .key("frame-reader")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .focusable(true)
                .scroll(ScrollSpec::default())
                .child(body)
                .scroll_bar(&Kit::neutral(!m.shell.light)),
        )
}
