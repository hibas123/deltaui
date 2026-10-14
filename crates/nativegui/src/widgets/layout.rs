//! Layout containers beyond rows and columns.

use masonry::core::NewWidget;
use masonry::kurbo::Axis;
use masonry::layout::{Length, UnitPoint};
use masonry::widgets::{
    Align as AlignWidget, CollapsePanel, Grid, GridParams, GridTrackSize, IndexedStack, Portal,
    SizedBox, Split, ZStack,
};

use crate::bridge::{LazyId, bind_widget};
use crate::view::{Element, IntoText, View, ViewSeq};

// --- MARK: Container

/// Wraps a single child, e.g. to give it a background, border or padding via `.style()`.
pub fn container(child: impl View) -> Element {
    let child = child.build();
    Element::new(NewWidget::new(SizedBox::new(child.widget)))
}

/// Centers its child in the available space.
pub fn center(child: impl View) -> Element {
    let child = child.build();
    Element::new(NewWidget::new(AlignWidget::centered(child.widget)))
}

/// Positions its child at `align` within the available space.
pub fn align(align: UnitPoint, child: impl View) -> Element {
    let child = child.build();
    Element::new(NewWidget::new(AlignWidget::new(align, child.widget)))
}

// --- MARK: Scroll

/// A scrollable viewport (vertical by default).
pub fn scroll(child: impl View) -> ScrollView {
    ScrollView {
        child: child.build(),
        horizontal: false,
        both: false,
    }
}

pub struct ScrollView {
    child: Element,
    horizontal: bool,
    both: bool,
}

impl ScrollView {
    /// Scrolls horizontally instead of vertically.
    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }

    /// Scrolls in both directions.
    pub fn both(mut self) -> Self {
        self.both = true;
        self
    }
}

impl View for ScrollView {
    fn build(self) -> Element {
        let portal = Portal::new(self.child.widget)
            .constrain_horizontal(!self.horizontal && !self.both)
            .constrain_vertical(self.horizontal && !self.both);
        let mut element = Element::new(NewWidget::new(portal));
        element.flex = self.child.flex;
        element
    }
}

// --- MARK: Grid

/// Track size for grid rows and columns.
#[derive(Clone, Copy, Debug)]
pub enum Track {
    /// Fixed size in px.
    Px(f64),
    /// A fraction of the remaining space (like CSS `fr`).
    Fr(f64),
    /// Percentage (0–100) of the grid size.
    Percent(f64),
    /// Sized by content.
    Auto,
}

impl From<Track> for GridTrackSize {
    fn from(track: Track) -> Self {
        match track {
            Track::Px(px) => GridTrackSize::Fixed(Length::px(px)),
            Track::Fr(fr) => GridTrackSize::Fraction(fr),
            Track::Percent(p) => GridTrackSize::Percentage(p / 100.0),
            Track::Auto => GridTrackSize::Auto,
        }
    }
}

/// A grid. Children are placed explicitly with [`GridView::cell`]:
///
/// ```ignore
/// grid([Track::Fr(1.0), Track::Fr(2.0)], [Track::Auto; 2])
///     .cell(0, 0, text("Name"))
///     .cell(1, 0, text_input(name))
///     .span(0, 1, 2, 1, button("Save"))
/// ```
pub fn grid(
    columns: impl IntoIterator<Item = Track>,
    rows: impl IntoIterator<Item = Track>,
) -> GridView {
    GridView {
        grid: Grid::with_dimensions(0, 0)
            .with_columns(columns.into_iter().map(Into::into))
            .with_rows(rows.into_iter().map(Into::into)),
    }
}

/// A grid with `columns` equal columns and `rows` equal rows.
pub fn uniform_grid(columns: usize, rows: usize) -> GridView {
    GridView {
        grid: Grid::with_dimensions(columns, rows),
    }
}

pub struct GridView {
    grid: Grid,
}

impl GridView {
    /// Places `child` at column `col`, row `row`.
    pub fn cell(self, col: u16, row: u16, child: impl View) -> Self {
        self.span(col, row, 1, 1, child)
    }

    /// Places `child` spanning `width` columns and `height` rows.
    pub fn span(mut self, col: u16, row: u16, width: u16, height: u16, child: impl View) -> Self {
        let child = child.build();
        self.grid = self.grid.with(
            child.widget,
            GridParams::pos(col, row).with_span(width, height),
        );
        self
    }
}

impl View for GridView {
    fn build(self) -> Element {
        Element::new(NewWidget::new(self.grid))
    }
}

// --- MARK: Overlay

/// Stacks children on top of each other (later children on top).
/// Position each child with `.align_self(UnitPoint::…)`; the default is centered.
pub fn zstack<C: ViewSeq>(children: C) -> Element {
    let mut built = Vec::new();
    children.build_seq(&mut built);
    let mut stack = ZStack::new();
    for child in built {
        stack = stack.with(child.widget, child.align.unwrap_or(UnitPoint::CENTER));
    }
    Element::new(NewWidget::new(stack))
}

// --- MARK: Split

/// Two panes with a draggable divider.
pub fn split(first: impl View, second: impl View) -> SplitView {
    SplitView {
        first: first.build(),
        second: second.build(),
        vertical: false,
        fraction: 0.5,
    }
}

pub struct SplitView {
    first: Element,
    second: Element,
    vertical: bool,
    fraction: f64,
}

impl SplitView {
    /// Stacks the panes vertically (divider is horizontal).
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }

    /// Initial position of the divider as a fraction (0.0–1.0).
    pub fn fraction(mut self, fraction: f64) -> Self {
        self.fraction = fraction;
        self
    }
}

impl View for SplitView {
    fn build(self) -> Element {
        let axis = if self.vertical {
            Axis::Vertical
        } else {
            Axis::Horizontal
        };
        let split = Split::new(self.first.widget, self.second.widget)
            .split_axis(axis)
            .split_fraction(self.fraction)
            .draggable(true);
        Element::new(NewWidget::new(split))
    }
}

// --- MARK: Switcher

/// Shows one of several children; the others keep their state (e.g. tabs).
pub fn switcher<C: ViewSeq>(active: impl Fn() -> usize + 'static, children: C) -> Element {
    let mut built = Vec::new();
    children.build_seq(&mut built);
    let id = LazyId::new();
    let initial =
        bind_widget::<IndexedStack, _>(&id, active, |w, i| IndexedStack::set_active_child(w, i));
    let mut stack = IndexedStack::new();
    for child in built {
        stack = stack.with(child.widget);
    }
    let widget = NewWidget::new(stack.with_active_child(initial));
    id.set(widget.id());
    Element::new(widget)
}

// --- MARK: Collapsible

/// A titled section that can be expanded and collapsed by the user.
pub fn collapsible(title: impl IntoText, collapsed: bool, child: impl View) -> Element {
    let id = LazyId::new();
    let title = title.into_text().bind({
        let id = id.clone();
        move |text| {
            if let Some(id) = id.get() {
                crate::bridge::queue_edit::<CollapsePanel>(id, move |mut w| {
                    CollapsePanel::set_text(&mut w, text)
                });
            }
        }
    });
    let child = child.build();
    let widget = NewWidget::new(CollapsePanel::new(collapsed, title, child.widget));
    id.set(widget.id());
    Element::new(widget)
}
