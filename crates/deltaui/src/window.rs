//! Windows: the state of the window a component lives in, and opening more of them.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn settings() -> impl View { text("Settings") }
//! # fn main() { let _ = {
//! let settings_open = signal(false);
//! column((
//!     button("Settings…").on_click(move || settings_open.set(true)),
//!     window(settings_open, WindowOptions::new("Settings").size(420.0, 320.0), settings),
//! ))
//! # }; }
//! ```
//!
//! A window is open while its signal is `true`; the OS close button sets it to `false`.
//! The window's content belongs to the component that declared the window, so it can use
//! that component's signals and contexts directly. On the web and on Android, where there are no
//! OS windows, it is shown as a floating panel inside the app.

#![cfg_attr(
    any(target_arch = "wasm32", target_os = "android"),
    allow(unused_imports, dead_code)
)]

use crate::tree::with_tree;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use deltaui_reactive::{Effect, Owner, Signal, on_cleanup, provide_context, untrack, use_context};
use kurbo::{Point, Size};

use crate::tree::WinId;
use crate::view::{Element, IntoText, TextSource, View};

/// Identifies a window across platforms: the window's id in the tree, or a number reserved
/// before the host created it.
pub(crate) type WindowKey = usize;

/// Failure to attach a dialog to an XDG portal parent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ParentWindowError {
    /// The window system or portal identifier scheme is unsupported (including X11).
    Unsupported,
    /// No native window is available on this UI thread yet, or it has closed.
    WindowUnavailable,
    /// The compositor does not advertise xdg-foreign v2.
    ProtocolUnavailable,
    /// The portal handle is malformed.
    InvalidHandle,
    /// The compositor rejected the handle or the export has expired.
    ParentUnavailable,
    /// The Wayland connection failed during import.
    ConnectionFailed,
}

impl std::fmt::Display for ParentWindowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "unsupported window system or parent identifier",
            Self::WindowUnavailable => "native dialog window is unavailable",
            Self::ProtocolUnavailable => "xdg-foreign v2 is unavailable",
            Self::InvalidHandle => "invalid portal parent handle",
            Self::ParentUnavailable => "parent window is unknown or no longer exported",
            Self::ConnectionFailed => "Wayland connection failed during parent import",
        })
    }
}

impl std::error::Error for ParentWindowError {}

fn wayland_handle(parent: &str) -> Result<&str, ParentWindowError> {
    let (scheme, handle) = parent
        .split_once(':')
        .ok_or(ParentWindowError::InvalidHandle)?;
    if scheme != "wayland" {
        return Err(ParentWindowError::Unsupported);
    }
    // libwayland's 4096-byte message carries a header, new_id, string size and trailing NUL.
    if handle.is_empty() || handle.contains('\0') || handle.len() > 4079 {
        return Err(ParentWindowError::InvalidHandle);
    }
    Ok(handle)
}

/// Title, size and behavior of a [`window`].
pub struct WindowOptions {
    pub(crate) title: Rc<dyn Fn() -> String>,
    pub(crate) attrs: Attrs,
}

/// Everything about a window but its title, as the host needs it to make the window.
#[derive(Clone, Debug)]
pub(crate) struct Attrs {
    pub(crate) size: (f64, f64),
    pub(crate) min_size: Option<(f64, f64)>,
    pub(crate) max_size: Option<(f64, f64)>,
    pub(crate) position: Option<(f64, f64)>,
    pub(crate) maximized: bool,
    pub(crate) resizable: bool,
    pub(crate) transparent: bool,
    pub(crate) blur: bool,
    pub(crate) fullscreen: bool,
    pub(crate) decorations: bool,
    /// The window draws its own title bar and borders ([`WindowOptions::custom_decorations`]).
    pub(crate) custom_decorations: bool,
    pub(crate) icon: Option<WindowIcon>,
    pub(crate) level: WindowLevel,
    pub(crate) modal: bool,
    /// The window that declared this one (set for modal windows when it opens).
    pub(crate) parent: Option<WindowKey>,
}

