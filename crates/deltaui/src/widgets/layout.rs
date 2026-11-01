//! Layout containers beyond rows and columns.

use std::rc::Rc;

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, CursorIcon, LayoutCtx, MeasureCtx, NewWidget, NoAction, PaintCtx,
    PropertiesRef, QueryCtx, RegisterCtx, Widget, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Rect, Size};
use masonry::layout::{LayoutSize, LenReq, Length, SizeDef, UnitPoint};
use masonry::widgets::{
    Align as AlignWidget, Grid, GridParams, GridTrackSize, IndexedStack, Portal, SizedBox, Split,
    ZStack,
};

use crate::bridge::{LazyId, bind_widget};
use crate::view::{Element, View, ViewSeq};

// --- MARK: Container

/// Wraps a single child, e.g. to give it a background, border or padding via `.style()`.
///
/// ```ignore
/// ui! {
///     container {
///         style { padding: 12.0, background: theme().accent.with_alpha(0.1) },
///         text("Highlighted"),
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// container(text("Highlighted"))
///     .style(|s| s.padding(12.0).background(theme().accent.with_alpha(0.1)))
/// ```
pub fn container(child: impl crate::view::IntoChild) -> Element {
    let child = child.into_child().build();
    Element::new(NewWidget::new(SizedBox::new(child.widget)))
}

/// A raised surface around one view: padding, the theme's surface color, border and corner
/// radius. Cybercore also puts bracket marks on its corners; a theme sets such things in
/// [`Components::card`](crate::Components::card). Adjust one card with `.style(..)`.
///
/// ```ignore
/// ui! {
///     card {
///         column { text("Title").bold(), text("Some content") }
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// card(column((text("Title").bold(), text("Some content"))))
/// ```
pub fn card(child: impl crate::view::IntoChild) -> CardView {
    CardView {
        child: child.into_child().build(),
    }
}

/// A card; see [`card`].
pub struct CardView {
    child: Element,
}

impl View for CardView {
    fn base_style(&self) -> Option<crate::view::BaseStyle> {
        Some(std::rc::Rc::new(card_style))
    }

    fn build_unstyled(self) -> Element {
        container(self.child).build()
    }

    fn build(self) -> Element {
        crate::view::ViewExt::style(self, |s| s).build()
    }
}

/// `s` as the box of a [`card`]: for cards built from other views.
pub fn card_style(s: crate::Style) -> crate::Style {
    let t = crate::theme();
    s.padding(crate::space(16.0))
        .rounded_large()
        .background(t.surface)
        .border(crate::theme::border_width(), t.border)
        .merged(&t.components.card)
}

/// Centers its child in the available space.
///
/// ```ignore
/// ui! {
///     center { spinner() }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// center(spinner())
/// ```
pub fn center(child: impl crate::view::IntoChild) -> Element {
    let child = child.into_child().build();
    Element::new(NewWidget::new(AlignWidget::centered(child.widget)))
}

/// Places its child at `at` within the available space, e.g. `UnitPoint::TOP_RIGHT`.
///
/// ```ignore
/// ui! {
///     place(UnitPoint::TOP_RIGHT) { badge("New") }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// place(UnitPoint::TOP_RIGHT, badge("New"))
/// ```
pub fn place(at: UnitPoint, child: impl crate::view::IntoChild) -> Element {
    let child = child.into_child().build();
    Element::new(NewWidget::new(Place {
        align: at,
        child: child.widget.to_pod(),
    }))
}

/// An empty area that shows the mouse cursor `icon` while the pointer is over it, e.g. a drag
/// handle: `cursor_area(CursorIcon::ColResize).style(|s| s.width(6.0).height(26.0))`.
///
/// ```ignore
/// ui! {
///     cursor_area(CursorIcon::ColResize, style: { width: 6.0, height: 26.0 })
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// cursor_area(CursorIcon::ColResize).style(|s| s.width(6.0).height(26.0))
/// ```
pub fn cursor_area(icon: CursorIcon) -> Element {
    Element::new(NewWidget::new(CursorArea { icon }))
}

struct CursorArea {
    icon: CursorIcon,
}

impl Widget for CursorArea {
    type Action = NoAction;

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        _: Axis,
        _: LenReq,
        _: Option<Length>,
    ) -> Length {
        Length::ZERO
    }

    fn layout(&mut self, _: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, _: Size) {}

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn get_cursor(&self, _: &QueryCtx<'_>, _: masonry::kurbo::Point) -> CursorIcon {
        self.icon
    }

    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        node.set_hidden();
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::new()
    }
}

