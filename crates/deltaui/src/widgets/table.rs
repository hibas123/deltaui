//! A table: column headers (click to sort, drag the edges to resize) over a virtualized
//! list of rows with selection, keyboard navigation and row context menus.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # #[derive(Clone, PartialEq)] struct File { name: String, size: u64 }
//! # fn format_size(n: u64) -> String { n.to_string() }
//! # fn main() { let _ = {
//! # let files = signal(Vec::<File>::new());
//! # let selected = signal(None::<File>);
//! # let open = |f: File| {};
//! # let delete = |f: &File| {};
//! table(move || files.get())
//!     .column(table_column("Name", |f: &File| text(f.name.clone())).sort_by_key(|f| f.name.clone()))
//!     .column(table_column("Size", |f: &File| text(format_size(f.size))).width(90.0).sort_by_key(|f| f.size))
//!     .selection(selected)
//!     .on_activate(move |f| open(f))
//!     .row_menu(move |f| menu().item("Delete", move || delete(&f)))
//! # }; }
//! ```

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::Rc;

use accesskit::Role;
use deltaui_reactive::{Effect, Memo, Signal};
use kurbo::Point;

use crate::control::dynamic;
use crate::style::Style;
use crate::theme::theme;
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::menu::{Menu, MenuAnchor, menu_layer};
use crate::widgets::rows::{MultiSelect, RowNav, action_modifier, nav_target};
use crate::widgets::{
    Align, DragPhase, Icon, InteractAction, InteractFlags, InteractState, column, container,
    cursor_area, divider, empty, icon, icon_button, interact, row, scroll, spacer, text,
    virtual_list_ctl,
};

/// Width of the gap between columns, which is also the resize handle in the header.
const HANDLE: f64 = 6.0;
const MIN_WIDTH: f64 = 40.0;
/// The horizontal padding of a cell, both sides.
const CELL_PADDING: f64 = 16.0;

/// How wide a column is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Width {
    Px(f64),
    Flex(f64),
}

type Compare<T> = Rc<dyn Fn(&T, &T) -> Ordering>;

/// A table column; see [`table_column`].
pub struct TableColumn<T> {
    title: TextSource,
    cell: Rc<dyn Fn(&T) -> AnyView>,
    width: Width,
    sort: Option<Compare<T>>,
}

/// A column titled `title` whose cells are built by `cell`. It takes the remaining width
/// (shared with other flexible columns) unless [`width`](TableColumn::width) is set.
pub fn table_column<T, V: View>(
    title: impl IntoText,
    cell: impl Fn(&T) -> V + 'static,
) -> TableColumn<T> {
    TableColumn {
        title: title.into_text(),
        cell: Rc::new(move |item| cell(item).into_any()),
        width: Width::Flex(1.0),
        sort: None,
    }
}

impl<T: 'static> TableColumn<T> {
    /// A fixed width in logical pixels at first. The user can resize every column by the handle
    /// after it in the header.
    pub fn width(mut self, px: f64) -> Self {
        self.width = Width::Px(px);
        self
    }

    /// Takes a share of the remaining width (default 1).
    pub fn flex(mut self, factor: f64) -> Self {
        self.width = Width::Flex(factor);
        self
    }

    /// Makes the column sortable: clicking the header sorts by `compare`, clicking again
    /// reverses the order.
    pub fn sort_by(mut self, compare: impl Fn(&T, &T) -> Ordering + 'static) -> Self {
        self.sort = Some(Rc::new(compare));
        self
    }

    /// Makes the column sortable by a key.
    pub fn sort_by_key<K: Ord>(self, key: impl Fn(&T) -> K + 'static) -> Self {
        self.sort_by(move |a, b| key(a).cmp(&key(b)))
    }
}

