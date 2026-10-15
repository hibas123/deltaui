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
