//! Shared machinery of the table and the tree: rows in a virtual list, keyboard focus that
//! follows the selection, and scrolling the focused row into view.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use taffy::NodeId;

use crate::widgets::{NavKey, VirtualCtl};

/// How many rows Page Up/Down move.
const PAGE: usize = 10;

/// Focus and scrolling of the rows of a virtual list, by index.
#[derive(Default)]
pub(crate) struct RowNav {
    ctl: RefCell<Option<VirtualCtl>>,
    /// A row to focus once it's built (after scrolling to it).
    pending: Cell<Option<usize>>,
}

impl RowNav {
    pub(crate) fn set_ctl(self: &Rc<Self>, ctl: VirtualCtl) {
        let nav = self.clone();
        ctl.on_built(move |index, node: NodeId| {
            if nav.pending.get() == Some(index) {
                nav.pending.set(None);
                crate::input::focus(node);
            }
        });
        *self.ctl.borrow_mut() = Some(ctl);
    }

    /// Focuses row `index`, scrolling it into view.
    pub(crate) fn focus(&self, index: usize) {
        let Some(ctl) = self.ctl.borrow().clone() else {
            return;
        };
        match ctl.node_of(index) {
            Some(node) => {
                crate::input::focus(node);
                ctl.scroll_into_view(index);
            }
            None => {
                // Not built: jump there; it gets focus once it exists.
                self.pending.set(Some(index));
                ctl.scroll_to(index);
            }
        }
    }