/// A table over `rows`. Rows are compared by value (`PartialEq`) to keep the selection
/// when the data changes or is sorted; with [`Store`](crate::Store) items that's their
/// identity.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone, PartialEq)] struct Person { name: String, age: u32 }
/// # fn main() { let _ = {
/// # let people = signal(Vec::<Person>::new());
/// # let selected = signal(None::<Person>);
/// ui! {
///     table(move || people.get(), selection: selected)
///         .column(table_column("Name", |p: &Person| text(p.name.clone())).sort_by_key(|p| p.name.clone()))
///         .column(table_column("Age", |p: &Person| text(p.age.to_string())).width(80.0))
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone, PartialEq)] struct Person { name: String, age: u32 }
/// # fn main() { let _ = {
/// # let people = signal(Vec::<Person>::new());
/// # let selected = signal(None::<Person>);
/// table(move || people.get())
///     .column(table_column("Name", |p: &Person| text(p.name.clone())).sort_by_key(|p| p.name.clone()))
///     .column(table_column("Age", |p: &Person| text(p.age.to_string())).width(80.0))
///     .selection(selected)
/// # }; }
/// ```
pub fn table<T: Clone + PartialEq + 'static>(rows: impl Fn() -> Vec<T> + 'static) -> TableView<T> {
    TableView {
        mods: Default::default(),
        rows: Rc::new(rows),
        columns: Vec::new(),
        selection: None,
        multi: None,
        sort: None,
        on_activate: None,
        row_menu: None,
        row_padding: 5.0,
        tap_activates: false,
        fit_rows: None,
        scroll_x: false,
        page_size: None,
        page: None,
    }
}

type Activate<T> = Rc<RefCell<dyn FnMut(T)>>;

/// A table; see [`table`].
pub struct TableView<T> {
    rows: Rc<dyn Fn() -> Vec<T>>,
    columns: Vec<TableColumn<T>>,
    selection: Option<Signal<Option<T>>>,
    multi: Option<Signal<Vec<T>>>,
    sort: Option<Signal<Option<(usize, bool)>>>,
    on_activate: Option<Activate<T>>,
    row_menu: Option<Rc<dyn Fn(T) -> Menu>>,
    row_padding: f64,
    tap_activates: bool,
    fit_rows: Option<usize>,
    scroll_x: bool,
    page_size: Option<usize>,
    page: Option<Signal<usize>>,
    mods: crate::view::Mods,
}

impl<T: Clone + PartialEq + 'static> TableView<T> {
    /// Shows `rows` rows at a time with a footer to go to the previous and next page ("1–50 of
    /// 230"). Sorting applies to all rows, then the page is cut out; selection and keyboard
    /// navigation work within the page.
    pub fn page_size(mut self, rows: usize) -> Self {
        self.page_size = Some(rows.max(1));
        self
    }

    /// The current page (counted from 0) as a signal, to read or set it (with
    /// [`page_size`](Self::page_size)). Sorting goes back to the first page.
    pub fn page(mut self, page: Signal<usize>) -> Self {
        self.page = Some(page);
        self
    }

    /// A single tap or click activates a row (like a double click otherwise), and with
    /// [`multi_selection`](Self::multi_selection) it toggles the row: for touch screens, where
    /// there is no double click and no Ctrl.
    pub fn tap_activates(mut self, tap: bool) -> Self {
        self.tap_activates = tap;
        self
    }

    /// Scrolls horizontally when the columns need more width than the table gets (fixed
    /// columns plus the content of flexible ones), e.g. on a phone. The header scrolls with the
    /// rows. Without it the columns share the available width and long cell content is cut
    /// off.
    pub fn scroll_x(mut self) -> Self {
        self.scroll_x = true;
        self
    }

    /// Sizes the table by its rows instead of filling the height it is given: for small tables
    /// that don't scroll themselves, e.g. inside a [`scroll`](crate::scroll) (a virtualized
    /// table has no natural height otherwise). Use [`max_rows`](Self::max_rows) to cap it.
    pub fn auto_height(mut self) -> Self {
        self.fit_rows.get_or_insert(usize::MAX);
        self
    }

    /// Like [`auto_height`](Self::auto_height), but stops growing at `rows` rows; more rows
    /// scroll inside the table.
    pub fn max_rows(mut self, rows: usize) -> Self {
        self.fit_rows = Some(rows);
        self
    }

    /// Vertical padding of each row's cells in logical px (default 5): more for touch.
    pub fn row_padding(mut self, px: f64) -> Self {
        self.row_padding = px;
        self
    }

    /// Adds a column.
    pub fn column(mut self, column: TableColumn<T>) -> Self {
        self.columns.push(column);
        self
    }

    /// The selected row (set by clicks and arrow keys; can be set from outside).
    pub fn selection(mut self, selected: Signal<Option<T>>) -> Self {
        self.selection = Some(selected);
        self
    }

    /// Lets the user select several rows: Ctrl+click toggles, Shift+click and Shift+arrows
    /// select ranges, Ctrl+A selects all. [`selection`](Self::selection) then follows the
    /// row last clicked or moved to.
    pub fn multi_selection(mut self, selected: Signal<Vec<T>>) -> Self {
        self.multi = Some(selected);
        self
    }

    /// The sort order as (column index, ascending); `None` keeps the order of `rows`.
    pub fn sort(mut self, sort: Signal<Option<(usize, bool)>>) -> Self {
        self.sort = Some(sort);
        self
    }

    /// Called on double click or Enter.
    pub fn on_activate(mut self, f: impl FnMut(T) + 'static) -> Self {
        self.on_activate = Some(Rc::new(RefCell::new(f)));
        self
    }

    /// A context menu for rows (right click, long press, Menu key). The row is selected
    /// first.
    pub fn row_menu(mut self, menu: impl Fn(T) -> Menu + 'static) -> Self {
        self.row_menu = Some(Rc::new(menu));
        self
    }
}

