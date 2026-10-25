//! The widget that lays out and draws a chart. The data is fixed per widget (a chart whose data
//! changes is rebuilt), the hover is its only state.

use std::rc::Rc;

use masonry::accesskit::{Node, Role};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, ChildrenIds, EventCtx, LayoutCtx, MeasureCtx, NewWidget, NoAction, PaintCtx,
    PointerEvent, PointerUpdate, PropertiesMut, PropertiesRef, RegisterCtx, StyleProperty,
    TextEvent, Update, UpdateCtx, Widget, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{
    Arc, Axis as Direction, BezPath, Cap, Circle, Join, Point, Rect, RoundedRect, RoundedRectRadii,
    Size, Stroke, Vec2,
};
use masonry::layout::{LenReq, Length, SizeDef};
use masonry::peniko::Color;
use masonry::widgets::Label;

use super::model::{
    self, Axis, Bar, ChartData, Plot, Slice, bars, extent, line_points, slice_at, slices,
};
use crate::theme::{Theme, theme};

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

/// See the module docs.
pub(crate) struct ChartWidget {
    spec: Rc<Spec>,
    axis: Axis,
    y_labels: Vec<WidgetPod<Label>>,
    x_labels: Vec<WidgetPod<Label>>,
    /// The tooltip per position; for a donut also one more (the last): the total.
    infos: Vec<WidgetPod<Label>>,
    hover: Option<usize>,
    /// The hover was set with the keys: leaving with the pointer doesn't clear it.
    keyboard: bool,
    plot: Option<Plot>,
    /// Center, inner and outer radius of a donut.
    ring: Option<(Point, f64, f64)>,
    info_rect: Option<Rect>,
}

fn label(text: &str, size_rule: fn(&Theme) -> f32) -> WidgetPod<Label> {
    NewWidget::new(
        Label::new(text.to_string())
            .with_style(StyleProperty::FontSize(crate::theme_with(size_rule))),
    )
    .to_pod()
}

impl ChartWidget {
    pub(crate) fn new(spec: Rc<Spec>) -> Self {
        let axis = spec.axis();
        let (mut y_labels, mut x_labels, mut infos) = (vec![], vec![], vec![]);
        if matches!(spec.kind, Kind::Bars { .. } | Kind::Lines { .. }) {
            for tick in axis.ticks() {
                y_labels.push(label(&(spec.format)(tick), Theme::font_xsmall));
            }
            for i in 0..spec.positions() {
                let text = spec.data.x_labels.get(i).cloned().unwrap_or_default();
                x_labels.push(label(&text, Theme::font_xsmall));
            }
        }
        if !matches!(spec.kind, Kind::Spark { .. }) {
            for i in 0..spec.positions() {
                infos.push(label(&spec.tooltip(i), Theme::font_small));
            }
            if spec.kind == Kind::Donut {
                let total = (spec.format)(spec.donut_total());
                infos.push(label(&total, Theme::font_large));
            }
        }
        ChartWidget {
            spec,
            axis,
            y_labels,
            x_labels,
            infos,
            hover: None,
            keyboard: false,
            plot: None,
            ring: None,
            info_rect: None,
        }
    }

