//! Keyboard shortcuts and app-wide key handling.
//!
//! The app's root widget ([`AppRoot`]) sees every key press that no widget handled (and
//! all key presses while nothing is focused). Shortcuts registered with [`on_shortcut`]
//! belong to the current component and are removed with it.

use std::any::TypeId;
use std::cell::RefCell;
use std::rc::Rc;

use masonry::accesskit::{Node, Role};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, ChildrenIds, EventCtx, KeyboardEvent, LayoutCtx, MeasureCtx, Modifiers, NewWidget,
    PaintCtx, PropertiesMut, PropertiesRef, RegisterCtx, TextEvent, UpdateCtx, Widget, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Size};
use masonry::layout::{LenReq, Length};
use nativegui_reactive::{batch, on_cleanup};

// --- MARK: Root widget

/// Emitted by [`AppRoot`] for key presses nobody handled.
#[derive(Debug)]
pub(crate) struct UnhandledKey(pub KeyboardEvent);

/// The root of every nativegui window: lays out its child and reports unhandled keys.
pub(crate) struct AppRoot {
    child: WidgetPod<dyn Widget>,
}

impl AppRoot {
    pub(crate) fn new(child: NewWidget<dyn Widget>) -> Self {
        Self {
            child: child.to_pod(),
        }
    }
}

impl Widget for AppRoot {
    type Action = UnhandledKey;

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        if let TextEvent::Keyboard(key) = event
            && key.state == KeyState::Down
            && !ctx.is_handled()
        {
            ctx.submit_action::<UnhandledKey>(UnhandledKey(key.clone()));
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
        ctx.run_layout(&mut self.child, size);
        ctx.place_child(&mut self.child, Point::ORIGIN);
        ctx.derive_baselines(&self.child);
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
    crate::bridge::on_typed_action::<UnhandledKey>(root.id(), |key| dispatch(&key.0));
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

    pub fn ctrl(key: impl Into<ShortcutKey>) -> Self {
        Self::key(key).with(Modifiers::CONTROL)
    }

    pub fn alt(key: impl Into<ShortcutKey>) -> Self {
        Self::key(key).with(Modifiers::ALT)
    }

    /// Adds Shift.
    pub fn shift(self) -> Self {
        self.with(Modifiers::SHIFT)
    }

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
    let owner = nativegui_reactive::Owner::current();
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
    batch(|| {
        for handler in handlers.iter().rev() {
            if (handler.borrow_mut())(event) {
                break;
            }
        }
    });
}
