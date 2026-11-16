//! The numbers behind the charts: data, axis ticks, stacking, colors and the geometry of the
//! marks. No widgets in here, so all of it is unit-tested.

use std::f64::consts::{FRAC_PI_2, TAU};

use kurbo::{Point, Rect};
use peniko::Color;

/// One data series: a name (the legend, the tooltip), a value per x position and optionally a
/// fixed color. Without a color the series takes the palette color of its position, so a series
/// keeps its color when others are hidden.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub(crate) name: String,
    pub(crate) values: Vec<f64>,
    pub(crate) color: Option<Color>,
}

/// A series called `name` with one value per x position (missing values count as 0).
pub fn series(name: impl Into<String>, values: impl IntoIterator<Item = f64>) -> Series {
    Series {
        name: name.into(),
        values: values.into_iter().collect(),
        color: None,
    }
}

/// One value per label in `labels`: the value of the matching `(label, value)` in `points`
/// (summed if a label repeats), 0 where there is none. Use it to fill the gaps of sparse data,
/// e.g. days without requests, so that every day has its own position on the x axis:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let days = ["Mon", "Tue", "Wed"];
/// let counts = zero_fill(days, [("Mon", 3.0), ("Wed", 5.0)]); // [3.0, 0.0, 5.0]
/// ChartData::new(days).series(series("requests", counts))
/// # }; }
/// ```
pub fn zero_fill<L: AsRef<str>, P: AsRef<str>>(
    labels: impl IntoIterator<Item = L>,
    points: impl IntoIterator<Item = (P, f64)>,
) -> Vec<f64> {
    let mut sums = std::collections::HashMap::<String, f64>::new();
    for (label, value) in points {
        *sums.entry(label.as_ref().to_owned()).or_default() += value;
    }
    labels
        .into_iter()
        .map(|l| sums.get(l.as_ref()).copied().unwrap_or(0.0))
        .collect()
}

impl Series {
    /// A fixed color instead of the palette's.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub(crate) fn value(&self, index: usize) -> f64 {
        self.values
            .get(index)
            .copied()
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
    }
}

/// What a bar or line chart shows: the x labels (one per position) and the series.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ChartData::new(["Mon", "Tue", "Wed"])
///     .series(series("input", [12.0, 8.0, 15.0]))
///     .series(series("output", [4.0, 6.0, 9.0]))
/// # }; }
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartData {
    pub(crate) x_labels: Vec<String>,
    pub(crate) series: Vec<Series>,
}

impl ChartData {
    /// Data with these x labels and no series yet.
    pub fn new(x_labels: impl IntoIterator<Item = impl Into<String>>) -> Self {
        ChartData {
            x_labels: x_labels.into_iter().map(Into::into).collect(),
            series: Vec::new(),
        }
    }

    /// Adds a series.
    pub fn series(mut self, series: Series) -> Self {
        self.series.push(series);
        self
    }

    /// The number of x positions: the longer of the labels and the longest series.
    pub(crate) fn len(&self) -> usize {
        self.series
            .iter()
            .map(|s| s.values.len())
            .max()
            .unwrap_or(0)
            .max(self.x_labels.len())
    }
}

// --- MARK: Colors

/// The categorical palette: eight hues in a fixed order (adjacent hues stay apart for color
/// vision deficiencies), each stepped for the light or the dark surface.
const LIGHT: [u32; 8] = [
    0x2a78d6, 0xeb6834, 0x1baf7a, 0xeda100, 0xe87ba4, 0x008300, 0x6250d6, 0xe34948,
];
const DARK: [u32; 8] = [
    0x3987e5, 0xd95926, 0x199e70, 0xc98500, 0xd55181, 0x008300, 0x9085e9, 0xe66767,
];

fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The color of series `index`. From the ninth on the palette starts over: more series than
/// that don't read in a chart anyway, fold them into "Other".
pub(crate) fn palette(index: usize, dark: bool) -> Color {
    rgb(if dark { DARK } else { LIGHT }[index % 8])
}

// --- MARK: Ticks

/// The y axis: from `lo` to `hi` in steps of `step`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Axis {
    pub lo: f64,
    pub hi: f64,
    pub step: f64,
}

impl Axis {
    /// The tick values.
    pub fn ticks(&self) -> Vec<f64> {
        let count = ((self.hi - self.lo) / self.step).round() as usize;
        (0..=count)
            .map(|i| self.lo + self.step * i as f64)
            .collect()
    }
}