    fn set_hover(&mut self, ctx: &mut EventCtx<'_>, hover: Option<usize>) {
        if self.hover != hover {
            self.hover = hover;
            ctx.request_layout();
            ctx.request_paint_only();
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
    fn step(&mut self, ctx: &mut EventCtx<'_>, delta: isize) {
        let count = self.spec.positions();
        if count == 0 {
            return;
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
            self.set_hover(ctx, Some(next as usize));
        }
    }
}

impl Widget for ChartWidget {
    type Action = NoAction;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        match event {
            PointerEvent::Move(PointerUpdate { current, .. }) => {
                let point = ctx.local_position(current.position);
                let hover = self.hover_at(point);
                self.keyboard = false;
                self.set_hover(ctx, hover);
            }
            PointerEvent::Down(_) => {
                if !matches!(self.spec.kind, Kind::Spark { .. }) {
                    ctx.request_focus();
                }
            }
            PointerEvent::Leave(_) | PointerEvent::Cancel(_) if !self.keyboard => {
                self.set_hover(ctx, None);
            }
            _ => {}
        }
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        let TextEvent::Keyboard(key) = event else {
            return;
        };
        if key.state != KeyState::Down || !ctx.is_focus_target() {
            return;
        }
        match &key.key {
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => self.step(ctx, -1),
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => self.step(ctx, 1),
            Key::Named(NamedKey::Home) => {
                self.hover = None;
                self.step(ctx, 1);
            }
            Key::Named(NamedKey::End) => {
                self.hover = None;
                self.step(ctx, -1);
            }
            Key::Named(NamedKey::Escape) => {
                self.keyboard = false;
                self.set_hover(ctx, None);
            }
            _ => return,
        }
        ctx.set_handled();
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        match event {
            // The pointer left the chart.
            Update::HoveredChanged(false) if !self.keyboard && self.hover.is_some() => {
                self.hover = None;
                ctx.request_layout();
                ctx.request_paint_only();
            }
            Update::FocusChanged(focused) => {
                if !focused && self.keyboard && self.hover.is_some() {
                    self.hover = None;
                    self.keyboard = false;
                    ctx.request_layout();
                }
                ctx.request_paint_only();
            }
            _ => {}
        }
    }

    fn accepts_focus(&self) -> bool {
        !matches!(self.spec.kind, Kind::Spark { .. })
    }

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        for child in self
            .y_labels
            .iter_mut()
            .chain(&mut self.x_labels)
            .chain(&mut self.infos)
        {
            ctx.register_child(child);
        }
    }

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Direction,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let _ = cross_length;
        match (axis, len_req) {
            (Direction::Vertical, _) => Length::px(self.spec.height),
            (Direction::Horizontal, LenReq::FitContent(space)) if self.spec.fill_width => space,
            (Direction::Horizontal, LenReq::FitContent(space)) => {
                Length::px(space.get().min(self.spec.width))
            }
            // A chart that fills the width can shrink to a small size (a phone) when it must.
            (Direction::Horizontal, LenReq::MinContent) if self.spec.fill_width => {
                Length::px(120.0)
            }
            (Direction::Horizontal, _) => Length::px(self.spec.width),
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        ctx.set_clip_path(size.to_rect());
        let measure = |ctx: &mut LayoutCtx<'_>, pod: &mut WidgetPod<Label>| {
            ctx.compute_size(pod, SizeDef::MAX, size.into())
        };
        match self.spec.kind {
            Kind::Bars { .. } | Kind::Lines { .. } => {
                // Gutters sized by the labels they hold.
                let mut gutter: f64 = 0.0;
                let mut y_sizes = Vec::new();
                for pod in &mut self.y_labels {
                    let s = measure(ctx, pod);
                    gutter = gutter.max(s.width);
                    y_sizes.push(s);
                }
                let mut x_sizes = Vec::new();
                let mut x_height: f64 = 0.0;
                for pod in &mut self.x_labels {
                    let s = measure(ctx, pod);
                    x_height = x_height.max(s.height);
                    x_sizes.push(s);
                }
                let rect = Rect::new(
                    PAD + gutter + 6.0,
                    PAD,
                    (size.width - PAD).max(PAD + gutter + 7.0),
                    (size.height - PAD - x_height - 6.0).max(PAD + 1.0),
                );
                let plot = Plot {
                    rect,
                    axis: self.axis,
                    categories: self.spec.positions(),
                };
                self.plot = Some(plot);
                for ((pod, s), tick) in self
                    .y_labels
                    .iter_mut()
                    .zip(&y_sizes)
                    .zip(self.axis.ticks())
                {
                    ctx.run_layout(pod, *s);
                    let y = (plot.y(tick) - s.height / 2.0)
                        .clamp(0.0, (size.height - s.height).max(0.0));
                    ctx.place_child(pod, Point::new(rect.x0 - 6.0 - s.width, y));
                }
                // Labels that would touch the previous one are left out.
                let mut next_free = f64::NEG_INFINITY;
                for (i, (pod, s)) in self.x_labels.iter_mut().zip(&x_sizes).enumerate() {
                    let x0 = (plot.point_x(i) - s.width / 2.0)
                        .clamp(0.0, (size.width - s.width).max(0.0));
                    let fits = x0 >= next_free;
                    ctx.set_stashed(pod, !fits);
                    if fits {
                        next_free = x0 + s.width + 6.0;
                        ctx.run_layout(pod, *s);
                        ctx.place_child(pod, Point::new(x0, rect.y1 + 6.0));
                    }
                }
                self.layout_infos(ctx, size, |this, info_size| {
                    let i = this.hover?;
                    let x = plot.point_x(i);
                    let right = x + 14.0 + info_size.width + PAD <= size.width;
                    let x0 = if right {
                        x + 14.0
                    } else {
                        x - 14.0 - info_size.width
                    };
                    Some(Point::new(x0.max(PAD), rect.y0 + 4.0))
                });
            }
            Kind::Donut => {
                let side = size.width.min(size.height);
                let center = Point::new(size.width / 2.0, size.height / 2.0);
                let outer = (side / 2.0 - PAD).max(4.0);
                let inner = outer * 0.62;
                self.ring = Some((center, inner, outer));
                let hover = self.hover;
                let last = self.infos.len().saturating_sub(1);
                for (i, pod) in self.infos.iter_mut().enumerate() {
                    // The total shows in the hole when nothing is hovered, else the slice.
                    let shown = match hover {
                        Some(h) => i == h,
                        None => i == last,
                    };
                    ctx.set_stashed(pod, !shown);
                    if shown {
                        let s = measure(ctx, pod);
                        ctx.run_layout(pod, s);
                        ctx.place_child(
                            pod,
                            Point::new(center.x - s.width / 2.0, center.y - s.height / 2.0),
                        );
                    }
                }
                self.info_rect = None;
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

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        let t = theme();
        match self.spec.kind {
            Kind::Bars { stacked } => {
                let Some(plot) = self.plot else { return };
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
            }
            Kind::Lines { area } => {
                let Some(plot) = self.plot else { return };
                self.paint_grid(painter, &plot);
                self.paint_lines(painter, &plot, area, true);
            }
            Kind::Spark { area } => {
                let Some(plot) = self.plot else { return };
                self.paint_lines(painter, &plot, area, false);
            }
            Kind::Donut => self.paint_donut(painter),
        }
        if let Some(rect) = self.info_rect {
            let bubble = RoundedRect::from_rect(rect.inflate(8.0, 5.0), 6.0);
            painter.fill(bubble, t.surface).draw();
            painter
                .stroke(bubble, &Stroke::new(1.0), t.border_hover)
                .draw();
        }
        if ctx.is_focus_target() {
            let outline = ctx.content_box().inset(-1.0);
            painter
                .stroke(
                    RoundedRect::from_rect(outline, 4.0),
                    &Stroke::new(2.0),
                    t.focus,
                )
                .draw();
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::Image
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        node.set_label(self.spec.description.clone());
    }

    fn children_ids(&self) -> ChildrenIds {
        let ids: Vec<_> = self
            .y_labels
            .iter()
            .map(|p| p.id())
            .chain(self.x_labels.iter().map(|p| p.id()))
            .chain(self.infos.iter().map(|p| p.id()))
            .collect();
        ChildrenIds::from_slice(&ids)
    }
}

impl ChartWidget {
    /// Shows the tooltip of the hovered position at the spot `place` returns.
    fn layout_infos(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        size: Size,
        place: impl Fn(&Self, Size) -> Option<Point>,
    ) {
        self.info_rect = None;
        let hover = self.hover;
        for i in 0..self.infos.len() {
            let shown = hover == Some(i);
            ctx.set_stashed(&mut self.infos[i], !shown);
            if !shown {
                continue;
            }
            let s = ctx.compute_size(&mut self.infos[i], SizeDef::MAX, size.into());
            if let Some(at) = place(self, s) {
                ctx.run_layout(&mut self.infos[i], s);
                ctx.place_child(&mut self.infos[i], at);
                self.info_rect = Some(Rect::from_origin_size(at, s));
            }
        }
    }

    fn paint_grid(&self, painter: &mut Painter<'_>, plot: &Plot) {
        let t = theme();
        for tick in self.axis.ticks() {
            let y = plot.y(tick).round() + 0.5;
            let line = masonry::kurbo::Line::new((plot.rect.x0, y), (plot.rect.x1, y));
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

    fn paint_lines(&self, painter: &mut Painter<'_>, plot: &Plot, area: bool, markers: bool) {
        let t = theme();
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
            painter
                .stroke(
                    &line,
                    &Stroke::new(width)
                        .with_join(Join::Round)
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
            let line = masonry::kurbo::Line::new((x, plot.rect.y0), (x, plot.rect.y1));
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