impl Attrs {
    pub(crate) fn new(size: (f64, f64)) -> Self {
        Self {
            size,
            min_size: None,
            max_size: None,
            position: None,
            maximized: false,
            resizable: true,
            transparent: false,
            blur: false,
            fullscreen: false,
            decorations: true,
            custom_decorations: false,
            icon: None,
            level: WindowLevel::Normal,
            modal: false,
            parent: None,
        }
    }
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
            attrs: Attrs::new((480.0, 360.0)),
        }
    }

    /// Initial size in logical pixels.
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.attrs.size = (width, height);
        self
    }

    /// The smallest size the user can resize the window to.
    pub fn min_size(mut self, width: f64, height: f64) -> Self {
        self.attrs.min_size = Some((width, height));
        self
    }

    /// The largest size the user can resize the window to.
    pub fn max_size(mut self, width: f64, height: f64) -> Self {
        self.attrs.max_size = Some((width, height));
        self
    }

    /// Initial position of the window's top-left corner on screen (logical px).
    /// Ignored where the platform doesn't allow it (Wayland).
    pub fn position(mut self, x: f64, y: f64) -> Self {
        self.attrs.position = Some((x, y));
        self
    }

    /// Opens the window maximized.
    pub fn maximized(mut self, maximized: bool) -> Self {
        self.attrs.maximized = maximized;
        self
    }

    /// Whether the user can resize the window (default: yes).
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.attrs.resizable = resizable;
        self
    }

    /// Makes the window transparent, see [`App::transparent`](crate::App::transparent).
    pub fn transparent(mut self, transparent: bool) -> Self {
        self.attrs.transparent = transparent;
        self
    }

    /// Blurs what is behind a transparent window, see [`App::blur`](crate::App::blur).
    pub fn blur(mut self, blur: bool) -> Self {
        self.attrs.blur = blur;
        self
    }

    /// Opens the window fullscreen on its monitor (without a title bar and borders; the
    /// system's video mode stays). See [`WindowHandle::set_fullscreen`].
    pub fn fullscreen(mut self, fullscreen: bool) -> Self {
        self.attrs.fullscreen = fullscreen;
        self
    }

    /// Whether the system draws a title bar and borders (default: yes). Without them, draw
    /// your own title bar and let it move the window with [`WindowHandle::start_drag`].
    pub fn decorations(mut self, decorations: bool) -> Self {
        self.attrs.decorations = decorations;
        self
    }

    /// Draws the window's title bar and borders itself, in the app's theme: the app's icon and
    /// the title, and the minimize, maximize and close buttons, with the window resizable from
    /// its borders. On Windows only; elsewhere the system's decorations stay. See
    /// [`App::custom_decorations`](crate::App::custom_decorations).
    pub fn custom_decorations(mut self, custom: bool) -> Self {
        self.attrs.custom_decorations = custom;
        self
    }

    /// The icon in the title bar and the task bar (Windows, X11; on macOS and Wayland the app's
    /// icon comes from its bundle or `.desktop` file).
    pub fn icon(mut self, icon: WindowIcon) -> Self {
        self.attrs.icon = Some(icon);
        self
    }

    /// Keeps the window above (or below) the others: a tool palette, a picture-in-picture
    /// player. Not on Wayland, where the compositor decides.
    pub fn level(mut self, level: WindowLevel) -> Self {
        self.attrs.level = level;
        self
    }

    /// Makes the window modal to the window that declares it: that window takes no input while
    /// this one is open (a click on it brings this one to the front instead), and where the
    /// platform supports it (Windows, macOS, X11) this window stays above it.
    pub fn modal(mut self, modal: bool) -> Self {
        self.attrs.modal = modal;
        self
    }
}

/// Where a window sits among the others ([`WindowOptions::level`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowLevel {
    /// Like any other window.
    #[default]
    Normal,
    /// Above the windows that are not.
    AlwaysOnTop,
    /// Below the windows that are not (a desktop widget).
    AlwaysOnBottom,
}

/// The edge or corner of a window to resize from ([`WindowHandle::start_resize`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum ResizeEdge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// A window's icon ([`WindowOptions::icon`], [`App::icon`](crate::App::icon)).
#[derive(Clone, Debug, PartialEq)]
pub struct WindowIcon {
    pub(crate) rgba: Rc<[u8]>,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl WindowIcon {
    /// From RGBA pixels (straight alpha), `width` × `height`.
    pub fn from_rgba(rgba: Vec<u8>, width: u32, height: u32) -> Result<Self, crate::Error> {
        if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 || width == 0 {
            return Err(crate::Error::new(format!(
                "a {width} × {height} icon needs {} bytes of RGBA, not {}",
                u64::from(width) * u64::from(height) * 4,
                rgba.len()
            )));
        }
        Ok(Self {
            rgba: rgba.into(),
            width,
            height,
        })
    }

    /// From the bytes of a PNG file (`include_bytes!("icon.png")`).
    pub fn from_png(bytes: &[u8]) -> Result<Self, crate::Error> {
        let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .map_err(crate::Error::new)?
            .into_rgba8();
        let (width, height) = image.dimensions();
        Self::from_rgba(image.into_raw(), width, height)
    }
}

/// A screen, as [`monitors`] and [`WindowHandle::monitor`] report it.
#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    /// The name the system gives it (`DP-1`, `\\.\DISPLAY1`), if any.
    pub name: Option<String>,
    /// Its top-left corner in the desktop's coordinates, in physical pixels.
    pub position: (i32, i32),
    /// Its size in physical pixels.
    pub size: (u32, u32),
    /// Physical pixels per logical pixel on it.
    pub scale_factor: f64,
    /// Refreshes per second, if known.
    pub refresh_rate: Option<f64>,
    /// Whether it is the system's primary monitor.
    pub primary: bool,
}

impl Monitor {
    /// Its size in logical pixels.
    pub fn logical_size(&self) -> Size {
        Size::new(
            f64::from(self.size.0) / self.scale_factor,
            f64::from(self.size.1) / self.scale_factor,
        )
    }
}

thread_local! {
    static MONITORS: RefCell<Vec<Monitor>> = const { RefCell::new(Vec::new()) };
}

