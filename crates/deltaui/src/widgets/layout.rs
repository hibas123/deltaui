//! Layout containers beyond rows and columns.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::layout::UnitPoint;
use taffy::Style as TStyle;
use taffy::prelude::*;

use crate::theme::theme_with;
use crate::tree::*;
use crate::view::{BaseStyle, Element, IntoChild, View, ViewSeq, bind};

fn column_box() -> TStyle {
    TStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::STRETCH,
        ..Default::default()
    }
}

// --- MARK: Container

crate::view::element_view!(
    /// What [`container`] returns.
    ContainerView
);

/// Wraps a single child, e.g. to give it a background, border or padding via `.style()`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     container {
///         style { padding: 12.0, background: theme().accent.with_alpha(0.1) },
///         text("Highlighted"),
///     }
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// container(text("Highlighted"))
///     .style(|s| s.padding(12.0).background(theme().accent.with_alpha(0.1)))
/// # }; }
/// ```
pub fn container(child: impl IntoChild + 'static) -> ContainerView {
    ContainerView::new(move || {
        let child = child.into_child().build();
        let id = with_tree(|t| {
            let id = t.new_box(column_box());
            t.add_child(id, child.id);
            id
        });
        Element::new(id)
    })
}

/// A clipped container that can reuse the pixels of a mostly static section while it scrolls.
/// This is a container with [`.cached()`](crate::ViewExt::cached), for a view that has no
/// container of its own to mark.
///
/// Give the container a solid, opaque background and put rounded cards, borders and other
/// decoration inside it. Use one container per section, with the size of a few rows or a card.
/// Its children remain available for pointer input, keyboard navigation and accessibility.
///
/// Eligible sections are warmed when the UI is idle. Scroll areas warm visible sections first,
/// then nearby mounted sections in the direction of travel. Focused sections, sections whose edges
/// fall between device pixels, and content with no current cached image are painted normally.
///
/// Scrolled content is drawn on whole device pixels, so a section keeps its snapshot while it
/// scrolls. Whether its edges are on device pixels depends on the layout and the display's scale:
/// a size in multiples of 8 logical pixels is whole at every common scale (1.25, 1.5, 1.75, 2.625,
/// 2.75, 3.5 and the integer ones), and so is a position made of such sizes and gaps.
/// A UI tree retains up to 48 MiB of snapshot pixels. Entries go away when their sections are
/// removed. A virtual list can reuse an entry while that row is mounted.
///
/// ```no_run
/// use deltaui::prelude::*;
/// # fn example() -> impl View {
/// cached_scroll_section(card(text("Account details")))
///     .style(|s| s.fill_width().background(theme().background))
/// # }
/// ```
pub fn cached_scroll_section(child: impl IntoChild + 'static) -> ContainerView {
    ContainerView::new(move || {
        let element = container(child).build();
        with_tree(|t| t.set_cached(element.id()));
        element
    })
}

/// A raised surface around one view: padding, the theme's surface color, border and corner
/// radius. Cybercore also puts bracket marks on its corners; a theme sets such things in
/// [`Components::card`](crate::Components::card). Adjust one card with `.style(..)`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     card {
///         column { text("Title").bold(), text("Some content") }
///     }
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// card(column((text("Title").bold(), text("Some content"))))
/// # }; }
/// ```
pub fn card(child: impl IntoChild) -> CardView {
    CardView {
        mods: Default::default(),
        child: crate::view::lazy_child(child),
    }
}

/// A card; see [`card`].
pub struct CardView {
    child: crate::view::LazyChild,
    mods: crate::view::Mods,
}

impl crate::view::Widget for CardView {
    fn base_style(&self) -> Option<BaseStyle> {
        Some(Rc::new(super::styles::card))
    }

