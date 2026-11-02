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

// On the web and on Android, windows are panels; the native window bookkeeping is unused there.
#![cfg_attr(
    any(target_arch = "wasm32", target_os = "android"),
    allow(unused_imports, dead_code)
)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use deltaui_reactive::{Effect, Owner, Signal, on_cleanup, provide_context, untrack, use_context};
use masonry::core::NewWidget;
use masonry::kurbo::{Point, Size};

use crate::bridge::{self, LazyId};
use crate::shortcuts::{AppRoot, RootEvent};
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
    max_size: Option<(f64, f64)>,
    position: Option<(f64, f64)>,
    maximized: bool,
    resizable: bool,
    transparent: bool,
    blur: bool,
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
            max_size: None,
            position: None,
            maximized: false,
            resizable: true,
            transparent: false,
            blur: false,
        }
    }

    /// Initial size in logical pixels.
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.size = (width, height);
        self
    }

    /// The smallest size the user can resize the window to.
    pub fn min_size(mut self, width: f64, height: f64) -> Self {
        self.min_size = Some((width, height));
        self
    }

    /// The largest size the user can resize the window to.
    pub fn max_size(mut self, width: f64, height: f64) -> Self {
        self.max_size = Some((width, height));
        self
    }

    /// Initial position of the window's top-left corner on screen (logical px).
    /// Ignored where the platform doesn't allow it (Wayland).
    pub fn position(mut self, x: f64, y: f64) -> Self {
        self.position = Some((x, y));
        self
    }

    /// Opens the window maximized.
    pub fn maximized(mut self, maximized: bool) -> Self {
        self.maximized = maximized;
        self
    }

    /// Whether the user can resize the window (default: yes).
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Makes the window transparent, see [`App::transparent`](crate::App::transparent).
    pub fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    /// Blurs what is behind a transparent window, see [`App::blur`](crate::App::blur).
    pub fn blur(mut self, blur: bool) -> Self {
        self.blur = blur;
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
        max_size: Option<(f64, f64)>,
        position: Option<(f64, f64)>,
        maximized: bool,
        resizable: bool,
        transparent: bool,
        blur: bool,
        root: Box<NewWidget<AppRoot>>,
    },
    Close(WindowKey),
    SetTitle(WindowKey, String),
    SetSize(WindowKey, Size),
    SetMinSize(WindowKey, Option<Size>),
    SetMaxSize(WindowKey, Option<Size>),
    SetPosition(WindowKey, Point),
    SetMaximized(WindowKey, bool),
    Minimize(WindowKey),
    Focus(WindowKey),
    SetResizable(WindowKey, bool),
    SetBlur(WindowKey, bool),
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
            deltaui_reactive::batch(|| handler());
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
    handle: WindowHandle,
}

thread_local! {
    /// Handles of open windows, so backends can report state they poll (position, …).
    static HANDLES: RefCell<HashMap<WindowKey, WindowHandle>> = RefCell::new(HashMap::new());
}

/// Reactive state and controls of a window. Get it with [`use_window`].
///
/// ```ignore
/// let win = use_window();
/// text(move || format!("{:.0} × {:.0}", win.width(), win.height()))
/// button("Compact").on_click(move || win.set_size(400.0, 300.0))
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowHandle {
    key: WindowKey,
    size: Signal<Size>,
    scale: Signal<f64>,
    focused: Signal<bool>,
    position: Signal<Option<Point>>,
    maximized: Signal<bool>,
    file_hover: Signal<bool>,
    safe_area: Signal<Insets>,
}

/// The space (logical px) at the window's edges that the system covers: status and
/// navigation bars, display cutouts. Content inside the [safe area](WindowHandle::safe_area)
/// is never hidden by them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    /// Under the status bar or a camera cutout.
    pub top: f64,
    /// Along the right edge (landscape navigation bar, cutouts).
    pub right: f64,
    /// Over the navigation bar or gesture area.
    pub bottom: f64,
    /// Along the left edge.
    pub left: f64,
}

impl WindowHandle {
    fn new(key: WindowKey, initial_size: Size, maximized: bool) -> Self {
        Self {
            key,
            size: Signal::new(initial_size),
            scale: Signal::new(1.0),
            focused: Signal::new(true),
            position: Signal::new(None),
            maximized: Signal::new(maximized),
            file_hover: Signal::new(false),
            safe_area: Signal::new(Insets::default()),
        }
    }

    /// The insets the system's bars and cutouts take (reactive). The window's root already
    /// keeps the app's content out of them; this is for apps that want to draw behind them.
    pub fn safe_area(&self) -> Insets {
        self.safe_area.get()
    }

    // Reading (reactive)

    /// Content size in logical pixels.
    pub fn size(&self) -> Size {
        self.size.get()
    }

    /// Content width in logical pixels.
    pub fn width(&self) -> f64 {
        self.size.with(|s| s.width)
    }

    /// Content height in logical pixels.
    pub fn height(&self) -> f64 {
        self.size.with(|s| s.height)
    }

