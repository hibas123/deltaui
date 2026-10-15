//! Multiple windows.
//!
//! ```ignore
//! let settings_open = signal(false);
//! column((
//!     button("Settings…").on_click(move || settings_open.set(true)),
//!     window(settings_open, WindowOptions::new("Settings").size(420.0, 320.0), settings),
//! ))
//! ```
//!
//! A window is open while its signal is `true`; the OS close button sets it to `false`.
//! The window's content belongs to the component that declared the window, so it can use
//! that component's signals and contexts directly. On the web, where there are no OS
//! windows, it is shown as a floating panel inside the page.

// On the web, windows are panels; the native window bookkeeping is unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused_imports, dead_code))]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use masonry::core::NewWidget;
use nativegui_reactive::{
    Effect, Owner, Signal, on_cleanup, provide_context, untrack, use_context,
};

use crate::bridge::{self, LazyId};
use crate::shortcuts::AppRoot;
use crate::view::{Element, IntoText, TextSource, View};

/// Identifies a window across platforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct WindowKey(pub(crate) u64);

/// The window created by [`App::run`](crate::App::run).
pub(crate) const MAIN_WINDOW: WindowKey = WindowKey(0);

impl WindowKey {
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

// --- MARK: Options

/// Title, size and behavior of a [`window`].
pub struct WindowOptions {
    title: Rc<dyn Fn() -> String>,
    size: (f64, f64),
    min_size: Option<(f64, f64)>,
    resizable: bool,
}

impl WindowOptions {
    /// `title` may be a closure reading signals; the title then updates live.
    pub fn new(title: impl IntoText) -> Self {
        let title: Rc<dyn Fn() -> String> = match title.into_text() {
            TextSource::Static(text) => Rc::new(move || text.to_string()),
            TextSource::Dynamic(f) => Rc::new(f),
        };
        Self {
            title,
            size: (480.0, 360.0),
            min_size: None,
            resizable: true,
        }
    }

    /// Initial size in logical pixels.
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.size = (width, height);
        self
    }

    pub fn min_size(mut self, width: f64, height: f64) -> Self {
        self.min_size = Some((width, height));
        self
    }

    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }
}

// --- MARK: Ops for the platform backend

/// What the backend should do with its windows. Queued by views, applied by the host.
pub(crate) enum WindowOp {
    Open {
        key: WindowKey,
        title: String,
        size: (f64, f64),
        min_size: Option<(f64, f64)>,
        resizable: bool,
        root: Box<NewWidget<AppRoot>>,
    },
    Close(WindowKey),
    SetTitle(WindowKey, String),
}

type CloseHandler = Rc<dyn Fn()>;

thread_local! {
    static OPS: RefCell<Vec<WindowOp>> = const { RefCell::new(Vec::new()) };
    static CLOSE_HANDLERS: RefCell<HashMap<WindowKey, CloseHandler>> = RefCell::new(HashMap::new());
}

