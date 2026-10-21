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
/// hover color + disabled color), so disabled text still looks disabled.
#[derive(Clone, Copy)]
struct ColorRoot {
    stack: PropertyStackId,
    /// The stack has a color for while the pointer is over the root.
    hover: bool,
    /// The pointer is over the root (or something in it) right now.
    hovered: bool,
    /// Set by a style on the widget, as opposed to the theme's default for it.
    explicit: bool,
}

/// The class the labels below a hovered root carry; the stack's hover layer matches it.
const HOVERED: &str = crate::widgets::HOVERED_WITHIN;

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
    let hovered = COLOR_ROOTS.with(|r| r.borrow().get(&root).is_some_and(|e| e.hovered));
    for id in targets {
        assign(tree, id, stack, hovered);
    }
}

fn assign(tree: &mut dyn WidgetTree, id: WidgetId, stack: Option<PropertyStackId>, hovered: bool) {
    tree.edit_widget(
        id,
        Box::new(move |mut w| {
            w.remove_prop::<ContentColor>();
            // An unknown stack id falls back to the theme's stack for the widget type.
            w.ctx
                .set_property_stack(stack.unwrap_or_else(PropertyStackId::next));
            if hovered {
                w.ctx.add_class(HOVERED);
            } else {
                w.ctx.remove_class(HOVERED);
            }
        }),
    );
}

thread_local! {
    /// Colors waiting for their root to be in a widget tree (the content of a layer is added to
    /// the tree after it was built).
    static PENDING: RefCell<Vec<(WidgetId, Option<PropertyStackId>)>> = const { RefCell::new(Vec::new()) };
}

/// Applies `stack` to the text below `root` once `root` is in a tree.
fn queue_apply(root: WidgetId, stack: Option<PropertyStackId>) {
    bridge::queue_tree_op(move |tree| {
        if tree.has_widget(root) {
            apply(tree, root, stack);
        } else {
            PENDING.with(|p| p.borrow_mut().push((root, stack)));
        }
    });
}

/// Applies the colors whose roots were not in a tree yet and are now; drops the ones whose
/// root is gone.
pub(crate) fn retry_pending(tree: &mut dyn WidgetTree) {
    if PENDING.with(|p| p.borrow().is_empty()) {
        return;
    }
    let pending = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    for (root, stack) in pending {
        if tree.has_widget(root) {
            apply(tree, root, stack);
        } else if COLOR_ROOTS.with(|r| r.borrow().contains_key(&root)) {
            PENDING.with(|p| p.borrow_mut().push((root, stack)));
        }
    }
}

/// Called by Masonry when `root` starts or stops having the pointer over it or its children:
/// the labels below it get (or lose) the class that switches them to the hover color.
fn on_hover_within(root: WidgetId, hovered: bool) {
    let watched = COLOR_ROOTS.with(|r| {
        let mut roots = r.borrow_mut();
        match roots.get_mut(&root) {
            Some(entry) if entry.hover => {
                entry.hovered = hovered;
                true
            }
            _ => false,
        }
    });
    if !watched {
        return;
    }
    // This runs inside Masonry's update pass: wake the event loop so the queued edit is
    // applied and painted without waiting for the next input event.
    deltaui_reactive::UiDispatcher::current().dispatch(|| {});
    bridge::queue_tree_op(move |tree| {
        let mut targets = Vec::new();
        if let Some(widget) = tree.widget(root) {
            collect_targets(widget, &mut targets);
        }
        for id in targets {
            tree.edit_widget(
                id,
                Box::new(move |mut w| {
                    if hovered {
                        w.ctx.add_class(HOVERED);
                    } else {
                        w.ctx.remove_class(HOVERED);
                    }
                }),
            );
        }
    });
}

