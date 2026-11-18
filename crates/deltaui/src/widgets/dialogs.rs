//! Ready-made dialogs you can `await`: confirm, alert, prompt.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn delete_files() {}
//! # fn rename(name: String) {}
//! # fn main() { let _ = {
//! spawn_local(async move {
//!     if confirm("Delete 3 files?").detail("This can't be undone.").danger().confirm_label("Delete").await {
//!         delete_files();
//!     }
//!     if let Some(name) = prompt("Rename").default_text("notes.txt").await {
//!         rename(name);
//!     }
//!     alert("Done").await;
//! });
//! # }; }
//! ```
//!
//! They're modal: Escape and a click outside cancel. Focus starts on the main button (or
//! the input) and returns where it was.

use std::cell::{Cell, RefCell};
use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use deltaui_reactive::{Effect, Owner, Signal};
use taffy::NodeId;

use crate::theme::theme;
use crate::view::{Element, IntoText, TextSource, View};
use crate::widgets::overlay::{OverlaySpec, layer_view};
use crate::widgets::{button, column, row, spacer, text, text_input};

struct Pending<R> {
    result: Option<R>,
    waker: Option<Waker>,
}

/// The future of a dialog.
pub struct DialogFuture<R>(Rc<RefCell<Pending<R>>>);