fn cell_width(widths: Signal<Vec<Width>>, column: usize) -> impl Fn(Style) -> Style + Clone {
    move |s| match widths.with(|w| w[column]) {
        Width::Px(px) => s.width(px),
        Width::Flex(_) => s,
    }
}

/// Places a cell of `column`. A flexible column takes its share from a zero basis, so its width
/// depends only on the table's width and the factors, not on the content of one row (every row
/// is a flex row of its own, and the cells of different rows must line up). A table that scrolls
/// sideways is as wide as its content, so there the share is taken from the content.
///
/// The share follows `widths`: dragging a handle changes the factors (or turns a column into a
/// fixed one), and every cell of the column, in the header and in all rows, takes it over.
fn column_cell(
    cell: Element,
    widths: Signal<Vec<Width>>,
    column: usize,
    scroll_x: bool,
) -> AnyView {
    let id = cell.id();
    Effect::new(move || {
        let width = widths.with(|w| w[column]);
        crate::tree::with_tree(|t| {
            t.set_spec(id, |s| match width {
                Width::Flex(factor) => {
                    s.flex = Some(factor);
                    s.flex_equal = !scroll_x;
                }
                Width::Px(_) => {
                    s.flex = None;
                    s.flex_equal = false;
                }
            })
        });
    });
    cell.into_any()
}

fn place_cell(
    content: AnyView,
    widths: Signal<Vec<Width>>,
    column: usize,
    pad_y: f64,
    scroll_x: bool,
) -> AnyView {
    let width = cell_width(widths, column);
    let cell = container(content)
        .style(move |s| width(s.padding_xy(8.0, pad_y)))
        .build();
    column_cell(cell, widths, column, scroll_x)
}

