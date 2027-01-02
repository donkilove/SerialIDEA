use super::chart::{Scale, number};
use rune::{Drag, Phase, TextEdit, WheelEvent};
use serialidea_core::plotter::{MAX_PLOT_SAMPLES, PlotProtocol, PlotSample, PlotSeries};
use std::collections::HashMap;

pub(super) const WINDOWS: [usize; 7] = [50, 100, 200, 300, 500, 1000, MAX_PLOT_SAMPLES];

#[derive(Default)]
pub struct Trace {
    pub limited: bool,
    pub series: PlotSeries,
    pub frozen: Option<PlotSeries>,
    pub epoch: u64,
    pub protocol: PlotProtocol,
    pub hidden: Vec<usize>,
    pub zoom: usize,
    pub cursor: Option<f32>,
    pub scope: Scope,
}

#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Panel {
    #[default]
    Closed,
    Range,
    Channels,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Style {
    pub color: Option<usize>,
    pub thick: bool,
}

// Only this tab owns its navigation, measurements and channel preferences.
// Keep the public field default-constructible for the host's Trace { ..Default::default() }.
#[derive(Default)]
pub struct Scope {
    pub(super) panel: Panel,
    pub(super) limits: [TextEdit; 2],
    pub(super) manual: Option<Scale>,
    pub(super) styles: HashMap<String, Style>,
    pub(super) selected: usize,
    pub(super) hover_y: f32,
    pub(super) light: bool,
    navigation: Navigation,
    wheel: f32,
    dragging: Option<Gesture>,
}

#[derive(Clone, Copy, Default)]
struct Navigation {
    epoch: u64,
    // Sequences, not ring offsets. In particular a moving tail must not move
    // an inspected sample when old entries are evicted.
    first: Option<u64>,
    markers: [Option<u64>; 2],
}

struct Gesture {
    before: Navigation,
    first: u64,
    marker: Option<usize>,
    moved: bool,
}

impl Trace {
    /// Copy the inspected series exactly once. No text editor, borrowed model
    /// or live renderer crosses the worker-thread boundary.
    pub fn png_job(
        &self,
        light: bool,
    ) -> impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static + use<> {
        let data = self.visible().clone();
        let (epoch, zoom, cursor) = (self.epoch, self.zoom, self.cursor);
        let hidden = self.hidden.clone();
        let styles = self.scope.styles.clone();
        let (manual, selected) = (self.scope.manual, self.scope.selected);
        let (navigation, hover_y) = (self.nav(), self.scope.hover_y);
        move || {
            let trace = Trace {
                frozen: Some(data),
                hidden,
                zoom,
                epoch,
                cursor,
                scope: Scope {
                    manual,
                    selected,
                    styles,
                    navigation,
                    hover_y,
                    light,
                    ..Default::default()
                },
                ..Default::default()
            };
            trace.snapshot_png()
        }
    }

    pub fn visible(&self) -> &PlotSeries {
        self.frozen.as_ref().unwrap_or(&self.series)
    }

    pub(super) fn limit(&self) -> usize {
        WINDOWS[self.zoom.min(WINDOWS.len() - 1)]
    }

    fn nav(&self) -> Navigation {
        if self.scope.navigation.epoch == self.epoch {
            self.scope.navigation
        } else {
            Navigation {
                epoch: self.epoch,
                ..Default::default()
            }
        }
    }

    fn first_index(&self, seq: Option<u64>) -> usize {
        let samples = &self.visible().samples;
        let end = samples.len().saturating_sub(self.limit());
        seq.map_or(end, |s| samples.partition_point(|v| v.seq < s).min(end))
    }

    pub(super) fn window(&self) -> &[PlotSample] {
        let samples = &self.visible().samples;
        let first = self.first_index(self.nav().first);
        &samples[first..(first + self.limit()).min(samples.len())]
    }

    pub(super) fn historical(&self) -> bool {
        self.nav().first.is_some()
    }

    pub(super) fn markers(&self) -> [Option<u64>; 2] {
        if self.frozen.is_some() {
            self.nav().markers
        } else {
            [None; 2]
        }
    }

    pub(super) fn clear_markers(&mut self) {
        self.scope.navigation = Navigation {
            markers: [None; 2],
            ..self.nav()
        };
    }

    fn seek(&mut self, offset: f32) {
        let samples = &self.visible().samples;
        let max = samples.len().saturating_sub(self.limit());
        let index = (offset.round() as usize).min(max);
        let first = (index < max).then(|| samples[index].seq);
        self.scope.navigation = Navigation {
            first,
            ..self.nav()
        };
    }

    pub(super) fn zoom_at(&mut self, inward: bool, fraction: f32) {
        let next = if inward {
            self.zoom.saturating_sub(1)
        } else {
            self.zoom.saturating_add(1)
        }
        .min(WINDOWS.len() - 1);
        self.set_window_at(next, fraction);
    }

    pub(super) fn set_window(&mut self, index: usize) {
        self.set_window_at(index.min(WINDOWS.len() - 1), 1.);
    }

    fn set_window_at(&mut self, index: usize, fraction: f32) {
        let anchor = fraction.clamp(0., 1.);
        let old = self.window().len().saturating_sub(1) as f32;
        let position = self.first_index(self.nav().first) as f32 + old * anchor;
        self.zoom = index.min(WINDOWS.len() - 1);
        let new = self
            .visible()
            .samples
            .len()
            .min(self.limit())
            .saturating_sub(1) as f32;
        self.seek(position - new * anchor);
    }