/// A 1, 2, 5 × 10ⁿ number at or above `x` (or the closest below when `round`).
fn nice(x: f64, round: bool) -> f64 {
    let exp = x.log10().floor();
    let fraction = x / 10f64.powf(exp);
    let nice = if round {
        match fraction {
            f if f < 1.5 => 1.0,
            f if f < 3.0 => 2.0,
            f if f < 7.0 => 5.0,
            _ => 10.0,
        }
    } else {
        match fraction {
            f if f <= 1.0 => 1.0,
            f if f <= 2.0 => 2.0,
            f if f <= 5.0 => 5.0,
            _ => 10.0,
        }
    };
    nice * 10f64.powf(exp)
}

/// An axis covering `min..=max` (which always includes 0: bars start at the baseline) with
/// about `target` round steps.
pub(crate) fn axis(min: f64, max: f64, target: usize) -> Axis {
    let (mut min, mut max) = (min.min(0.0), max.max(0.0));
    if !min.is_finite() || !max.is_finite() || min == max {
        (min, max) = (0.0, 1.0);
    }
    let step = nice(nice(max - min, false) / target.max(1) as f64, true);
    Axis {
        lo: (min / step).floor() * step,
        hi: (max / step).ceil() * step,
        step,
    }
}

/// The smallest and largest value to plot: stacked series add up (negative values stack
/// downwards on their own).
pub(crate) fn extent(data: &ChartData, visible: &[usize], stacked: bool) -> (f64, f64) {
    let (mut lo, mut hi) = (0.0f64, 0.0f64);
    for x in 0..data.len() {
        let (mut up, mut down) = (0.0, 0.0);
        for &s in visible {
            let v = data.series[s].value(x);
            if stacked {
                if v >= 0.0 { up += v } else { down += v }
            } else {
                up = f64::max(up, v);
                down = f64::min(down, v);
            }
        }
        hi = hi.max(up);
        lo = lo.min(down);
    }
    (lo, hi)
}

/// A compact number: 1 234 → "1.2k", 3 400 000 → "3.4M", 0.25 → "0.25".
pub fn format_compact(value: f64) -> String {
    let abs = value.abs();
    let (scaled, suffix) = match abs {
        a if a >= 1e9 => (value / 1e9, "B"),
        a if a >= 1e6 => (value / 1e6, "M"),
        a if a >= 1e3 => (value / 1e3, "k"),
        _ => (value, ""),
    };
    let digits = if scaled.abs() >= 100.0 || scaled.fract() == 0.0 {
        0
    } else if scaled.abs() >= 10.0 || !suffix.is_empty() {
        1
    } else {
        2
    };
    let text = format!("{scaled:.digits$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    };
    format!("{text}{suffix}")
}

// --- MARK: Plot geometry

/// The plot area and how values map into it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plot {
    pub rect: Rect,
    pub axis: Axis,
    pub categories: usize,
}

impl Plot {
    /// The y coordinate of `value`.
    pub fn y(&self, value: f64) -> f64 {
        let t = (value - self.axis.lo) / (self.axis.hi - self.axis.lo);
        self.rect.y1 - t * self.rect.height()
    }

    /// The horizontal band of category `index`.
    pub fn band(&self, index: usize) -> (f64, f64) {
        let width = self.rect.width() / self.categories.max(1) as f64;
        let x0 = self.rect.x0 + width * index as f64;
        (x0, x0 + width)
    }

    /// The category under x (clamped to the plot's sides).
    pub fn category_at(&self, x: f64) -> Option<usize> {
        if self.categories == 0 || self.rect.width() <= 0.0 {
            return None;
        }
        let t = (x - self.rect.x0) / self.rect.width();
        Some(((t * self.categories as f64).floor().max(0.0) as usize).min(self.categories - 1))
    }

    /// The x of a point on a line chart: the middle of its band.
    pub fn point_x(&self, index: usize) -> f64 {
        let (a, b) = self.band(index);
        (a + b) / 2.0
    }
}

/// One bar: the series (index into the data) and its rectangle, and whether nothing is
/// stacked above it (only that end is rounded).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bar {
    pub series: usize,
    pub rect: Rect,
    pub top: bool,
}

