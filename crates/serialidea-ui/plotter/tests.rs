use super::{
    chart::{Chart, Palette, Scale, clip, peaks},
    state::{Trace, sample_index, sample_x},
};
use crate::{Action, Controller, FileTask, Model, Tab, Workbench};
use rune::{AppSpec, Env, Runtime, TextEdit, Tx, Waker, WheelEvent};
use serialidea_core::plotter::{PlotSample, PlotSeries};
use std::io::Cursor;

fn data(count: usize) -> PlotSeries {
    PlotSeries {
        channels: vec!["CH1".into(), "CH2".into(), "CH3".into()],
        samples: (0..count)
            .map(|i| {
                let phase = i as f64 * 0.065;
                PlotSample {
                    seq: i as u64 + 1,
                    time: format!("12:01:{:02}.{:03}", i / 100, i % 100 * 10),
                    values: vec![
                        Some(phase.sin()),
                        Some(phase.cos() * 0.5),
                        Some(0.7 - (phase * 0.2).fract()),
                    ],
                }
            })
            .collect(),
    }
}

fn trace(count: usize) -> Trace {
    Trace {
        series: data(count),
        zoom: 2,
        ..Default::default()
    }
}

#[test]
fn zoom_keeps_anchor_and_history_tracks_sequence_across_ring_turnover() {
    let mut t = trace(1000);
    assert_eq!(t.window()[0].seq, 801);
    let center = t.window()[sample_index(0.5, 200)].seq;
    t.zoom_at(true, 0.5);
    assert_eq!(t.limit(), 100);
    assert_eq!(t.window()[sample_index(0.5, 100)].seq, center);
    t.series = data(1060);
    t.series.samples.drain(..60);
    assert_eq!(t.window()[0].seq, 851);
    t.series.samples.drain(..800);
    assert_eq!(t.window()[0].seq, 861);
    t.resume();
    assert_eq!(t.window()[0].seq, 961);
    t.zoom_at(false, 1.);
    assert_eq!(t.window().last().unwrap().seq, 1060);
    t.zoom = usize::MAX;
    t.zoom_at(false, 0.);
    assert_eq!(t.limit(), 2000);
}

#[test]
fn precise_wheel_accumulates_and_button_zoom_preserves_tail() {
    let mut t = trace(250);
    let step = WheelEvent::new(0., 16.).at(150., 10.).precise(true);
    for _ in 0..2 {
        assert!(t.wheel(step, 300.));
        assert_eq!(t.zoom, 2);
    }
    assert!(t.wheel(step, 300.));
    assert_eq!(t.zoom, 1);
    assert_eq!(t.window()[0].seq, 101);
    t.resume();
    for _ in 0..10 {
        t.zoom_at(true, 1.);
    }
    assert!(!t.historical());
    assert_eq!(t.window()[0].seq, 201);
    assert_eq!(sample_x(0, 1), 0.5);
}

#[test]
fn stats_skip_missing_values_preserve_zero_and_ignore_hidden_channels_for_range() {
    let mut t = trace(202);
    for sample in &mut t.series.samples {
        sample.values = vec![None, Some(10_000.)];
    }
    t.series.samples[0].values[0] = Some(-1e12); // Outside the current window.
    for (idx, v) in [0., 3., 9., f64::NAN, f64::INFINITY]
        .into_iter()
        .enumerate()
    {
        t.series.samples[2 + idx].values[0] = Some(v);
    }
    t.toggle(1);
    let chart = Chart::new(&t, false);
    let stats = chart.channels[0].stats.unwrap();
    assert_eq!(
        (stats.min, stats.max, stats.avg, stats.last),
        (0., 9., 4., 9.)
    );
    assert!(chart.scale.lo < 0. && chart.scale.hi < 10.);
    assert!(chart.channels[2].stats.is_none());
    t.cursor = Some(1.);
    assert_eq!(Chart::new(&t, false).channels[0].current, None);
    t.toggle(0);
    assert_eq!(Chart::new(&t, false).scale, Scale { lo: -1., hi: 1. });
}

