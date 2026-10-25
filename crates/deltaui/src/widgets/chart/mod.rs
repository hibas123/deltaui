//! Charts: bars (grouped or stacked), lines and areas, donuts and sparklines, driven by signals.
//!
//! ```ignore
//! bar_chart(move || {
//!     ChartData::new(hours.get())
//!         .series(series("input", input.get()))
//!         .series(series("output", output.get()))
//! })
//! .stacked()
//! .description("Tokens per hour")
//! ```
//!
//! Each chart has a legend (from two series on; click an entry to hide that series), a tooltip
//! when hovered or when an arrow key moves along the data (the chart takes keyboard focus), series
//! colors from a palette whose order keeps neighbors apart for color vision deficiencies (a
//! series keeps its color when others are hidden), and a text description for screen readers.
//! X labels are strings; they are left out where they would touch.

mod model;
mod widget;

use std::rc::Rc;

use deltaui_reactive::{Memo, Signal};
use masonry::accesskit::Role;
use masonry::core::NewWidget;

pub use model::{ChartData, Series, format_compact, series, zero_fill};

use widget::{ChartWidget, Kind, Spec};

use crate::bridge::{self, LazyId, bind_widget};
use crate::control::dynamic;
use crate::theme::theme;
use crate::view::{Element, View, ViewExt};
use crate::widgets::{
    InteractAction, InteractFlags, InteractState, InteractWidget, column, container, empty, row,
    text, wrap,
};

type Format = Rc<dyn Fn(f64) -> String>;

/// A bar chart; see [`bar_chart`].
pub struct ChartView {
    data: Rc<dyn Fn() -> ChartData>,
    kind: Kind,
    legend: Option<bool>,
    description: Option<String>,
    height: f64,
    format: Format,
}

/// Bars, one group per x position. Stack them with [`stacked`](ChartView::stacked).
pub fn bar_chart(data: impl Fn() -> ChartData + 'static) -> ChartView {
    chart(data, Kind::Bars { stacked: false })
}

/// One line per series. Fill below the lines with [`area`](ChartView::area).
pub fn line_chart(data: impl Fn() -> ChartData + 'static) -> ChartView {
    chart(data, Kind::Lines { area: false })
}

/// A donut: the x labels name the slices, the first series gives their sizes (the others are
/// ignored). The total shows in the hole, the hovered slice replaces it.
pub fn donut_chart(data: impl Fn() -> ChartData + 'static) -> ChartView {
    let mut view = chart(data, Kind::Donut);
    view.height = 200.0;
    view
}

fn chart(data: impl Fn() -> ChartData + 'static, kind: Kind) -> ChartView {
    ChartView {
        data: Rc::new(data),
        kind,
        legend: None,
        description: None,
        height: 240.0,
        format: Rc::new(format_compact),
    }
}

impl ChartView {
    /// Stacks the bars of one position on top of each other (bar charts).
    pub fn stacked(mut self) -> Self {
        if let Kind::Bars { stacked } = &mut self.kind {
            *stacked = true;
        }
        self
    }

    /// Fills the area below the lines (line charts).
    pub fn area(mut self) -> Self {
        if let Kind::Lines { area } = &mut self.kind {
            *area = true;
        }
        self
    }

    /// Forces the legend on or off. By default it shows from two series on (for a donut: two
    /// slices).
    pub fn legend(mut self, show: bool) -> Self {
        self.legend = Some(show);
        self
    }

    /// What a screen reader says for the chart. Without it, one is made from the kind of chart
    /// and its series.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The height of the plot in logical pixels (default 240; 200 for a donut, which is as wide
    /// as it is tall).
    pub fn height(mut self, px: f64) -> Self {
        self.height = px;
        self
    }

    /// How values are written on the axis and in the tooltip (default: 1.2k, 3.4M).
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }
}

fn describe(kind: Kind, data: &ChartData) -> String {
    let what = match kind {
        Kind::Bars { stacked: true } => "Stacked bar chart",
        Kind::Bars { .. } => "Bar chart",
        Kind::Lines { area: true } => "Area chart",
        Kind::Lines { .. } => "Line chart",
        Kind::Donut => "Donut chart",
        Kind::Spark { .. } => "Trend",
    };
    if kind == Kind::Donut {
        return format!("{what}: {}", data.x_labels.join(", "));
    }
    let names: Vec<_> = data.series.iter().map(|s| s.name.as_str()).collect();
    match names.len() {
        0 => format!("{what}, no data"),
        _ => format!("{what}: {} over {} positions", names.join(", "), data.len()),
    }
}

impl View for ChartView {
    fn build(self) -> Element {
        let (source, kind, format, height) = (self.data, self.kind, self.format, self.height);
        let description = self.description;
        let data = Memo::new(move || source());
        // Hidden by name: the legend entry stays put when the data changes.
        let hidden: Signal<Vec<String>> = Signal::new(Vec::new());
        let donut = kind == Kind::Donut;

        // The names the legend toggles: the series, or the slices of a donut.
        let names = move |d: &ChartData| -> Vec<String> {
            if donut {
                d.x_labels.clone()
            } else {
                d.series.iter().map(|s| s.name.clone()).collect()
            }
        };
        let show_legend = self.legend;
        let plot = dynamic(
            move || (data.get(), hidden.get()),
            move |(data, hidden)| {
                let visible = names(&data)
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| !hidden.contains(n))
                    .map(|(i, _)| i)
                    .collect();
                let spec = Spec {
                    kind,
                    visible,
                    format: format.clone(),
                    description: description.clone().unwrap_or_else(|| describe(kind, &data)),
                    width: if donut { height } else { 320.0 },
                    height,
                    fill_width: !donut,
                    data,
                };
                chart_element(spec)
            },
        );

