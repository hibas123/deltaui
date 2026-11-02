//! Keyboard shortcuts and app-wide key handling.
//!
//! The app's root widget ([`AppRoot`]) sees every key press that no widget handled (and
//! all key presses while nothing is focused). Shortcuts registered with [`on_shortcut`]
//! belong to the current component and are removed with it.

use std::any::TypeId;
use std::cell::RefCell;
use std::rc::Rc;

use deltaui_reactive::{batch, on_cleanup};
use masonry::accesskit::{Node, Role};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, ChildrenIds, ComposeCtx, EventCtx, KeyboardEvent, LayoutCtx, MeasureCtx, Modifiers,
    NewWidget, PaintCtx, PropertiesMut, PropertiesRef, RegisterCtx, TextEvent, UpdateCtx, Widget,
    WidgetMut, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Size};
use masonry::layout::{LenReq, Length};

// --- MARK: Root widget

/// Window-level events reported by [`AppRoot`].
#[derive(Debug)]
pub(crate) enum RootEvent {
    /// A key press nobody handled.
    Key(KeyboardEvent),
    /// The window's content size (logical px) or scale factor changed.
    Resized { size: Size, scale: f64 },
    /// The window gained or lost focus.
    Focus(bool),
}

/// The root of every deltaui window: lays out its child and reports window events
/// (unhandled keys, size, focus).
pub(crate) struct AppRoot {
    child: WidgetPod<dyn Widget>,
    size: Size,
    reported: Option<(Size, f64)>,
    /// Space the system's bars and cutouts take (logical px); the child lies inside.
    insets: crate::window::Insets,
}

impl AppRoot {
    pub(crate) fn new(child: NewWidget<dyn Widget>) -> Self {
        Self {
            child: child.to_pod(),
            size: Size::ZERO,
            reported: None,
            insets: Default::default(),
        }
    }

    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn set_insets(this: &mut WidgetMut<'_, Self>, insets: crate::window::Insets) {
        if this.widget.insets != insets {
            this.widget.insets = insets;
            this.ctx.request_layout();
        }
    }
}

impl Widget for AppRoot {
    type Action = RootEvent;

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        match event {
            TextEvent::Keyboard(key) if key.state == KeyState::Down && !ctx.is_handled() => {
                ctx.submit_action::<RootEvent>(RootEvent::Key(key.clone()));
            }
            TextEvent::WindowFocusChange(focused) => {
                ctx.submit_action::<RootEvent>(RootEvent::Focus(*focused));
            }
            _ => {}
        }
    }

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.child);
    }

    fn property_changed(&mut self, _: &mut UpdateCtx<'_>, _: TypeId) {}

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        _: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        ctx.redirect_measurement(&mut self.child, axis, cross_length)
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        self.size = size;
        let i = self.insets;
        let inner = Size::new(
            (size.width - i.left - i.right).max(0.0),
            (size.height - i.top - i.bottom).max(0.0),
        );
        ctx.run_layout(&mut self.child, inner);
        ctx.place_child(&mut self.child, Point::new(i.left, i.top));
        ctx.derive_baselines(&self.child);
    }

    fn compose(&mut self, ctx: &mut ComposeCtx<'_>) {
        // Report size changes here: unlike layout, compose knows the scale factor.
        let current = (self.size, ctx.scale_factor());
        if self.reported != Some(current) {
            self.reported = Some(current);
            ctx.submit_action::<RootEvent>(RootEvent::Resized {
                size: current.0,
                scale: current.1,
            });
        }
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.child.id()])
    }
}

/// Wraps the app's root element and registers the key dispatcher on it.
/// Returns the new root widget; hosts should make it the focus fallback.
pub(crate) fn wrap_root(child: NewWidget<dyn Widget>) -> NewWidget<AppRoot> {
    let root = NewWidget::new(AppRoot::new(child));
    crate::bridge::on_typed_action::<RootEvent>(root.id(), |event| {
        if let RootEvent::Key(key) = event {
            dispatch(key);
        }
    });
    root
}

// --- MARK: Shortcuts

