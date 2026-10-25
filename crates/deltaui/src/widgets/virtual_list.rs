//! A virtualized list: only the items in (and near) the viewport exist as widgets.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::widgets::virtual_scroll::{VirtualScroll, VirtualScrollAction};
use deltaui_reactive::Owner;
use masonry::core::NewWidget;

use crate::bridge::{self, LazyId, bind_widget};
use crate::view::{Element, View};

/// A list of `len()` items where only visible items are built. Items are identified by
/// index; read your data reactively inside `item` (e.g. `move || rows.get(i)`).
///
/// ```ignore
/// ui! {
///     virtual_list(move || rows.len(), move |i| text(move || rows.get(i).name.get()))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// virtual_list(move || rows.len(), move |i| text(move || rows.get(i).name.get()))
/// ```
pub fn virtual_list<V: View>(
    len: impl Fn() -> usize + 'static,
    item: impl Fn(usize) -> V + 'static,
) -> Element {
    virtual_list_fit(len, item, None)
}

/// [`virtual_list`] that, with `fit` = (most rows, guess for a row's height), is as tall as
/// its first rows instead of a constant.
pub(crate) fn virtual_list_fit<V: View>(
    len: impl Fn() -> usize + 'static,
    item: impl Fn(usize) -> V + 'static,
    fit: Option<(usize, f64)>,
) -> Element {
    let parent = Owner::current();
    let id = LazyId::new();
    let initial_len = bind_widget::<VirtualScroll, _>(&id, len, VirtualScroll::set_len);
    let mut scroll = VirtualScroll::new(0, initial_len);
    if let Some((max_rows, row_hint)) = fit {
        scroll = scroll.with_fit_rows(max_rows, row_hint);
    }
    let widget = NewWidget::new(scroll);
    let widget_id = widget.id();
    id.set(widget_id);

    let items: Rc<RefCell<HashMap<usize, Owner>>> = Rc::default();
    let cleanup_items = items.clone();
    deltaui_reactive::on_cleanup(move || {
        for (_, owner) in cleanup_items.borrow_mut().drain() {
            owner.dispose();
        }
    });

    bridge::on_action_with_tree(widget_id, move |action, tree| {
        let Some(VirtualScrollAction::Fetch(fetch)) = action.downcast_ref::<VirtualScrollAction>()
        else {
            return;
        };
        let mut items = items.borrow_mut();
        let mut added = Vec::new();
        for idx in fetch.target().clone() {
            if !fetch.old_active().contains(&idx) {
                let owner = match parent {
                    Some(p) if !p.is_disposed() => p.with(Owner::new),
                    _ => Owner::new_root(),
                };
                let element = owner.with(|| item(idx).build());
                if let Some(old) = items.insert(idx, owner) {
                    old.dispose();
                }
                added.push((idx, element));
            }
        }
        let removed: Vec<usize> = fetch
            .old_active()
            .clone()
            .filter(|idx| !fetch.target().contains(idx))
            .collect();
        for idx in &removed {
            if let Some(owner) = items.remove(idx) {
                owner.dispose();
            }
        }
        tree.edit_widget(
            widget_id,
            Box::new(move |mut w| {
                let mut scroll = w.downcast::<VirtualScroll>();
                VirtualScroll::will_handle_action(&mut scroll, fetch);
                for idx in removed {
                    VirtualScroll::remove_child(&mut scroll, idx);
                }
                for (idx, element) in added {
                    VirtualScroll::add_child(&mut scroll, idx, element.widget);
                }
            }),
        );
    });
    Element::new(widget)
}
