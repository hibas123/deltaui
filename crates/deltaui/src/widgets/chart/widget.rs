//! The node that lays out and draws a chart. The data is fixed per node (a chart whose data
//! changes is rebuilt), the hover is its only state.

use std::cell::RefCell;
use std::rc::Rc;

use crate::paint_util::{BrushIndex, render_text};
use accesskit::Role;
use imaging::Painter;
use kurbo::{
    Affine, Arc, BezPath, Cap, Circle, Join, Point, Rect, RoundedRect, RoundedRectRadii, Size,
    Stroke, Vec2,
};
use parley::Layout;
use peniko::{Brush, Color};
use ui_events::keyboard::{Key, KeyState, NamedKey};

use super::model::{
    self, Axis, Bar, ChartData, Plot, Slice, bars, extent, line_points, slice_at, slices,
};
use crate::text::{TextStyle, shape};
use crate::theme::{Theme, theme, theme_peek};
use crate::tree::*;
use crate::view::Element;
use crate::widgets::controls::custom_leaf;

/// What a chart draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Bars {
        stacked: bool,
    },
    Lines {
        area: bool,
    },
    /// Slices are the x positions, their sizes the values of the first series.
    Donut,
    /// A line without axes, labels or hover.
    Spark {
        area: bool,
    },
}

/// Everything a chart widget needs, decided when it is built.
pub(crate) struct Spec {
    pub kind: Kind,
    pub data: ChartData,
    /// The series (or, for a donut, the slices) that are shown.
    pub visible: Vec<usize>,
    pub format: Rc<dyn Fn(f64) -> String>,
    pub description: String,
    pub width: f64,
    pub height: f64,
    /// Takes all the width it is offered (axes charts), else `width` at most.
    pub fill_width: bool,
}

impl Spec {
    pub(crate) fn color_of(&self, index: usize) -> Color {
        let own = match self.kind {
            Kind::Donut => None,
            _ => self.data.series.get(index).and_then(|s| s.color),
        };
        own.unwrap_or_else(|| model::palette(index, theme().is_dark))
    }

    fn axis(&self) -> Axis {
        match self.kind {
            Kind::Bars { stacked } => {
                let (lo, hi) = extent(&self.data, &self.visible, stacked);
                model::axis(lo, hi, 5)
            }
            Kind::Lines { .. } => {
                let (lo, hi) = extent(&self.data, &self.visible, false);
                model::axis(lo, hi, 5)
            }
            Kind::Spark { .. } => {
                let values = self.data.series.first().map_or(&[][..], |s| &s.values[..]);
                let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let (lo, hi) = if lo.is_finite() && hi > lo {
                    (lo, hi)
                } else {
                    (lo.min(0.0) - 1.0, lo.max(0.0) + 1.0)
                };
                Axis {
                    lo,
                    hi,
                    step: hi - lo,
                }
            }
            Kind::Donut => Axis {
                lo: 0.0,
                hi: 1.0,
                step: 1.0,
            },
        }
    }

    /// The tooltip text for position `index`.
    pub(crate) fn tooltip(&self, index: usize) -> String {
        let name = self
            .data
            .x_labels
            .get(index)
            .cloned()
            .unwrap_or_else(|| (index + 1).to_string());
        match self.kind {
            Kind::Donut => {
                let value = self.data.series.first().map_or(0.0, |s| s.value(index));
                let total = self.donut_total();
                let share = if total > 0.0 {
                    value / total * 100.0
                } else {
                    0.0
                };
                format!("{name}\n{} ({share:.0}%)", (self.format)(value))
            }
            _ => {
                let mut text = name;
                let mut sum = 0.0;
                for &s in &self.visible {
                    let series = &self.data.series[s];
                    sum += series.value(index);
                    text.push_str(&format!(
                        "\n{}: {}",
                        series.name,
                        (self.format)(series.value(index))
                    ));
                }
                if matches!(self.kind, Kind::Bars { stacked: true }) && self.visible.len() > 1 {
                    text.push_str(&format!("\nTotal: {}", (self.format)(sum)));
                }
                text
            }
        }
    }

    pub(crate) fn donut_total(&self) -> f64 {
        self.visible
            .iter()
            .map(|&i| {
                self.data
                    .series
                    .first()
                    .map_or(0.0, |s| s.value(i).max(0.0))
            })
            .sum()
    }