impl<R> Future for DialogFuture<R> {
    type Output = R;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<R> {
        let mut pending = self.0.borrow_mut();
        match pending.result.take() {
            Some(result) => Poll::Ready(result),
            None => {
                pending.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// Shows a modal dialog built by `content` (which gets a `finish` callback and records
/// the widget to focus); dismissing it yields `dismissed`.
pub(crate) fn show<R: Clone + 'static>(
    dismissed: R,
    content: impl FnOnce(Rc<dyn Fn(R)>, &Cell<Option<NodeId>>) -> Element + 'static,
) -> DialogFuture<R> {
    let pending = Rc::new(RefCell::new(Pending {
        result: None,
        waker: None,
    }));
    let in_window = crate::window::capture_window_context();
    let owner = Owner::new_root();
    let done = Rc::new(Cell::new(false));
    let hook = Rc::new(Cell::new(None));
    let finish: Rc<dyn Fn(R)> = {
        let (pending, done, hook) = (pending.clone(), done.clone(), hook.clone());
        Rc::new(move |result: R| {
            if done.replace(true) {
                return;
            }
            crate::window::forget_window_closed(hook.take());
            let mut p = pending.borrow_mut();
            p.result = Some(result);
            if let Some(waker) = p.waker.take() {
                waker.wake();
            }
            drop(p);
            // Removes the layer (and gives the focus back).
            owner.dispose();
        })
    };
    owner.with(move || {
        in_window();
        // The dialog goes with its window, without an answer: the code awaiting it was
        // written for a component that is gone now (its signals with it), so it never resumes.
        hook.set(crate::window::on_window_closed({
            let done = done.clone();
            move || {
                if !done.replace(true) {
                    owner.dispose();
                }
            }
        }));
        let open = Signal::new(true);
        // Escape or a click outside closes the layer: that's a cancel.
        let on_dismiss = finish.clone();
        Effect::new(move || {
            if !open.get() {
                let dismissed = dismissed.clone();
                let on_dismiss = on_dismiss.clone();
                deltaui_reactive::untrack(move || on_dismiss(dismissed));
            }
        });
        let focus = Rc::new(Cell::new(None));
        let content = RefCell::new(Some(content));
        let focus_root = focus.clone();
        let _ = layer_view(
            open,
            move || OverlaySpec {
                modal: true,
                escape: true,
                focus: true,
                focus_node: focus_root.get().map(Some),
                ..Default::default()
            },
            Rc::new(move || match content.borrow_mut().take() {
                Some(content) => content(finish.clone(), &focus),
                None => crate::view::View::build(crate::widgets::empty()),
            }),
        );
    });
    DialogFuture(pending)
}

/// `s` as the box of a dialog: the surface, border and shadow of the theme (and its
/// [`dialog`](crate::Components::dialog) override). For dialogs built with
/// [`modal`](crate::modal).
pub fn dialog_style(s: crate::Style) -> crate::Style {
    let t = theme();
    s.rounded_large()
        .background(t.surface)
        .border(crate::theme::border_width(), t.border)
        .shadow_of(crate::theme::shadow_large())
        .color(t.text)
        .merged(&t.components.dialog)
}

/// `s` as the title of a dialog: the theme's [`dialog_title`](crate::Components::dialog_title)
/// override over the text color.
pub fn dialog_title_style(s: crate::Style) -> crate::Style {
    s.merged(&theme().components.dialog_title)
}

fn panel(
    title: TextSource,
    detail: Option<TextSource>,
    body: Option<Element>,
    buttons: Element,
) -> Element {
    // The dialog is 400 px wide, or less in a window that is narrower.
    let window = crate::window::current_window_handle();
    column((
        text(title).font_large().bold().style(dialog_title_style),
        detail.map(|d| {
            text(d)
                .wrap()
                .style(|s| s.color(theme().text_muted).fill_width())
        }),
        body,
        row((spacer(), buttons)).style(|s| {
            s.padding_each(
                crate::space(8.0),
                crate::space(0.0),
                crate::space(0.0),
                crate::space(0.0),
            )
        }),
    ))
    .style(move |s| {
        dialog_style(
            s.gap(crate::space(10.0))
                .width(crate::window::fit_width(window, 400.0, 16.0))
                .padding(crate::space(20.0)),
        )
    })
    .build()
}

pub(crate) fn main_button(
    label: impl IntoText,
    danger: bool,
    on_click: impl FnMut() + 'static,
) -> Element {
    button(text(label))
        .on_click(on_click)
        .style(move |s| {
            let t = theme();
            let color = if danger { t.danger } else { t.accent };
            s.background(color)
                .border_color(color)
                .color(t.on_accent)
                .when_hovered(|s| s.background(color.with_alpha(0.85)))
        })
        .build()
}

// --- MARK: Confirm

/// Asks a yes/no question; `.await` gives `true` if confirmed.
pub fn confirm(title: impl IntoText) -> ConfirmDialog {
    ConfirmDialog {
        title: title.into_text(),
        detail: None,
        confirm: crate::i18n::ui("ok").into_text(),
        cancel: crate::i18n::ui("cancel").into_text(),
        danger: false,
    }
}

/// A confirmation dialog; see [`confirm`].
pub struct ConfirmDialog {
    title: TextSource,
    detail: Option<TextSource>,
    confirm: TextSource,
    cancel: TextSource,
    danger: bool,
}

impl ConfirmDialog {
    /// Text under the title.
    pub fn detail(mut self, detail: impl IntoText) -> Self {
        self.detail = Some(detail.into_text());
        self
    }

    /// The confirm button's label (default "OK").
    pub fn confirm_label(mut self, label: impl IntoText) -> Self {
        self.confirm = label.into_text();
        self
    }

    /// The cancel button's label (default "Cancel").
    pub fn cancel_label(mut self, label: impl IntoText) -> Self {
        self.cancel = label.into_text();
        self
    }

    /// A destructive action: red confirm button, focus starts on Cancel.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Shows the dialog and runs `f` if it is confirmed, without an `async` block:
    /// `confirm("Delete the file?").danger().then(move || delete.dispatch(id))`.
    pub fn then(self, f: impl FnOnce() + 'static) {
        deltaui_reactive::spawn_local(async move {
            if self.await {
                f();
            }
        });
    }
}

impl IntoFuture for ConfirmDialog {
    type Output = bool;
    type IntoFuture = DialogFuture<bool>;

    fn into_future(self) -> DialogFuture<bool> {
        show(false, move |finish, focus| {
            let (yes, no) = (finish.clone(), finish);
            let cancel = button(text(self.cancel))
                .on_click(move || no(false))
                .build();
            let confirm = main_button(self.confirm, self.danger, move || yes(true));
            focus.set(Some(if self.danger { cancel.id } else { confirm.id }));
            panel(
                self.title,
                self.detail,
                None,
                row((cancel, confirm))
                    .style(|s| s.gap(crate::space(8.0)))
                    .build(),
            )
        })
    }
}

// --- MARK: Alert

/// Shows a message with one button; `.await` returns once it's closed.
pub fn alert(title: impl IntoText) -> AlertDialog {
    AlertDialog {
        title: title.into_text(),
        detail: None,
        button: crate::i18n::ui("ok").into_text(),
    }
}

/// A message dialog; see [`alert`].
pub struct AlertDialog {
    title: TextSource,
    detail: Option<TextSource>,
    button: TextSource,
}

impl AlertDialog {
    /// Text under the title.
    pub fn detail(mut self, detail: impl IntoText) -> Self {
        self.detail = Some(detail.into_text());
        self
    }

    /// The button's label (default "OK").
    pub fn button_label(mut self, label: impl IntoText) -> Self {
        self.button = label.into_text();
        self
    }
}

impl IntoFuture for AlertDialog {
    type Output = ();
    type IntoFuture = DialogFuture<()>;

    fn into_future(self) -> DialogFuture<()> {
        show((), move |finish, focus| {
            let ok = main_button(self.button, false, move || finish(()));
            focus.set(Some(ok.id));
            panel(self.title, self.detail, None, ok)
        })
    }
}

// --- MARK: Prompt

/// Asks for a line of text; `.await` gives `None` if cancelled.
pub fn prompt(title: impl IntoText) -> PromptDialog {
    PromptDialog {
        title: title.into_text(),
        detail: None,
        default: String::new(),
        placeholder: None,
        confirm: crate::i18n::ui("ok").into_text(),
    }
}

/// A text input dialog; see [`prompt`].
pub struct PromptDialog {
    title: TextSource,
    detail: Option<TextSource>,
    default: String,
    placeholder: Option<TextSource>,
    confirm: TextSource,
}

impl PromptDialog {
    /// Text under the title.
    pub fn detail(mut self, detail: impl IntoText) -> Self {
        self.detail = Some(detail.into_text());
        self
    }

    /// The initial text.
    pub fn default_text(mut self, text: impl Into<String>) -> Self {
        self.default = text.into();
        self
    }

    /// Hint text while the field is empty.
    pub fn placeholder(mut self, text: impl IntoText) -> Self {
        self.placeholder = Some(text.into_text());
        self
    }

    /// The confirm button's label (default "OK").
    pub fn confirm_label(mut self, label: impl IntoText) -> Self {
        self.confirm = label.into_text();
        self
    }
}

impl IntoFuture for PromptDialog {
    type Output = Option<String>;
    type IntoFuture = DialogFuture<Option<String>>;

    fn into_future(self) -> DialogFuture<Option<String>> {
        show(None, move |finish, focus| {
            let value = Signal::new(self.default);
            let (submit, ok, no) = (finish.clone(), finish.clone(), finish);
            let mut input = text_input(value).on_submit(move |text| submit(Some(text)));
            if let Some(placeholder) = self.placeholder {
                input = input.placeholder(placeholder);
            }
            let input = input.style(|s| s.fill_width()).build();
            focus.set(Some(input.id));
            let buttons = row((
                button(crate::i18n::ui("cancel")).on_click(move || no(None)),
                main_button(self.confirm, false, move || ok(Some(value.get_untracked()))),
            ))
            .style(|s| s.gap(crate::space(8.0)))
            .build();
            panel(self.title, self.detail, Some(input), buttons)
        })
    }
}