    /// Physical pixels per logical pixel (e.g. 2.0 on HiDPI screens).
    pub fn scale_factor(&self) -> f64 {
        self.scale.get()
    }

    /// Whether the window has keyboard focus.
    pub fn is_focused(&self) -> bool {
        self.focused.get()
    }

    /// Top-left corner on screen (logical px). `None` where the platform doesn't report
    /// window positions (Wayland, the web).
    pub fn position(&self) -> Option<Point> {
        self.position.get()
    }

    /// Whether the window is maximized.
    pub fn is_maximized(&self) -> bool {
        self.maximized.get()
    }

    /// `true` while files from the OS are dragged over the window (see
    /// [`on_file_drop`](crate::on_file_drop)). Not every platform reports hovering.
    pub fn is_file_hovering(&self) -> bool {
        self.file_hover.get()
    }

    // Controlling

    /// Requests a new content size (logical px). The window manager may adjust it;
    /// [`size`](Self::size) reports what was applied.
    pub fn set_size(&self, width: f64, height: f64) {
        queue(WindowOp::SetSize(self.key, Size::new(width, height)));
    }

    /// Changes the minimum size (`None` removes it).
    pub fn set_min_size(&self, size: Option<(f64, f64)>) {
        queue(WindowOp::SetMinSize(self.key, size.map(Size::from)));
    }

    /// Changes the maximum size (`None` removes it).
    pub fn set_max_size(&self, size: Option<(f64, f64)>) {
        queue(WindowOp::SetMaxSize(self.key, size.map(Size::from)));
    }

    /// Moves the window (logical px). Ignored where not supported (Wayland).
    pub fn set_position(&self, x: f64, y: f64) {
        queue(WindowOp::SetPosition(self.key, Point::new(x, y)));
    }

    /// Maximizes or restores the window.
    pub fn set_maximized(&self, maximized: bool) {
        queue(WindowOp::SetMaximized(self.key, maximized));
    }

    /// Minimizes (iconifies) the window.
    pub fn minimize(&self) {
        queue(WindowOp::Minimize(self.key));
    }

    /// Brings the window to the front and focuses it (if the platform allows).
    pub fn focus(&self) {
        queue(WindowOp::Focus(self.key));
    }

    /// Allows or forbids resizing by the user.
    pub fn set_resizable(&self, resizable: bool) {
        queue(WindowOp::SetResizable(self.key, resizable));
    }

    /// Switches the blur behind a transparent window on or off (see
    /// [`App::blur`](crate::App::blur)). Has no effect on windows that aren't transparent.
    pub fn set_blur(&self, blur: bool) {
        queue(WindowOp::SetBlur(self.key, blur));
    }

    /// Changes the window title (also see reactive titles in [`WindowOptions::new`]).
    pub fn set_title(&self, title: impl Into<String>) {
        queue(WindowOp::SetTitle(self.key, title.into()));
    }

    /// Closes the window, like its close button. For the main window this quits the app.
    pub fn close(&self) {
        if !request_close(self.key) {
            queue(WindowOp::Close(self.key));
        }
    }

    // Backend side

    pub(crate) fn report_resized(&self, size: Size, scale: f64) {
        self.size.set_if_changed(size);
        self.scale.set_if_changed(scale);
    }

    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    /// Whether the insets differ from the ones before.
    pub(crate) fn report_safe_area(&self, insets: Insets) -> bool {
        let changed = self.safe_area.with_untracked(|old| *old != insets);
        self.safe_area.set_if_changed(insets);
        changed
    }

