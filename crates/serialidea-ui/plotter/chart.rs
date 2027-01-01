//! All measurements use raw samples. Only the final stroke is thinned.
use super::state::{Trace, sample_index, sample_x};
use crate::theme::*;
use serialidea_core::plotter::PlotSample;

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub surface: u32,
    pub plot: u32,
    pub grid: u32,
    pub border: u32,
    pub text: u32,
    pub soft: u32,
    pub muted: u32,
    pub hover: u32,
    pub active: u32,
    pub accent: u32,
    pub warning: u32,
    pub error: u32,
    pub traces: [u32; 6],
}

impl Palette {
    pub fn new(light: bool) -> Self {
        if light {
            Self {
                surface: 0xffffff,
                plot: 0xf7f9fc,
                grid: 0xe2e8f0,
                border: 0xc9d3e0,
                text: 0x17253a,
                soft: 0x37465e,
                muted: 0x52647c,
                hover: 0xe9eef6,
                active: 0xddeaff,
                accent: 0x205ab3,
                warning: 0xa2540c,
                error: 0xb42640,
                traces: [0x00785e, 0x215ec8, 0xb2510a, 0x8044b6, 0xc13152, 0x617712],
            }
        } else {
            Self {
                surface: SURFACE,
                plot: INPUT,
                grid: 0x303541,
                border: BORDER,
                text: TEXT,
                soft: SOFT,
                muted: MUTED,
                hover: HOVER,
                active: ACTIVE,
                accent: ACCENT,
                warning: YELLOW,
                error: RED,
                traces: TRACES,
            }
        }
    }
}

pub(super) fn value(sample: &PlotSample, ch: usize) -> Option<f64> {
    sample
        .values
        .get(ch)
        .copied()
        .flatten()
        .filter(|v| v.is_finite())
}