/// The bars of category `index`. Grouped bars sit side by side in the middle 70% of the band;
/// stacked ones share one bar (positive values up from zero, negative down).
pub(crate) fn bars(
    plot: &Plot,
    data: &ChartData,
    visible: &[usize],
    stacked: bool,
    index: usize,
) -> Vec<Bar> {
    let (a, b) = plot.band(index);
    let usable = (b - a) * 0.7;
    let left = a + ((b - a) - usable) / 2.0;
    let mut out = Vec::new();
    if stacked {
        let (mut up, mut down) = (0.0, 0.0);
        for &s in visible {
            let v = data.series[s].value(index);
            if v == 0.0 {
                continue;
            }
            let (from, to) = if v > 0.0 {
                up += v;
                (up - v, up)
            } else {
                down += v;
                (down - v, down)
            };
            let (y0, y1) = (plot.y(from), plot.y(to));
            out.push(Bar {
                series: s,
                rect: Rect::new(left, y0.min(y1), left + usable, y0.max(y1)),
                top: false,
            });
        }
        // The last bar of each direction ends the stack.
        let last_up = out
            .iter()
            .rposition(|b| data.series[b.series].value(index) > 0.0);
        let last_down = out
            .iter()
            .rposition(|b| data.series[b.series].value(index) < 0.0);
        for i in [last_up, last_down].into_iter().flatten() {
            out[i].top = true;
        }
    } else if !visible.is_empty() {
        let each = usable / visible.len() as f64;
        for (n, &s) in visible.iter().enumerate() {
            let v = data.series[s].value(index);
            let (y0, y1) = (plot.y(0.0), plot.y(v));
            let x0 = left + each * n as f64;
            out.push(Bar {
                series: s,
                rect: Rect::new(x0, y0.min(y1), x0 + each, y0.max(y1)),
                top: true,
            });
        }
    }
    out
}

/// The points of series `s` on a line chart.
pub(crate) fn line_points(plot: &Plot, series: &Series) -> Vec<Point> {
    (0..plot.categories)
        .map(|i| Point::new(plot.point_x(i), plot.y(series.value(i))))
        .collect()
}

/// A slice of a donut: where it starts (radians, 0 = up, clockwise) and how far it goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slice {
    pub start: f64,
    pub sweep: f64,
}

/// The slices for non-negative `values`; they fill the circle. All zero gives none.
pub(crate) fn slices(values: &[f64]) -> Vec<Slice> {
    let total: f64 = values.iter().map(|v| v.max(0.0)).sum();
    if total <= 0.0 {
        return vec![];
    }
    let mut start = 0.0;
    values
        .iter()
        .map(|v| {
            let sweep = v.max(0.0) / total * TAU;
            let slice = Slice { start, sweep };
            start += sweep;
            slice
        })
        .collect()
}