/// The monitors connected, as the desktop host saw them last (it looks again when a window is
/// opened, moved or changes its scale). Empty on the web, on Android and before the first window
/// is open.
pub fn monitors() -> Vec<Monitor> {
    MONITORS.with(|m| m.borrow().clone())
}

#[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
pub(crate) fn report_monitors(monitors: Vec<Monitor>) {
    MONITORS.with(|m| *m.borrow_mut() = monitors);
}

// --- MARK: Ops for the host

/// What the host should do with its windows. Queued by views, applied by the host.
pub(crate) enum WindowOp {
    Open {
        key: WindowKey,
        title: String,
        attrs: Attrs,
        /// The window's root node (already built).
        root: taffy::NodeId,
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
    SetFullscreen(WindowKey, bool),
    SetDecorations(WindowKey, bool),
    SetLevel(WindowKey, WindowLevel),
    SetIcon(WindowKey, Option<WindowIcon>),
    StartDrag(WindowKey),
    StartResize(WindowKey, ResizeEdge),
}

impl WindowOp {
    /// The window an op other than `Open` and `Close` is for.
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) fn key(&self) -> WindowKey {
        match self {
            WindowOp::Open { key, .. } | WindowOp::Close(key) => *key,
            WindowOp::SetTitle(k, _)
            | WindowOp::SetSize(k, _)
            | WindowOp::SetMinSize(k, _)
            | WindowOp::SetMaxSize(k, _)
            | WindowOp::SetPosition(k, _)
            | WindowOp::SetMaximized(k, _)
            | WindowOp::Minimize(k)
            | WindowOp::Focus(k)
            | WindowOp::SetResizable(k, _)
            | WindowOp::SetBlur(k, _)
            | WindowOp::SetFullscreen(k, _)
            | WindowOp::SetDecorations(k, _)
            | WindowOp::SetLevel(k, _)
            | WindowOp::SetIcon(k, _)
            | WindowOp::StartDrag(k)
            | WindowOp::StartResize(k, _) => *k,
        }
    }
}

type CloseHandler = Rc<dyn Fn()>;
type CloseGuard = Rc<RefCell<dyn FnMut() -> bool>>;

thread_local! {
    /// The tree window of each window key.
    static WINS: RefCell<HashMap<WindowKey, WinId>> = RefCell::new(HashMap::new());
    static OPS: RefCell<Vec<WindowOp>> = const { RefCell::new(Vec::new()) };
    static CLOSE_HANDLERS: RefCell<HashMap<WindowKey, CloseHandler>> = RefCell::new(HashMap::new());
    /// What may keep a window open ([`WindowHandle::on_close_request`]), each with a number
    /// of its own.
    static CLOSE_GUARDS: RefCell<HashMap<WindowKey, (u64, CloseGuard)>> =
        RefCell::new(HashMap::new());
    static NEXT_CLOSE_GUARD: Cell<u64> = const { Cell::new(0) };
    /// Handles of open windows, so hosts can report state they poll (position, …).
    static HANDLES: RefCell<HashMap<WindowKey, WindowHandle>> = RefCell::new(HashMap::new());
    static NEXT_KEY: std::cell::Cell<usize> = const { std::cell::Cell::new(1 << 20) };
}

/// The key of the window [`App::run`](crate::App::run) creates.
pub(crate) const MAIN_WINDOW: WindowKey = 0;

fn next_key() -> WindowKey {
    NEXT_KEY.with(|k| {
        let key = k.get();
        k.set(key + 1);
        key
    })
}

/// Tells the window layer which tree window belongs to `key` (the host does this when it makes
/// one).
pub(crate) fn register(key: WindowKey, win: WinId) {
    WINS.with(|w| w.borrow_mut().insert(key, win));
}

/// The tree window registered for `key`.
#[cfg(target_os = "android")]
pub(crate) fn win_of_key(key: WindowKey) -> Option<WinId> {
    WINS.with(|w| w.borrow().get(&key).copied())
}

pub(crate) fn unregister(key: WindowKey) {
    WINS.with(|w| w.borrow_mut().remove(&key));
    crate::widgets::toast::window_closed(key);
    let hooks = ON_CLOSE
        .with(|c| c.borrow_mut().remove(&key))
        .unwrap_or_default();
    for (_, f) in hooks {
        f();
    }
}

type CloseHook = (u64, Box<dyn FnOnce()>);

