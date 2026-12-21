//! Toasts: short notifications at the bottom of the window that disappear on their own.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! # let restore = || {};
//! toast("Saved");
//! toast(Toast::error("Couldn't reach the server"));
//! toast(Toast::new("3 files deleted").action("Undo", move || restore()));
//! # }; }
//! ```

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use std::fmt::Display;

use accesskit::Role;
use deltaui_reactive::{Owner, Signal, batch, timeout};

use crate::control::for_each;
use crate::theme::theme;
use crate::tree::WinId;
use crate::view::{Element, View, ViewExt};
use crate::widgets::overlay::{OverlaySpec, Side, layer_view};
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, button, container, empty, icon, interact,
    row, text,
};

/// How long a toast stays by default.
const DEFAULT_DURATION: Duration = Duration::from_secs(4);
/// At most this many toasts are shown; older ones make room.
const MAX_SHOWN: usize = 4;

/// The kind of a toast; sets its color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastKind {
    /// Neutral information.
    #[default]
    Info,
    /// Something worked.
    Success,
    /// Something needs attention.
    Warning,
    /// Something failed.
    Error,
}

/// A notification; see [`toast`].
pub struct Toast {
    message: String,
    kind: ToastKind,
    action: Option<(String, Box<dyn FnMut()>)>,
    duration: Option<Duration>,
}

impl Toast {
    /// An informational toast.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: ToastKind::Info,
            action: None,
            duration: Some(DEFAULT_DURATION),
        }
    }

    /// A success toast.
    pub fn success(message: impl Into<String>) -> Self {
        Self::new(message).kind(ToastKind::Success)
    }

    /// A warning toast.
    pub fn warning(message: impl Into<String>) -> Self {
        Self::new(message).kind(ToastKind::Warning)
    }

    /// An error toast. Errors stay longer (8 s).
    pub fn error(message: impl Into<String>) -> Self {
        Self::new(message)
            .kind(ToastKind::Error)
            .duration(Duration::from_secs(8))
    }

    /// Sets the kind.
    pub fn kind(mut self, kind: ToastKind) -> Self {
        self.kind = kind;
        self
    }

    /// A button in the toast (e.g. "Undo"). Clicking closes the toast and runs `f`
    /// if the component that showed the toast is still alive.
    pub fn action(mut self, label: impl Into<String>, f: impl FnMut() + 'static) -> Self {
        self.action = Some((label.into(), Box::new(f)));
        self
    }

    /// How long the toast stays (it also stays while the pointer is on it).
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(duration);
        self
    }

    /// Stays until closed.
    pub fn sticky(mut self) -> Self {
        self.duration = None;
        self
    }
}

impl From<&str> for Toast {
    fn from(message: &str) -> Self {
        Toast::new(message)
    }
}

impl From<String> for Toast {
    fn from(message: String) -> Self {
        Toast::new(message)
    }
}

struct ToastEntry {
    toast: RefCell<Toast>,
    /// The pointer is on it: don't close it now.
    hovered: Cell<bool>,
    /// The component that showed it: its action runs there (or in the host while the window
    /// lives), so work the action starts isn't ended by the toast closing.
    opener: Option<Owner>,
}

type Entry = (u64, Rc<ToastEntry>);

/// The toasts of one window. Its owner lives as long as the app, so timers survive the
/// component that showed a toast.
#[derive(Clone, Copy)]
struct Host {
    toasts: Signal<Vec<Entry>>,
    owner: Owner,
    win: Option<WinId>,
}

thread_local! {
    static HOSTS: RefCell<HashMap<crate::window::WindowKey, Host>> = RefCell::new(HashMap::new());
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
}

/// A toast that is showing; [`dismiss`](Self::dismiss) closes it early.
#[derive(Clone, Copy)]
pub struct ToastHandle {
    toasts: Signal<Vec<Entry>>,
    id: u64,
}

impl ToastHandle {
    /// Closes the toast (nothing happens if it is already gone).
    pub fn dismiss(self) {
        close(self.toasts, self.id);
    }
}

