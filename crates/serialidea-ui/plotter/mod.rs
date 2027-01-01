pub(crate) mod state;
use crate::{
    Action, Model, Workbench,
    components::{icons::*, *},
    theme::*,
};
use rune::{El, LineCap, Shape, canvas, col, row};
use serialidea_core::plotter::{PlotProtocol, PlotSample};

const WINDOWS: [usize; 6] = [50, 100, 200, 500, 1000, 2000];

fn bounds(samples: &[PlotSample], hidden: &[usize]) -> (f32, f32) {
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for sample in samples {
        for (i, x) in sample.values.iter().enumerate() {
            if let Some(x) = x
                && !hidden.contains(&i)
                && x.is_finite()
            {
                let value = (*x as f32).clamp(-1.0e30, 1.0e30);
                lo = lo.min(value);
                hi = hi.max(value);
            }
        }
    }
    if !lo.is_finite() {
        return (0., 1.);
    }
    let span = (hi - lo).max(1.0e-6).max(hi.abs() * 0.001);
    (lo - 0.12 * span, hi + 0.12 * span)
}

pub fn view(m: &Model, height: f32, width: f32) -> El {
    let t = &m.tab().trace;
    let data = t.visible();
    let zoom = t.zoom.min(WINDOWS.len() - 1);
    let len = data.samples.len().min(WINDOWS[zoom]);
    let samples = &data.samples[data.samples.len() - len..];
    let cursor = t
        .cursor
        .map(|x| (x * len.saturating_sub(1) as f32).round() as usize);
    let index = cursor.unwrap_or(len.saturating_sub(1));
    let mut bar = line()
        .h(35.)
        .gap(4.)
        .px(10.)
        .child(glyph(&WAVE, 16., GREEN))
        .child(bold("实时波形"));
    if width > 490. {
        let (name, next) = match t.protocol {
            PlotProtocol::Auto => ("自动识别", PlotProtocol::Text),
            PlotProtocol::Text => ("文本", PlotProtocol::JustFloat),
            PlotProtocol::JustFloat => ("JustFloat", PlotProtocol::Auto),
        };
        bar = bar.child(act("protocol", name, false, Action::Protocol(next)).help("切换解析协议"));
    }
    if width > 630.
        && let Some(s) = samples.get(index)
    {
        bar = bar.child(code(format!("  {}   #{}", s.time, s.seq), MUTED));
    }
    bar = bar
        .child(spacer())
        .child(
            tool("zoom-out", "增大采样窗口", &MINUS, false).on_press(|s: &mut Workbench| {
                let trace = &mut s.model.tab_mut().trace;
                trace.zoom = (trace.zoom + 1).min(WINDOWS.len() - 1);
            }),
        )
        .child(code(format!("{} 点", WINDOWS[zoom]), SOFT))
        .child(
            tool("zoom-in", "缩小采样窗口", &ZOOM, false).on_press(|s: &mut Workbench| {
                let trace = &mut s.model.tab_mut().trace;
                trace.zoom = trace.zoom.saturating_sub(1);
            }),
        )
        .child(vline())
        .child(
            tool(
                "pause-plot",
                "暂停或恢复波形",
                if t.frozen.is_some() { &PLAY } else { &PAUSE },
                t.frozen.is_some(),
            )
            .on_press(|s: &mut Workbench| {
                let trace = &mut s.model.tab_mut().trace;
                trace.frozen = if trace.frozen.is_some() {
                    None
                } else {
                    Some(trace.series.clone())
                };
            }),
        )
        .child(tool_action(
            "clear-plot",
            "清空波形",
            &CLEAR,
            false,
            Action::ClearPlot,
        ))
        .child(tool_action(
            "hide-plot",
            "收起波形",
            &CLOSE,
            false,
            Action::SetPlot(false),
        ));
    let panel = col()
        .key("plotter")
        .h(height)
        .w_full()
        .radius(8.)
        .fill(c(SURFACE))
        .child(bar);
    if len == 0 {
        return panel.child(
            col()
                .key("plot-empty")
                .w_full()
                .grow(1.)
                .center()
                .gap(6.)
                .child(glyph(&WAVE, 26., MUTED))
                .child(small("等待 CSV、键值对或 JustFloat 数据", MUTED)),
        );
    }
    let (lo, hi) = bounds(samples, &t.hidden);
    let w = (width - 76.).max(1.);
    let h = (height - 81.).max(1.);
    let mut shape = Shape::new();
    let mut labels = col().w(52.).h_full().justify_between();
    for i in 0..5 {
        let y = h * i as f32 / 4.;
        let value = hi - (hi - lo) * i as f32 / 4.;
        let tick = if value.abs() > 9999. {
            format!("{value:.0e}")
        } else {
            format!("{value:.1}")
        };
        labels = labels.child(code(tick, MUTED));
        shape = shape.line([0., y], [w, y], 0.85, LineCap::Butt, c(BORDER));
    }
    for i in 0..=10 {
        let x = w * i as f32 / 10.;
        shape = shape.line([x, 0.], [x, h], 0.7, LineCap::Butt, c(0x343944));
    }
    let x = |i: usize| i as f32 / len.saturating_sub(1).max(1) as f32 * w;
    let y =
        |value: f64| ((hi - (value as f32).clamp(-1.0e30, 1.0e30)) / (hi - lo) * h).clamp(0., h);
    let mut legend = row().scroll_x().min_w(0.).grow(1.).gap(9.).center_y();
    for (ch, name) in data.channels.iter().enumerate() {
        let color = TRACES[ch % TRACES.len()];
        let on = !t.hidden.contains(&ch);
        let v = samples[index].values.get(ch).copied().flatten();
        let formatted = v.map_or_else(|| "—".into(), |v| format!("{v:.2}"));
        legend = legend.child(
            button(format!("channel-{ch}"), name, false)
                .px(4.)
                .child(dot(if on { color } else { MUTED }))
                .child(code(name, if on { SOFT } else { MUTED }))
                .child(code(formatted, if on { color } else { MUTED }))
                .on_press(move |s: &mut Workbench| {
                    let h = &mut s.model.tab_mut().trace.hidden;
                    if h.contains(&ch) {
                        h.retain(|i| *i != ch);
                    } else {
                        h.push(ch);
                    }
                }),
        );
        if !on {
            continue;
        }
        let mut points = Vec::with_capacity(len);
        for (i, sample) in samples.iter().enumerate() {
            match sample
                .values
                .get(ch)
                .copied()
                .flatten()
                .filter(|v| v.is_finite())
            {
                Some(value) => points.push([x(i), y(value)]),
                None => {
                    if points.len() > 1 {
                        shape = shape.stroke(std::mem::take(&mut points), 1.8, c(color));
                    } else {
                        points.clear();
                    }
                }
            }
        }
        if points.len() > 1 {
            shape = shape.stroke(points, 1.8, c(color));
        }
        if let Some(v) = v {
            let (px, py) = (x(index), y(v));
            shape = shape.line(
                [px - 0.25, py],
                [px + 0.25, py],
                4.5,
                LineCap::Round,
                c(color),
            );
        }
    }
    if let Some(cursor) = cursor {
        shape = shape.line([x(cursor), 0.], [x(cursor), h], 1., LineCap::Butt, c(MUTED));
    }
    let graph = canvas(shape.view_box(w, h))
        .key("graph")
        .min_w(0.)
        .grow(1.)
        .h_full()
        .on_pointer_move_local(|s: &mut Workbench, e, _| {
            s.model.tab_mut().trace.cursor = Some((e.x / e.w.max(1.)).clamp(0., 1.));
        })
        .on_hover_change(|s: &mut Workbench, on, _| {
            if !on {
                s.model.tab_mut().trace.cursor = None;
            }
        });
    panel
        .child(
            line()
                .key("axes")
                .grow(1.)
                .px(12.)
                .py(6.)
                .gap(0.)
                .child(labels)
                .child(graph),
        )
        .child(
            line()
                .key("legend")
                .px(12.)
                .h(34.)
                .child(legend)
                .child(code(format!("{len} / {}", data.samples.len()), MUTED)),
        )
}
