//! A table: column headers (click to sort, drag the edges to resize) over a virtualized
//! list of rows with selection, keyboard navigation and row context menus.
//!
//! ```ignore
//! table(move || files.get())
//!     .column(table_column("Name", |f: &File| text(f.name.clone())).sort_by_key(|f| f.name.clone()))
//!     .column(table_column("Size", |f: &File| text(format_size(f.size))).width(90.0).sort_by_key(|f| f.size))
//!     .selection(selected)
//!     .on_activate(move |f| open(f))
//!     .row_menu(move |f| menu().item("Delete", move || delete(&f)))
//! ```

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::Rc;

use deltaui_reactive::{Memo, Signal};
use masonry::accesskit::Role;
use masonry::core::NewWidget;
use masonry::kurbo::Point;
use masonry::widgets::Portal;

use crate::bridge::{self, LazyId, bind_widget};
use crate::control::dynamic;
use crate::cursor_area;
use crate::style::Style;
use crate::theme::theme;
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::menu::{Menu, MenuAnchor, menu_layer};
use crate::widgets::rows::{MultiSelect, RowNav, action_modifier, nav_target};
use crate::widgets::virtual_list::virtual_list_fit;
use crate::widgets::{
    DragPhase, Icon, InteractAction, InteractFlags, InteractState, InteractWidget, column,
    container, divider, empty, icon_dynamic, row, text,
};