pub(super) fn number(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    if v == 0. {
        return "0".into();
    }
    if !(0.001..100_000.).contains(&v.abs()) {
        return format!("{v:.2e}");
    }
    let digits = (4 - v.abs().log10().floor() as i32).clamp(0, 6) as usize;
    if digits == 0 {
        format!("{v:.0}")
    } else {
        format!("{v:.digits$}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .into()
    }
}

pub(super) fn reading(v: Option<f64>) -> String {
    v.map_or_else(|| "—".into(), number)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Scale {
    pub lo: f64,
    pub hi: f64,
}

impl Scale {
    pub fn new(lo: f64, hi: f64) -> Option<Self> {
        (lo.is_finite() && hi.is_finite() && lo < hi).then_some(Self { lo, hi })
    }

    fn auto(channels: &[Channel]) -> Self {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for channel in channels.iter().filter(|ch| ch.on) {
            if let Some(stats) = channel.stats {
                lo = lo.min(stats.min);
                hi = hi.max(stats.max);
            }
        }
        let fallback = Self { lo: -1., hi: 1. };
        if !lo.is_finite() {
            return fallback;
        }
        let pad = if lo == hi {
            (lo.abs() * 0.2).max(1.)
        } else {
            // Scale before subtracting so opposite-sign extremes remain finite.
            (hi * 0.08 - lo * 0.08).max(f64::from_bits(1))
        };
        Self::new((lo - pad).max(f64::MIN), (hi + pad).min(f64::MAX)).unwrap_or(fallback)
    }

    pub fn contains(self, v: f64) -> bool {
        (self.lo..=self.hi).contains(&v)
    }

    pub fn y(self, v: f64) -> f32 {
        fraction(self.hi, self.lo, v)
    }

    pub fn at(self, y: f32) -> f64 {
        let y = f64::from(y.clamp(0., 1.));
        self.hi * (1. - y) + self.lo * y
    }

    /// Prefer readable divisions, aligned to zero. Keep the exact endpoints
    /// of a manual range and fall back to them on tiny or extreme spans.
    pub fn ticks(self, height: f32, manual: bool) -> Vec<(f32, f64)> {
        let endpoints = [(0., self.hi), (1., self.lo)];
        let count = (height / 20.).clamp(1., 10.) as f64;
        let raw = (self.hi - self.lo) / count;
        let unit = 10_f64.powf(raw.log10().floor());
        let Some(step) = [1., 2., 2.5, 5., 10.]
            .map(|v| v * unit)
            .into_iter()
            .find(|v| v.is_finite() && *v > 0. && *v >= raw)
        else {
            return endpoints.to_vec();
        };
        let top = (self.hi / step).floor();
        let mut ticks = Vec::with_capacity(12);
        if manual {
            ticks.push(endpoints[0]);
        }
        for i in 0..=10 {
            let v = (top - f64::from(i)) * step;
            if !self.contains(v) {
                continue;
            }
            let y = self.y(v);
            if manual && (1. - y) * height < 17. {
                continue;
            }
            if ticks
                .last()
                .is_none_or(|(prev, _)| (y - prev) * height >= 17.)
            {
                ticks.push((y, v));
            }
        }
        if manual {
            ticks.push(endpoints[1]);
        }
        if ticks.len() < 2 {
            endpoints.to_vec()
        } else {
            ticks
        }
    }
}

fn fraction(a: f64, b: f64, v: f64) -> f32 {
    let delta = b - a;
    let ratio = if delta.is_infinite() {
        (v * 0.5 - a * 0.5) / (b * 0.5 - a * 0.5)
    } else {
        (v - a) / delta
    };
    ratio.clamp(0., 1.) as f32
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stats {
    pub min: f64,
    pub max: f64,
    pub avg: f64,
    pub last: f64,
}

impl Stats {
    fn compute(samples: &[PlotSample], ch: usize) -> Option<Self> {
        let mut iter = samples.iter().filter_map(|s| value(s, ch));
        let first = iter.next()?;
        let mut stats = Self {
            min: first,
            max: first,
            avg: first,
            last: first,
        };
        for (i, v) in iter.enumerate() {
            let n = (i + 2) as f64;
            stats.min = stats.min.min(v);
            stats.max = stats.max.max(v);
            stats.last = v;
            let delta = v - stats.avg;
            stats.avg = if delta.is_finite() {
                stats.avg + delta / n
            } else {
                stats.avg * ((n - 1.) / n) + v / n
            };
        }
        Some(stats)
    }
}

pub(super) struct Channel<'a> {
    pub name: &'a str,
    pub color: u32,
    pub on: bool,
    pub thick: bool,
    pub stats: Option<Stats>,
    pub current: Option<f64>,
}

impl Channel<'_> {
    pub fn summary(&self) -> String {
        self.stats.map_or_else(
            || "暂无有效采样".into(),
            |s| {
                format!(
                    "min {}  max {}  avg {}",
                    number(s.min),
                    number(s.max),
                    number(s.avg)
                )
            },
        )
    }
}

pub(super) struct Chart<'a> {
    pub samples: &'a [PlotSample],
    pub channels: Vec<Channel<'a>>,
    pub selected: usize,
    pub scale: Scale,
    pub manual: bool,
    pub hover: Option<(usize, f32)>,
    pub markers: [Option<&'a PlotSample>; 2],
    pub colors: Palette,
}

impl<'a> Chart<'a> {
    pub fn new(trace: &'a Trace, light: bool) -> Self {
        let colors = Palette::new(light);
        let samples = trace.window();
        let hover = trace
            .cursor
            .filter(|_| !samples.is_empty())
            .map(|x| (sample_index(x, samples.len()), trace.scope.hover_y));
        let data = trace.visible();
        let channels: Vec<_> = data
            .channels
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let style = trace.scope.styles.get(name).copied().unwrap_or_default();
                let stats = Stats::compute(samples, i);
                Channel {
                    name,
                    color: colors.traces[style.color.unwrap_or(i) % colors.traces.len()],
                    on: !trace.hidden.contains(&i),
                    thick: style.thick,
                    stats,
                    current: match hover {
                        Some((idx, _)) => value(&samples[idx], i),
                        None => stats.map(|s| s.last),
                    },
                }
            })
            .collect();
        let markers = trace.markers().map(|seq| {
            seq.and_then(|seq| data.samples.binary_search_by_key(&seq, |s| s.seq).ok())
                .map(|i| &data.samples[i])
        });
        Self {
            samples,
            selected: trace.scope.selected.min(channels.len().saturating_sub(1)),
            scale: trace.scope.manual.unwrap_or_else(|| Scale::auto(&channels)),
            manual: trace.scope.manual.is_some(),
            channels,
            hover,
            markers,
            colors,
        }
    }

    pub fn marker_positions(&self) -> [Option<f32>; 2] {
        self.markers.map(|sample| {
            let seq = sample?.seq;
            let index = self.samples.binary_search_by_key(&seq, |s| s.seq).ok()?;
            Some(sample_x(index, self.samples.len()))
        })
    }

    pub fn measurement(&self, ch: usize) -> String {
        let [Some(a), Some(b)] = self.markers else {
            return String::new();
        };
        let av = value(a, ch);
        let bv = value(b, ch);
        format!(
            "A {}   B {}   ΔY {}",
            reading(av),
            reading(bv),
            reading(self.delta(ch))
        )
    }

    pub fn delta(&self, ch: usize) -> Option<f64> {
        let [a, b] = self.markers;
        Some(value(b?, ch)? - value(a?, ch)?)
    }

    pub fn interval(&self) -> String {
        let [Some(a), Some(b)] = self.markers else {
            return String::new();
        };
        let mut text = format!("Δ# {}", i128::from(b.seq) - i128::from(a.seq));
        if let (Some(ta), Some(tb)) = (millis(&a.time), millis(&b.time)) {
            let mut delta = tb - ta;
            const DAY: i64 = 86_400_000;
            if delta.abs() > DAY / 2 {
                delta -= delta.signum() * DAY;
            }
            text.push_str(&format!("  Δt {delta} ms"));
        }
        text
    }
}