    /// A positions count that is the same for every kind.
    fn positions(&self) -> usize {
        match self.kind {
            Kind::Donut => self
                .data
                .x_labels
                .len()
                .max(self.data.series.first().map_or(0, |s| s.values.len())),
            _ => self.data.len(),
        }
    }
}

const PAD: f64 = 8.0;

/// A shaped, unwrapped line (or lines) of text and its size.
struct Label {
    layout: Layout<BrushIndex>,
    size: Size,
}

fn label(text: &str, size_rule: fn(&Theme) -> f32) -> Label {
    let size = theme_peek(size_rule);
    let mut layout = shape(
        text,
        &TextStyle {
            size,
            ..Default::default()
        },
        1.0,
    );
    layout.break_all_lines(None);
    let s = Size::new(layout.full_width() as f64, layout.height() as f64);
    Label { layout, size: s }
}

fn draw_label(p: &mut Painter<'_>, l: &Label, at: Point, color: Color) {
    render_text(
        p,
        Affine::translate((at.x, at.y)),
        &l.layout,
        &[Brush::Solid(color)],
        true,
    );
}

/// The state of one chart node.
pub(crate) struct ChartState {
    spec: Rc<Spec>,
    axis: Axis,
    y_labels: Vec<Label>,
    x_labels: Vec<Label>,
    /// The tooltip per position; for a donut also one more (the last): the total.
    infos: Vec<Label>,
    hover: Option<usize>,
    /// The hover was set with the keys: leaving with the pointer doesn't clear it.
    keyboard: bool,
    plot: Option<Plot>,
    /// Center, inner and outer radius of a donut.
    ring: Option<(Point, f64, f64)>,
    info_rect: Option<Rect>,
    /// Font sizes the labels were shaped with (reshaped when the theme changes).
    shaped_for: f32,
}

impl ChartState {
    fn new(spec: Rc<Spec>) -> Self {
        let axis = spec.axis();
        let mut s = ChartState {
            spec,
            axis,
            y_labels: vec![],
            x_labels: vec![],
            infos: vec![],
            hover: None,
            keyboard: false,
            plot: None,
            ring: None,
            info_rect: None,
            shaped_for: 0.0,
        };
        s.shape_labels();
        s
    }

    fn shape_labels(&mut self) {
        let spec = self.spec.clone();
        self.shaped_for = theme_peek(|t| t.font_size);
        self.y_labels.clear();
        self.x_labels.clear();
        self.infos.clear();
        if matches!(spec.kind, Kind::Bars { .. } | Kind::Lines { .. }) {
            for tick in self.axis.ticks() {
                self.y_labels
                    .push(label(&(spec.format)(tick), Theme::font_xsmall));
            }
            for i in 0..spec.positions() {
                let text = spec.data.x_labels.get(i).cloned().unwrap_or_default();
                self.x_labels.push(label(&text, Theme::font_xsmall));
            }
        }
        if !matches!(spec.kind, Kind::Spark { .. }) {
            for i in 0..spec.positions() {
                self.infos.push(label(&spec.tooltip(i), Theme::font_small));
            }
            if spec.kind == Kind::Donut {
                let total = (spec.format)(spec.donut_total());
                self.infos.push(label(&total, Theme::font_large));
            }
        }
    }

    fn hover_at(&self, point: Point) -> Option<usize> {
        match self.spec.kind {
            Kind::Bars { .. } | Kind::Lines { .. } => {
                let plot = self.plot?;
                (point.x >= plot.rect.x0 && point.x <= plot.rect.x1)
                    .then(|| plot.category_at(point.x))
                    .flatten()
            }
            Kind::Donut => {
                let (center, inner, outer) = self.ring?;
                let values = self.donut_values();
                slice_at(&slices(&values), center, inner, outer + 4.0, point)
            }
            Kind::Spark { .. } => None,
        }
    }