    pub(super) fn wheel(&mut self, e: WheelEvent, width: f32) -> bool {
        if e.cancelled || e.momentum || e.dy == 0. {
            return false;
        }
        let amount = e
            .ticks
            .unwrap_or_else(|| if e.precise { e.dy / 48. } else { e.dy.signum() });
        if self.scope.wheel.signum() != amount.signum() {
            self.scope.wheel = 0.;
        }
        self.scope.wheel += amount;
        let anchor = (e.x / width.max(1.)).clamp(0., 1.);
        for _ in 0..(self.scope.wheel.abs() as usize).min(WINDOWS.len()) {
            self.zoom_at(amount > 0., anchor);
        }
        self.scope.wheel = self.scope.wheel.fract();
        true
    }

    pub(super) fn resume(&mut self) {
        self.frozen = None;
        self.cursor = None;
        self.scope.navigation = Navigation::default();
        self.scope.dragging = None;
        self.scope.wheel = 0.;
    }

    pub(super) fn pause(&mut self) {
        if self.frozen.is_some() {
            self.resume();
        } else if !self.series.samples.is_empty() {
            self.frozen = Some(self.series.clone());
        }
    }

    /// Clear sample-dependent UI state when the host replaces the decoder.
    pub fn reset_plot_view(&mut self) {
        self.resume();
        self.hidden.clear();
        self.scope.selected = 0;
        self.scope.panel = Panel::Closed;
    }

    pub(super) fn toggle(&mut self, ch: usize) {
        if self.hidden.contains(&ch) {
            self.hidden.retain(|&i| i != ch);
            self.scope.selected = ch;
        } else {
            self.hidden.push(ch);
            if self.scope.selected == ch {
                self.scope.selected = (0..self.visible().channels.len())
                    .find(|i| !self.hidden.contains(i))
                    .unwrap_or(0);
            }
        }
    }

    pub(super) fn edit_style(&mut self, ch: usize, edit: impl FnOnce(&mut Style)) {
        if let Some(name) = self.visible().channels.get(ch).cloned() {
            edit(self.scope.styles.entry(name).or_default());
            self.scope.selected = ch;
        }
    }

    pub(super) fn open_range(&mut self, scale: Scale) {
        let limits = [scale.lo, scale.hi];
        if self.scope.manual.is_none() {
            self.scope.limits = limits.map(|v| TextEdit::new(number(v)));
        }
        if self.draft_range().is_none()
            || (self.scope.manual.is_some() && self.draft_range() != Some(scale))
        {
            self.scope.limits = limits.map(|v| TextEdit::new(format!("{v:?}")));
        }
        self.scope.panel = Panel::Range;
    }

    pub(super) fn draft_range(&self) -> Option<Scale> {
        let [lo, hi] = self
            .scope
            .limits
            .each_ref()
            .map(|edit| edit.text.trim().parse::<f64>().ok());
        Scale::new(lo?, hi?)
    }

    pub(super) fn apply_range(&mut self) {
        if let Some(scale) = self.draft_range() {
            self.scope.manual = Some(scale);
            self.scope.panel = Panel::Closed;
        }
    }

    fn place_marker(&mut self, slot: Option<usize>, fraction: f32) {
        let samples = self.window();
        if samples.is_empty() {
            return;
        }
        let seq = samples[sample_index(fraction, samples.len())].seq;
        // A measurement must survive live buffer turnover until the user resumes.
        if self.frozen.is_none() {
            self.pause();
        }
        let mut nav = self.nav();
        if let Some(i) = slot {
            nav.markers[i] = Some(seq);
        } else if nav.markers[0].is_some() && nav.markers[1].is_none() {
            nav.markers[1] = Some(seq);
        } else {
            nav.markers = [Some(seq), None];
        }
        self.scope.navigation = nav;
    }

    pub(super) fn drag(&mut self, d: &Drag) {
        let width = d.w.max(1.);
        let samples = self.window();
        let Some(first) = samples.first() else { return };
        let intervals = samples.len().saturating_sub(1) as f32;
        if d.phase == Phase::Down {
            let marker = self.markers().into_iter().enumerate().find_map(|(i, seq)| {
                let pos = samples.binary_search_by_key(&seq?, |s| s.seq).ok()?;
                let x = sample_x(pos, samples.len()) * width;
                ((x - d.x).abs() <= 6.).then_some(i)
            });
            self.scope.dragging = Some(Gesture {
                before: self.nav(),
                first: first.seq,
                marker,
                moved: false,
            });
            return;
        }
        let Some(mut gesture) = self.scope.dragging.take() else {
            return;
        };
        if gesture.before.epoch != self.epoch {
            return;
        }
        if d.cancelled() {
            self.scope.navigation = gesture.before;
            return;
        }
        gesture.moved |= d.dx.abs().max(d.dy.abs()) > 3.;
        if gesture.moved {
            if gesture.marker.is_some() {
                self.place_marker(gesture.marker, d.x / width);
            } else {
                let start = self.first_index(Some(gesture.first));
                self.seek(start as f32 - d.dx * intervals / width);
            }
        } else if d.phase == Phase::Up {
            self.place_marker(None, d.x / width);
        }
        if d.phase == Phase::Move {
            self.scope.dragging = Some(gesture);
        }
    }
}

pub(super) fn sample_index(fraction: f32, len: usize) -> usize {
    (fraction.clamp(0., 1.) * len.saturating_sub(1) as f32).round() as usize
}

pub(super) fn sample_x(index: usize, len: usize) -> f32 {
    if len < 2 {
        0.5
    } else {
        index as f32 / (len - 1) as f32
    }
}