#[test]
fn range_validates_extremes_and_clips_crossings_without_false_plateaus() {
    let mut t = trace(2);
    for (s, v) in t.series.samples.iter_mut().zip([f64::MIN, f64::MAX]) {
        s.values = vec![Some(v)];
    }
    let chart = Chart::new(&t, false);
    assert_eq!(chart.channels[0].stats.unwrap().avg, 0.);
    assert_eq!(chart.scale.y(0.), 0.5);
    assert_eq!(chart.scale.at(0.5), 0.);
    for (lo, hi) in [
        ("NaN", "1"),
        ("0", "inf"),
        ("1", "1"),
        ("10", "0"),
        ("", "2"),
    ] {
        t.scope.limits = [TextEdit::new(lo), TextEdit::new(hi)];
        t.apply_range();
        assert!(t.scope.manual.is_none());
    }
    t.scope.limits = [TextEdit::new(" -1e0 "), TextEdit::new("1")];
    t.apply_range();
    let scale = t.scope.manual.unwrap();
    assert_eq!(clip((0., 2.), (10., 100.), scale), None);
    assert_eq!(clip((0., -2.), (8., 2.), scale), Some([[2., 1.], [6., 0.]]));
    assert_eq!(clip((0., 1.), (8., -1.), scale), Some([[0., 0.], [8., 1.]]));
}

#[test]
fn tick_steps_stay_legible_and_respect_manual_endpoints() {
    let scale = Scale::new(-1.15999, 1.16).unwrap();
    let ticks = scale.ticks(108., false);
    assert_eq!(
        ticks.iter().map(|t| t.1).collect::<Vec<_>>(),
        [1., 0.5, 0., -0.5, -1.]
    );
    for height in [15., 32., 80., 360.] {
        let ticks = scale.ticks(height, true);
        assert_eq!(ticks[0].1, scale.hi);
        assert_eq!(ticks.last().unwrap().1, scale.lo);
        assert!(
            ticks
                .windows(2)
                .all(|pair| (pair[1].0 - pair[0].0) * height >= 14.)
        );
    }
    for (lo, hi) in [(0., f64::from_bits(1)), (f64::MIN, f64::MAX)] {
        assert_eq!(
            Scale::new(lo, hi).unwrap().ticks(100., false),
            [(0., hi), (1., lo)]
        );
    }
}

#[test]
fn connection_gaps_break_both_full_resolution_and_decimated_curves() {
    let mut d = data(2000);
    for sample in &mut d.samples[17..] {
        sample.seq += 1;
    }
    for width in [32, 2000] {
        let mut runs = Vec::new();
        peaks(&d.samples, 0, width, |run| runs.push(run.to_vec()));
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].last().unwrap().0, 16);
        assert_eq!(runs[1].first().unwrap().0, 17);
        assert_eq!(runs[1].last().unwrap().0, 1999);
    }
}

#[test]
fn decimation_retains_ordered_extrema_run_endpoints_and_singletons() {
    let mut d = data(2000);
    for s in &mut d.samples {
        s.values = vec![Some(0.)];
    }
    for (idx, v) in [
        (34, 90.),
        (35, -45.),
        (36, f64::NAN),
        (38, f64::INFINITY),
        (1300, -12.),
        (1301, 76.),
    ] {
        d.samples[idx].values[0] = Some(v);
    }
    let mut runs = Vec::new();
    peaks(&d.samples, 0, 50, |run| runs.push(run.to_vec()));
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[0], [(0, 0.), (34, 90.), (35, -45.)]);
    assert_eq!(runs[1], [(37, 0.)]);
    assert_eq!(runs[2][0].0, 39);
    assert!(runs[2].windows(2).any(|p| p == [(1300, -12.), (1301, 76.)]));
    assert_eq!(runs[2].last().unwrap().0, 1999);
    assert!(runs[2].len() <= 102);
    assert!(runs.iter().all(|r| r.windows(2).all(|w| w[0].0 < w[1].0)));
}

#[test]
fn frozen_csv_uses_full_snapshot_even_after_live_replacement_and_zoom() {
    let mut t = trace(240);
    let csv = t.visible().to_csv();
    t.pause();
    t.series = data(4);
    t.zoom_at(true, 0.2);
    t.toggle(1);
    assert_eq!(t.window().len(), 100);
    assert_eq!(t.visible().to_csv(), csv);
    assert!(csv.starts_with("seq,time,CH1,CH2,CH3\n"));
    assert_eq!(csv.lines().count(), 241);
    t.pause();
    assert_eq!(t.visible().to_csv().lines().count(), 5);
    assert!(!t.historical());
}

