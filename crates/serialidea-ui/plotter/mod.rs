//! Tab-local oscilloscope. The host still owns acquisition, file I/O and epochs.
mod chart;
mod controls;
mod graph;
mod image;
pub(crate) mod state;
#[cfg(test)]
mod tests;

use crate::{
    Model, Workbench,
    components::{icons::*, *},
    theme::c,
    workbench::shell::Popup,
};
use chart::{Chart, number, reading};
pub(crate) use controls::{protocol_menu, window_menu};
use rune::{El, TextStyle, col, row};
use state::{Panel, Trace};

fn readouts(t: &Trace, chart: &Chart, width: f32) -> El {
    let p = chart.colors;
    let mut bar = line().key("plot-readout").px(9.).h(21.).gap(5.);
    let [a, b] = chart.markers;
    if let Some(a) = a {
        let mut values = row()
            .key(if b.is_some() {
                "plot-measure-pair"
            } else {
                "plot-measure-first"
            })
            .center_y()
            .min_w(0.)
            .grow(1.)
            .gap(10.)
            .scroll_x();
        if let Some(b) = b {
            if width >= 800. {
                values = values.child(code(
                    format!("A #{}  {}    B #{}  {}", a.seq, a.time, b.seq, b.time),
                    p.warning,
                ));
            } else if width >= 610. {
                values = values.child(code(format!("A #{}   B #{}", a.seq, b.seq), p.warning));
            }
            values = values.child(code(chart.interval(), p.soft));
            let mut visible = chart
                .channels
                .iter()
                .enumerate()
                .cycle()
                .skip(chart.selected)
                .take(chart.channels.len())
                .filter(|(_, ch)| ch.on);
            if let Some((i, ch)) = visible.next() {
                let full = chart.measurement(i);
                let name = code(ch.name, ch.color).max_w(if width < 530. { 55. } else { 95. });
                values = if let Some((next, _)) = visible.next() {
                    values.child(
                        button("plot-measure-channel", "切换测量通道", false)
                            .h(20.)
                            .px(4.)
                            .gap(3.)
                            .fill(c(p.surface))
                            .hover(c(p.hover))
                            .press(c(p.active))
                            .help(format!("{}  {full} · 点击切换通道", ch.name))
                            .child(name)
                            .child(glyph(&CHEVRON_DOWN, 11., p.muted))
                            .on_press(move |s: &mut Workbench| {
                                s.model.tab_mut().trace.scope.selected = next
                            }),
                    )
                } else {
                    values.child(name)
                };
                values = values.child(if width < 530. {
                    code(format!("ΔY {}", reading(chart.delta(i))), ch.color).help(full)
                } else {
                    code(full, ch.color)
                });
            }
        } else {
            values = values
                .child(code(format!("A #{}  {}", a.seq, a.time), p.warning))
                .child(small("再单击放置 B 游标", p.soft));
        }
        return bar.child(values).child(
            button("plot-cursors-clear", "清除游标", false)
                .h(20.)
                .px(4.)
                .fill(c(p.surface))
                .hover(c(p.hover))
                .press(c(p.active))
                .child(small("清除游标", p.accent))
                .on_press(|s: &mut Workbench| s.model.tab_mut().trace.clear_markers()),
        );
    }
    if let Some((index, y)) = chart.hover {
        let s = &chart.samples[index];
        return bar
            .child(code(format!("#{}  {}", s.seq, s.time), p.soft).key("plot-hover-sample"))
            .child(spacer().key("plot-hover-spacer"))
            .child(
                code(format!("Y  {}", number(chart.scale.at(y))), p.accent).key("plot-hover-y"),
            );
    }
    if t.scope.panel == Panel::Channels
        && let Some(ch) = chart.channels.get(chart.selected)
    {
        return bar.child(
            row()
                .key("plot-channel-summary")
                .grow(1.)
                .min_w(0.)
                .gap(8.)
                .center_y()
                .scroll_x()
                .child(code(ch.name, ch.color).max_w(86.))
                .child(code(ch.summary(), p.soft)),
        );
    }
    let first = &chart.samples[0];
    let last = &chart.samples[chart.samples.len() - 1];
    let endpoint = |sample: &serialidea_core::plotter::PlotSample| {
        if width >= 510. {
            format!("#{}  {}", sample.seq, sample.time)
        } else {
            format!("#{}", sample.seq)
        }
    };
    bar = bar
        .child(code(endpoint(first), p.muted).key("plot-first"))
        .child(spacer().key("plot-left-space"));
    if t.historical() && t.frozen.is_none() {
        bar = bar.child(
            button("plot-live", "跟随最新波形", false)
                .h(20.)
                .px(4.)
                .fill(c(p.surface))
                .hover(c(p.hover))
                .press(c(p.active))
                .child(small("返回实时", p.accent))
                .on_press(|s: &mut Workbench| s.model.tab_mut().trace.resume()),
        );
    } else {
        let hint = if width >= 640. {
            "滚轮缩放 · 拖动平移 · 单击放置 A/B 游标"
        } else {
            "单击测量 A/B"
        };
        bar = bar.child(small(hint, p.muted).key("plot-instructions"));
    }
    bar.child(spacer().key("plot-right-space"))
        .child(code(endpoint(last), p.muted).key("plot-last"))
}

fn statistics(chart: &Chart) -> El {
    let p = chart.colors;
    let font = TextStyle::new(11., 450.).mono();
    let mut entries = row()
        .key("plot-stats")
        .w_full()
        .h(21.)
        .px(10.)
        .gap(14.)
        .center_y()
        .scroll_x();
    for (i, ch) in chart.channels.iter().enumerate().filter(|(_, ch)| ch.on) {
        entries = entries.child(
            row()
                .key(format!("plot-stats-{i}"))
                .center_y()
                .gap(6.)
                .child(code(ch.name, ch.color).font(font).max_w(90.))
                .child(code(ch.summary(), p.soft).font(font)),
        );
    }
    entries
}

pub fn view(m: &Model, height: f32, width: f32) -> El {
    let t = &m.tab().trace;
    let chart = Chart::new(t, m.shell.light);
    let p = chart.colors;
    let mut panel = col()
        .key("plotter")
        .h(height)
        .w_full()
        .clip_rounded(8.)
        .fill(c(p.surface))
        .child(controls::toolbar(
            t,
            &chart,
            width,
            matches!(m.shell.popup, Some(Popup::PlotWindow)),
            matches!(m.shell.popup, Some(Popup::PlotProtocol)),
        ));
    let mut free = height - 33.;
    if t.scope.panel != Panel::Closed {
        panel = panel.child(controls::settings(t, &chart, width));
        free -= 30.;
    }
    if chart.samples.is_empty() {
        return panel.child(
            col()
                .key("plot-empty")
                .w_full()
                .grow(1.)
                .center()
                .gap(6.)
                .child(glyph(&WAVE, 22., p.muted))
                .child(small("等待 CSV、键值对或 JustFloat 数据", p.muted)),
        );
    }
    let show_stats = free >= 155. && t.scope.panel != Panel::Channels;
    let show_readout = free >= 105. || t.scope.panel != Panel::Range;
    let graph_height =
        free - 29. - if show_readout { 21. } else { 0. } - if show_stats { 21. } else { 0. };
    panel = panel.child(graph::axes(&chart, width, graph_height, true));
    if show_readout {
        panel = panel.child(readouts(t, &chart, width));
    }
    panel = panel.child(controls::legend(t, &chart, width));
    if show_stats {
        panel = panel.child(statistics(&chart));
    }
    panel
}