/// Width of the gap between columns, which is also the resize handle in the header.
const HANDLE: f64 = 6.0;
const MIN_WIDTH: f64 = 40.0;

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
    /// A fixed width in logical pixels. The user can resize it.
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
/// ```ignore
/// ui! {
///     table(move || people.get(), selection: selected)
///         .column(table_column("Name", |p: &Person| text(p.name.clone())).sort_by_key(|p| p.name.clone()))
///         .column(table_column("Age", |p: &Person| text(p.age.to_string())).width(80.0))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// table(move || people.get())
///     .column(table_column("Name", |p: &Person| text(p.name.clone())).sort_by_key(|p| p.name.clone()))
///     .column(table_column("Age", |p: &Person| text(p.age.to_string())).width(80.0))
///     .selection(selected)
/// ```
pub fn table<T: Clone + PartialEq + 'static>(rows: impl Fn() -> Vec<T> + 'static) -> TableView<T> {
    TableView {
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
}

impl<T: Clone + PartialEq + 'static> TableView<T> {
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

fn place_cell(content: AnyView, widths: Signal<Vec<Width>>, column: usize, pad_y: f64) -> AnyView {
    let width = cell_width(widths, column);
    let cell = container(content).style(move |s| width(s.padding_xy(8.0, pad_y)));
    match widths.with_untracked(|w| w[column]) {
        Width::Flex(factor) => cell.flex(factor).into_any(),
        Width::Px(_) => cell.into_any(),
    }
}

impl<T: Clone + PartialEq + 'static> View for TableView<T> {
    fn build(self) -> Element {
        let mut columns = self.columns;
        // Titles move into the header (dynamic titles can't be cloned).
        let titles: Vec<TextSource> = columns
            .iter_mut()
            .map(|c| std::mem::replace(&mut c.title, TextSource::Static("".into())))
            .collect();
        let columns = Rc::new(columns);
        let count = columns.len();
        let rows = self.rows;
        let selection = self.selection.unwrap_or_else(|| Signal::new(None));
        let multi = self.multi.map(MultiSelect::new);
        let sort = self.sort.unwrap_or_else(|| Signal::new(None));
        let widths = Signal::new(columns.iter().map(|c| c.width).collect::<Vec<_>>());
        let sorted = {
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

        // --- Header
        let mut header = Vec::new();
        for (index, (column, title)) in columns.iter().zip(titles).enumerate() {
            let sortable = column.sort.is_some();
            let content = row((
                text(title).bold().ellipsis().flex(1.0),
                icon_dynamic(move || match sort.get() {
                    Some((c, true)) if c == index => Icon::ChevronUp,
                    Some((c, false)) if c == index => Icon::ChevronDown,
                    _ => Icon::None,
                }),
            ))
            .style(|s| s.gap(4.0))
            .build();
            let widget = NewWidget::new(InteractWidget::new(
                content.widget,
                Role::ColumnHeader,
                InteractFlags {
                    focusable: sortable,
                    activate: sortable,
                    ..InteractFlags::default()
                },
                InteractState::default(),
            ));
            bridge::on_typed_action::<InteractAction>(widget.id(), move |action| {
                if let InteractAction::Activate(_) = action {
                    sort.update(|s| {
                        *s = match *s {
                            Some((c, ascending)) if c == index => Some((c, !ascending)),
                            _ => Some((index, true)),
                        }
                    });
                }
            });
            let width = cell_width(widths, index);
            let cell = Element::new(widget).style(move |s| {
                width(s.padding_xy(8.0, 6.0).rounded_small()).when(sortable, |s| {
                    s.hovered(|s| s.background(theme().control_hover))
                })
            });
            header.push(match column.width {
                Width::Flex(factor) => cell.flex(factor).into_any(),
                Width::Px(_) => cell.into_any(),
            });
            if index + 1 < count {
                header.push(resize_handle(widths, index).into_any());
            }
        }
        let header = row(header).style(|s| s.fill_width()).build();
        let header = Element::new(NewWidget::new(InteractWidget::new(
            header.widget,
            Role::Row,
            InteractFlags::default(),
            InteractState::default(),
        )))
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
        let list = virtual_list_fit(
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
                let id = LazyId::new();
                let initial = bind_widget::<InteractWidget, _>(
                    &id,
                    move || InteractState {
                        selected: Some(is_selected()),
                        ..InteractState::default()
                    },
                    InteractWidget::set_state,
                );
                let widget = NewWidget::new(InteractWidget::new(
                    content.widget,
                    Role::Row,
                    InteractFlags {
                        focusable: true,
                        activate: true,
                        nav_keys: true,
                        context_menu: has_menu,
                        modifiers: multi.is_some(),
                        watch: true,
                        ..InteractFlags::default()
                    },
                    initial,
                ));
                let row_id = widget.id();
                // The pointer is over a cell, never over the row itself, so the `hovered` style
                // variant doesn't apply: follow the pointer in the subtree.
                let hovered = Signal::new(false);
                id.set(row_id);
                nav_rows.register(index, row_id);

                let (nav, on_activate, menu_item, menu_anchor, menu_focus_first) = (
                    nav_rows.clone(),
                    on_activate.clone(),
                    menu_item.clone(),
                    menu_anchor.clone(),
                    menu_focus_first.clone(),
                );
                bridge::on_typed_action::<InteractAction>(row_id, move |action| {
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
                                selection.set(sorted.with_untracked(|v| v.get(target).cloned()));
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
                });
                Element::new(widget).style(move |s| {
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
        nav.set_scroll(list.id());

        // A table that fills its height lets the rows take what the header leaves; one sized
        // by its rows is as tall as they are.
        let fits = fit.is_some();
        let mut list = list;
        if !fits {
            list.flex = Some(1.0);
        }
        let scroll_x = self.scroll_x;
        let table = column((header, divider(), list)).style(move |s| {
            // Inside the horizontal portal the width is the content's; the portal fills it up.
            let s = if scroll_x { s } else { s.fill_width() };
            if fits { s } else { s.fill_height() }
        });
        // The wrapper has to stretch itself: the column inside only fills what the wrapper
        // gives it, which would be the width of the widest cell in a scroll area.
        let table = table.build().widget;
        // Content wider than the table scrolls instead of being cut off; the portal gives
        // the table at least its own width.
        let table = if self.scroll_x {
            NewWidget::new(
                Portal::new(table)
                    .constrain_horizontal(false)
                    .constrain_vertical(true)
                    .content_must_fill(true),
            )
            .erased()
        } else {
            table
        };
        Element::new(NewWidget::new(InteractWidget::new(
            table,
            Role::Table,
            InteractFlags::default(),
            InteractState::default(),
        )))
        .style(move |s| {
            if fits {
                s.fill_width()
            } else {
                s.fill_width().fill_height()
            }
        })
        .build()
    }
}

/// The gap after header cell `column`; dragging it resizes the neighboring fixed column.
fn resize_handle(widths: Signal<Vec<Width>>, column: usize) -> impl View {
    let dragging = Signal::new(false);
    let last_x = Cell::new(0.0);
    cursor_area(masonry::core::CursorIcon::ColResize)
        .style(move |s| {
            let s = s.width(HANDLE).height(26.0).radius(2.0);
            if dragging.get() {
                s.background(theme().accent.with_alpha(0.5))
            } else {
                s.hovered(|s| s.background(theme().border))
            }
        })
        .on_drag(move |d| {
            // Window coordinates: the handle itself moves while its column resizes.
            let x = d.window_position.x;
            let dx = match d.phase {
                DragPhase::Start => {
                    dragging.set(true);
                    last_x.set(x);
                    return;
                }
                DragPhase::End | DragPhase::Cancel => {
                    dragging.set(false);
                    return;
                }
                DragPhase::Move => x - last_x.replace(x),
            };
            if dx == 0.0 {
                return;
            }
            widths.update(|w| match (w[column], w.get(column + 1).copied()) {
                (Width::Px(px), _) => w[column] = Width::Px((px + dx).max(MIN_WIDTH)),
                (Width::Flex(_), Some(Width::Px(next))) => {
                    w[column + 1] = Width::Px((next - dx).max(MIN_WIDTH))
                }
                _ => {}
            });
        })
}
