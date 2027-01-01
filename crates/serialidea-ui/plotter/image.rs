use super::{
    chart::{Chart, reading},
    graph,
    state::Trace,
};
use crate::{components::*, theme::c};
use rune::{AppSpec, El, Env, col, el};

// Export the inspected window at a stable 2× resolution, independent of how
// much room the terminal or the side panes currently leave on screen.
const WIDTH: f32 = 1024.;
const MAX_ROWS: usize = 32;

fn picture(chart: &Chart, height: f32) -> El {
    let p = chart.colors;
    let first = &chart.samples[0];
    let last = &chart.samples[chart.samples.len() - 1];
    let mut header = line()
        .px(16.)
        .h(42.)
        .child(bold("SerialIDEA   /   实时波形").color(c(p.text)))
        .child(spacer())
        .child(code(
            format!(
                "#{}  {}    —    #{}  {}     ·    {} 点",
                first.seq,
                first.time,
                last.seq,
                last.time,
                chart.samples.len()
            ),
            p.soft,
        ));
    if chart.markers[1].is_some() {
        header = header.child(code(chart.interval(), p.accent));
    }
    let mut root = col()
        .size(WIDTH, height)
        .fill(c(p.surface))
        .child(header)
        .child(graph::axes(chart, WIDTH, 346., false));
    let mut rows = chart.channels.iter().enumerate().filter(|(_, ch)| ch.on);
    for (i, ch) in rows.by_ref().take(MAX_ROWS) {
        let mut bar = line()
            .px(16.)
            .gap(10.)
            .h(24.)
            .child(dot(ch.color))
            .child(code(ch.name, p.text).w(128.))
            .child(code(reading(ch.current), ch.color).w(94.))
            .child(code(ch.summary(), p.soft));
        if chart.markers[1].is_some() {
            bar = bar
                .child(spacer())
                .child(code(chart.measurement(i), p.accent));
        }
        root = root.child(bar);
    }
    let remaining = rows.count();
    if remaining > 0 {
        root = root.child(
            line()
                .px(16.)
                .h(24.)
                .child(small(format!("另有 {remaining} 个通道已绘制"), p.muted)),
        );
    }
    root
}

impl Trace {
    /// Encode a chart, with no file access or dependency on the active window.
    /// Prefer `png_job` when queuing work from the interactive driver.
    pub fn snapshot_png(&self) -> Result<Vec<u8>, String> {
        if self.visible().samples.is_empty() {
            return Err("当前没有可导出的波形数据".into());
        }
        let chart = Chart::new(self, self.scope.light);
        let count = chart.channels.iter().filter(|ch| ch.on).count();
        let height = 404. + count.min(MAX_ROWS + 1) as f32 * 24.;
        let size = (WIDTH, height);
        let spec = AppSpec {
            families: (
                "Segoe UI, Microsoft YaHei UI, Microsoft YaHei, sans-serif",
                "Consolas, Microsoft YaHei UI, ui-monospace",
            ),
            ..AppSpec::without_init("SerialIDEA", size, |_: &(), _| el())
        };
        let mut runtime = spec
            .with_state(())
            .headless_runtime(size, Env::new(!self.scope.light, 1.));
        let pixels = runtime
            .capture_el_pixels(picture(&chart, height), size, 2.)
            .map_err(|e| format!("波形绘制失败 {e}"))?;
        pixels
            .with_rgba(encode)
            .ok_or_else(|| "波形画面为空".to_owned())?
            .map_err(|e| format!("PNG 编码失败 {e}"))
    }
}

pub(super) fn encode(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, png::EncodingError> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(rgba)?;
        writer.finish()?;
    }
    Ok(bytes)
}