struct Fixture;
impl Controller for Fixture {
    fn setup(&mut self, _: &mut Model, _: Waker) -> Result<(), String> {
        Ok(())
    }
    fn poll(&mut self, _: &mut Model, _: &mut Tx) -> bool {
        false
    }
    fn handle(&mut self, m: &mut Model, action: Action) -> Result<(), String> {
        let t = &mut m.tab_mut().trace;
        match action {
            Action::ClearPlot => {
                t.series = PlotSeries::default();
                t.epoch += 1;
            }
            Action::Protocol(p) => t.protocol = p,
            Action::PlotImage(id, generation, path) => {
                m.note = format!("png {id} {generation} {}", path.display());
            }
            Action::File(FileTask::Csv, id, generation, path) => {
                m.note = format!("csv {id} {generation} {}", path.display());
            }
            other => panic!("unexpected action {other:?}"),
        }
        Ok(())
    }
}

fn bench(light: bool) -> Workbench {
    let tabs = ["a", "b"].map(|id| {
        let mut t = Tab::new(id.into(), Default::default());
        t.trace = trace(400);
        t
    });
    let mut m = Model {
        replay_name: None,
        replay_loading: false,
        inspection: Default::default(),
        skipped_batches: 0,
        shell: Default::default(),
        highlight_defaults: tabs[0].highlights.clone(),
        tabs: tabs.into(),
        active: 0,
        reveal_tab: false,
        ports: vec![],
        isolated: true,
        layout: Default::default(),
        commands: vec![],
        rules: vec![],
        sequences: vec![],
        note: String::new(),
        palette: None,
        picker: None,
        editor: None,
        highlight_filter: None,
        group_rename: None,
        reply_group: None,
        current_sequence: 0,
        sequence_detail: false,
        advanced: false,
    };
    m.shell.light = light;
    Workbench {
        model: m,
        driver: Box::new(Fixture),
    }
}

fn runtime(size: (f32, f32), light: bool) -> Runtime<Workbench> {
    let spec = AppSpec::without_init("plot", size, |s: &Workbench, cx| {
        let (w, h) = cx.window_size();
        super::view(&s.model, h, w)
    });
    let mut rt = spec
        .with_state(bench(light))
        .headless_runtime(size, Env::new(!light, 1.));
    rt.frame(0.);
    rt
}

fn capture(rt: &mut Runtime<Workbench>, name: &str) {
    if std::env::var_os("SERIALIDEA_PLOT_QA").is_none() {
        return;
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/rune-qa");
    std::fs::create_dir_all(&dir).unwrap();
    let pixels = rt.capture_subtree_pixels("plotter").unwrap();
    let png = pixels.with_rgba(super::image::encode).unwrap().unwrap();
    std::fs::write(dir.join(format!("plot-{name}.png")), png).unwrap();
}

fn click_at(rt: &mut Runtime<Workbench>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}

fn click(rt: &mut Runtime<Workbench>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    click_at(rt, x, y);
}

#[test]
fn minimum_workbench_with_both_sidebars_and_composer_keeps_plot_controls_inside() {
    let size = (960., 620.);
    let mut workbench = bench(false);
    let layout = &mut workbench.model.layout;
    layout.plotter_open = true;
    layout.composer_open = true;
    layout.left_panel = Some("ports".into());
    layout.right_panel = Some("inspector".into());
    let spec = AppSpec {
        families: (
            "Segoe UI, Microsoft YaHei UI, Microsoft YaHei, sans-serif",
            "Consolas, Microsoft YaHei UI, ui-monospace",
        ),
        ..AppSpec::without_init("plot", size, crate::view)
    };
    let mut rt = spec
        .with_state(workbench)
        .headless_runtime(size, Env::new(true, 1.5));
    rt.frame(0.);
    let left = rt.find("left-split").unwrap().0;
    let right = rt.find("right-split").unwrap().0;
    let top = rt.find("plot-split").unwrap().1;
    let bottom = rt.find("composer-split").unwrap().1;
    for key in [
        "protocol",
        "zoom-in",
        "plot-png",
        "hide-plot",
        "graph",
        "channel-2",
    ] {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            (left..right).contains(&x) && (top..bottom).contains(&y),
            "{key} ({x}, {y})"
        );
    }
    click(&mut rt, "pause-plot");
    assert!(rt.state.model.tab().trace.frozen.is_some());
    click(&mut rt, "channel-2");
    assert_eq!(rt.state.model.tab().trace.hidden, [2]);
    capture(&mut rt, "workbench-min");
}