    /// The donut's values with hidden slices at 0.
    fn donut_values(&self) -> Vec<f64> {
        let first = self.spec.data.series.first();
        (0..self.spec.positions())
            .map(|i| {
                if self.spec.visible.contains(&i) {
                    first.map_or(0.0, |s| s.value(i).max(0.0))
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// Moves the keyboard hover by `delta` positions (visible ones only for a donut).
    fn step(&mut self, delta: isize) -> bool {
        let count = self.spec.positions();
        if count == 0 {
            return false;
        }
        let mut next = match self.hover {
            Some(i) => i as isize + delta,
            None if delta > 0 => 0,
            None => count as isize - 1,
        };
        let shown = |i: isize| {
            i >= 0
                && (i as usize) < count
                && (self.spec.kind != Kind::Donut || self.spec.visible.contains(&(i as usize)))
        };
        while next >= 0 && (next as usize) < count && !shown(next) {
            next += delta.signum();
        }
        if shown(next) {
            self.keyboard = true;
            self.hover = Some(next as usize);
            true
        } else {
            false
        }
    }

    /// Lays out the plot for `size`.
    fn lay_out(&mut self, size: Size) {
        if self.shaped_for != theme_peek(|t| t.font_size) {
            self.shape_labels();
        }
        match self.spec.kind {
            Kind::Bars { .. } | Kind::Lines { .. } => {
                let gutter = self
                    .y_labels
                    .iter()
                    .map(|l| l.size.width)
                    .fold(0.0, f64::max);
                let x_height = self
                    .x_labels
                    .iter()
                    .map(|l| l.size.height)
                    .fold(0.0, f64::max);
                let rect = Rect::new(
                    PAD + gutter + 6.0,
                    PAD,
                    (size.width - PAD).max(PAD + gutter + 7.0),
                    (size.height - PAD - x_height - 6.0).max(PAD + 1.0),
                );
                self.plot = Some(Plot {
                    rect,
                    axis: self.axis,
                    categories: self.spec.positions(),
                });
            }
            Kind::Donut => {
                let side = size.width.min(size.height);
                let center = Point::new(size.width / 2.0, size.height / 2.0);
                let outer = (side / 2.0 - PAD).max(4.0);
                self.ring = Some((center, outer * 0.62, outer));
            }
            Kind::Spark { .. } => {
                self.plot = Some(Plot {
                    rect: Rect::new(
                        3.0,
                        3.0,
                        (size.width - 3.0).max(4.0),
                        (size.height - 3.0).max(4.0),
                    ),
                    axis: self.axis,
                    categories: self.spec.positions(),
                });
            }
        }
    }

    fn paint(&mut self, painter: &mut Painter<'_>, size: Size, muted: Color, focused: bool) {
        self.lay_out(size);
        let t = theme_peek(|t| t.clone());
        self.info_rect = None;
        match self.spec.kind {
            Kind::Bars { stacked } => {
                let Some(plot) = self.plot else { return };
                self.paint_axes(painter, &plot, size, muted);
                self.paint_grid(painter, &plot);
                if let Some(h) = self.hover {
                    let (a, b) = plot.band(h);
                    let band = Rect::new(a, plot.rect.y0, b, plot.rect.y1);
                    painter.fill(band, t.text.with_alpha(0.07)).draw();
                }
                for i in 0..plot.categories {
                    for bar in bars(&plot, &self.spec.data, &self.spec.visible, stacked, i) {
                        self.paint_bar(painter, bar);
                    }
                }
                self.paint_info(painter, &plot, size, &t);
            }
            Kind::Lines { area } => {
                let Some(plot) = self.plot else { return };
                self.paint_axes(painter, &plot, size, muted);
                self.paint_grid(painter, &plot);
                self.paint_lines(painter, &plot, area, true, &t);
                self.paint_info(painter, &plot, size, &t);
            }
            Kind::Spark { area } => {
                let Some(plot) = self.plot else { return };
                self.paint_lines(painter, &plot, area, false, &t);
            }
            Kind::Donut => {
                self.paint_donut(painter);
                if let Some((center, _, _)) = self.ring {
                    // The total shows in the hole when nothing is hovered, else the slice.
                    let i = self.hover.unwrap_or(self.infos.len().saturating_sub(1));
                    if let Some(l) = self.infos.get(i) {
                        let at = Point::new(
                            center.x - l.size.width / 2.0,
                            center.y - l.size.height / 2.0,
                        );
                        draw_label(painter, l, at, muted);
                    }
                }
            }
        }
        if let Some(rect) = self.info_rect {
            let bubble = RoundedRect::from_rect(rect.inflate(8.0, 5.0), 6.0);
            painter.fill(bubble, t.surface).draw();
            painter
                .stroke(bubble, &Stroke::new(1.0), t.border_hover)
                .draw();
            if let Some(l) = self.hover.and_then(|h| self.infos.get(h)) {
                draw_label(painter, l, Point::new(rect.x0, rect.y0), t.text);
            }
        }
        if focused {
            let outline = Rect::from_origin_size(Point::ZERO, size).inset(-1.0);
            painter
                .stroke(
                    RoundedRect::from_rect(outline, 4.0),
                    &Stroke::new(2.0),
                    t.focus,
                )
                .draw();
        }
    }

    /// The axis labels: y at the ticks, x under the categories (those that would touch the
    /// previous one are left out).
    fn paint_axes(&self, painter: &mut Painter<'_>, plot: &Plot, size: Size, muted: Color) {
        for (l, tick) in self.y_labels.iter().zip(self.axis.ticks()) {
            let y = (plot.y(tick) - l.size.height / 2.0)
                .clamp(0.0, (size.height - l.size.height).max(0.0));
            draw_label(
                painter,
                l,
                Point::new(plot.rect.x0 - 6.0 - l.size.width, y),
                muted,
            );
        }
        let mut next_free = f64::NEG_INFINITY;
        for (i, l) in self.x_labels.iter().enumerate() {
            let x0 = (plot.point_x(i) - l.size.width / 2.0)
                .clamp(0.0, (size.width - l.size.width).max(0.0));
            if x0 >= next_free {
                next_free = x0 + l.size.width + 6.0;
                draw_label(painter, l, Point::new(x0, plot.rect.y1 + 6.0), muted);
            }
        }
    }

    /// The tooltip bubble of the hovered position, next to its x.
    fn paint_info(&mut self, _painter: &mut Painter<'_>, plot: &Plot, size: Size, _t: &Theme) {
        let Some(h) = self.hover else { return };
        let Some(l) = self.infos.get(h) else { return };
        let x = plot.point_x(h);
        let right = x + 14.0 + l.size.width + PAD <= size.width;
        let x0 = if right {
            x + 14.0
        } else {
            x - 14.0 - l.size.width
        };
        let at = Point::new(x0.max(PAD), plot.rect.y0 + 4.0);
        self.info_rect = Some(Rect::from_origin_size(at, l.size));
    }

    fn paint_grid(&self, painter: &mut Painter<'_>, plot: &Plot) {
        let t = theme_peek(|t| t.clone());
        for tick in self.axis.ticks() {
            let y = plot.y(tick).round() + 0.5;
            let line = kurbo::Line::new((plot.rect.x0, y), (plot.rect.x1, y));
            let color = if tick == 0.0 {
                t.border_hover
            } else {
                t.border.with_alpha(0.6)
            };
            painter.stroke(line, &Stroke::new(1.0), color).draw();
        }
    }

    fn paint_bar(&self, painter: &mut Painter<'_>, bar: Bar) {
        let color = self.spec.color_of(bar.series);
        // A 1px gap on every side separates neighbors and stacked segments.
        let rect = bar.rect.inset((-1.0, -0.5, -1.0, -0.5));
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        let r = 4.0f64.min(rect.width() / 2.0).min(rect.height());
        let up = bar.rect.y0 < self.plot.map_or(0.0, |p| p.y(0.0)) - 0.001
            || bar.rect.y1 <= self.plot.map_or(0.0, |p| p.y(0.0)) + 0.001;
        let radii = match (bar.top, up) {
            (true, true) => RoundedRectRadii::new(r, r, 0.0, 0.0),
            (true, false) => RoundedRectRadii::new(0.0, 0.0, r, r),
            _ => RoundedRectRadii::from_single_radius(0.0),
        };
        painter
            .fill(RoundedRect::from_rect(rect, radii), color)
            .draw();
    }

    fn paint_lines(
        &self,
        painter: &mut Painter<'_>,
        plot: &Plot,
        area: bool,
        markers: bool,
        t: &Theme,
    ) {
        let spark = matches!(self.spec.kind, Kind::Spark { .. });
        let shown: Vec<usize> = if spark {
            vec![0]
        } else {
            self.spec.visible.clone()
        };
        for &s in &shown {
            let Some(series) = self.spec.data.series.get(s) else {
                continue;
            };
            let color = self.spec.color_of(s);
            let points = line_points(plot, series);
            if points.is_empty() {
                continue;
            }
            let mut line = BezPath::new();
            for (i, p) in points.iter().enumerate() {
                if i == 0 {
                    line.move_to(*p);
                } else {
                    line.line_to(*p);
                }
            }
            if area && points.len() > 1 {
                let base = plot.y(0.0_f64.clamp(plot.axis.lo, plot.axis.hi));
                let mut fill = line.clone();
                fill.line_to(Point::new(points[points.len() - 1].x, base));
                fill.line_to(Point::new(points[0].x, base));
                fill.close_path();
                painter.fill(&fill, color.with_alpha(0.18)).draw();
            }
            let width = if spark { 1.5 } else { 2.0 };
            // A dense line has no corners to round (the points are a few pixels apart), and a
            // round join costs a third more strip generation than a bevel.
            let dense = points.len() > 8
                && (points[points.len() - 1].x - points[0].x).abs() < 4.0 * points.len() as f64;
            painter
                .stroke(
                    &line,
                    &Stroke::new(width)
                        .with_join(if dense { Join::Bevel } else { Join::Round })
                        .with_caps(Cap::Round),
                    color,
                )
                .draw();
            let single = points.len() == 1;
            if spark {
                let last = points[points.len() - 1];
                painter.fill(Circle::new(last, 2.5), color).draw();
            } else if markers && (single || self.hover.is_some()) {
                let at = match self.hover {
                    Some(h) => points.get(h).copied(),
                    None => points.first().copied(),
                };
                if let Some(at) = at {
                    painter.fill(Circle::new(at, 6.0), t.surface).draw();
                    painter.fill(Circle::new(at, 4.0), color).draw();
                }
            }
        }
        if let (Some(h), false) = (self.hover, spark) {
            let x = plot.point_x(h);
            let line = kurbo::Line::new((x, plot.rect.y0), (x, plot.rect.y1));
            painter
                .stroke(line, &Stroke::new(1.0), t.text_muted.with_alpha(0.5))
                .draw();
            // Redraw the markers of all series at the crosshair, on top of it.
            for &s in &shown {
                if let Some(series) = self.spec.data.series.get(s) {
                    let at = Point::new(x, plot.y(series.value(h)));
                    painter.fill(Circle::new(at, 6.0), t.surface).draw();
                    painter
                        .fill(Circle::new(at, 4.0), self.spec.color_of(s))
                        .draw();
                }
            }
        }
    }

    fn paint_donut(&self, painter: &mut Painter<'_>) {
        let Some((center, inner, outer)) = self.ring else {
            return;
        };
        let values = self.donut_values();
        let parts: Vec<Slice> = slices(&values);
        // The gap between slices only exists between two or more of them.
        let shown = parts.iter().filter(|s| s.sweep > 0.0).count();
        let gap = if shown > 1 {
            2.0 / ((inner + outer) / 2.0)
        } else {
            0.0
        };
        for (i, slice) in parts.iter().enumerate() {
            if slice.sweep <= 0.0 {
                continue;
            }
            let grow = if self.hover == Some(i) { 3.0 } else { 0.0 };
            let radius = (inner + outer) / 2.0 + grow / 2.0;
            let thickness = outer - inner + grow;
            let (start, sweep) = if gap > 0.0 && slice.sweep > gap * 2.0 {
                (slice.start + gap / 2.0, slice.sweep - gap)
            } else {
                (slice.start, slice.sweep)
            };
            let arc = Arc::new(
                center,
                Vec2::splat(radius),
                start - std::f64::consts::FRAC_PI_2,
                sweep,
                0.0,
            );
            // A single slice is the full ring.
            painter
                .stroke(
                    arc,
                    &Stroke::new(thickness).with_caps(Cap::Butt),
                    self.spec.color_of(i),
                )
                .draw();
        }
    }
}

/// Builds the chart node.
pub(crate) fn chart_node(spec: Spec) -> Element {
    let spec = Rc::new(spec);
    let (width, height, fill_width) = (spec.width as f32, spec.height as f32, spec.fill_width);
    let interactive = !matches!(spec.kind, Kind::Spark { .. });
    let description = spec.description.clone();
    let state = Rc::new(RefCell::new(ChartState::new(spec)));
    let draw_state = state.clone();
    let id = custom_leaf(
        Some(Rc::new(move |max_w| {
            let w = match (fill_width, max_w) {
                (true, Some(m)) => m,
                (true, None) => width,
                (false, Some(m)) => m.min(width),
                (false, None) => width,
            };
            (w, height)
        })),
        true,
        move |p, size, st| {
            draw_state
                .borrow_mut()
                .paint(p, size, st.color, st.focused && interactive)
        },
    );
    with_tree(|t| {
        t.set_role(id, Role::Image);
        t.set_label(id, Some(Rc::from(description.as_str())));
        if interactive {
            t.set_focusable(id, true);
            let (ps, ks, hs, fs) = (state.clone(), state.clone(), state.clone(), state);
            let set_hover = move |s: &mut ChartState, hover: Option<usize>| {
                if s.hover != hover {
                    s.hover = hover;
                    with_tree(|t| t.invalidate(id));
                }
            };
            let mut h = t.handlers_mut(id);
            h.pointer = Some(Rc::new(move |e: &Ptr| {
                match e.phase {
                    Phase::Move => {
                        let mut s = ps.borrow_mut();
                        let hover = s.hover_at(Point::new(e.x, e.y));
                        s.keyboard = false;
                        set_hover(&mut s, hover);
                    }
                    Phase::Down => {
                        crate::input::focus(id);
                    }
                    Phase::Cancel => {
                        let mut s = ps.borrow_mut();
                        if !s.keyboard {
                            set_hover(&mut s, None);
                        }
                    }
                    Phase::Up => {}
                }
                true
            }));
            h.hover = Some(Rc::new(move |over| {
                let mut s = hs.borrow_mut();
                if !over && !s.keyboard && s.hover.is_some() {
                    s.hover = None;
                    with_tree(|t| t.invalidate(id));
                }
            }));
            h.focus = Some(Rc::new(move |focused| {
                let mut s = fs.borrow_mut();
                if !focused && s.keyboard && s.hover.is_some() {
                    s.hover = None;
                    s.keyboard = false;
                }
                with_tree(|t| t.invalidate(id));
            }));
            h.key = Some(Rc::new(move |k: &ui_events::keyboard::KeyboardEvent| {
                if k.state != KeyState::Down {
                    return false;
                }
                let mut s = ks.borrow_mut();
                let changed = match &k.key {
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => s.step(-1),
                    Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => s.step(1),
                    Key::Named(NamedKey::Home) => {
                        s.hover = None;
                        s.step(1)
                    }
                    Key::Named(NamedKey::End) => {
                        s.hover = None;
                        s.step(-1)
                    }
                    Key::Named(NamedKey::Escape) => {
                        s.keyboard = false;
                        s.hover = None;
                        true
                    }
                    _ => return false,
                };
                if changed {
                    with_tree(|t| t.invalidate(id));
                }
                true
            }));
        }
    });
    Element::new(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tooltip_lists_the_visible_series() {
        let spec = Spec {
            kind: Kind::Bars { stacked: true },
            data: ChartData::new(["Mon"])
                .series(model::series("in", [1500.0]))
                .series(model::series("out", [500.0])),
            visible: vec![0, 1],
            format: Rc::new(model::format_compact),
            description: String::new(),
            width: 300.0,
            height: 200.0,
            fill_width: true,
        };
        assert_eq!(spec.tooltip(0), "Mon\nin: 1.5k\nout: 500\nTotal: 2k");
        let hidden = Spec {
            visible: vec![1],
            ..spec
        };
        assert_eq!(hidden.tooltip(0), "Mon\nout: 500");
    }

    #[test]
    fn a_donut_tooltip_shows_the_share() {
        let spec = Spec {
            kind: Kind::Donut,
            data: ChartData::new(["a", "b"]).series(model::series("t", [1.0, 3.0])),
            visible: vec![0, 1],
            format: Rc::new(model::format_compact),
            description: String::new(),
            width: 300.0,
            height: 200.0,
            fill_width: true,
        };
        assert_eq!(spec.tooltip(1), "b\n3 (75%)");
        assert_eq!(spec.donut_total(), 4.0);
    }
}