/// A key combination, e.g. `Shortcut::cmd_or_ctrl("s")` or `Shortcut::key(NamedKey::Escape)`.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortcut {
    key: Key,
    modifiers: Modifiers,
    /// Ctrl on Windows/Linux/web, Cmd on macOS.
    primary: bool,
}

impl Shortcut {
    /// A key without modifiers.
    pub fn key(key: impl Into<ShortcutKey>) -> Self {
        Self {
            key: key.into().0,
            modifiers: Modifiers::empty(),
            primary: false,
        }
    }

    /// Ctrl+key on Windows/Linux/web, Cmd+key on macOS.
    pub fn cmd_or_ctrl(key: impl Into<ShortcutKey>) -> Self {
        Self {
            primary: true,
            ..Self::key(key)
        }
    }

    /// Ctrl + key on every platform (prefer [`cmd_or_ctrl`](Self::cmd_or_ctrl) for app commands).
    pub fn ctrl(key: impl Into<ShortcutKey>) -> Self {
        Self::key(key).with(Modifiers::CONTROL)
    }

    /// Alt (Option on macOS) + key.
    pub fn alt(key: impl Into<ShortcutKey>) -> Self {
        Self::key(key).with(Modifiers::ALT)
    }

    /// Adds Shift.
    pub fn shift(self) -> Self {
        self.with(Modifiers::SHIFT)
    }

    /// Adds more modifier keys.
    pub fn with(mut self, modifiers: Modifiers) -> Self {
        self.modifiers |= modifiers;
        self
    }

    fn matches(&self, event: &KeyboardEvent) -> bool {
        let mut wanted = self.modifiers;
        if self.primary {
            wanted |= if cfg!(target_os = "macos") {
                Modifiers::META
            } else {
                Modifiers::CONTROL
            };
        }
        let relevant = Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT | Modifiers::META;
        if event.modifiers & relevant != wanted {
            return false;
        }
        match (&self.key, &event.key) {
            (Key::Character(a), Key::Character(b)) => a.eq_ignore_ascii_case(b),
            (a, b) => a == b,
        }
    }
}

/// The usual notation: `Ctrl+Shift+S` (`⌘⇧S` on macOS). Shown by menu items.
impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mac = cfg!(target_os = "macos");
        let mut modifiers = self.modifiers;
        if self.primary {
            modifiers |= if mac {
                Modifiers::META
            } else {
                Modifiers::CONTROL
            };
        }
        let names: [(Modifiers, &str, &str); 4] = [
            (Modifiers::CONTROL, "Ctrl+", "⌃"),
            (Modifiers::ALT, "Alt+", "⌥"),
            (Modifiers::SHIFT, "Shift+", "⇧"),
            (Modifiers::META, "Super+", "⌘"),
        ];
        for (modifier, name, symbol) in names {
            if modifiers.contains(modifier) {
                f.write_str(if mac { symbol } else { name })?;
            }
        }
        match &self.key {
            Key::Character(c) => f.write_str(&c.to_uppercase()),
            Key::Named(NamedKey::ArrowUp) => f.write_str("↑"),
            Key::Named(NamedKey::ArrowDown) => f.write_str("↓"),
            Key::Named(NamedKey::ArrowLeft) => f.write_str("←"),
            Key::Named(NamedKey::ArrowRight) => f.write_str("→"),
            Key::Named(NamedKey::Escape) => f.write_str("Esc"),
            Key::Named(NamedKey::Delete) => f.write_str("Del"),
            Key::Named(named) => write!(f, "{named:?}"),
        }
    }
}

/// A key for a [`Shortcut`]: a character (`"s"`) or a named key (`NamedKey::Escape`).
pub struct ShortcutKey(Key);

impl From<&str> for ShortcutKey {
    fn from(c: &str) -> Self {
        Self(Key::Character(c.into()))
    }
}

impl From<char> for ShortcutKey {
    fn from(c: char) -> Self {
        Self(Key::Character(c.to_string()))
    }
}

impl From<NamedKey> for ShortcutKey {
    fn from(key: NamedKey) -> Self {
        Self(Key::Named(key))
    }
}