/// Shows a toast at the bottom of the window the current component lives in.
pub fn toast(toast: impl Into<Toast>) {
    show_toast(toast);
}

/// Like [`toast`], and returns a handle that can close the toast early.
pub fn show_toast(toast: impl Into<Toast>) -> ToastHandle {
    let toast = toast.into();
    let key = crate::window::current_window_key().unwrap_or(crate::window::MAIN_WINDOW);
    let win = crate::window::current_win();
    // A host of an earlier window under this key (one that wasn't unregistered) goes.
    let stale = HOSTS.with(|h| {
        let hosts = h.borrow();
        hosts.get(&key).is_some_and(|host| host.win != win)
    });
    if stale {
        window_closed(key);
    }
    let existing = HOSTS.with(|h| h.borrow().get(&key).copied());
    let host = existing.unwrap_or_else(|| {
        let host = create_host(win);
        HOSTS.with(|h| h.borrow_mut().insert(key, host));
        host
    });
    let id = NEXT_ID.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    let duration = toast.duration;
    let entry = Rc::new(ToastEntry {
        toast: RefCell::new(toast),
        hovered: Cell::new(false),
        opener: Owner::current(),
    });
    host.toasts.update(|list| {
        list.push((id, entry.clone()));
        let excess = list.len().saturating_sub(MAX_SHOWN);
        list.drain(..excess);
    });
    if let Some(duration) = duration {
        schedule_close(host, id, entry, duration);
    }
    ToastHandle {
        toasts: host.toasts,
        id,
    }
}

fn close(toasts: Signal<Vec<Entry>>, id: u64) {
    if toasts.try_with_untracked(|l| l.iter().any(|(i, _)| *i == id)) == Some(true) {
        toasts.try_update(|l| l.retain(|(i, _)| *i != id));
    }
}

/// Drops the toasts of a window that closed, with everything that showed them.
pub(crate) fn window_closed(key: crate::window::WindowKey) {
    if let Some(host) = HOSTS.with(|h| h.borrow_mut().remove(&key)) {
        host.owner.dispose();
    }
}

/// Closes toast `id` after `after`, unless the pointer is on it then (it closes shortly
/// after the pointer leaves).
fn schedule_close(host: Host, id: u64, entry: Rc<ToastEntry>, after: Duration) {
    host.owner.with(|| {
        timeout(after, move || {
            if !entry.hovered.get() {
                close(host.toasts, id);
            }
        })
    });
}

/// Creates the layer showing a window's toasts.
fn create_host(win: Option<WinId>) -> Host {
    let in_window = crate::window::capture_window_context();
    let owner = Owner::new_root();
    let toasts = owner.with(move || {
        in_window();
        let toasts: Signal<Vec<Entry>> = Signal::new(Vec::new());
        let open = Signal::new(true);
        let _ = layer_view(
            open,
            || OverlaySpec {
                placement: Some((Side::WindowBottom, 0.0, true)),
                ..Default::default()
            },
            Rc::new(move || {
                let list = for_each(
                    move || toasts.get(),
                    |(id, _)| *id,
                    move |(id, entry)| toast_view(Host { toasts, owner, win }, id, entry),
                )
                .style(|s| s.gap(crate::space(8.0)))
                .build();
                let list = interact(
                    list,
                    Role::Status,
                    InteractFlags::default(),
                    InteractState::default(),
                    |_| {},
                );
                // New toasts are read out when the screen reader is done speaking.
                crate::tree::with_tree(|t| t.set_live(list.id, Some(accesskit::Live::Polite)));
                list
            }),
        );
        toasts
    });
    Host { toasts, owner, win }
}