fn queue(op: WindowOp) {
    // The web has no OS windows to open or close.
    if cfg!(not(target_arch = "wasm32")) {
        OPS.with(|ops| ops.borrow_mut().push(op));
    }
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn take_ops() -> Vec<WindowOp> {
    OPS.with(|ops| std::mem::take(&mut *ops.borrow_mut()))
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn has_pending_ops() -> bool {
    OPS.with(|ops| !ops.borrow().is_empty())
}

/// The user asked to close `key` (e.g. the OS close button). Returns `false` if nobody
/// handles it, in which case the backend should just close the window.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn request_close(key: WindowKey) -> bool {
    let handler = CLOSE_HANDLERS.with(|h| h.borrow().get(&key).cloned());
    match handler {
        Some(handler) => {
            nativegui_reactive::batch(|| handler());
            true
        }
        None => false,
    }
}

// --- MARK: Window context

/// Provided inside every window: which window a component lives in.
#[derive(Clone)]
struct WindowContext {
    key: WindowKey,
    root: LazyId,
}

/// The root widget of the window the current component lives in (known once built).
pub(crate) fn current_window_root() -> Option<LazyId> {
    use_context::<WindowContext>().map(|ctx| ctx.root)
}

/// Builds a window's root: provides the window context, builds `content` and wraps it in
/// the app root widget (keyboard shortcuts, focus fallback).
pub(crate) fn build_root<V: View>(
    key: WindowKey,
    content: impl FnOnce() -> V,
) -> NewWidget<AppRoot> {
    let ctx = WindowContext {
        key,
        root: LazyId::new(),
    };
    provide_context(ctx.clone());
    let root = crate::shortcuts::wrap_root(content().build().widget);
    ctx.root.set(root.id());
    root
}

/// Closes the window the current component lives in (like pressing its close button).
/// In the main window this quits the app.
pub fn close_window() {
    let Some(ctx) = use_context::<WindowContext>() else {
        return;
    };
    if !request_close(ctx.key) {
        queue(WindowOp::Close(ctx.key));
    }
}

// --- MARK: View

/// A separate window, open while `open` is `true`. Place it anywhere in your view tree
/// (it takes no space); its content shares the surrounding component's state.
#[cfg(not(target_arch = "wasm32"))]
pub fn window<V: View>(
    open: Signal<bool>,
    options: WindowOptions,
    content: impl Fn() -> V + 'static,
) -> Element {
    let parent = Owner::current();
    let options = Rc::new(options);
    let current: Rc<RefCell<Option<(WindowKey, Owner)>>> = Rc::default();

    let close = {
        let current = current.clone();
        move || {
            if let Some((key, owner)) = current.borrow_mut().take() {
                CLOSE_HANDLERS.with(|h| h.borrow_mut().remove(&key));
                owner.dispose();
                queue(WindowOp::Close(key));
            }
        }
    };
    let on_dispose = close.clone();
    on_cleanup(on_dispose);

    Effect::new(move || {
        let is_open = open.get();
        untrack(|| {
            let is_shown = current.borrow().is_some();
            if is_open == is_shown {
                return;
            }
            if !is_open {
                close();
                return;
            }
            let key = WindowKey::next();
            let owner = match parent {
                Some(p) if !p.is_disposed() => p.with(Owner::new),
                _ => Owner::new_root(),
            };
            let options = options.clone();
            let (root, title) = owner.with(|| {
                let root = build_root(key, &content);
                let title_fn = options.title.clone();
                let title = bridge::bind(
                    move || title_fn(),
                    move |title| queue(WindowOp::SetTitle(key, title)),
                );
                (root, title)
            });
            CLOSE_HANDLERS.with(|h| {
                h.borrow_mut().insert(key, Rc::new(move || open.set(false)));
            });
            queue(WindowOp::Open {
                key,
                title,
                size: options.size,
                min_size: options.min_size,
                resizable: options.resizable,
                root: Box::new(root),
            });
            *current.borrow_mut() = Some((key, owner));
        });
    });
    crate::widgets::empty()
}

/// On the web there are no OS windows: the window is shown as a floating panel with a
/// title bar and a close button.
#[cfg(target_arch = "wasm32")]
pub fn window<V: View>(
    open: Signal<bool>,
    options: WindowOptions,
    content: impl Fn() -> V + 'static,
) -> Element {
    use crate::prelude::*;
    let options = Rc::new(options);
    let content = Rc::new(content);
    crate::widgets::modal(open, move || {
        // The panel acts as its own window: `close_window()` inside it closes the panel.
        let key = WindowKey::next();
        provide_context(WindowContext {
            key,
            root: LazyId::new(),
        });
        CLOSE_HANDLERS.with(|h| h.borrow_mut().insert(key, Rc::new(move || open.set(false))));
        on_cleanup(move || {
            CLOSE_HANDLERS.with(|h| h.borrow_mut().remove(&key));
        });
        let title = options.title.clone();
        let content = content.clone();
        let (width, height) = options.size;
        column((
            row((
                text(move || title()).bold().flex(1.0),
                button("×").on_click(move || open.set(false)),
            ))
            .style(|s| {
                s.padding_xy(12.0, 6.0)
                    .fill_width()
                    .background(theme().control)
            }),
            container(content()).style(move |s| s.size(width, height)),
        ))
        .style(|s| {
            s.gap(0.0)
                .radius(theme().radius)
                .background(theme().background)
                .border(1.0, theme().border)
                .shadow(0.0, 12.0, 32.0, rgba(0, 0, 0, 140))
        })
    })
}
