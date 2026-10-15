//! Shared machinery of the table and the tree: rows in a virtual list, keyboard focus that
//! follows the selection, and scrolling the focused row into view.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use crate::widgets::virtual_scroll::VirtualScroll;
use masonry::core::WidgetId;
use nativegui_reactive::on_cleanup;

use crate::bridge;
use crate::widgets::NavKey;

/// How many rows Page Up/Down move.
const PAGE: usize = 10;

/// The built rows of a virtual list, by index.
#[derive(Default)]
pub(crate) struct RowNav {
    rows: RefCell<HashMap<usize, WidgetId>>,
    /// A row to focus once it's built (after scrolling to it).
    pending: Cell<Option<usize>>,
    scroll: Cell<Option<WidgetId>>,
}

impl RowNav {
    pub(crate) fn set_scroll(&self, id: WidgetId) {
        self.scroll.set(Some(id));
    }

    /// Records the widget of row `index` (while the current owner lives).
    pub(crate) fn register(self: &Rc<Self>, index: usize, id: WidgetId) {
        self.rows.borrow_mut().insert(index, id);
        if self.pending.get() == Some(index) {
            self.pending.set(None);
            bridge::queue_focus(id);
        }
        let nav = self.clone();
        on_cleanup(move || {
            let mut rows = nav.rows.borrow_mut();
            if rows.get(&index) == Some(&id) {
                rows.remove(&index);
            }
        });
    }

    /// Focuses row `index`, scrolling it into view.
    pub(crate) fn focus(&self, index: usize) {
        let Some(scroll) = self.scroll.get() else {
            return;
        };
        let row = self.rows.borrow().get(&index).copied();
        match row {
            Some(row) => {
                bridge::queue_focus(row);
                bridge::queue_edit::<VirtualScroll>(scroll, move |mut list| {
                    VirtualScroll::scroll_into_view(&mut list, index);
                });
            }
            None => {
                // Not built: jump there; it gets focus once it exists.
                self.pending.set(Some(index));
                bridge::queue_edit::<VirtualScroll>(scroll, move |mut list| {
                    VirtualScroll::scroll_to(&mut list, index);
                });
            }
        }
    }
}

impl RowNav {
    /// Scrolls row `index` into view without focusing it.
    pub(crate) fn reveal(&self, index: usize) {
        if let Some(scroll) = self.scroll.get() {
            bridge::queue_edit::<VirtualScroll>(scroll, move |mut list| {
                VirtualScroll::scroll_into_view(&mut list, index);
            });
        }
    }
}

/// The row a navigation key moves to from `from` in a list of `len` rows (`None` for keys
/// the caller handles itself, like left and right).
pub(crate) fn nav_target(key: NavKey, from: usize, len: usize) -> Option<usize> {
    let last = len.checked_sub(1)?;
    Some(match key {
        NavKey::Up => from.saturating_sub(1),
        NavKey::Down => (from + 1).min(last),
        NavKey::Home => 0,
        NavKey::End => last,
        NavKey::PageUp => from.saturating_sub(PAGE),
        NavKey::PageDown => (from + PAGE).min(last),
        NavKey::Left | NavKey::Right => return None,
    })
}

/// Ctrl on Windows/Linux/web, Cmd on macOS.
pub(crate) fn action_modifier(modifiers: masonry::core::Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.meta()
    } else {
        modifiers.ctrl()
    }
}

/// Multi-selection over rows shown in some order: click, Ctrl+click (toggle), Shift+click
/// (range from the anchor), Shift+arrows, Ctrl+A.
pub(crate) struct MultiSelect<T: 'static> {
    pub(crate) selected: nativegui_reactive::Signal<Vec<T>>,
    /// Where Shift ranges start (row index).
    anchor: nativegui_reactive::StoredValue<Option<usize>>,
}

impl<T: 'static> Clone for MultiSelect<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for MultiSelect<T> {}

impl<T: Clone + PartialEq + 'static> MultiSelect<T> {
    pub(crate) fn new(selected: nativegui_reactive::Signal<Vec<T>>) -> Self {
        Self {
            selected,
            anchor: nativegui_reactive::StoredValue::new(None),
        }
    }

    /// Whether `item` is selected (reactive).
    pub(crate) fn contains(&self, item: &T) -> bool {
        self.selected.with(|s| s.contains(item))
    }

    fn range(&self, items: &[T], a: usize, b: usize, add: bool) {
        let (from, to) = (a.min(b), a.max(b).min(items.len().saturating_sub(1)));
        let range = items.get(from..=to).unwrap_or_default();
        self.selected.update(|s| {
            if !add {
                s.clear();
            }
            for item in range {
                if !s.contains(item) {
                    s.push(item.clone());
                }
            }
        });
    }

    /// A click on row `index` with `modifiers`.
    pub(crate) fn click(&self, items: &[T], index: usize, modifiers: masonry::core::Modifiers) {
        let Some(item) = items.get(index) else { return };
        let add = action_modifier(modifiers);
        match self.anchor.get_value() {
            Some(anchor) if modifiers.shift() => self.range(items, anchor, index, add),
            _ if add => {
                self.toggle(item);
                self.anchor.update_value(|a| *a = Some(index));
            }
            _ => self.only(item, index),
        }
    }

    /// Selects only `item` (row `index`).
    pub(crate) fn only(&self, item: &T, index: usize) {
        self.selected.set(vec![item.clone()]);
        self.anchor.update_value(|a| *a = Some(index));
    }

    /// Keyboard navigation from `from` to `to`: Shift extends, Ctrl only moves the focus.
    pub(crate) fn moved(
        &self,
        items: &[T],
        from: usize,
        to: usize,
        modifiers: masonry::core::Modifiers,
    ) {
        if modifiers.shift() {
            let anchor = self.anchor.get_value().unwrap_or(from);
            self.anchor.update_value(|a| *a = Some(anchor));
            self.range(items, anchor, to, false);
        } else if !action_modifier(modifiers)
            && let Some(item) = items.get(to)
        {
            self.only(item, to);
        }
    }

    /// Adds or removes `item`.
    pub(crate) fn toggle(&self, item: &T) {
        self.selected
            .update(|s| match s.iter().position(|x| x == item) {
                Some(i) => {
                    s.remove(i);
                }
                None => s.push(item.clone()),
            });
    }

    /// Selects every row.
    pub(crate) fn all(&self, items: &[T]) {
        self.selected.set(items.to_vec());
    }
}