    fn build_node(self) -> Element {
        let child = self.child;
        crate::view::View::build(container(crate::view::LazyView(child)))
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget CardView);

/// `s` as the box of a [`card`]: for cards built from other views.
pub fn card_style(s: crate::Style) -> crate::Style {
    super::styles::card(crate::Style::default()).merged(&s)
}

crate::view::element_view!(
    /// What [`center`] returns.
    CenterView
);

/// Centers its child in the available space.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     center { spinner() }
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// center(spinner())
/// # }; }
/// ```
pub fn center(child: impl IntoChild + 'static) -> CenterView {
    CenterView::new(move || crate::view::View::build(place(UnitPoint::CENTER, child)))
}

crate::view::element_view!(
    /// What [`place`] returns.
    PlaceView
);

/// Places its child at `at` within the available space, e.g. `UnitPoint::TOP_RIGHT`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     place(UnitPoint::TOP_RIGHT) { badge("New") }
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// place(UnitPoint::TOP_RIGHT, badge("New"))
/// # }; }
/// ```
pub fn place(at: UnitPoint, child: impl IntoChild + 'static) -> PlaceView {
    PlaceView::new(move || {
        let child = child.into_child().build();
        let al = |v: f64| {
            if v <= 0.01 {
                AlignItems::START
            } else if v >= 0.99 {
                AlignItems::END
            } else {
                AlignItems::CENTER
            }
        };
        let jc = |v: f64| {
            if v <= 0.01 {
                JustifyContent::START
            } else if v >= 0.99 {
                JustifyContent::END
            } else {
                JustifyContent::CENTER
            }
        };
        let at_p = at.resolve(kurbo::Rect::new(0.0, 0.0, 1.0, 1.0));
        let id = with_tree(|t| {
            let id = t.new_box(TStyle {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                align_items: al(at_p.x),
                justify_content: jc(at_p.y),
                ..Default::default()
            });
            t.set_spec(id, |s| s.fill = true);
            t.add_child(id, child.id);
            id
        });
        Element::new(id)
    })
}

crate::view::element_view!(
    /// What [`cursor_area`] returns.
    CursorAreaView
);

/// An empty area that shows the mouse cursor `icon` while the pointer is over it, e.g. a drag
/// handle: `cursor_area(Cursor::ResizeH).style(|s| s.width(6.0).height(26.0))`.
pub fn cursor_area(icon: Cursor) -> CursorAreaView {
    CursorAreaView::new(move || {
        let id = with_tree(|t| {
            let id = t.new_box(TStyle::default());
            t.set_cursor(id, icon);
            id
        });
        Element::new(id)
    })
}

// --- MARK: Scroll

/// A scrollable viewport (vertical by default).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone)] struct Line { id: u32, text: String }
/// # fn main() { let _ = {
/// # let lines = signal(Vec::<Line>::new());
/// ui! {
///     scroll {
///         column { for line in lines.get(), key = line.id { text(line.text.clone()) } }
///     }
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// scroll(column((text("Line 1"), text("Line 2"), text("Line 3"))))
/// # }; }
/// ```
pub fn scroll(child: impl IntoChild) -> ScrollView {
    ScrollView {
        mods: Default::default(),
        child: crate::view::lazy_child(child),
        horizontal: false,
        both: false,
        follow_end: false,
        refresh: None,
        max_height: None,
    }
}

/// A scrollable area; see [`scroll`].
pub struct ScrollView {
    child: crate::view::LazyChild,
    horizontal: bool,
    both: bool,
    follow_end: bool,
    refresh: Option<PullToRefresh>,
    max_height: Option<f64>,
    mods: crate::view::Mods,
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