fn toast_view(host: Host, id: u64, entry: Rc<ToastEntry>) -> Element {
    let toasts = host.toasts;
    let (message, kind, action, duration) = {
        let mut t = entry.toast.borrow_mut();
        (t.message.clone(), t.kind, t.action.take(), t.duration)
    };
    let accent = move || {
        let t = theme();
        match kind {
            ToastKind::Info => t.accent,
            ToastKind::Success => t.success,
            ToastKind::Warning => t.warning,
            ToastKind::Error => t.danger,
        }
    };
    let opener = entry.opener;
    let action = action.map(|(label, f)| {
        let f = RefCell::new(f);
        button(label).on_click(move || {
            batch(|| {
                close(toasts, id);
                let target = opener.unwrap_or(host.owner);
                if !target.is_disposed() {
                    deltaui_reactive::run_handler(target, || (f.borrow_mut())());
                }
            })
        })
    });
    let window = crate::window::current_window_handle();
    let content = row((
        container(empty()).style(move |s| s.size(4.0, 20.0).radius(2.0).background(accent())),
        // Wraps: in a narrow window the toast is narrower than its message.
        text(message).wrap().flex(1.0),
        action,
        button(icon(Icon::Close))
            .on_click(move || close(toasts, id))
            .style(|s| {
                s.padding(crate::space(2.0))
                    .min_height(0.0)
                    .background(peniko::Color::TRANSPARENT)
                    .border_color(peniko::Color::TRANSPARENT)
                    .when_hovered(|s| s.background(theme().control_hover))
            })
            .label(crate::i18n::ui("close"))
            .tooltip(crate::i18n::ui("close")),
    ))
    .style(|s| s.gap(crate::space(10.0)))
    .build();
    // Hovering keeps the toast; leaving restarts a short timer.
    let element = interact(
        content,
        Role::GenericContainer,
        InteractFlags {
            watch: true,
            ..Default::default()
        },
        InteractState::default(),
        move |action| {
            if let InteractAction::Hover(h) = action {
                entry.hovered.set(*h);
                if !h && duration.is_some() {
                    schedule_close(host, id, entry.clone(), Duration::from_secs(2));
                }
            }
        },
    );
    element
        .style(move |s| {
            let t = theme();
            s.padding_each(
                crate::space(10.0),
                crate::space(10.0),
                crate::space(10.0),
                crate::space(12.0),
            )
            .width(crate::window::fit_width(window, 360.0, 12.0))
            .background(t.surface)
            // The border is the toast's own color.
            .border(crate::theme::border_width(), accent())
            .rounded_large()
            .shadow_of(crate::theme::shadow_medium())
            .color(t.text)
            .enter(|s| s.opacity(0.0).translate(0.0, 12.0))
            .exit(|s| s.opacity(0.0))
            .transition(t.motion.presence)
        })
        .build()
}

// --- MARK: Actions

/// Toasts for finished [`Action`](deltaui_reactive::Action)s that return a `Result`.
pub trait ActionToast<T, E>: Sized {
    /// Shows `success` as a toast when a run finishes with `Ok` (nothing if it is empty) and the
    /// error as an error toast on `Err`. Returns the action, so it chains:
    /// `action(save).toast("Saved")`.
    fn toast(self, success: impl Into<String>) -> Self
    where
        E: Display;

    /// Like [`toast`](Self::toast), with the texts built from the result: `success` may return
    /// `None` to stay silent, `error` turns the error into the message (e.g. to translate it).
    fn toast_with(
        self,
        success: impl Fn(&T) -> Option<String> + 'static,
        error: impl Fn(&E) -> String + 'static,
    ) -> Self;
}

impl<I: 'static, T: 'static, E: 'static> ActionToast<T, E>
    for deltaui_reactive::Action<I, Result<T, E>>
{
    fn toast(self, success: impl Into<String>) -> Self
    where
        E: Display,
    {
        let success = success.into();
        self.toast_with(
            move |_| (!success.is_empty()).then(|| success.clone()),
            |e| e.to_string(),
        )
    }

    fn toast_with(
        self,
        success: impl Fn(&T) -> Option<String> + 'static,
        error: impl Fn(&E) -> String + 'static,
    ) -> Self {
        deltaui_reactive::effect(move || {
            // Reading the value subscribes: every finished run sets it again.
            self.with_value(|result| match result {
                Some(Ok(value)) => {
                    if let Some(message) = success(value) {
                        toast(Toast::success(message));
                    }
                }
                Some(Err(e)) => toast(Toast::error(error(e))),
                None => {}
            });
        });
        self
    }
}