thread_local! {
    /// What runs when a window closes, by window: see [`on_window_closed`].
    static ON_CLOSE: RefCell<HashMap<WindowKey, Vec<CloseHook>>> = RefCell::new(HashMap::new());
    static NEXT_HOOK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Runs `f` when the window the current component lives in closes (for things that live in
/// owners of their own, such as dialogs, which would outlive it). The returned id takes it
/// back with [`forget_window_closed`].
pub(crate) fn on_window_closed(f: impl FnOnce() + 'static) -> Option<(WindowKey, u64)> {
    let key = current_window_key()?;
    let id = NEXT_HOOK.with(|n| n.replace(n.get() + 1));
    ON_CLOSE.with(|c| {
        c.borrow_mut()
            .entry(key)
            .or_default()
            .push((id, Box::new(f)))
    });
    Some((key, id))
}

/// Takes back a hook of [`on_window_closed`].
pub(crate) fn forget_window_closed(hook: Option<(WindowKey, u64)>) {
    if let Some((key, id)) = hook {
        // (Dropping the closure outside the borrow: it may hold things that end hooks too.)
        let gone = ON_CLOSE.with(|c| {
            let mut c = c.borrow_mut();
            let list = c.get_mut(&key)?;
            let i = list.iter().position(|(i, _)| *i == id)?;
            Some(list.remove(i))
        });
        drop(gone);
    }
}

/// The tree window of the window the current component lives in (the first one that is open
/// when it lives in none).
pub(crate) fn current_win() -> Option<WinId> {
    let key = current_window_key();
    WINS.with(|w| {
        let w = w.borrow();
        match key {
            Some(k) => w.get(&k).copied(),
            None => w.values().min().copied(),
        }
    })
}

/// A function that finds the tree window of the window the current component lives in, for
/// later (the window may not exist while the component is being built).
pub(crate) fn current_win_lazy() -> Rc<dyn Fn() -> Option<WinId>> {
    let key = current_window_key();
    Rc::new(move || {
        WINS.with(|w| {
            let w = w.borrow();
            match key {
                Some(k) => w.get(&k).copied(),
                None => w.values().min().copied(),
            }
        })
    })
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

/// Closes a window the way a host does when nobody handles the close request (tests).
#[cfg(feature = "testing")]
pub(crate) fn queue_close_for_tests(key: WindowKey) {
    queue(WindowOp::Close(key));
}

#[cfg(feature = "testing")]
pub(crate) fn has_pending_ops() -> bool {
    OPS.with(|ops| !ops.borrow().is_empty())
}

/// The user asked to close `key` (e.g. the OS close button). Returns `false` if nobody
/// handles it, in which case the host should just close the window.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn request_close(key: WindowKey) -> bool {
    let guard = CLOSE_GUARDS.with(|g| g.borrow().get(&key).map(|(_, guard)| guard.clone()));
    if let Some(guard) = guard
        // Asked again from inside itself: not before it has answered.
        && !guard.try_borrow_mut().is_ok_and(|mut may_close| {
            deltaui_reactive::batch(|| deltaui_reactive::untrack(&mut *may_close))
        })
    {
        // Kept open: as far as the host goes, that is handled.
        return true;
    }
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
    handle: WindowHandle,
}

/// Reactive state and controls of a window. Get it with [`use_window`].
/// After the window closes, its size and insets are zero, scale is 1, flags
/// are false, and optional properties are absent. See [`Self::is_closed`].
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let win = use_window();
/// let size = text(move || format!("{:.0} × {:.0}", win.width(), win.height()));
/// let compact = button("Compact").on_click(move || win.set_size(400.0, 300.0));
/// # }; }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowHandle {
    key: WindowKey,
    #[cfg(windows)]
    hwnd: Signal<Option<std::num::NonZeroIsize>>,
    size: Signal<Size>,
    scale: Signal<f64>,
    focused: Signal<bool>,
    position: Signal<Option<Point>>,
    maximized: Signal<bool>,
    fullscreen: Signal<bool>,
    monitor: Signal<Option<usize>>,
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
            #[cfg(windows)]
            hwnd: Signal::new(None),
            size: Signal::new(initial_size),
            scale: Signal::new(1.0),
            focused: Signal::new(true),
            position: Signal::new(None),
            maximized: Signal::new(maximized),
            fullscreen: Signal::new(false),
            monitor: Signal::new(None),
            file_hover: Signal::new(false),
            safe_area: Signal::new(Insets::default()),
        }
    }

    /// Whether this window's reactive state has gone away (not reactive).
    pub fn is_closed(&self) -> bool {
        self.size.is_disposed()
    }

    /// The native Win32 window handle (reactive). Windows only.
    ///
    /// The view is built before the OS window exists. Read this in an effect to
    /// receive the handle when it becomes available. Returns `None` before
    /// creation and after close. The window owns the handle. Do not destroy it
    /// or use it after the window closes.
    #[cfg(windows)]
    pub fn hwnd(&self) -> Option<std::num::NonZeroIsize> {
        self.hwnd.try_with(|h| *h).flatten()
    }

    /// The insets the system's bars and cutouts take (reactive). On Android this includes the soft
    /// keyboard. The window's root already pads its content by these insets; padding a page by them
    /// again counts them twice.
    pub fn safe_area(&self) -> Insets {
        self.safe_area.try_with(|v| *v).unwrap_or_default()
    }

    /// Content size in logical pixels.
    pub fn size(&self) -> Size {
        self.size.try_with(|s| *s).unwrap_or(Size::ZERO)
    }

    /// Content width in logical pixels.
    pub fn width(&self) -> f64 {
        self.size().width
    }

    /// Content height in logical pixels.
    pub fn height(&self) -> f64 {
        self.size().height
    }

    /// Physical pixels per logical pixel (e.g. 2.0 on HiDPI screens).
    pub fn scale_factor(&self) -> f64 {
        self.scale.try_with(|s| *s).unwrap_or(1.0)
    }

    /// Whether the window has keyboard focus.
    pub fn is_focused(&self) -> bool {
        self.focused.try_with(|v| *v).unwrap_or_default()
    }

    /// Top-left corner on screen (logical px). `None` where the platform doesn't report
    /// window positions (Wayland, the web).
    pub fn position(&self) -> Option<Point> {
        self.position.try_with(|p| *p).flatten()
    }

    /// Whether the window is maximized.
    pub fn is_maximized(&self) -> bool {
        self.maximized.try_with(|v| *v).unwrap_or_default()
    }

    /// Whether the window is fullscreen.
    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen.try_with(|v| *v).unwrap_or_default()
    }

    /// The monitor the window is on (reactive: it changes when the window is moved to another
    /// one). `None` on the web, on Android and where the platform doesn't say.
    pub fn monitor(&self) -> Option<Monitor> {
        let i = self.monitor.try_with(|m| *m)??;
        MONITORS.with(|m| m.borrow().get(i).cloned())
    }

    /// `true` while files from the OS are dragged over the window.
    pub fn is_file_hovering(&self) -> bool {
        self.file_hover.try_with(|v| *v).unwrap_or_default()
    }

    /// Requests a new content size (logical px).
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

    /// Attaches this native Wayland dialog to an exported XDG portal parent
    /// (`wayland:<handle>`). Call on the UI thread after native window creation.
    /// For the main window, [`crate::on_first_frame`] runs just after its first draw.
    ///
    /// This waits for Wayland round trips to check for rejection. Success means the
    /// compositor accepted the import at that time. The parent can subsequently close
    /// or revoke the export, leaving the dialog independent. Closing the dialog releases
    /// the import. With `modal`, DeltaUI also requests activation where available.
    /// Focus, stacking and actual modality depend on the compositor.
    ///
    /// X11 identifiers and other window systems return [`ParentWindowError::Unsupported`].
    /// On error the caller can close the dialog and fall back to another backend.
    pub fn set_transient_parent(
        &self,
        parent_window: &str,
        modal: bool,
    ) -> Result<(), ParentWindowError> {
        let handle = wayland_handle(parent_window)?;
        #[cfg(all(
            unix,
            not(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "android",
                target_arch = "wasm32"
            ))
        ))]
        {
            if handle_of(self.key) != Some(*self) {
                return Err(ParentWindowError::WindowUnavailable);
            }
            crate::wayland_parent::attach(self.key, handle, modal)
        }
        #[cfg(not(all(
            unix,
            not(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "android",
                target_arch = "wasm32"
            ))
        )))]
        {
            let _ = (handle, modal);
            Err(ParentWindowError::Unsupported)
        }
    }

    /// Allows or forbids resizing by the user.
    pub fn set_resizable(&self, resizable: bool) {
        queue(WindowOp::SetResizable(self.key, resizable));
    }

    /// Switches the blur behind a transparent window on or off.
    pub fn set_blur(&self, blur: bool) {
        queue(WindowOp::SetBlur(self.key, blur));
    }

    /// Makes the window fullscreen on its monitor, or a window again.
    pub fn set_fullscreen(&self, fullscreen: bool) {
        queue(WindowOp::SetFullscreen(self.key, fullscreen));
    }

    /// Shows or hides the system's title bar and borders.
    pub fn set_decorations(&self, decorations: bool) {
        queue(WindowOp::SetDecorations(self.key, decorations));
    }

    /// Keeps the window above or below the others, or neither (see [`WindowOptions::level`]).
    pub fn set_level(&self, level: WindowLevel) {
        queue(WindowOp::SetLevel(self.key, level));
    }

    /// Changes the window's icon (`None`: the default one).
    pub fn set_icon(&self, icon: Option<WindowIcon>) {
        queue(WindowOp::SetIcon(self.key, icon));
    }

    /// Lets the user move the window with the pointer that is pressed now: call it from the
    /// press of your own title bar (`on_press`), for a window without
    /// [decorations](WindowOptions::decorations). The system moves the window until the button
    /// is released.
    pub fn start_drag(&self) {
        queue(WindowOp::StartDrag(self.key));
    }

    /// Like [`start_drag`](Self::start_drag), but resizes the window from `edge`: for the
    /// borders of a window without decorations.
    pub fn start_resize(&self, edge: ResizeEdge) {
        queue(WindowOp::StartResize(self.key, edge));
    }

    /// Changes the window title.
    pub fn set_title(&self, title: impl Into<String>) {
        queue(WindowOp::SetTitle(self.key, title.into()));
    }

    /// Asks `may_close` whenever the window is about to close, through its close button, the
    /// system or [`close`](Self::close). The window stays open while it answers `false`, so an
    /// app can first ask the user, and then call `close` again with `may_close` answering
    /// `true`. The last call counts, and it ends with the component that made it. Only the
    /// desktop asks: phones and the web close windows without asking.
    ///
    /// ```no_run
    /// # use deltaui::prelude::*;
    /// # use deltaui::*;
    /// # fn main() { let _ = {
    /// let window = use_window();
    /// let saved = signal(false);
    /// window.on_close_request(move || {
    ///     if !saved.get() {
    ///         toast("Save first");
    ///     }
    ///     saved.get()
    /// });
    /// # }; }
    /// ```
    pub fn on_close_request(&self, may_close: impl FnMut() -> bool + 'static) {
        let key = self.key;
        let number = NEXT_CLOSE_GUARD.with(|n| n.replace(n.get() + 1));
        CLOSE_GUARDS.with(|g| {
            g.borrow_mut()
                .insert(key, (number, Rc::new(RefCell::new(may_close))))
        });
        deltaui_reactive::on_cleanup(move || {
            CLOSE_GUARDS.with(|g| {
                let mut guards = g.borrow_mut();
                // Not one that took its place.
                if guards.get(&key).is_some_and(|(n, _)| *n == number) {
                    guards.remove(&key);
                }
            });
        });
    }

    /// Closes the window, like its close button. For the main window this quits the app.
    pub fn close(&self) {
        if !request_close(self.key) {
            queue(WindowOp::Close(self.key));
        }
    }

    // Host side

    #[cfg(windows)]
    pub(crate) fn report_hwnd(&self, hwnd: Option<std::num::NonZeroIsize>) {
        self.hwnd.try_set_if_changed(hwnd);
    }

    pub(crate) fn report_resized(&self, size: Size, scale: f64) {
        // Size subscribers can close the window synchronously.
        deltaui_reactive::batch(|| {
            self.size.try_set_if_changed(size);
            self.scale.try_set_if_changed(scale);
        });
    }

    /// Whether the insets differ from the ones before.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn report_safe_area(&self, insets: Insets) -> bool {
        let (changed, grew) = self
            .safe_area
            .try_with_untracked(|old| (*old != insets, insets.bottom > old.bottom))
            .unwrap_or_default();
        self.safe_area.try_set_if_changed(insets);
        // The keyboard came up (or got taller): the focused field goes above it once the
        // window's content has been laid out in the room that is left (set after the insets,
        // whose effects may lay out on the way).
        if grew {
            with_tree(|t| t.reveal_focus_after_layout = true);
        }
        changed
    }

    pub(crate) fn report_focus(&self, focused: bool) {
        deltaui_reactive::batch(|| {
            if self.focused.try_set_if_changed(focused).is_some() {
                crate::system::report_window_focus(self.key, focused);
            }
        });
    }

    pub(crate) fn report_position(&self, position: Option<Point>) {
        self.position.try_set_if_changed(position);
    }

    pub(crate) fn report_file_hover(&self, hovering: bool) {
        self.file_hover.try_set_if_changed(hovering);
    }

    pub(crate) fn report_maximized(&self, maximized: bool) {
        self.maximized.try_set_if_changed(maximized);
    }

    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) fn report_fullscreen(&self, fullscreen: bool) {
        self.fullscreen.try_set_if_changed(fullscreen);
    }

    /// The index in [`monitors`] of the window's monitor.
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) fn report_monitor(&self, monitor: Option<usize>) {
        self.monitor.try_set_if_changed(monitor);
    }
}