    /// The same as [`follow_end`](Self::follow_end), under the name chat views look for: the
    /// view stays at the bottom while messages arrive, until the user scrolls up.
    pub fn stick_to_bottom(self) -> Self {
        self.follow_end()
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
    /// `refreshing` true (an `action` or `resource` that is loading, or a signal you set).
    pub fn pull_to_refresh(
        mut self,
        on_refresh: impl FnMut() + 'static,
        refreshing: impl deltaui_reactive::IntoReactive<bool> + 'static,
    ) -> Self {
        let refreshing = deltaui_reactive::IntoReactive::into_reactive(refreshing).into_fn();
        self.refresh = Some((crate::util::shared0(on_refresh), Box::new(refreshing)));
        self
    }
}

impl crate::view::Widget for ScrollView {
    fn build_node(self) -> Element {
        let (horizontal, both, follow) = (self.horizontal, self.both, self.follow_end);
        let child = (self.child)();
        let flex = child.flex_factor();
        let id = with_tree(|t| {
            let base = TStyle {
                display: Display::Flex,
                flex_direction: if horizontal && !both {
                    FlexDirection::Row
                } else {
                    FlexDirection::Column
                },
                align_items: if both {
                    AlignItems::START
                } else {
                    AlignItems::STRETCH
                },
                flex_grow: if self.max_height.is_some() { 0.0 } else { 1.0 },
                // A scroll area fills the parent across, too (the page next to a sidebar).
                align_self: if self.max_height.is_some() {
                    None
                } else {
                    Some(AlignItems::STRETCH)
                },
                min_size: taffy::Size {
                    width: if horizontal { auto() } else { length(0.0) },
                    height: length(0.0),
                },
                max_size: taffy::Size {
                    width: auto(),
                    height: self
                        .max_height
                        .map(|m| length(m as f32))
                        .unwrap_or_else(auto),
                },
                ..Default::default()
            };
            let id = t.new_box(base);
            t.set_base(child.id, |_| {});
            t.add_child(id, child.id);
            // The content keeps its size; it is the viewport that gives.
            let c = child.id;
            let mut cb = t.base_of(c).clone();
            cb.flex_shrink = 0.0;
            t.set_base(c, |b| *b = cb);
            t.set_scrollable(id, horizontal || both, !horizontal || both);
            t.set_follow_end(id, follow);
            id
        });
        if let Some(f) = flex {
            with_tree(|t| t.set_spec(id, |s| s.flex = Some(f)));
        }
        if let Some((on_refresh, state)) = self.refresh {
            crate::widgets::touch::attach_pull_to_refresh(id, on_refresh, state);
        }
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget ScrollView);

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
    /// As many columns (or rows) of at least this many px as fit, sharing the space evenly (like
    /// CSS `repeat(auto-fill, minmax(min, 1fr))`). Needs a grid of definite size.
    AutoFill(f64),
}

impl Track {
    fn to_taffy(self) -> GridTemplateComponent<String> {
        match self {
            Track::Px(px) => GridTemplateComponent::Single(length(px as f32)),
            Track::Fr(f) => GridTemplateComponent::Single(fr(f as f32)),
            Track::Percent(p) => GridTemplateComponent::Single(percent((p / 100.0) as f32)),
            Track::Auto => GridTemplateComponent::Single(auto()),
            Track::AutoFill(min) => GridTemplateComponent::Repeat(taffy::GridTemplateRepetition {
                count: taffy::RepetitionCount::AutoFill,
                tracks: vec![minmax(length(min as f32), fr(1.0))],
                line_names: Vec::new(),
            }),
        }
    }
}

/// A grid. Children are placed explicitly with [`GridView::cell`]:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let name = signal(String::new());
/// ui! {
///     grid([Track::Fr(1.0), Track::Fr(2.0)], [Track::Auto; 2])
///         .cell(0, 0, text("Name"))
///         .cell(1, 0, text_input(name))
///         .span(0, 1, 2, 1, button("Save"))
/// }
/// # }; }
/// ```
pub fn grid(
    columns: impl IntoIterator<Item = Track>,
    rows: impl IntoIterator<Item = Track>,
) -> GridView {
    GridView {
        mods: Default::default(),
        columns: columns.into_iter().collect(),
        rows: rows.into_iter().collect(),
        cells: Vec::new(),
    }
}

/// A grid that fits as many columns of at least `min_width` px as the width allows, shares the
/// width between them and flows the children into it row by row. 12 items of 80 px in a 340 px
/// container give 4 per row; at 260 px, 3.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn app_icon(name: &String) -> impl View { text(name.clone()) }
/// # fn main() { let _ = {
/// # let apps = vec![String::from("Mail")];
/// auto_grid(80.0, apps.iter().map(|a| app_icon(a)).collect::<Vec<_>>())
/// # }; }
/// ```
pub fn auto_grid<C: ViewSeq>(min_width: f64, children: C) -> GridView {
    let mut built = Vec::new();
    children.build_seq(&mut built);
    GridView {
        mods: Default::default(),
        columns: vec![Track::AutoFill(min_width)],
        rows: Vec::new(),
        cells: built.into_iter().map(|e| (None, e)).collect(),
    }
}

/// A grid with `columns` equal columns and `rows` equal rows.
pub fn uniform_grid(columns: usize, rows: usize) -> GridView {
    GridView {
        mods: Default::default(),
        columns: vec![Track::Fr(1.0); columns],
        rows: vec![Track::Fr(1.0); rows],
        cells: Vec::new(),
    }
}

/// A grid; see [`grid`] and [`uniform_grid`].
pub struct GridView {
    columns: Vec<Track>,
    rows: Vec<Track>,
    cells: Vec<(Option<(u16, u16, u16, u16)>, Element)>,
    mods: crate::view::Mods,
}

impl GridView {
    /// Places `child` at column `col`, row `row`.
    pub fn cell(self, col: u16, row: u16, child: impl IntoChild) -> Self {
        self.span(col, row, 1, 1, child)
    }

    /// Places `child` spanning `width` columns and `height` rows.
    pub fn span(
        mut self,
        col: u16,
        row: u16,
        width: u16,
        height: u16,
        child: impl IntoChild,
    ) -> Self {
        let child = child.into_child().build();
        self.cells.push((Some((col, row, width, height)), child));
        self
    }