#[test]
fn rune_pointer_wheel_pan_drag_markers_and_resume_are_tab_local() {
    let mut rt = runtime((900., 225.), false);
    capture(&mut rt, "desktop");
    let (x, y) = rt.find("graph").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.02);
    capture(&mut rt, "hover");
    assert!((rt.state.model.tab().trace.cursor.unwrap() - 0.5).abs() < 0.01);
    rt.wheel_event(WheelEvent::new(0., 60.).at(x, y));
    rt.frame(0.02);
    let t = &rt.state.model.tab().trace;
    assert_eq!(t.limit(), 100);
    let start = t.window()[0].seq;
    rt.pointer_down(x, y);
    rt.pointer_move(x + 100., y);
    rt.frame(0.02);
    rt.pointer_up(x + 100., y);
    rt.frame(0.02);
    let t = &rt.state.model.tab().trace;
    assert!(t.window()[0].seq < start);
    assert_eq!(t.markers(), [None; 2]);
    click_at(&mut rt, x - 120., y);
    click_at(&mut rt, x + 120., y);
    capture(&mut rt, "cursors");
    let [Some(a), Some(b)] = rt.state.model.tab().trace.markers() else {
        panic!("missing cursors")
    };
    assert!(a < b);
    assert!(
        Chart::new(&rt.state.model.tab().trace, false)
            .interval()
            .contains(&format!("{} ms", (b - a) * 10))
    );
    rt.pointer_down(x - 120., y);
    rt.pointer_move(x - 60., y);
    rt.pointer_up(x - 60., y);
    rt.frame(0.02);
    let [next_a, next_b] = rt.state.model.tab().trace.markers();
    assert!(next_a.unwrap() > a);
    assert_eq!(next_b, Some(b));
    click(&mut rt, "plot-measure-channel");
    assert_eq!(rt.state.model.tab().trace.scope.selected, 1);
    rt.update(|s, _| s.model.active = 1);
    rt.frame(0.02);
    assert_eq!(rt.state.model.tab().trace.markers(), [None; 2]);
    assert_eq!(rt.state.model.tab().trace.limit(), 200);
    assert_eq!(rt.state.model.tab().trace.scope.selected, 0);
    rt.update(|s, _| s.model.active = 0);
    rt.frame(0.02);
    assert_eq!(rt.state.model.tab().trace.markers(), [next_a, next_b]);
    click(&mut rt, "plot-cursors-clear");
    assert_eq!(rt.state.model.tab().trace.markers(), [None; 2]);
    click(&mut rt, "pause-plot");
    assert!(rt.state.model.tab().trace.frozen.is_none());
    assert_eq!(rt.state.model.tab().trace.window().last().unwrap().seq, 400);
}

#[test]
fn compact_light_controls_are_reachable_and_clear_invalidates_measurements() {
    let mut rt = runtime((375., 142.), true);
    capture(&mut rt, "compact-light");
    for key in [
        "protocol",
        "zoom-in",
        "zoom-out",
        "plot-settings",
        "plot-csv",
        "plot-png",
        "pause-plot",
        "clear-plot",
        "hide-plot",
        "graph",
        "channel-1",
    ] {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            (0.0..375.).contains(&x) && (0.0..142.).contains(&y),
            "{key} ({x}, {y})"
        );
    }
    click(&mut rt, "zoom-in");
    assert_eq!(rt.state.model.tab().trace.zoom, 1);
    click(&mut rt, "zoom-out");
    click(&mut rt, "channel-1");
    assert_eq!(rt.state.model.tab().trace.hidden, [1]);
    click(&mut rt, "channel-color-0");
    capture(&mut rt, "compact-channel");
    click(&mut rt, "plot-color-4");
    click(&mut rt, "plot-thick");
    let chart = Chart::new(&rt.state.model.tab().trace, true);
    assert_eq!(chart.channels[0].color, Palette::new(true).traces[4]);
    assert!(chart.channels[0].thick);
    click(&mut rt, "plot-solo");
    assert_eq!(rt.state.model.tab().trace.hidden, [1, 2]);
    click(&mut rt, "plot-options-switch");
    capture(&mut rt, "compact-axis");
    rt.update(|s, _| {
        s.model.tab_mut().trace.scope.limits = [TextEdit::new("-0.5"), TextEdit::new("0.5")]
    });
    rt.frame(0.02);
    click(&mut rt, "plot-y-apply");
    assert_eq!(
        rt.state.model.tab().trace.scope.manual,
        Scale::new(-0.5, 0.5)
    );
    click(&mut rt, "plot-settings");
    click(&mut rt, "plot-y-auto");
    assert!(rt.state.model.tab().trace.scope.manual.is_none());
    let (x, y) = rt.find("graph").unwrap();
    click_at(&mut rt, x - 70., y);
    click_at(&mut rt, x + 70., y);
    capture(&mut rt, "compact-cursors");
    click(&mut rt, "clear-plot");
    let t = &rt.state.model.tab().trace;
    assert!(t.frozen.is_none() && t.hidden.is_empty() && t.cursor.is_none());
    assert_eq!(t.markers(), [None; 2]);
    assert!(rt.find("plot-empty").is_some());
    assert!(t.snapshot_png().is_err());
}