/// The window the current component lives in.
///
/// # Panics
///
/// Panics outside of a window (e.g. in a test without a harness).
#[track_caller]
pub fn use_window() -> WindowHandle {
    try_use_window().expect("use_window() must be called inside a window's component tree")
}

/// The current window if the caller is inside a live window scope.
pub fn try_use_window() -> Option<WindowHandle> {
    current_window_handle().filter(|h| !h.is_closed())
}

/// The current window's safe area, or none (zero) outside a window. Not reactive: for
/// overlays that are built when they open.
pub(crate) fn safe_area_now() -> Insets {
    use_context::<WindowContext>()
        .map(|ctx| deltaui_reactive::untrack(|| ctx.handle.safe_area()))
        .unwrap_or_default()
}

/// Handle of an open window, for hosts reporting polled state.
pub(crate) fn handle_of(key: WindowKey) -> Option<WindowHandle> {
    HANDLES.with(|h| h.borrow().get(&key).copied())
}

/// `px`, but at most the room `window` has: its width less the system bars and `margin` on both
/// sides. Read inside a style, it follows the window. Without a window: `px`.
pub(crate) fn fit_width(window: Option<WindowHandle>, px: f64, margin: f64) -> f64 {
    let Some(window) = window else { return px };
    let bars = window.safe_area();
    px.min(window.width() - bars.left - bars.right - 2.0 * margin)
        .max(MIN_FIT)
}