    pub(crate) fn report_focus(&self, focused: bool) {
        self.focused.set_if_changed(focused);
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn report_position(&self, position: Option<Point>) {
        self.position.set_if_changed(position);
    }

    pub(crate) fn report_file_hover(&self, hovering: bool) {
        self.file_hover.set_if_changed(hovering);
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn report_maximized(&self, maximized: bool) {
        self.maximized.set_if_changed(maximized);
    }
}

/// The window the current component lives in.
///
/// # Panics
///
/// Panics outside of a window (e.g. in a test without a harness).
#[track_caller]
pub fn use_window() -> WindowHandle {
    use_context::<WindowContext>()
        .expect("use_window() must be called inside a window's component tree")
        .handle
}

/// The current window's safe area, or none (zero) outside a window. Not reactive: for
/// overlays that are built when they open.
pub(crate) fn safe_area_now() -> Insets {
    use_context::<WindowContext>()
        .map(|ctx| deltaui_reactive::untrack(|| ctx.handle.safe_area.get()))
        .unwrap_or_default()
}

/// Handle of an open window, for backends reporting polled state.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn handle_of(key: WindowKey) -> Option<WindowHandle> {
    HANDLES.with(|h| h.borrow().get(&key).copied())
}

/// `px`, but at most the room `window` has: its width less the system bars and `margin` on both
/// sides. For content with a comfortable width in a large window that has to shrink in a small
/// one (a dialog on a phone). Read inside a style, it follows the window. Without a window: `px`.
pub(crate) fn fit_width(window: Option<WindowHandle>, px: f64, margin: f64) -> f64 {
    let Some(window) = window else {
        return px;
    };
    let bars = window.safe_area();
    px.min(window.width() - bars.left - bars.right - 2.0 * margin)
        .max(MIN_FIT)
}

/// Like [`fit_width`], for a height.
pub(crate) fn fit_height(window: Option<WindowHandle>, px: f64, margin: f64) -> f64 {
    let Some(window) = window else {
        return px;
    };
    let bars = window.safe_area();
    px.min(window.height() - bars.top - bars.bottom - 2.0 * margin)
        .max(MIN_FIT)
}

/// The least [`fit_width`] and [`fit_height`] go down to.
const MIN_FIT: f64 = 120.0;

/// The handle of the window the current component lives in, if it lives in one.
pub(crate) fn current_window_handle() -> Option<WindowHandle> {
    use_context::<WindowContext>().map(|ctx| ctx.handle)
}

/// The window the current component lives in.
pub(crate) fn current_window_key() -> Option<WindowKey> {
    use_context::<WindowContext>().map(|ctx| ctx.key)
}

/// Runs `f` with the window context of the current component (if any) provided, e.g. in a
/// new root owner that should still belong to this window.
pub(crate) fn capture_window_context() -> impl Fn() + Clone {
    let ctx = use_context::<WindowContext>();
    move || {
        if let Some(ctx) = ctx.clone() {
            deltaui_reactive::provide_context(ctx);
        }
    }
}

/// The root widget of the window the current component lives in (known once built).
pub(crate) fn current_window_root() -> Option<LazyId> {
    use_context::<WindowContext>().map(|ctx| ctx.root)
}

/// Builds a window's root: provides the window context, builds `content` and wraps it in
/// the app root widget (keyboard shortcuts, focus fallback).
pub(crate) fn build_root<V: View>(
    key: WindowKey,
    initial_size: (f64, f64),
    maximized: bool,
    content: impl FnOnce() -> V,
) -> NewWidget<AppRoot> {
    let handle = WindowHandle::new(key, Size::from(initial_size), maximized);
    let ctx = WindowContext {
        key,
        root: LazyId::new(),
        handle,
    };
    provide_context(ctx.clone());
    HANDLES.with(|h| h.borrow_mut().insert(key, handle));
    on_cleanup(move || {
        HANDLES.with(|h| h.borrow_mut().remove(&key));
    });
    let root = crate::shortcuts::wrap_root(content().build().widget);
    bridge::on_typed_action::<RootEvent>(root.id(), move |event| match event {
        RootEvent::Resized { size, scale } => handle.report_resized(*size, *scale),
        RootEvent::Focus(focused) => handle.report_focus(*focused),
        RootEvent::Key(_) => {}
    });
    ctx.root.set(root.id());
    #[cfg(target_os = "android")]
    {
        let root_id = root.id();
        deltaui_reactive::effect(move || {
            let insets = handle.safe_area.get();
            bridge::queue_edit::<AppRoot>(root_id, move |mut root| {
                AppRoot::set_insets(&mut root, insets)
            });
            // Open modals keep out of the bars and the keyboard too.
            crate::widgets::overlay::update_backdrop_insets(insets);
        });
    }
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
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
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
                let root = build_root(key, options.size, options.maximized, &content);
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
                max_size: options.max_size,
                position: options.position,
                maximized: options.maximized,
                resizable: options.resizable,
                transparent: options.transparent,
                blur: options.blur,
                root: Box::new(root),
            });
            *current.borrow_mut() = Some((key, owner));
        });
    });
    crate::widgets::empty()
}

/// On the web and on Android there are no OS windows: the window is shown as a floating panel
/// with a title bar and a close button (kept inside the app's window, and closed by Back).
#[cfg(any(target_arch = "wasm32", target_os = "android"))]
pub fn window<V: View>(
    open: Signal<bool>,
    options: WindowOptions,
    content: impl Fn() -> V + 'static,
) -> Element {
    use crate::prelude::*;
    let options = Rc::new(options);
    let content = Rc::new(content);
    crate::widgets::modal(open, move || {
        let host = use_window();
        // The panel acts as its own window: `close_window()` inside it closes the panel.
        let key = WindowKey::next();
        provide_context(WindowContext {
            key,
            root: LazyId::new(),
            handle: WindowHandle::new(key, Size::from(options.size), false),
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
            container(content()).style(move |s| {
                // Never bigger than the window it floats in.
                s.size(
                    width.min((host.width() - 32.0).max(120.0)),
                    height.min((host.height() - 96.0).max(80.0)),
                )
            }),
        ))
        .style(|s| {
            s.gap(0.0)
                .rounded()
                .background(theme().background)
                .border(crate::theme::border_width(), theme().border)
                .shadow_of(crate::theme::shadow_large())
        })
    })
}