thread_local! {
    static HOOK_INSTALLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn install_hover_hook() {
    if !HOOK_INSTALLED.replace(true) {
        masonry::core::set_hover_within_hook(Some(on_hover_within));
    }
}

/// Sets (or clears) the inherited text color of `root`'s subtree.
/// `disabled` is the color used while the text is disabled (defaults to the theme's), `hover`
/// the one while the pointer is over `root` (or anything in it).
pub(crate) fn set_color(
    root: WidgetId,
    color: Option<Color>,
    disabled: Option<Color>,
    hover: Option<Color>,
) {
    set_color_from(root, color, disabled, hover, false)
}

/// The theme's text color for a widget, and its color while hovered.
type ThemeColors = (Option<Color>, Option<Color>);

thread_local! {
    /// The theme's colors last given for a widget, to apply them again when its style changes
    /// whether they hold.
    static THEME_COLORS: RefCell<HashMap<WidgetId, ThemeColors>> = RefCell::new(HashMap::new());
    /// Widgets whose own style sets a hover background: the theme's hover text color was made
    /// for the theme's hover background, so it doesn't apply to these.
    static OWN_HOVER_BACKGROUND: RefCell<std::collections::HashSet<WidgetId>> =
        RefCell::new(std::collections::HashSet::new());
}

/// The theme's text colors for a widget (buttons): applied unless the widget's own style has
/// set a color, which wins. The hover color is left out when the widget's style has its own hover
/// background.
pub(crate) fn set_theme_color(root: WidgetId, color: Option<Color>, hover: Option<Color>) {
    THEME_COLORS.with(|c| c.borrow_mut().insert(root, (color, hover)));
    let explicit = COLOR_ROOTS.with(|r| r.borrow().get(&root).is_some_and(|e| e.explicit));
    if !explicit {
        let own = OWN_HOVER_BACKGROUND.with(|s| s.borrow().contains(&root));
        set_color_from(root, color, None, if own { None } else { hover }, true);
    }
}

/// Tells whether the style of `root` sets its own hover background (see
/// [`set_theme_color`]).
pub(crate) fn set_own_hover_background(root: WidgetId, own: bool) {
    let changed = OWN_HOVER_BACKGROUND.with(|s| {
        let mut set = s.borrow_mut();
        if own {
            set.insert(root)
        } else {
            set.remove(&root)
        }
    });
    if changed && let Some((color, hover)) = THEME_COLORS.with(|c| c.borrow().get(&root).copied()) {
        set_theme_color(root, color, hover);
    }
}

fn set_color_from(
    root: WidgetId,
    color: Option<Color>,
    disabled: Option<Color>,
    hover: Option<Color>,
    theme_default: bool,
) {
    let existing = COLOR_ROOTS.with(|r| r.borrow_mut().remove(&root));
    match color {
        Some(color) => {
            let disabled = disabled.unwrap_or_else(|| theme::theme_with(|t| t.text_disabled));
            let style = Style::default()
                .color(color)
                .when(hover.is_some(), |s| {
                    s.hovered(|s| s.color(hover.unwrap_or(color)))
                })
                .disabled(|s| s.color(disabled));
            // Shared between all subtrees with the same colors.
            let stack = theme::acquire_stack(TypeId::of::<Label>(), &style);
            if hover.is_some() {
                install_hover_hook();
            }
            let hovered = existing.is_some_and(|e| e.hovered);
            COLOR_ROOTS.with(|r| {
                r.borrow_mut().insert(
                    root,
                    ColorRoot {
                        stack,
                        hover: hover.is_some(),
                        hovered,
                        explicit: !theme_default,
                    },
                )
            });
            if existing.map(|e| e.stack) != Some(stack) {
                queue_apply(root, Some(stack));
            }
            if let Some(old) = existing {
                theme::release_stack(old.stack);
            }
        }
        None => {
            if let Some(old) = existing {
                theme::release_stack(old.stack);
                queue_apply(root, None);
            }
        }
    }
}

pub(crate) fn forget(root: WidgetId) {
    THEME_COLORS.with(|c| c.borrow_mut().remove(&root));
    OWN_HOVER_BACKGROUND.with(|s| s.borrow_mut().remove(&root));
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
        let roots: Vec<_> = COLOR_ROOTS.with(|r| {
            r.borrow()
                .iter()
                .map(|(k, v)| (*k, v.stack, v.hovered))
                .collect()
        });
        // Find the closest colored ancestor (smallest distance to the container).
        let nearest = roots
            .into_iter()
            .filter_map(|(root, stack, hovered)| {
                let depth = contains(tree.widget(root)?, container)?;
                Some((depth, stack, hovered))
            })
            .min_by_key(|(depth, _, _)| *depth);
        if let Some((_, stack, hovered)) = nearest
            && let Some(widget) = tree.widget(container)
        {
            let mut targets = Vec::new();
            if is_text(&widget) {
                targets.push(container);
            }
            collect_targets(widget, &mut targets);
            for id in targets {
                assign(tree, id, Some(stack), hovered);
            }
        }
    });
}