/// Like [`fit_width`], for a height.
pub(crate) fn fit_height(window: Option<WindowHandle>, px: f64, margin: f64) -> f64 {
    let Some(window) = window else { return px };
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

/// Runs the returned function to provide the current window context again, e.g. in a new root
/// owner that should still belong to this window.
pub(crate) fn capture_window_context() -> impl Fn() + Clone {
    // Outside every window (a task started from app setup), the main window is the best guess.
    let ctx = use_context::<WindowContext>().or_else(|| {
        HANDLES
            .with(|h| h.borrow().get(&MAIN_WINDOW).copied())
            .map(|handle| WindowContext {
                key: MAIN_WINDOW,
                handle,
            })
    });
    move || {
        if let Some(ctx) = ctx.clone() {
            deltaui_reactive::provide_context(ctx);
        }
    }
}

/// Whether this platform draws [custom decorations](WindowOptions::custom_decorations) (the others
/// keep the system's).
pub(crate) const CUSTOM_DECORATIONS: bool = cfg!(windows);

/// Builds a window's root: provides the window context and builds `content`. The caller makes
/// the tree window from the returned element and calls [`attach`].
pub(crate) fn build_root<V: View>(
    key: WindowKey,
    initial_size: (f64, f64),
    maximized: bool,
    frame: Option<crate::decorations::Frame>,
    content: impl FnOnce() -> V,
) -> (Element, WindowHandle) {
    let handle = WindowHandle::new(key, Size::from(initial_size), maximized);
    provide_context(WindowContext { key, handle });
    HANDLES.with(|h| h.borrow_mut().insert(key, handle));
    on_cleanup(move || {
        HANDLES.with(|h| h.borrow_mut().remove(&key));
    });
    let content = content().build();
    let content = match frame {
        Some(frame) => crate::decorations::frame(frame, content),
        None => content,
    };
    // On Android the system bars and the keyboard cover part of the window: keep the content out.
    #[cfg(target_os = "android")]
    let content = {
        use taffy::prelude::*;
        let root = crate::tree::with_tree(|t| {
            let root = t.new_box(taffy::Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::STRETCH,
                size: taffy::Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..Default::default()
            });
            t.add_child(root, content.id());
            t.set_base(content.id(), |s| {
                s.flex_grow = 1.0;
                s.flex_shrink = 1.0;
                s.min_size = taffy::Size {
                    width: length(0.0),
                    height: length(0.0),
                };
            });
            root
        });
        deltaui_reactive::Effect::new(move || {
            let b = handle.safe_area();
            crate::tree::with_tree(|t| {
                if t.exists(root) {
                    t.set_base(root, move |s| {
                        s.padding = taffy::Rect {
                            left: length(b.left as f32),
                            right: length(b.right as f32),
                            top: length(b.top as f32),
                            bottom: length(b.bottom as f32),
                        };
                    });
                }
            });
        });
        Element::new(root)
    };
    (content, handle)
}