/// Like Masonry's `Align`, but pointer events outside the child pass through to whatever
/// lies beneath, so a `place` in a `zstack` doesn't block the layers below.
struct Place {
    align: UnitPoint,
    child: WidgetPod<dyn Widget>,
}

impl Widget for Place {
    type Action = NoAction;

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.child);
    }

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let context_size = LayoutSize::maybe(axis.cross(), cross_length);
        let length = ctx.compute_length(
            &mut self.child,
            len_req.into(),
            context_size,
            axis,
            cross_length,
        );
        match len_req {
            LenReq::FitContent(space) => space,
            _ => length,
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        // The child's natural size (a row would otherwise stretch to all the space), as far
        // as it fits.
        let natural = ctx.compute_size(&mut self.child, SizeDef::MAX, size.into());
        let child_size = Size::new(
            natural.width.min(size.width),
            natural.height.min(size.height),
        );
        ctx.run_layout(&mut self.child, child_size);
        let extra = Rect::new(
            0.0,
            0.0,
            size.width - child_size.width,
            size.height - child_size.height,
        );
        ctx.place_child(&mut self.child, self.align.resolve(extra));
        ctx.derive_baselines(&self.child);
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accepts_pointer_interaction(&self) -> bool {
        false
    }

    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.child.id()])
    }
}

// --- MARK: Scroll

/// A scrollable viewport (vertical by default).
///
/// ```ignore
/// ui! {
///     scroll {
///         column { for line in lines.get(), key = line.id { text(line.text.clone()) } }
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// scroll(column((text("Line 1"), text("Line 2"), text("Line 3"))))
/// ```
pub fn scroll(child: impl crate::view::IntoChild) -> ScrollView {
    ScrollView {
        child: child.into_child().build(),
        horizontal: false,
        both: false,
        follow_end: false,
        refresh: None,
        max_height: None,
    }
}

/// A scrollable area; see [`scroll`].
pub struct ScrollView {
    child: Element,
    horizontal: bool,
    both: bool,
    follow_end: bool,
    refresh: Option<PullToRefresh>,
    max_height: Option<f64>,
}

/// What a pull-to-refresh scroll area calls to refresh, and asks whether it is refreshing.
type PullToRefresh = (Rc<dyn Fn()>, Box<dyn Fn() -> bool>);

impl ScrollView {
    /// Scrolls horizontally instead of vertically.
    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }

    /// Keeps the end in view while the content grows, as long as it was in view before (a
    /// log or a terminal; scrolling up stops following until the end is reached again).
    pub fn follow_end(mut self) -> Self {
        self.follow_end = true;
        self
    }

    /// Grows with its content up to `px` and scrolls beyond that, instead of taking all the
    /// space it is offered (a dialog form: short forms stay short, long ones scroll).
    pub fn max_height(mut self, px: f64) -> Self {
        self.max_height = Some(px);
        self
    }

    /// Scrolls in both directions.
    pub fn both(mut self) -> Self {
        self.both = true;
        self
    }

    /// Pulling the content down with a finger at the top calls `on_refresh`. A spinner shows
    /// until `refreshing` returns `false` again: `on_refresh` starts the work and makes
    /// `refreshing` true (an `action` or `resource` that is
    /// loading, or a signal you set).
    ///
    /// ```ignore
    /// scroll(list).pull_to_refresh(move || users.refetch(), move || users.loading())
    /// ```
    pub fn pull_to_refresh(
        mut self,
        on_refresh: impl Fn() + 'static,
        refreshing: impl Fn() -> bool + 'static,
    ) -> Self {
        self.refresh = Some((Rc::new(on_refresh), Box::new(refreshing)));
        self
    }
}

impl View for ScrollView {
    fn build(self) -> Element {
        let mut portal = Portal::new(self.child.widget)
            .constrain_horizontal(!self.horizontal && !self.both)
            .constrain_vertical(self.horizontal && !self.both)
            .with_follow_end(self.follow_end);
        let mut refreshing = None;
        if let Some((on_refresh, state)) = self.refresh {
            portal = portal.with_pull_to_refresh(on_refresh);
            refreshing = Some(state);
        }
        let widget = NewWidget::new(portal);
        if let Some(state) = refreshing {
            let id = LazyId::new();
            id.set(widget.id());
            // Ends the spinner when the work is done.
            bind_widget::<Portal<dyn Widget>, _>(&id, state, |portal, refreshing| {
                Portal::set_refreshing(portal, refreshing)
            });
        }
        let flex = self.child.flex;
        let mut element = match self.max_height {
            Some(max) => Element::new(NewWidget::new(CapHeight {
                max,
                child: widget.erased().to_pod(),
            })),
            None => Element::new(widget),
        };
        element.flex = flex;
        element
    }
}