        let legend = dynamic(
            move || {
                let d = data.get();
                let n = names(&d);
                let colors: Vec<_> = if donut {
                    vec![None; n.len()]
                } else {
                    d.series.iter().map(|s| s.color).collect()
                };
                (n, colors)
            },
            move |(names, colors)| {
                let show = show_legend.unwrap_or(names.len() >= 2);
                let items: Vec<_> = names
                    .iter()
                    .zip(colors)
                    .enumerate()
                    .map(|(i, (name, color))| legend_item(i, name.clone(), color, hidden))
                    .collect();
                if show {
                    wrap(items)
                        .gap(14.0)
                        .style(|s| s.padding_xy(4.0, 2.0))
                        .into_any()
                } else {
                    empty().into_any()
                }
            },
        );
        column((legend, plot))
            .style(move |s| s.gap(6.0).when(!donut, |s| s.fill_width()))
            .build()
    }
}

fn chart_element(spec: Spec) -> Element {
    let widget = NewWidget::new(ChartWidget::new(Rc::new(spec)));
    let id = widget.id();
    // The marks are drawn in theme colors: draw again when the theme changes.
    let mut first = true;
    deltaui_reactive::Effect::new(move || {
        let _ = theme();
        if std::mem::take(&mut first) {
            return;
        }
        bridge::queue_edit::<ChartWidget>(id, |mut w| w.ctx.request_render());
    });
    Element::new(widget)
        .style(|s| s.color(theme().text_muted).fill_width())
        .build()
}

/// A legend entry: a swatch and the name; a click hides or shows the series.
fn legend_item(
    index: usize,
    name: String,
    color: Option<masonry::peniko::Color>,
    hidden: Signal<Vec<String>>,
) -> Element {
    let shown = {
        let name = name.clone();
        move || !hidden.with(|h| h.contains(&name))
    };
    let swatch = {
        let shown = shown.clone();
        container(empty()).style(move |s| {
            let c = color.unwrap_or_else(|| model::palette(index, theme().is_dark));
            s.size(10.0, 10.0)
                .radius(2.0)
                .background(if shown() { c } else { c.with_alpha(0.25) })
        })
    };
    let label = {
        let shown = shown.clone();
        text(name.clone()).font_small().style(move |s| {
            s.color(if shown() {
                theme().text
            } else {
                theme().text_muted
            })
        })
    };
    let content = row((swatch, label))
        .style(|s| s.gap(6.0).padding_xy(4.0, 2.0))
        .build();
    let id = LazyId::new();
    let state = shown.clone();
    let accessible_name = name.clone();
    let initial = bind_widget::<InteractWidget, _>(
        &id,
        move || InteractState {
            checked: Some(state()),
            label: Some(accessible_name.clone()),
            ..InteractState::default()
        },
        InteractWidget::set_state,
    );
    let widget = NewWidget::new(InteractWidget::new(
        content.widget,
        Role::CheckBox,
        InteractFlags {
            focusable: true,
            activate: true,
            ..InteractFlags::default()
        },
        initial,
    ));
    id.set(widget.id());
    bridge::on_typed_action::<InteractAction>(widget.id(), move |action| {
        let InteractAction::Activate(_) = action else {
            return;
        };
        hidden.update(|hidden| match hidden.iter().position(|n| *n == name) {
            Some(i) => {
                hidden.remove(i);
            }
            None => hidden.push(name.clone()),
        });
    });
    Element::new(widget)
        .style(|s| {
            s.radius(4.0)
                .hovered(|s| s.background(theme().control_hover))
                .focused(|s| s.border_color(theme().focus))
        })
        .build()
}

// --- MARK: Sparkline

/// A small line without axes for tables and cards; see [`sparkline`].
pub struct SparklineView {
    values: Rc<dyn Fn() -> Vec<f64>>,
    area: bool,
    width: f64,
    height: f64,
    description: Option<String>,
}

/// A small trend line (the last point marked) for a table cell or a card: no axes, labels or
/// hover. 96 × 28 px unless sized with [`size`](SparklineView::size).
pub fn sparkline(values: impl Fn() -> Vec<f64> + 'static) -> SparklineView {
    SparklineView {
        values: Rc::new(values),
        area: false,
        width: 96.0,
        height: 28.0,
        description: None,
    }
}

impl SparklineView {
    /// Fills the area below the line.
    pub fn area(mut self) -> Self {
        self.area = true;
        self
    }

    /// The size in logical pixels.
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// What a screen reader says (default: "Trend" with the first and last value).
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

impl View for SparklineView {
    fn build(self) -> Element {
        let (values, area, width, height) = (self.values, self.area, self.width, self.height);
        let description = self.description;
        let values = Memo::new(move || values());
        dynamic(
            move || values.get(),
            move |values| {
                let summary = match (values.first(), values.last()) {
                    (Some(a), Some(b)) => format!(
                        "Trend from {} to {}",
                        format_compact(*a),
                        format_compact(*b)
                    ),
                    _ => "Trend, no data".to_string(),
                };
                let spec = Spec {
                    kind: Kind::Spark { area },
                    data: ChartData::new(Vec::<String>::new()).series(series("", values)),
                    visible: vec![0],
                    format: Rc::new(format_compact),
                    description: description.clone().unwrap_or(summary),
                    width,
                    height,
                    fill_width: false,
                };
                let widget = NewWidget::new(ChartWidget::new(Rc::new(spec)));
                Element::new(widget)
                    .style(move |s| s.size(width, height))
                    .build()
            },
        )
        .build()
    }
}