    /// Adds `child` in the next free cell, row by row.
    pub fn item(mut self, child: impl IntoChild) -> Self {
        let child = child.into_child().build();
        self.cells.push((None, child));
        self
    }
}

impl crate::view::Widget for GridView {
    fn build_node(self) -> Element {
        let cols: Vec<_> = self.columns.iter().map(|t| t.to_taffy()).collect();
        let rows: Vec<_> = self.rows.iter().map(|t| t.to_taffy()).collect();
        let id = with_tree(|t| {
            let id = t.new_box(TStyle {
                display: Display::Grid,
                grid_template_columns: cols,
                grid_template_rows: rows,
                // Empty tracks beyond the template get content size.
                ..Default::default()
            });
            for (cell, e) in self.cells {
                t.add_child(id, e.id);
                t.set_spec(e.id, |s| s.cell = cell);
            }
            id
        });
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget GridView);

// --- MARK: Overlay

crate::view::element_view!(
    /// What [`zstack`] returns.
    ZStackView
);

/// Stacks children on top of each other (later children on top).
/// Position each child with `.align_self(UnitPoint::…)`; the default is centered.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let photo: Signal<ImageSource> = todo!();
/// ui! {
///     zstack {
///         image(move || photo.get()),
///         badge("New").align_self(UnitPoint::TOP_RIGHT),
///     }
/// }
/// # }; }
/// ```
pub fn zstack<C: ViewSeq>(children: C) -> ZStackView {
    ZStackView::new(move || {
        let mut built = Vec::new();
        children.build_seq(&mut built);
        let id = with_tree(|t| {
            let id = t.new_box(TStyle {
                display: Display::Grid,
                // `minmax(0, 1fr)` takes the container's size when it has one; an `auto` track
                // would grow to the tallest child and push scroll areas out of the window.
                grid_template_columns: vec![GridTemplateComponent::Single(minmax(
                    length(0.0),
                    fr(1.0),
                ))],
                grid_template_rows: vec![GridTemplateComponent::Single(minmax(
                    length(0.0),
                    fr(1.0),
                ))],
                ..Default::default()
            });
            t.set_spec(id, |s| s.fill = true);
            for e in built {
                t.add_child(id, e.id);
                t.set_spec(e.id, |s| {
                    if s.align.is_none() {
                        s.align = Some((0.5, 0.5));
                    }
                    s.cell = Some((0, 0, 1, 1));
                });
            }
            id
        });
        Element::new(id)
    })
}

// --- MARK: Split

/// Two panes with a draggable divider.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn list_view() -> impl View { text("List") }
/// # fn detail_view() -> impl View { text("Detail") }
/// # fn main() { let _ = {
/// ui! {
///     split(list_view(), detail_view()).fraction(0.3)
/// }
/// # }; }
/// ```
pub fn split(first: impl View, second: impl View) -> SplitView {
    SplitView {
        mods: Default::default(),
        first: crate::view::lazy_child(first),
        second: crate::view::lazy_child(second),
        vertical: false,
        fraction: 0.5,
        on_resize: None,
    }
}

/// Two resizable panes; see [`split`].
pub struct SplitView {
    first: crate::view::LazyChild,
    second: crate::view::LazyChild,
    vertical: bool,
    fraction: f64,
    on_resize: Option<Rc<RefCell<dyn FnMut(f64)>>>,
    mods: crate::view::Mods,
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