    /// Scrolls row `index` into view without focusing it.
    pub(crate) fn reveal(&self, index: usize) {
        if let Some(ctl) = self.ctl.borrow().as_ref() {
            ctl.scroll_into_view(index);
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
pub(crate) fn action_modifier(modifiers: ui_events::keyboard::Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.meta()
    } else {
        modifiers.ctrl()
    }
}

/// Multi-selection over rows shown in some order: click, Ctrl+click (toggle), Shift+click
/// (range from the anchor), Shift+arrows, Ctrl+A.
pub(crate) struct MultiSelect<T: 'static> {
    pub(crate) selected: deltaui_reactive::Signal<Vec<T>>,
    /// Where Shift ranges start (row index).
    anchor: deltaui_reactive::StoredValue<Option<usize>>,
}

impl<T: 'static> Clone for MultiSelect<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for MultiSelect<T> {}

impl<T: Clone + PartialEq + 'static> MultiSelect<T> {
    pub(crate) fn new(selected: deltaui_reactive::Signal<Vec<T>>) -> Self {
        Self {
            selected,
            anchor: deltaui_reactive::StoredValue::new(None),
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
    pub(crate) fn click(
        &self,
        items: &[T],
        index: usize,
        modifiers: ui_events::keyboard::Modifiers,
    ) {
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
        modifiers: ui_events::keyboard::Modifiers,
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

// --- MARK: Reorderable list

/// The drag payload of a reorderable list: the dragged row's index.
#[derive(Clone, Copy, Debug)]
struct DraggedRow(usize);

/// Moves the item at `from` so that it ends up at index `to` (and the ones in between shift by
/// one). This is what dropping an item on another one in a sortable list should do: dragging up
/// puts the item in front of the target, dragging down puts it behind it, so the last place can
/// be reached. (Removing the item and inserting it at the target's position *after* the removal,
/// which looks the same, puts a downward drop one place too early.) Out-of-range or equal indices
/// do nothing.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # type Id = u32;
/// # fn main() { let _ = {
/// # let tasks = signal(Vec::<Id>::new());
/// # let this: Id = 1;
/// # let row = text("Task");
/// row.drop_target(move |dragged: Id| tasks.update(|list| {
///     let at = |id| list.iter().position(|t| *t == id);
///     if let (Some(from), Some(to)) = (at(dragged), at(this)) {
///         move_item(list, from, to);
///     }
/// }))
/// # }; }
/// ```
pub fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) {
    if from < items.len() && to < items.len() && from != to {
        let item = items.remove(from);
        items.insert(to, item);
    }
}

/// A list the user can reorder by dragging rows (or Alt+↑/↓ on the focused row);
/// `items` is changed in place.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone)] struct Task { id: u32, title: String }
/// # fn main() { let _ = {
/// # let tasks = signal(Vec::<Task>::new());
/// ui! {
///     reorderable_list(tasks, |t: &Task| t.id, |t: Task| text(t.title))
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
/// # #[derive(Clone)] struct Task { id: u32, title: String }
/// # fn main() { let _ = {
/// # let tasks = signal(Vec::<Task>::new());
/// reorderable_list(tasks, |t: &Task| t.id, |t: Task| text(t.title))
/// # }; }
/// ```
pub fn reorderable_list<T, K, V>(
    items: deltaui_reactive::Signal<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
    row_view: impl Fn(T) -> V + 'static,
) -> ReorderableListView
where
    T: Clone + 'static,
    K: Clone + Eq + std::hash::Hash + 'static,
    V: crate::view::View,
{
    let list = reorderable_list_element(items, key, row_view);
    ReorderableListView::new(move || list)
}

crate::view::element_view!(
    /// A list the user reorders; see [`reorderable_list`].
    ReorderableListView
);

fn reorderable_list_element<T, K, V>(
    items: deltaui_reactive::Signal<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
    row_view: impl Fn(T) -> V + 'static,
) -> crate::view::Element
where
    T: Clone + 'static,
    K: Clone + Eq + std::hash::Hash + 'static,
    V: crate::view::View,
{
    use accesskit::Role;

    use crate::theme::theme;
    use crate::view::{View, ViewExt};
    use crate::widgets::{Icon, InteractAction, InteractFlags, InteractState, icon, interact, row};

    let key = Rc::new(key);
    let position_key = key.clone();
    let position =
        move |k: &K| items.with_untracked(|v| v.iter().position(|i| position_key(i) == *k));
    let move_item = move |from: usize, to: usize| items.update(|v| move_item(v, from, to));
    let row_key = key.clone();
    let row_view = Rc::new(row_view);
    crate::control::for_each(
        move || items.get(),
        move |item: &T| key(item),
        move |item: T| {
            let k = row_key(&item);
            let over = deltaui_reactive::Signal::new(false);
            let preview_item = item.clone();
            let preview_view = row_view.clone();
            let content = row((
                icon(Icon::Grip).style(|s| s.color(theme().text_muted)),
                row_view(item).flex(1.0),
            ))
            .style(|s| s.gap(8.0).fill_width())
            .build();
            let (action_key, drag_key, drop_key) = (k.clone(), k.clone(), k);
            let action_position = position.clone();
            // The pointer may be over a child of the row, not the row itself, so the `hovered`
            // style variant wouldn't apply: follow the pointer in the subtree.
            let hovered = deltaui_reactive::Signal::new(false);
            let element = interact(
                content,
                Role::ListItem,
                InteractFlags {
                    focusable: true,
                    nav_keys: true,
                    modifiers: true,
                    watch: true,
                    ..Default::default()
                },
                InteractState::default(),
                move |action| {
                    if let InteractAction::Hover(over) = action {
                        hovered.set(*over);
                        return;
                    }
                    if let InteractAction::NavWith(nav, modifiers) = action
                        && modifiers.alt()
                        && let Some(from) = action_position(&action_key)
                    {
                        match nav {
                            NavKey::Up if from > 0 => move_item(from, from - 1),
                            NavKey::Down => move_item(from, from + 1),
                            _ => {}
                        }
                    }
                },
            );
            let (drag_position, drop_position) = (position.clone(), position.clone());
            element
                .style(move |s| {
                    let t = theme();
                    let s = s
                        .fill_width()
                        .padding_xy(8.0, 6.0)
                        .rounded()
                        .when(hovered.get(), |s| s.background(t.control_hover))
                        .border(crate::theme::border_width(), peniko::Color::TRANSPARENT)
                        .when_focused(|s| s.border_color(t.focus));
                    // Where the dragged row will land.
                    if over.get() {
                        s.border(2.0, t.accent)
                    } else {
                        s
                    }
                })
                .draggable(move || DraggedRow(drag_position(&drag_key).unwrap_or(0)))
                .drag_preview(move || {
                    // A lifted copy of the row follows the pointer.
                    row((
                        icon(Icon::Grip).style(|s| s.color(theme().text_muted)),
                        preview_view(preview_item.clone()),
                    ))
                    .style(|s| {
                        let t = theme();
                        s.gap(8.0)
                            .padding_xy(12.0, 8.0)
                            .rounded()
                            .background(t.surface)
                            .border(crate::theme::border_width(), t.accent)
                            .shadow_of(crate::theme::shadow_medium())
                    })
                })
                .drop_target(move |dragged: DraggedRow| {
                    if let Some(to) = drop_position(&drop_key) {
                        move_item(dragged.0, to);
                    }
                })
                .drag_over(over)
        },
    )
    .style(|s| s.gap(2.0))
    .build()
}
