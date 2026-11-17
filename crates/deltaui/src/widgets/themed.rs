//! A theme for a part of the app (MIS-11).

use deltaui_reactive::{Effect, Owner, Signal, untrack};

use crate::theme::{Theme, theme};
use crate::tree::with_tree;
use crate::view::{Element, View};

/// What [`themed`] returns.
pub struct ThemedView<V> {
    make: Box<dyn Fn(&Theme) -> Theme>,
    child: V,
    surface: bool,
    mods: crate::view::Mods,
}

/// `view` with a theme of its own: `make` gets the theme around it (the app's, or an outer
/// `themed`'s) and returns the one to use inside, and is called again when the outer one
/// changes. Styles, widgets, text, custom drawing and what the part opens (menus, dialogs)
/// take it; the area gets the theme's background and text color. For rounded corners or a
/// border, style the view inside (its style reads the scoped theme) and make the area
/// [`transparent`](ThemedView::transparent).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// // A dark sidebar in a light app, and a red accent for a danger zone.
/// row((
///     themed(|_| Theme::dark(), column((text("Inbox"), text("Sent")))),
///     themed(|t| t.clone().with_accent(rgb(220, 38, 38)), button("Delete account")),
/// ))
/// # }; }
/// ```
pub fn themed<V: View>(make: impl Fn(&Theme) -> Theme + 'static, view: V) -> ThemedView<V> {
    ThemedView {
        make: Box::new(make),
        child: view,
        surface: true,
        mods: Default::default(),
    }
}

impl<V> ThemedView<V> {
    /// Leaves the background to what is behind (text and widgets still take the theme).
    pub fn transparent(mut self) -> Self {
        self.surface = false;
        self
    }
}

impl<V: View> crate::view::Widget for ThemedView<V> {
    fn build_node(self) -> Element {
        let ThemedView {
            make,
            child,
            surface,
            mods: _,
        } = self;
        let outer = crate::theme::current_theme_signal();
        let owner = Owner::new();
        owner.with(|| {
            let scoped = Signal::new(untrack(|| outer.with(|t| make(t))));
            // Follows the theme around it.
            Effect::new(move || {
                let next = outer.with(|t| make(t));
                scoped.set_if_changed(next);
            });
            crate::theme::provide_scope(scoped);
            // Nodes painted with it draw again when it changes (custom drawing reads the theme
            // while painting, not in a style).
            let first = std::cell::Cell::new(true);
            Effect::new(move || {
                scoped.track();
                if first.replace(false) {
                    return;
                }
                with_tree(|t| {
                    let nodes: Vec<_> = t
                        .theme_of
                        .iter()
                        .filter(|(_, s)| **s == scoped)
                        .map(|(n, _)| *n)
                        .collect();
                    for n in nodes {
                        if t.exists(n) {
                            t.invalidate(n);
                        }
                    }
                });
            });
            crate::widgets::container(child)
                .style(move |s| {
                    let t = theme();
                    let s = s.padding(0.0).color(t.text);
                    if surface {
                        s.background(t.background)
                    } else {
                        s
                    }
                })
                .build()
        })
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[V: View] ThemedView<V>);