/// Closes the window the current component lives in (like pressing its close button).
/// In the main window this quits the app.
pub fn close_window() {
    // Inside a panel that stands in for a window (web, Android): close the panel.
    if let Some(PanelClose(open)) = use_context::<PanelClose>() {
        open.set(false);
        return;
    }
    let Some(key) = current_window_key() else {
        return;
    };
    if !request_close(key) {
        queue(WindowOp::Close(key));
    }
}

// --- MARK: View

/// The title bar of a window without [decorations](WindowOptions::decorations): pressing it
/// moves the window, a double press maximizes or restores it, as system title bars do. On the
/// web and on phones, where windows don't move, it does nothing.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// window_drag_area(row((text("My tool").bold(), spacer(), button("×").on_click(close_window))))
/// # }; }
/// ```
pub fn window_drag_area<V: View>(child: V) -> crate::Gestures<V> {
    use deltaui_reactive::Instant;
    use std::cell::Cell;
    let win = use_window();
    let last_press: Cell<Option<Instant>> = Cell::new(None);
    crate::Gestures::new(child).on_press(move |_| {
        let now = Instant::now();
        // The system takes the pointer when a move starts, so the release of the first press may
        // never arrive: a double press is two presses in a short time.
        let double = last_press
            .replace(Some(now))
            .is_some_and(|t| now.duration_since(t).as_millis() < 400);
        if double {
            last_press.set(None);
            win.set_maximized(!win.is_maximized());
        } else {
            win.start_drag();
        }
    })
}

/// A separate window, open while `open` is `true`. Place it anywhere in your view tree
/// (it takes no space); its content shares the surrounding component's state.
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub fn window<V: View>(
    open: Signal<bool>,
    options: WindowOptions,
    content: impl Fn() -> V + 'static,
) -> WindowView {
    let window = os_window(open, options, content);
    WindowView::new(move || window)
}