/// The slice at `point` of a donut centered at `center` with these radii.
pub(crate) fn slice_at(
    slices: &[Slice],
    center: Point,
    inner: f64,
    outer: f64,
    point: Point,
) -> Option<usize> {
    let d = point - center;
    let radius = d.hypot();
    if radius < inner || radius > outer {
        return None;
    }
    // Clockwise from up.
    let angle = (d.y.atan2(d.x) + FRAC_PI_2).rem_euclid(TAU);
    slices
        .iter()
        .position(|s| s.sweep > 0.0 && angle >= s.start && angle < s.start + s.sweep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> ChartData {
        ChartData::new(["a", "b", "c"])
            .series(series("x", [1.0, 2.0, 3.0]))
            .series(series("y", [4.0, 0.0, -1.0]))
    }

    #[test]
    fn zero_fill_gives_every_label_a_value() {
        assert_eq!(
            zero_fill(
                ["a", "b", "c"],
                [("c", 2.0), ("a", 1.0), ("a", 3.0), ("x", 9.0)]
            ),
            vec![4.0, 0.0, 2.0]
        );
    }

    #[test]
    fn a_single_slice_is_the_whole_circle() {
        let s = slices(&[5.0, 0.0]);
        assert_eq!(s[0].sweep, TAU);
    }

    #[test]
    fn axes_use_round_steps_and_include_zero() {
        let a = axis(3.0, 87.0, 5);
        assert_eq!((a.lo, a.hi, a.step), (0.0, 100.0, 20.0));
        let a = axis(0.0, 7.0, 5);
        assert_eq!((a.lo, a.hi, a.step), (0.0, 8.0, 2.0));
        let a = axis(-3.0, 9.0, 5);
        assert_eq!((a.lo, a.hi), (-5.0, 10.0));
        assert!(a.ticks().contains(&0.0));
        // Nothing to show still gives a usable axis.
        let a = axis(0.0, 0.0, 5);
        assert_eq!((a.lo, a.hi), (0.0, 1.0));
        let a = axis(0.0, 0.043, 5);
        assert!(a.hi >= 0.043 && a.step > 0.0);
    }

    #[test]
    fn extent_adds_up_stacks_per_direction() {
        let d = data();
        assert_eq!(extent(&d, &[0, 1], true), (-1.0, 5.0));
        assert_eq!(extent(&d, &[0, 1], false), (-1.0, 4.0));
        assert_eq!(extent(&d, &[], true), (0.0, 0.0));
    }

    #[test]
    fn numbers_are_compact() {
        assert_eq!(format_compact(0.0), "0");
        assert_eq!(format_compact(0.25), "0.25");
        assert_eq!(format_compact(12.0), "12");
        assert_eq!(format_compact(1234.0), "1.2k");
        assert_eq!(format_compact(1000.0), "1k");
        assert_eq!(format_compact(3_400_000.0), "3.4M");
        assert_eq!(format_compact(-2500.0), "-2.5k");
        assert_eq!(format_compact(2_000_000_000.0), "2B");
    }

    fn plot(categories: usize) -> Plot {
        Plot {
            rect: Rect::new(0.0, 0.0, 300.0, 100.0),
            axis: Axis {
                lo: 0.0,
                hi: 10.0,
                step: 2.0,
            },
            categories,
        }
    }

    #[test]
    fn values_map_to_the_plot() {
        let p = plot(3);
        assert_eq!(p.y(0.0), 100.0);
        assert_eq!(p.y(10.0), 0.0);
        assert_eq!(p.y(5.0), 50.0);
        assert_eq!(p.band(1), (100.0, 200.0));
        assert_eq!(p.category_at(0.0), Some(0));
        assert_eq!(p.category_at(150.0), Some(1));
        assert_eq!(p.category_at(999.0), Some(2));
        assert_eq!(p.category_at(-5.0), Some(0));
        assert_eq!(plot(0).category_at(5.0), None);
    }

    #[test]
    fn stacked_bars_sit_on_each_other() {
        let d = ChartData::new(["a"])
            .series(series("x", [2.0]))
            .series(series("y", [3.0]));
        let p = plot(1);
        let b = bars(&p, &d, &[0, 1], true, 0);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].rect.y1, p.y(0.0));
        assert_eq!(
            b[0].rect.y0, b[1].rect.y1,
            "the second starts where the first ends"
        );
        assert_eq!(b[1].rect.y0, p.y(5.0));
        assert!(!b[0].top && b[1].top);
        assert_eq!(b[0].rect.x0, b[1].rect.x0);
    }

    #[test]
    fn negative_values_stack_downwards() {
        let d = ChartData::new(["a"])
            .series(series("x", [2.0]))
            .series(series("y", [-3.0]));
        let mut p = plot(1);
        p.axis.lo = -4.0;
        let b = bars(&p, &d, &[0, 1], true, 0);
        assert!(b[0].top && b[1].top);
        assert_eq!(b[1].rect.y0, p.y(0.0));
        assert_eq!(b[1].rect.y1, p.y(-3.0));
    }

    #[test]
    fn grouped_bars_share_the_band() {
        let p = plot(3);
        let b = bars(&p, &data(), &[0, 1], false, 1);
        assert_eq!(b.len(), 2);
        assert!(b[0].rect.x1 <= b[1].rect.x0 + 1e-9);
        let (a, z) = p.band(1);
        assert!(b[0].rect.x0 > a && b[1].rect.x1 < z);
        assert!(b.iter().all(|b| b.top));
        // A hidden series leaves its place to the others.
        assert_eq!(bars(&p, &data(), &[1], false, 1).len(), 1);
    }

    #[test]
    fn missing_values_are_zero() {
        let d = ChartData::new(["a", "b"]).series(series("x", [1.0]));
        assert_eq!(d.series[0].value(1), 0.0);
        let d = ChartData::new(["a"]).series(series("x", [f64::NAN]));
        assert_eq!(d.series[0].value(0), 0.0);
        assert_eq!(d.len(), 1);
    }

    #[test]
    fn slices_fill_the_circle() {
        let s = slices(&[1.0, 1.0, 2.0]);
        assert_eq!(s.len(), 3);
        let total: f64 = s.iter().map(|s| s.sweep).sum();
        assert!((total - TAU).abs() < 1e-9);
        assert!((s[2].start - TAU / 2.0).abs() < 1e-9);
        assert!(slices(&[0.0, 0.0]).is_empty());
        assert_eq!(slices(&[-1.0, 3.0])[0].sweep, 0.0);
    }

    #[test]
    fn a_point_finds_its_slice() {
        let s = slices(&[1.0, 1.0]);
        let c = Point::new(50.0, 50.0);
        // Right of the center is inside the first half (clockwise from up).
        assert_eq!(slice_at(&s, c, 20.0, 50.0, Point::new(90.0, 50.0)), Some(0));
        assert_eq!(slice_at(&s, c, 20.0, 50.0, Point::new(10.0, 50.0)), Some(1));
        // In the hole and outside there is none.
        assert_eq!(slice_at(&s, c, 20.0, 50.0, c), None);
        assert_eq!(slice_at(&s, c, 20.0, 50.0, Point::new(200.0, 50.0)), None);
    }

    #[test]
    fn palette_keeps_its_order() {
        assert_eq!(palette(0, false), rgb(0x2a78d6));
        assert_eq!(palette(1, true), rgb(0xd95926));
        assert_eq!(palette(8, false), palette(0, false));
    }
}
