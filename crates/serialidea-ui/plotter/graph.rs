use super::{
    chart::{Chart, clip, number, peaks, value},
    state::sample_x,
};
use crate::{Workbench, components::*, theme::c};
use rune::{Cursor, El, LineCap, Shape, TextStyle, canvas, col, el, row};

const LEFT: f32 = 71.;
const RIGHT: f32 = 10.;
const AXIS: TextStyle = TextStyle::new(11., 450.).mono();

fn dot_at(shape: Shape, [x, y]: [f32; 2], color: u32, size: f32) -> Shape {
    shape.segment([x - 0.15, y], [x + 0.15, y], size, LineCap::Round, c(color))
}

fn waves(chart: &Chart, w: f32, h: f32, mut shape: Shape) -> Shape {
    let samples = chart.samples;
    let x = |index| sample_x(index, samples.len()) * w;
    for (ch, channel) in chart.channels.iter().enumerate().filter(|(_, ch)| ch.on) {
        let color = channel.color;
        let weight = if channel.thick { 2.8 } else { 1.65 };
        peaks(samples, ch, w.ceil() as usize, |run| {
            if let &[(i, v)] = run {
                if chart.scale.contains(v) {
                    shape = dot_at(
                        std::mem::take(&mut shape),
                        [x(i), chart.scale.y(v) * h],
                        color,
                        weight + 2.,
                    );
                }
                return;
            }
            let mut points = Vec::with_capacity(run.len());
            let flush = |shape: &mut Shape, points: &mut Vec<[f32; 2]>| {
                if points.len() > 1 {
                    *shape = std::mem::take(shape).stroke(std::mem::take(points), weight, c(color));
                } else {
                    points.clear();
                }
            };
            for pair in run.windows(2) {
                let [(i, a), (j, b)] = [pair[0], pair[1]];
                if let Some([p, q]) = clip((x(i), a), (x(j), b), chart.scale) {
                    if points.is_empty() {
                        points.push([p[0], p[1] * h]);
                    }
                    points.push([q[0], q[1] * h]);
                }
                if !chart.scale.contains(b) {
                    flush(&mut shape, &mut points);
                }
            }
            flush(&mut shape, &mut points);
        });
        if let Some((i, _)) = chart.hover
            && let Some(v) = value(&samples[i], ch).filter(|&v| chart.scale.contains(v))
        {
            let point = [x(i), chart.scale.y(v) * h];
            shape = dot_at(shape, point, chart.colors.plot, 8.);
            shape = dot_at(shape, point, color, 5.);
        }
    }
    shape
}

fn grid(chart: &Chart, w: f32, h: f32, ticks: &[(f32, f64)]) -> Shape {
    let p = chart.colors;
    let mut shape = Shape::new();
    for &(ratio, _) in ticks {
        let y = h * ratio;
        shape = shape.segment([0., y], [w, y], 1., LineCap::Butt, c(p.grid));
    }
    for y in [0., h] {
        shape = shape.segment([0., y], [w, y], 1., LineCap::Butt, c(p.border));
    }
    let divisions = (w / 75.).round().clamp(3., 16.) as usize;
    for i in 0..=divisions {
        let x = w * i as f32 / divisions as f32;
        shape = shape.segment([x, 0.], [x, h], 1., LineCap::Butt, c(p.grid));
    }
    if chart.scale.contains(0.) {
        let y = chart.scale.y(0.) * h;
        shape = shape.segment([0., y], [w, y], 1., LineCap::Butt, c(p.muted).alpha(0.55));
    }
    if let Some((i, y)) = chart.hover {
        let x = sample_x(i, chart.samples.len()) * w;
        let color = c(p.soft).alpha(0.75);
        shape = shape
            .segment([x, 0.], [x, h], 1., LineCap::Butt, color)
            .segment([0., y * h], [w, y * h], 1., LineCap::Butt, color);
    }
    shape
}

/// Display and export share the exact grid, clipping and stroke construction.
pub(super) fn axes(chart: &Chart, width: f32, height: f32, interactive: bool) -> El {
    let p = chart.colors;
    let w = (width - LEFT - RIGHT).max(1.);
    let h = (height - 14.).max(1.);
    let ticks = chart.scale.ticks(h, chart.manual);
    let mut labels = col().w(LEFT).h_full();
    for &(ratio, v) in &ticks {
        labels = labels.child(
            row()
                .absolute(0., ratio * h)
                .size(LEFT - 7., 14.)
                .center_y()
                .justify_end()
                .child(code(number(v), p.muted).font(AXIS).max_w(LEFT - 9.)),
        );
    }
    let mut shape = waves(chart, w, h, grid(chart, w, h, &ticks));
    let mut overlay = el().size(w, h).absolute(LEFT, 7.).inert();
    for (slot, position) in chart.marker_positions().into_iter().enumerate() {
        if let Some(fraction) = position {
            let x = fraction * w;
            let (name, color) = if slot == 0 {
                ("A", p.warning)
            } else {
                ("B", p.accent)
            };
            shape = shape.segment([x, 0.], [x, h], 1.5, LineCap::Butt, c(color));
            overlay = overlay.child(
                el().absolute(
                    (x - 7.).clamp(0., (w - 15.).max(0.)),
                    if slot == 0 { 0. } else { (h - 15.).max(0.) },
                )
                .size(15., 15.)
                .radius(3.)
                .center()
                .fill(c(color))
                .child(code(name, p.plot)),
            );
        }
    }
    if chart.channels.iter().all(|ch| !ch.on) {
        overlay = overlay
            .center()
            .child(small("点击图例重新显示通道", p.muted));
    }
    let mut graph = canvas(shape.view_box(w, h))
        .key("graph")
        .size(w, h)
        .fill(c(p.plot))
        .clip_rounded(2.);
    if interactive {
        graph = graph
            .cursor(Cursor::Crosshair)
            .label("滚轮缩放，拖动平移，依次单击放置 A、B 游标，拖动游标调整")
            .on_pointer_move_local(|s: &mut Workbench, e, tx| {
                let trace = &mut s.model.tab_mut().trace;
                trace.cursor = Some((e.x / e.w.max(1.)).clamp(0., 1.));
                trace.scope.hover_y = (e.y / e.h.max(1.)).clamp(0., 1.);
                tx.instant();
            })
            .on_hover_change(|s: &mut Workbench, on, tx| {
                if !on {
                    s.model.tab_mut().trace.cursor = None;
                    tx.instant();
                }
            })
            .on_wheel(move |s: &mut Workbench, e, tx| {
                tx.instant();
                s.model.tab_mut().trace.wheel(e, w)
            })
            .on_drag(|s: &mut Workbench, d, tx| {
                tx.instant();
                s.model.tab_mut().trace.drag(d);
            });
    }
    row()
        .key("axes")
        .w_full()
        .h(height)
        .center_y()
        .child(labels)
        .child(graph)
        .child(overlay)
}