fn millis(s: &str) -> Option<i64> {
    let mut parts = s.split(':');
    let hour = parts.next()?.parse::<i64>().ok()?;
    let minute = parts.next()?.parse::<i64>().ok()?;
    let (second, ms) = parts.next()?.split_once('.')?;
    let second = second.parse::<i64>().ok()?;
    if parts.next().is_some()
        || !(0..24).contains(&hour)
        || !(0..60).contains(&minute)
        || !(0..60).contains(&second)
        || ms.len() != 3
        || !ms.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some(((hour * 60 + minute) * 60 + second) * 1000 + ms.parse::<i64>().ok()?)
}

// Keep both extrema, in acquisition order, for every occupied pixel column.
// Work on each continuous run independently so a missing value stays a gap.
pub(super) fn peaks(
    samples: &[PlotSample],
    ch: usize,
    columns: usize,
    mut emit: impl FnMut(&[(usize, f64)]),
) {
    let columns = columns.max(1);
    let dense = samples.len() > 2 * columns;
    let gap = |i: usize| i > 0 && samples[i - 1].seq.checked_add(1) != Some(samples[i].seq);
    let mut run = Vec::with_capacity(samples.len().min(2 * columns + 2));
    let mut i = 0;
    while i < samples.len() {
        if !run.is_empty() && gap(i) {
            emit(&run);
            run.clear();
        }
        let Some(v) = value(&samples[i], ch) else {
            if !run.is_empty() {
                emit(&run);
                run.clear();
            }
            i += 1;
            continue;
        };
        if !dense {
            run.push((i, v));
            i += 1;
            continue;
        }
        let first = (i, v);
        let mut min = first;
        let mut max = first;
        let mut last = first;
        let column = i * columns / samples.len();
        while i < samples.len() && i * columns / samples.len() == column {
            if i != first.0 && gap(i) {
                break;
            }
            let Some(y) = value(&samples[i], ch) else {
                break;
            };
            last = (i, y);
            if y < min.1 {
                min = last;
            }
            if y > max.1 {
                max = last;
            }
            i += 1;
        }
        if run.is_empty() && first != min && first != max {
            run.push(first);
        }
        if min.0 < max.0 {
            run.push(min);
        }
        run.push(max);
        if min.0 > max.0 {
            run.push(min);
        }
        if last != min
            && last != max
            && (i == samples.len() || gap(i) || value(&samples[i], ch).is_none())
        {
            run.push(last);
        }
    }
    if !run.is_empty() {
        emit(&run);
    }
}

// Clip at the actual crossings. Clamping each raw point onto the nearest
// boundary would produce false horizontal runs outside a manual range.
pub(super) fn clip(a: (f32, f64), b: (f32, f64), scale: Scale) -> Option<[[f32; 2]; 2]> {
    if (a.1 < scale.lo && b.1 < scale.lo) || (a.1 > scale.hi && b.1 > scale.hi) {
        return None;
    }
    let point = |(x, v): (f32, f64)| {
        if scale.contains(v) {
            [x, scale.y(v)]
        } else {
            let edge = v.clamp(scale.lo, scale.hi);
            [a.0 + (b.0 - a.0) * fraction(a.1, b.1, edge), scale.y(edge)]
        }
    };
    Some([point(a), point(b)])
}