#[test]
fn measured_time_handles_midnight_sparse_data_and_reverse_order() {
    let mut t = trace(2);
    t.series.samples[0].time = "23:59:59.990".into();
    t.series.samples[1].time = "00:00:00.005".into();
    t.series.samples[0].values = vec![Some(-4.), None];
    t.series.samples[1].values = vec![Some(2.), Some(1.)];
    let mut chart = Chart::new(&t, false);
    chart.markers = [chart.samples.first(), chart.samples.last()];
    assert_eq!(chart.interval(), "Δ# 1  Δt 15 ms");
    assert_eq!(chart.delta(0), Some(6.));
    assert_eq!(chart.delta(1), None);
    chart.markers.swap(0, 1);
    assert_eq!(chart.interval(), "Δ# -1  Δt -15 ms");
    assert_eq!(chart.delta(0), Some(-6.));
}

#[test]
fn save_dialog_uses_the_original_tab_and_generation_even_after_switching() {
    let mut rt = runtime((375., 142.), true);
    for (key, ext) in [("plot-csv", "csv"), ("plot-png", "png")] {
        rt.update(|s, _| {
            s.model.active = 0;
            s.model.tabs[0].generation = 19;
            s.model.note.clear();
        });
        rt.frame(0.02);
        click(&mut rt, key);
        let (_, options) = rt.file_dialog().expect("save dialog");
        assert_eq!(options.file_name, Some(format!("wave.{ext}")));
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.02);
        assert!(rt.state.model.note.is_empty());
        click(&mut rt, key);
        rt.update(|s, _| {
            s.model.active = 1;
            s.model.tabs[0].generation = 20;
        });
        let name = format!("波形.{ext}");
        rt.resolve_file_dialog(Some(name.clone().into())).unwrap();
        rt.frame(0.02);
        assert_eq!(rt.state.model.note, format!("{ext} a 19 {name}"));
    }
}

#[test]
fn png_worker_captures_the_visible_frozen_window_palette_and_channel_mask() {
    let mut t = trace(2000);
    t.toggle(1);
    t.pause();
    t.series = PlotSeries::default();
    let job = t.png_job(true);
    t.resume();
    let bytes = std::thread::spawn(job).join().unwrap().unwrap();
    let mut reader = png::Decoder::new(Cursor::new(&bytes)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.width, 2048);
    assert!(info.height >= 850);
    assert_eq!(info.color_type, png::ColorType::Rgba);
    let colors = Palette::new(true);
    let start = info.width as usize * 4;
    let count = |color: u32| {
        pixels[110 * start..750 * start]
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| {
                p[..3]
                    .iter()
                    .zip(&color.to_be_bytes()[1..])
                    .all(|(a, b)| a.abs_diff(*b) < 4)
            })
            .count()
    };
    assert!(count(colors.plot) > 100_000);
    assert!(count(colors.traces[0]) > 500);
    assert_eq!(count(colors.traces[1]), 0);
    assert!(count(colors.traces[2]) > 500);
    if std::env::var_os("SERIALIDEA_PLOT_QA").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/rune-qa");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("plot-export.png"), bytes).unwrap();
    }
}
