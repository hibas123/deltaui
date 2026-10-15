//! Text color inheritance.
//!
//! Masonry resolves `ContentColor` per widget; a button's color doesn't reach its label.
//! Here, `.style(|s| s.color(c))` on any widget colors every label and text area below it,
//! except subtrees that set their own color.

use std::any::TypeId;
use std::cell::RefCell;
use std::collections::HashMap;

use masonry::core::{PropertyStackId, Widget, WidgetId, WidgetRef};
use masonry::peniko::Color;
use masonry::properties::ContentColor;
use masonry::widgets::{Label, TextArea};

use crate::bridge::{self, WidgetTree};
use crate::style::Style;
use crate::theme;

/// Colors a subtree's text: one shared property stack (theme label stack + base color +
/// disabled color), so disabled text still looks disabled.
#[derive(Clone, Copy)]
struct ColorRoot {
    stack: PropertyStackId,
}

thread_local! {
    /// Widgets that set a text color for their subtree.
    static COLOR_ROOTS: RefCell<HashMap<WidgetId, ColorRoot>> = RefCell::new(HashMap::new());
}

fn is_text(widget: &WidgetRef<'_, dyn Widget>) -> bool {
    widget.downcast::<Label>().is_some()
        || widget.downcast::<crate::widgets::IconWidget>().is_some()
        || widget.downcast::<crate::widgets::SvgWidget>().is_some()
        || widget
            .downcast::<crate::widgets::RichTextWidget>()
            .is_some()
        || widget.downcast::<TextArea<true>>().is_some()
        || widget.downcast::<TextArea<false>>().is_some()
}

/// Collects text widgets below `widget`, skipping subtrees with their own color.
fn collect_targets(widget: WidgetRef<'_, dyn Widget>, out: &mut Vec<WidgetId>) {
    for child in widget.children() {
        if COLOR_ROOTS.with(|r| r.borrow().contains_key(&child.id())) {
            continue;
        }
        if is_text(&child) {
            out.push(child.id());
        }
        collect_targets(child, out);
    }
}

/// Points every text widget below `root` at `stack` (or back to the theme with `None`).
fn apply(tree: &mut dyn WidgetTree, root: WidgetId, stack: Option<PropertyStackId>) {
    let mut targets = Vec::new();
    if let Some(widget) = tree.widget(root) {
        collect_targets(widget, &mut targets);
    }
    for id in targets {
        assign(tree, id, stack);
    }
}

fn assign(tree: &mut dyn WidgetTree, id: WidgetId, stack: Option<PropertyStackId>) {
    tree.edit_widget(
        id,
        Box::new(move |mut w| {
            w.remove_prop::<ContentColor>();
            // An unknown stack id falls back to the theme's stack for the widget type.
            w.ctx
                .set_property_stack(stack.unwrap_or_else(PropertyStackId::next));
        }),
    );
}

/// Sets (or clears) the inherited text color of `root`'s subtree.
/// `disabled` is the color used while the text is disabled (defaults to the theme's).
pub(crate) fn set_color(root: WidgetId, color: Option<Color>, disabled: Option<Color>) {
    let existing = COLOR_ROOTS.with(|r| r.borrow_mut().remove(&root));
    match color {
        Some(color) => {
            let disabled = disabled.unwrap_or_else(|| theme::theme_with(|t| t.text_disabled));
            let style = Style::default()
                .color(color)
                .disabled(|s| s.color(disabled));
            // Shared between all subtrees with the same colors.
            let stack = theme::acquire_stack(TypeId::of::<Label>(), &style);
            COLOR_ROOTS.with(|r| r.borrow_mut().insert(root, ColorRoot { stack }));
            if existing.map(|e| e.stack) != Some(stack) {
                bridge::queue_tree_op(move |tree| apply(tree, root, Some(stack)));
            }
            if let Some(old) = existing {
                theme::release_stack(old.stack);
            }
        }
        None => {
            if let Some(old) = existing {
                theme::release_stack(old.stack);
                bridge::queue_tree_op(move |tree| apply(tree, root, None));
            }
        }
    }
}

pub(crate) fn forget(root: WidgetId) {
    if let Some(entry) = COLOR_ROOTS.with(|r| r.borrow_mut().remove(&root)) {
        theme::release_stack(entry.stack);
    }
}

/// Re-applies inherited colors to `container`'s subtree after children were inserted.
pub(crate) fn refresh(container: WidgetId) {
    if COLOR_ROOTS.with(|r| r.borrow().is_empty()) {
        return;
    }
    bridge::queue_tree_op(move |tree| {
        fn contains(widget: WidgetRef<'_, dyn Widget>, target: WidgetId) -> Option<usize> {
            if widget.id() == target {
                return Some(0);
            }
            widget
                .children()
                .into_iter()
                .find_map(|c| contains(c, target).map(|depth| depth + 1))
        }
        let roots: Vec<_> =
            COLOR_ROOTS.with(|r| r.borrow().iter().map(|(k, v)| (*k, v.stack)).collect());
        // Find the closest colored ancestor (smallest distance to the container).
        let nearest = roots
            .into_iter()
            .filter_map(|(root, stack)| {
                let depth = contains(tree.widget(root)?, container)?;
                Some((depth, stack))
            })
            .min_by_key(|(depth, _)| *depth);
        if let Some((_, stack)) = nearest
            && let Some(widget) = tree.widget(container)
        {
            let mut targets = Vec::new();
            if is_text(&widget) {
                targets.push(container);
            }
            collect_targets(widget, &mut targets);
            for id in targets {
                assign(tree, id, Some(stack));
            }
        }
    });
}