    /// Calls `f` with the new fraction whenever the user moves the divider, e.g. to
    /// remember it.
    pub fn on_resize(mut self, f: impl FnMut(f64) + 'static) -> Self {
        self.on_resize = Some(Rc::new(RefCell::new(f)));
        self
    }
}

impl crate::view::Widget for SplitView {
    fn build_node(self) -> Element {
        let vertical = self.vertical;
        let frac = Rc::new(Cell::new(self.fraction.clamp(0.05, 0.95)));
        let (a, b) = ((self.first)().id, (self.second)().id);
        let (divider, root) = with_tree(|t| {
            let root = t.new_box(TStyle {
                display: Display::Flex,
                flex_direction: if vertical {
                    FlexDirection::Column
                } else {
                    FlexDirection::Row
                },
                align_items: AlignItems::STRETCH,
                ..Default::default()
            });
            t.set_spec(root, |s| s.fill = true);
            let divider = t.new_box(TStyle {
                flex_shrink: 0.0,
                ..Default::default()
            });
            t.set_cursor(
                divider,
                if vertical {
                    Cursor::ResizeV
                } else {
                    Cursor::ResizeH
                },
            );
            t.add_child(root, a);
            t.add_child(root, divider);
            t.add_child(root, b);
            for (n, f) in [(a, self.fraction), (b, 1.0 - self.fraction)] {
                t.set_base(n, |b| {
                    b.flex_basis = length(0.0);
                    b.flex_shrink = 1.0;
                    b.min_size = taffy::Size {
                        width: length(0.0),
                        height: length(0.0),
                    };
                    // Clip what doesn't fit, but keep a pane that scrolls (a list, a tree, a
                    // `scroll`) scrolling.
                    let clip = |o: taffy::Overflow| match o {
                        taffy::Overflow::Visible => taffy::Overflow::Hidden,
                        o => o,
                    };
                    b.overflow = taffy::Point {
                        x: clip(b.overflow.x),
                        y: clip(b.overflow.y),
                    };
                });
                t.set_spec(n, |s| s.flex = Some(f * 100.0));
            }
            (divider, root)
        });
        let style = move |s: crate::Style| {
            theme_with(|t| {
                let s = if vertical {
                    s.height(6.0)
                } else {
                    s.width(6.0)
                };
                s.background(t.border)
                    .when_hovered(|s| s.background(t.accent))
            })
        };
        let styled = crate::view::apply_style(Element::new(divider), Some(Rc::new(style)));
        let _ = styled;
        let frac2 = frac.clone();
        let on_resize = self.on_resize;
        // The divider follows the pointer only between press and release: hovering over it
        // doesn't move it.
        let dragging = Cell::new(false);
        with_tree(|t| {
            t.handlers_mut(divider).pointer = Some(Rc::new(move |p: &Ptr| {
                match p.phase {
                    // The primary button (or a finger); the others have menus and pastes.
                    Phase::Down if p.button == 0 => dragging.set(true),
                    Phase::Down => return false,
                    Phase::Up | Phase::Cancel => dragging.set(false),
                    _ => {}
                }
                if dragging.get() && matches!(p.phase, Phase::Move | Phase::Down) {
                    let before = frac2.get();
                    with_tree(|t| {
                        let r = t.rect_of(root);
                        let f = if vertical {
                            (p.wy - r.y0) / r.height()
                        } else {
                            (p.wx - r.x0) / r.width()
                        };
                        let f = f.clamp(0.05, 0.95);
                        frac2.set(f);
                        t.set_spec(a, |s| s.flex = Some(f * 100.0));
                        t.set_spec(b, |s| s.flex = Some((1.0 - f) * 100.0));
                    });
                    // Outside the tree borrow: the callback may touch views.
                    // A callback that moves the divider itself isn't called inside itself.
                    if let Some(f) = &on_resize
                        && frac2.get() != before
                        && let Ok(mut f) = f.try_borrow_mut()
                    {
                        f(frac2.get());
                    }
                }
                true
            }));
        });
        Element::new(root)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget SplitView);

// --- MARK: Switcher

crate::view::element_view!(
    /// What [`switcher`] returns.
    SwitcherView
);

/// Shows one of several children; the others keep their state (e.g. tabs).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone, Copy)] enum Mode { Overview, Details, Settings }
/// # fn overview() -> impl View { text("Overview") }
/// # fn details() -> impl View { text("Details") }
/// # fn settings() -> impl View { text("Settings") }
/// # fn main() { let _ = {
/// # let mode = signal(Mode::Overview);
/// ui! {
///     switcher(move || mode.get() as usize) { overview(), details(), settings() }
/// }
/// # }; }
/// ```
pub fn switcher<C: ViewSeq>(
    active: impl deltaui_reactive::IntoReactive<usize> + 'static,
    children: C,
) -> SwitcherView {
    SwitcherView::new(move || {
        let active = deltaui_reactive::IntoReactive::into_reactive(active).into_fn();
        let mut built = Vec::new();
        children.build_seq(&mut built);
        let ids: Vec<NodeId> = built.iter().map(|e| e.id).collect();
        let root = with_tree(|t| {
            let root = t.new_box(column_box());
            for id in &ids {
                t.add_child(root, *id);
                t.set_displayed(*id, false);
            }
            root
        });
        let ids2 = ids.clone();
        let apply = move |active: usize| {
            with_tree(|t| {
                for (i, id) in ids2.iter().enumerate() {
                    if t.exists(*id) {
                        t.set_displayed(*id, i == active);
                    }
                }
                if t.exists(root)
                    && let Some(a) = ids2.get(active)
                {
                    let sp = t.spec_of(*a).clone();
                    let st = t.style_of(*a);
                    let (w, h) = (st.width, st.height);
                    t.set_spec(root, |s| *s = sp);
                    let mut rs = t.style_of(root).clone();
                    rs.width = w;
                    rs.height = h;
                    t.set_style(root, rs);
                }
            });
        };
        let initial = bind(active, apply.clone());
        apply(initial);
        Element::new(root)
    })
}