crate::view::element_view!(
    /// A window; see [`window`].
    WindowView
);

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn os_window<V: View>(
    open: Signal<bool>,
    options: WindowOptions,
    content: impl Fn() -> V + 'static,
) -> Element {
    let parent = Owner::current();
    let parent_window = current_window_key();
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
    on_cleanup(close.clone());

    // A modal window dims the window it belongs to, which takes no input meanwhile (see
    // `modal_over` in the desktop host): a scrim over its content, fading in and out.
    if options.attrs.modal {
        let _ = crate::widgets::overlay::layer_view(
            open,
            || crate::widgets::overlay::OverlaySpec {
                passive: true,
                ..Default::default()
            },
            Rc::new(|| {
                crate::view::View::build(crate::widgets::container(crate::widgets::empty()).style(
                    |s| {
                        s.fill_width()
                            .fill_height()
                            .background(crate::theme::theme().scrim_color())
                    },
                ))
            }),
        );
    }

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
            let key = next_key();
            let owner = match parent {
                Some(p) if !p.is_disposed() => p.with(Owner::new),
                _ => Owner::new_root(),
            };
            let options = options.clone();
            let (root, title) = owner.with(|| {
                let title_fn = options.title.clone();
                let frame = options
                    .attrs
                    .custom_decorations
                    .then(|| crate::decorations::Frame {
                        title: title_fn.clone(),
                        icon: options.attrs.icon.clone(),
                        resizable: options.attrs.resizable,
                    });
                let (root, _) = build_root(
                    key,
                    options.attrs.size,
                    options.attrs.maximized,
                    frame.filter(|_| CUSTOM_DECORATIONS),
                    &content,
                );
                let title = title_fn();
                // The title follows its signals.
                Effect::new(move || queue(WindowOp::SetTitle(key, title_fn())));
                (root.id(), title)
            });
            CLOSE_HANDLERS.with(|h| {
                h.borrow_mut().insert(key, Rc::new(move || open.set(false)));
            });
            let mut attrs = options.attrs.clone();
            if attrs.custom_decorations && CUSTOM_DECORATIONS {
                attrs.decorations = false;
            }
            attrs.parent = parent_window.filter(|_| attrs.modal);
            queue(WindowOp::Open {
                key,
                title,
                attrs,
                root,
            });
            *current.borrow_mut() = Some((key, owner));
        });
    });
    // Out of the flow: no size, and no gap of a row or column around it either.
    let placeholder = crate::view::View::build(crate::widgets::empty());
    crate::tree::with_tree(|t| {
        t.set_base(placeholder.id(), |s| s.position = taffy::Position::Absolute)
    });
    placeholder
}

/// On the web and on Android there are no OS windows: the window is shown as a floating panel
/// with a title bar and a close button (kept inside the app's window, and closed by Back).
///
/// The panel lives in the app's window: [`use_window`] in it is that window, and
/// [`close_window`] closes the panel. The size is the one asked for, as far as the screen has room;
/// the content scrolls when it is taller.
#[cfg(any(target_arch = "wasm32", target_os = "android"))]
pub fn window<V: View>(
    open: Signal<bool>,
    options: WindowOptions,
    content: impl Fn() -> V + 'static,
) -> WindowView {
    window_panel(open, options, content)
}

/// The height of a panel's title bar (padding and the close button).
#[cfg(any(target_arch = "wasm32", target_os = "android", feature = "testing"))]
const PANEL_TITLE_BAR: f64 = 52.0;

/// Closes the floating panel that stands in for a window (see [`window`] on the web).
#[derive(Clone)]
struct PanelClose(Signal<bool>);

/// [`window`] as a floating panel over the app, as on the web and Android (public for tests).
#[cfg(any(target_arch = "wasm32", target_os = "android", feature = "testing"))]
#[doc(hidden)]
pub fn window_panel<V: View>(
    open: Signal<bool>,
    options: WindowOptions,
    content: impl Fn() -> V + 'static,
) -> WindowView {
    let panel = window_panel_element(open, options, content);
    WindowView::new(move || panel)
}

#[cfg(any(target_arch = "wasm32", target_os = "android", feature = "testing"))]
fn window_panel_element<V: View>(
    open: Signal<bool>,
    options: WindowOptions,
    content: impl Fn() -> V + 'static,
) -> Element {
    use crate::widgets::*;
    let options = Rc::new(options);
    let content = Rc::new(content);
    crate::view::View::build(modal(open, move || {
        provide_context(PanelClose(open));
        let window = current_window_handle();
        let (width, height) = options.attrs.size;
        let title = options.title.clone();
        let content = content.clone();
        column((
            row((
                text(move || title())
                    .bold()
                    .ellipsis()
                    .style(|s| dialog_title_style(s.min_width(0.0)))
                    .flex(1.0),
                icon_button(Icon::Close, "Close").on_click(move || open.set(false)),
            ))
            .style(|s| {
                s.padding_each(
                    crate::space(8.0),
                    crate::space(8.0),
                    crate::space(8.0),
                    crate::space(16.0),
                )
            }),
            scroll(content()).flex(1.0),
        ))
        .style(move |s| {
            dialog_style(
                // The size asked for is the content's, as for a window; the title bar comes on top.
                s.width(fit_width(window, width, 16.0)).height(fit_height(
                    window,
                    height + PANEL_TITLE_BAR,
                    16.0,
                )),
            )
        })
    }))
}

/// Shows or hides the system's status and navigation bar (Android; nothing elsewhere). Hidden bars
/// come back for a moment with a swipe from the screen edge. The window's
/// [safe area](WindowHandle::safe_area) follows: it is 0 at an edge whose bar is hidden (a camera
/// cutout still counts). Android drops the setting when the app goes to the background; deltaui
/// applies it again when the app returns.
pub fn set_system_bars_visible(status: bool, navigation: bool) {
    #[cfg(target_os = "android")]
    crate::android::set_system_bars_visible(status, navigation);
    #[cfg(not(target_os = "android"))]
    let _ = (status, navigation);
}