/// Lets its child (a scroll area, which would take all the space it is offered) be as tall
/// as its content, but not taller than `max`.
struct CapHeight {
    max: f64,
    child: WidgetPod<dyn Widget>,
}

impl Widget for CapHeight {
    type Action = NoAction;

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.child);
    }

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let context_size = LayoutSize::maybe(axis.cross(), cross_length);
        if axis == Axis::Horizontal {
            return ctx.compute_length(
                &mut self.child,
                len_req.into(),
                context_size,
                axis,
                cross_length,
            );
        }
        // What the content would take, then the cap, then what there is.
        let content = ctx.compute_length(
            &mut self.child,
            LenReq::MaxContent.into(),
            context_size,
            axis,
            cross_length,
        );
        let capped = content.get().min(self.max);
        Length::px(match len_req {
            LenReq::FitContent(space) => capped.min(space.get()),
            LenReq::MaxContent => capped,
            LenReq::MinContent => 0.0,
        })
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        ctx.run_layout(&mut self.child, size);
        ctx.place_child(&mut self.child, masonry::kurbo::Point::ORIGIN);
        ctx.derive_baselines(&self.child);
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.child.id()])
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
/// ui! {
///     grid([Track::Fr(1.0), Track::Fr(2.0)], [Track::Auto; 2])
///         .cell(0, 0, text("Name"))
///         .cell(1, 0, text_input(name))
///         .span(0, 1, 2, 1, button("Save"))
/// }
/// ```
///
/// Without the macro:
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
///
/// ```ignore
/// ui! {
///     uniform_grid(2, 2)
///         .cell(0, 0, text("A"))
///         .cell(1, 0, text("B"))
///         .cell(0, 1, text("C"))
///         .cell(1, 1, text("D"))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// uniform_grid(2, 2)
///     .cell(0, 0, text("A"))
///     .cell(1, 0, text("B"))
///     .cell(0, 1, text("C"))
///     .cell(1, 1, text("D"))
/// ```
pub fn uniform_grid(columns: usize, rows: usize) -> GridView {
    GridView {
        grid: Grid::with_dimensions(columns, rows),
    }
}

/// A grid; see [`grid`] and [`uniform_grid`].
pub struct GridView {
    grid: Grid,
}

impl GridView {
    /// Places `child` at column `col`, row `row`.
    pub fn cell(self, col: u16, row: u16, child: impl crate::view::IntoChild) -> Self {
        self.span(col, row, 1, 1, child)
    }

    /// Places `child` spanning `width` columns and `height` rows.
    pub fn span(
        mut self,
        col: u16,
        row: u16,
        width: u16,
        height: u16,
        child: impl crate::view::IntoChild,
    ) -> Self {
        let child = child.into_child().build();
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
///
/// ```ignore
/// ui! {
///     zstack {
///         image(move || photo.get()),
///         badge("New").align_self(UnitPoint::TOP_RIGHT),
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// zstack((image(move || photo.get()), badge("New").align_self(UnitPoint::TOP_RIGHT)))
/// ```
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
///
/// ```ignore
/// ui! {
///     split(list_view(), detail_view()).fraction(0.3)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// split(list_view(), detail_view()).fraction(0.3)
/// ```
pub fn split(first: impl View, second: impl View) -> SplitView {
    SplitView {
        first: first.build(),
        second: second.build(),
        vertical: false,
        fraction: 0.5,
    }
}

/// Two resizable panes; see [`split`].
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
///
/// ```ignore
/// ui! {
///     switcher(move || mode.get() as usize) { overview(), details(), settings() }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// switcher(move || mode.get() as usize, (overview(), details(), settings()))
/// ```
pub fn switcher<C: ViewSeq>(active: impl Fn() -> usize + 'static, children: C) -> Element {
    let mut built = Vec::new();
    children.build_seq(&mut built);
    let id = LazyId::new();
    let initial = bind_widget::<IndexedStack, _>(&id, active, IndexedStack::set_active_child);
    let mut stack = IndexedStack::new();
    for child in built {
        stack = stack.with(child.widget);
    }
    let widget = NewWidget::new(stack.with_active_child(initial));
    id.set(widget.id());
    Element::new(widget)
}
