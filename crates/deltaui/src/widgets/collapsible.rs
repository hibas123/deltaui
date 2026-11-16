//! A section with a clickable header that shows or hides its content.

use std::cell::Cell;
use std::rc::Rc;

use accesskit::Role;
use deltaui_reactive::Signal;

use crate::theme::theme;
use crate::tree::with_tree;
use crate::view::{Element, IntoChild, IntoText, TextSource, View};
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, column, icon, interact, row, text,
};

/// A titled section the user can expand and collapse by clicking its header. It starts
/// open; use [`CollapsibleView::collapsed`] or bind it with [`CollapsibleView::open`].
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let (open, verbose, dry_run) = (signal(false), signal(false), signal(false));
/// ui! {
///     collapsible("Advanced", open: open) {
///         column { checkbox(verbose, "Verbose output"), checkbox(dry_run, "Dry run") }
///     }
/// }
/// # }; }
/// ```
pub fn collapsible(title: impl IntoText, child: impl IntoChild) -> CollapsibleView {
    CollapsibleView {
        mods: Default::default(),
        title: title.into_text(),
        initially_open: true,
        open: None,
        child: child.into_child().build(),
    }
}

/// A collapsible section; see [`collapsible`].
pub struct CollapsibleView {
    title: TextSource,
    initially_open: bool,
    open: Option<Signal<bool>>,
    child: Element,
    mods: crate::view::Mods,
}

impl CollapsibleView {
    /// Starts collapsed (ignored when bound with [`open`](Self::open)).
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.initially_open = !collapsed;
        self
    }

    /// Binds the open state two-way to `open`.
    pub fn open(mut self, open: Signal<bool>) -> Self {
        self.open = Some(open);
        self
    }
}

impl crate::view::Widget for CollapsibleView {
    fn build_node(self) -> Element {
        let open = self
            .open
            .unwrap_or_else(|| Signal::new(self.initially_open));
        let body = self.child;
        let body_node = body.id;
        let applied = Rc::new(Cell::new(None::<bool>));
        let apply = move |is_open: bool| {
            if applied.replace(Some(is_open)) != Some(is_open) {
                with_tree(|t| {
                    if t.exists(body_node) {
                        t.set_displayed(body_node, is_open);
                    }
                });
            }
        };
        apply(open.get_untracked());
        deltaui_reactive::Effect::new(move || apply(open.get()));
        let header = row((
            icon(move || {
                if open.get() {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                }
            }),
            text(self.title),
        ))
        .style(|s| {
            s.gap(crate::space(6.0))
                .padding_xy(crate::space(0.0), crate::space(4.0))
        })
        .build();
        let header = interact(
            header,
            Role::Button,
            InteractFlags {
                focusable: true,
                activate: true,
                ..Default::default()
            },
            InteractState {
                expanded: Some(false),
                ..Default::default()
            },
            move |a| {
                if let InteractAction::Activate(_) = a {
                    open.update(|o| *o = !*o);
                }
            },
        );
        with_tree(|t| t.set_cursor(header.id, crate::tree::Cursor::Pointer));
        let header = header.style(|s| {
            s.rounded_small()
                .when_focused(|s| s.border(1.5, theme().focus))
        });
        column((header, body))
            .style(|s| s.gap(crate::space(6.0)))
            .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget CollapsibleView);