type KeyHandler = Rc<RefCell<dyn FnMut(&KeyboardEvent) -> bool>>;

// --- MARK: Key capture

type Capture = Rc<dyn Fn(NamedKey, Modifiers) -> bool>;

thread_local! {
    static CAPTURES: RefCell<Vec<Capture>> = const { RefCell::new(Vec::new()) };
}

/// While the current component exists, `f` sees navigation keys (arrows, Enter, Escape,
/// Tab, Home/End, Page Up/Down, Backspace) *before* the focused widget; returning `true` consumes
/// the key. Used by popups that are driven from a text field (combobox suggestions).
pub(crate) fn capture_keys(f: impl Fn(NamedKey, Modifiers) -> bool + 'static) {
    let owner = deltaui_reactive::Owner::current();
    let capture: Capture = Rc::new(move |key, modifiers| match owner {
        Some(owner) if !owner.is_disposed() => owner.with(|| f(key, modifiers)),
        _ => f(key, modifiers),
    });
    let registered = capture.clone();
    CAPTURES.with(|c| c.borrow_mut().push(capture));
    on_cleanup(move || {
        CAPTURES.with(|c| c.borrow_mut().retain(|x| !Rc::ptr_eq(x, &registered)));
    });
}

/// Called by the backends for key presses before dispatching them: `true` if captured.
pub(crate) fn captured(key: NamedKey, modifiers: Modifiers) -> bool {
    use NamedKey::*;
    if !matches!(
        key,
        ArrowUp
            | ArrowDown
            | ArrowLeft
            | ArrowRight
            | Enter
            | Escape
            | Tab
            | Home
            | End
            | PageUp
            | PageDown
            | Backspace
    ) {
        return false;
    }
    let captures: Vec<Capture> = CAPTURES.with(|c| c.borrow().clone());
    batch(|| captures.iter().rev().any(|f| f(key, modifiers)))
}

thread_local! {
    static HANDLERS: RefCell<Vec<KeyHandler>> = const { RefCell::new(Vec::new()) };
}

/// Calls `f` when `shortcut` is pressed and no focused widget handled the key.
/// The shortcut is active while the current component exists.
pub fn on_shortcut(shortcut: Shortcut, mut f: impl FnMut() + 'static) {
    on_key(move |event| {
        if shortcut.matches(event) {
            f();
            true
        } else {
            false
        }
    });
}

/// Low-level: sees every unhandled key press. Return `true` to stop later handlers.
/// Handlers registered later (deeper in the tree) run first.
pub fn on_key(mut f: impl FnMut(&KeyboardEvent) -> bool + 'static) {
    let owner = deltaui_reactive::Owner::current();
    let handler: KeyHandler = Rc::new(RefCell::new(move |event: &KeyboardEvent| match owner {
        Some(owner) if !owner.is_disposed() => owner.with(|| f(event)),
        _ => f(event),
    }));
    let registered = handler.clone();
    HANDLERS.with(|h| h.borrow_mut().push(handler));
    on_cleanup(move || {
        HANDLERS.with(|h| h.borrow_mut().retain(|x| !Rc::ptr_eq(x, &registered)));
    });
}

fn dispatch(event: &KeyboardEvent) {
    let handlers: Vec<_> = HANDLERS.with(|h| h.borrow().clone());
    let mut consumed = false;
    batch(|| {
        for handler in handlers.iter().rev() {
            if (handler.borrow_mut())(event) {
                consumed = true;
                break;
            }
        }
    });
    if !consumed && matches!(event.key, Key::Named(NamedKey::Escape)) {
        // Nothing wanted this Escape: on Android that's the system's Back button reaching the
        // app's root (the host then moves the app to the background).
        ESCAPE_UNHANDLED.with(|e| e.set(true));
    }
}

thread_local! {
    static ESCAPE_UNHANDLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the last Escape key press went unhandled by the whole app (reset by the call).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn take_escape_unhandled() -> bool {
    ESCAPE_UNHANDLED.with(|e| e.replace(false))
}