impl<T: Clone + PartialEq + 'static> crate::view::Widget for TableView<T> {
    fn build_node(self) -> Element {
        let mut columns = self.columns;
        // Titles move into the header (dynamic titles can't be cloned).
        let titles: Vec<TextSource> = columns
            .iter_mut()
            .map(|c| std::mem::replace(&mut c.title, TextSource::Static("".into())))
            .collect();
        let columns = Rc::new(columns);
        let scroll_x = self.scroll_x;
        let count = columns.len();
        let rows = self.rows;
        let selection = self.selection.unwrap_or_else(|| Signal::new(None));
        let multi = self.multi.map(MultiSelect::new);
        let sort = self.sort.unwrap_or_else(|| Signal::new(None));
        let widths = Signal::new(columns.iter().map(|c| c.width).collect::<Vec<_>>());
        let ordered = {
            let columns = columns.clone();
            Memo::new(move || {
                let mut items = rows();
                if let Some((column, ascending)) = sort.get()
                    && let Some(compare) = columns.get(column).and_then(|c| c.sort.as_ref())
                {
                    items.sort_by(|a, b| {
                        let order = compare(a, b);
                        if ascending { order } else { order.reverse() }
                    });
                }
                items
            })
        };
        // The rows of the current page (all of them without `page_size`).
        let page_size = self.page_size;
        let page = self.page.unwrap_or_else(|| Signal::new(0));
        let sorted = Memo::new(move || {
            let all = ordered.get();
            match page_size {
                None => all,
                Some(size) => {
                    let first = page.get().min(page_count(all.len(), size) - 1) * size;
                    all[first..(first + size).min(all.len())].to_vec()
                }
            }
        });
        if page_size.is_some() {
            // Another order starts again at the first page.
            Effect::new(move || {
                sort.get();
                page.set(0);
            });
        }

        // --- Header
        let mut header = Vec::new();
        // The header cells, to measure what a flexible column is wide when a drag starts.
        let header_cells: Rc<RefCell<Vec<taffy::NodeId>>> = Rc::default();
        for (index, (column, title)) in columns.iter().zip(titles).enumerate() {
            let sortable = column.sort.is_some();
            let content = row((
                text(title).bold().ellipsis().flex(1.0),
                icon(move || match sort.get() {
                    Some((c, true)) if c == index => Icon::ChevronUp,
                    Some((c, false)) if c == index => Icon::ChevronDown,
                    _ => Icon::None,
                }),
            ))
            .style(|s| s.gap(4.0))
            .build();
            let element = interact(
                content,
                Role::ColumnHeader,
                InteractFlags {
                    focusable: sortable,
                    activate: sortable,
                    ..Default::default()
                },
                InteractState::default(),
                move |action| {
                    if let InteractAction::Activate(_) = action {
                        sort.update(|s| {
                            *s = match *s {
                                Some((c, ascending)) if c == index => Some((c, !ascending)),
                                _ => Some((index, true)),
                            }
                        });
                    }
                },
            );
            let width = cell_width(widths, index);
            let cell = element
                .style(move |s| {
                    width(s.padding_xy(8.0, 6.0).rounded_small()).when(sortable, |s| {
                        s.when_hovered(|s| s.background(theme().control_hover))
                    })
                })
                .build();
            header_cells.borrow_mut().push(cell.id());
            header.push(column_cell(cell, widths, index, scroll_x));
            if index + 1 < count {
                header
                    .push(resize_handle(widths, index, header_cells.clone(), scroll_x).into_any());
            }
        }
        let header = row(header).style(|s| s.fill_width()).build();
        let header = interact(
            header,
            Role::Row,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
        .style(|s| s.fill_width());

        // --- Rows
        let nav = Rc::new(RowNav::default());
        let menu_item: Rc<RefCell<Option<T>>> = Rc::default();
        let menu_open = Signal::new(false);
        let menu_anchor = Rc::new(Cell::new(MenuAnchor::Point(Point::ORIGIN)));
        let menu_focus_first = Rc::new(Cell::new(false));
        if let Some(row_menu) = self.row_menu.clone() {
            let item = menu_item.clone();
            menu_layer(
                menu_open,
                menu_anchor.clone(),
                Rc::new(move || match item.borrow().clone() {
                    Some(item) => row_menu(item),
                    None => crate::widgets::menu::menu(),
                }),
                None,
                menu_focus_first.clone(),
            );
        }
        let has_menu = self.row_menu.is_some();
        let row_padding = self.row_padding;
        let tap_activates = self.tap_activates;
        let on_activate = self.on_activate;
        let nav_rows = nav.clone();
        let fit = self.fit_rows.map(|rows| (rows, 2.0 * row_padding + 22.0));
        let (list, list_ctl) = virtual_list_ctl(
            move || sorted.with(|v| v.len()),
            move |index| {
                let columns = columns.clone();
                let content = dynamic(
                    move || sorted.with(|v| v.get(index).cloned()),
                    move |item: Option<T>| match item {
                        Some(item) => {
                            let mut cells = Vec::new();
                            for (c, column) in columns.iter().enumerate() {
                                cells.push(place_cell(
                                    (column.cell)(&item),
                                    widths,
                                    c,
                                    row_padding,
                                    scroll_x,
                                ));
                                if c + 1 < columns.len() {
                                    cells.push(empty().style(|s| s.width(HANDLE)).into_any());
                                }
                            }
                            row(cells).style(|s| s.fill_width()).into_any()
                        }
                        None => empty().into_any(),
                    },
                )
                .build();
                let item_at = move || sorted.with(|v| v.get(index).cloned());
                let is_selected = move || {
                    let item = sorted.with(|v| v.get(index).cloned());
                    match (&item, multi) {
                        (Some(item), Some(multi)) => multi.contains(item),
                        _ => item.is_some() && selection.with(|s| *s == item),
                    }
                };
                // The pointer is over a cell, never over the row itself, so the `hovered` style
                // variant doesn't apply: follow the pointer in the subtree.
                let hovered = Signal::new(false);
                let nav_rows = nav_rows.clone();
                let (nav, on_activate, menu_item, menu_anchor, menu_focus_first) = (
                    nav_rows.clone(),
                    on_activate.clone(),
                    menu_item.clone(),
                    menu_anchor.clone(),
                    menu_focus_first.clone(),
                );
                let element = interact(
                    content,
                    Role::Row,
                    InteractFlags {
                        focusable: true,
                        activate: true,
                        nav_keys: true,
                        context_menu: has_menu,
                        modifiers: multi.is_some(),
                        watch: true,
                        ..Default::default()
                    },
                    InteractState {
                        selected: Some(false),
                        ..Default::default()
                    },
                    move |action| {
                        if let InteractAction::Hover(over) = action {
                            hovered.set(*over);
                            return;
                        }
                        let Some(item) = item_at() else { return };
                        match action {
                            InteractAction::Activate(count) => {
                                selection.set(Some(item.clone()));
                                if (*count != 1 || tap_activates)
                                    && let Some(f) = &on_activate
                                {
                                    (f.borrow_mut())(item);
                                }
                            }
                            InteractAction::Nav(key) => {
                                let len = sorted.with_untracked(|v| v.len());
                                if let Some(target) = nav_target(*key, index, len) {
                                    selection
                                        .set(sorted.with_untracked(|v| v.get(target).cloned()));
                                    nav.focus(target);
                                }
                            }
                            InteractAction::ActivateWith(count, modifiers) => {
                                let Some(multi) = multi else { return };
                                let items = sorted.with_untracked(|v| v.clone());
                                match count {
                                    1 if tap_activates => {
                                        multi.toggle(&item);
                                        if let Some(f) = &on_activate {
                                            (f.borrow_mut())(item.clone());
                                        }
                                    }
                                    1 => multi.click(&items, index, *modifiers),
                                    0 if action_modifier(*modifiers) => multi.toggle(&item),
                                    _ => {
                                        if !multi.selected.with_untracked(|s| s.contains(&item)) {
                                            multi.only(&item, index);
                                        }
                                        if let Some(f) = &on_activate {
                                            (f.borrow_mut())(item.clone());
                                        }
                                    }
                                }
                                selection.set(Some(item));
                            }
                            InteractAction::NavWith(key, modifiers) => {
                                let Some(multi) = multi else { return };
                                let items = sorted.with_untracked(|v| v.clone());
                                if let Some(target) = nav_target(*key, index, items.len()) {
                                    multi.moved(&items, index, target, *modifiers);
                                    selection.set(items.get(target).cloned());
                                    nav.focus(target);
                                }
                            }
                            InteractAction::SelectAll => {
                                if let Some(multi) = multi {
                                    multi.all(&sorted.with_untracked(|v| v.clone()));
                                }
                            }
                            InteractAction::ContextMenu { at, keyboard } => {
                                // Right-clicking into a multi-selection keeps it.
                                if let Some(multi) = multi
                                    && !multi.selected.with_untracked(|s| s.contains(&item))
                                {
                                    multi.only(&item, index);
                                }
                                selection.set(Some(item.clone()));
                                *menu_item.borrow_mut() = Some(item);
                                menu_anchor.set(MenuAnchor::Point(*at));
                                menu_focus_first.set(*keyboard);
                                menu_open.set(false);
                                menu_open.set(true);
                            }
                            _ => {}
                        }
                    },
                );
                element.style(move |s| {
                    let t = theme();
                    let (over, selected) = (hovered.get(), is_selected());
                    s.fill_width()
                        .rounded_small()
                        .when(over && !selected, |s| s.background(t.control_hover))
                        .when(selected, |s| {
                            s.background(t.accent.with_alpha(if over { 0.4 } else { 0.28 }))
                        })
                })
            },
            fit,
        );
        nav.set_ctl(list_ctl);

        // A table that fills its height lets the rows take what the header leaves; one sized
        // by its rows is as tall as they are.
        let fits = fit.is_some();
        let list = if fits { list } else { list.flex(1.0).build() };
        let footer = page_size.map(|size| pager(ordered, page, size));
        let table = column((header, divider(), list, footer)).style(move |s| {
            // Inside the horizontal portal the width is the content's; the portal fills it up.
            let s = if scroll_x { s } else { s.fill_width() };
            if fits { s } else { s.fill_height() }
        });
        let table = table.build();
        if self.scroll_x {
            // The table fills the viewport at least: flexible columns share what is left over.
            crate::tree::with_tree(|t| {
                t.set_base(table.id, |b| {
                    b.min_size.width = taffy::prelude::percent(1.0)
                })
            });
        }
        // Content wider than the table scrolls instead of being cut off.
        let table = if self.scroll_x {
            scroll(table).horizontal().build()
        } else {
            table
        };
        interact(
            table,
            Role::Table,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
        .style(move |s| {
            if fits {
                s.fill_width()
            } else {
                s.fill_width().fill_height()
            }
        })
        .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[T: Clone + PartialEq + 'static] TableView<T>);

fn page_count(rows: usize, size: usize) -> usize {
    rows.div_ceil(size).max(1)
}

/// The footer of a paged table: which rows are shown, and the buttons for the other pages.
fn pager<T: Clone + PartialEq + 'static>(
    ordered: Memo<Vec<T>>,
    page: Signal<usize>,
    size: usize,
) -> impl View {
    let rows = move || ordered.with(|v| v.len());
    let current = move || page.get().min(page_count(rows(), size) - 1);
    let last = move || page_count(rows(), size) - 1;
    let label = move || {
        let (total, first) = (rows(), current() * size);
        crate::i18n::ui("table_range")
            .arg("from", if total == 0 { 0 } else { first + 1 })
            .arg("to", (first + size).min(total))
            .arg("total", total)
            .get()
    };
    row((
        spacer(),
        text(label).style(|s| s.color(theme().text_muted)),
        icon_button(Icon::ChevronLeft, crate::i18n::ui("table_previous").get())
            .on_click(move || page.set(current().saturating_sub(1)))
            .style(move |s| s.when(current() == 0, |s| s.opacity(0.4))),
        icon_button(Icon::ChevronRight, crate::i18n::ui("table_next").get())
            .on_click(move || page.set((current() + 1).min(last())))
            .style(move |s| s.when(current() >= last(), |s| s.opacity(0.4))),
    ))
    .align(Align::Center)
    .style(|s| s.fill_width().gap(8.0).padding_xy(8.0, 6.0))
}

/// The gap after header cell `column`; dragging it moves the edge between the column and the
/// next one.
///
/// - A fixed column gets wider or narrower (a flexible neighbor takes the difference, so the
///   table keeps its width).
/// - A flexible column before a fixed one resizes that one from the other side.
/// - Between two flexible columns the two share what they have together in another ratio: their
///   factors change, so they still follow the width of the table.
/// - In a table that scrolls sideways the column becomes a fixed one, and the table gets wider.
///
/// The width comes from where the pointer is since the press, not from adding up movements:
/// a column at its minimum width doesn't run away from the pointer.
fn resize_handle(
    widths: Signal<Vec<Width>>,
    column: usize,
    cells: Rc<RefCell<Vec<taffy::NodeId>>>,
    scroll_x: bool,
) -> impl View {
    let dragging = Signal::new(false);
    // The pointer's x at the press, the widths when the drag started (current and next column,
    // in px) and the columns' settings then.
    let start: Rc<Cell<(f64, f64, f64, [Width; 2])>> =
        Rc::new(Cell::new((0.0, 0.0, 0.0, [Width::Px(0.0); 2])));
    let fresh = Cell::new(false);
    cursor_area(crate::tree::Cursor::ResizeH)
        .style(move |s| {
            let s = s.width(HANDLE).height(26.0).radius(2.0);
            if dragging.get() {
                s.background(theme().accent.with_alpha(0.5))
            } else {
                s.when_hovered(|s| s.background(theme().border))
            }
        })
        .on_drag(move |d| {
            // Window coordinates: the handle itself moves while its column resizes.
            let x = d.window_position.x;
            match d.phase {
                DragPhase::Start => {
                    dragging.set(true);
                    let measured = |index: usize| {
                        let id = cells.borrow().get(index).copied();
                        id.map(|id| crate::tree::with_tree(|t| t.rect_of(id).width()))
                            .unwrap_or(MIN_WIDTH)
                    };
                    let kinds = widths.with_untracked(|w| [w[column], w[column + 1]]);
                    // The press itself: the first `Move` follows at once with what the pointer
                    // moved since the press (the drag threshold).
                    start.set((x, measured(column), measured(column + 1), kinds));
                    fresh.set(true);
                    return;
                }
                DragPhase::End | DragPhase::Cancel => {
                    dragging.set(false);
                    return;
                }
                DragPhase::Move => {}
            }
            let (mut press, own, next, kinds) = start.get();
            if fresh.replace(false) {
                press = x - d.delta.x;
                start.set((press, own, next, kinds));
            }
            let dx = x - press;
            widths.update(|w| match (kinds[0], kinds[1]) {
                (Width::Px(_), _) => w[column] = Width::Px((own + dx).max(MIN_WIDTH)),
                (Width::Flex(_), Width::Px(_)) => {
                    w[column + 1] = Width::Px((next - dx).max(MIN_WIDTH))
                }
                (Width::Flex(_), Width::Flex(_)) if scroll_x => {
                    w[column] = Width::Px((own + dx).max(MIN_WIDTH))
                }
                (Width::Flex(a), Width::Flex(b)) => {
                    // The cells' padding is no part of the share (the basis is zero, the
                    // padding comes on top), so the factors go by what is left of the widths.
                    let (own, next) = (own - CELL_PADDING, next - CELL_PADDING);
                    let total = (own + next).max(1.0);
                    let least = (MIN_WIDTH - CELL_PADDING).min(total / 2.0);
                    let wide = (own + dx).clamp(least, total - least);
                    // The two keep their sum of factors and share it like their widths.
                    let share = (a + b) * wide / total;
                    w[column] = Width::Flex(share);
                    w[column + 1] = Width::Flex(a + b - share);
                }
            });
        })
}
