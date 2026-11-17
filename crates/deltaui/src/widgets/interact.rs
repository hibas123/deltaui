//! A generic interactive behavior for any view: the building block of menu items, tabs, table
//! and tree rows, tooltips and context-menu areas.
//!
//! It reports what happens to a node and its subtree as [`InteractAction`]s; the views decide
//! what that means. The node keeps its own style.

use deltaui_reactive::Instant;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use accesskit::Role;
use kurbo::Point;
use ui_events::keyboard::Modifiers;
use ui_events::keyboard::{Key, KeyState, NamedKey};

use crate::tree::*;
use crate::view::Element;

const LONG_PRESS: Duration = Duration::from_millis(500);
const TOUCH_SLOP: f64 = 8.0;
const MULTI_CLICK: Duration = Duration::from_millis(450);

/// A navigation key pressed while an interactive node had focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKey {
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
}

/// What happened to an interactive node.
#[derive(Clone, Debug, PartialEq)]
pub enum InteractAction {
    /// Clicked or tapped (with the click count: 1, 2 for a double click, …), or activated by
    /// Enter, Space or a screen reader (count 0).
    Activate(u8),
    /// Context menu requested: right click, long press on touch, the Menu key or
    /// Shift+F10.
    ContextMenu {
        /// Where to open it, in window coordinates.
        at: Point,
        /// Requested with the keyboard (or a screen reader).
        keyboard: bool,
    },
    /// A pointer button went down somewhere in the subtree.
    Press,
    /// The pointer entered (`true`) or left (`false`) the subtree.
    Hover(bool),
    /// Keyboard focus entered (`true`) or left (`false`) the subtree.
    FocusWithin(bool),
    /// The node itself gained (`true`) or lost (`false`) focus.
    Focus(bool),
    /// A navigation key, if [`InteractFlags::nav_keys`] is set.
    Nav(NavKey),
    /// Escape, if [`InteractFlags::escape`] is set.
    Escape,
    /// Text typed while focused, if [`InteractFlags::type_ahead`] is set (jump to an option).
    Typed(String),
    /// Like [`Activate`](Self::Activate), with the modifier keys held (instead of
    /// `Activate`, if [`InteractFlags::modifiers`] is set): Ctrl/Shift+click selection.
    ActivateWith(u8, Modifiers),
    /// Like [`Nav`](Self::Nav), with modifiers (Shift+arrows extend a selection), if
    /// [`InteractFlags::modifiers`] is set.
    NavWith(NavKey, Modifiers),
    /// Ctrl+A (Cmd+A on macOS), if [`InteractFlags::modifiers`] is set.
    SelectAll,
}

/// Which behaviors an interactive node has.
#[derive(Clone, Copy, Debug, Default)]
pub struct InteractFlags {
    /// Can be focused (Tab, click).
    pub focusable: bool,
    /// Pressing it leaves the focus where it is (toolbars acting on a text field).
    pub keep_focus: bool,
    /// Reports [`InteractAction::Activate`].
    pub activate: bool,
    /// Takes focus when hovered (menu items).
    pub focus_on_hover: bool,
    /// Reports [`InteractAction::ContextMenu`].
    pub context_menu: bool,
    /// Reports [`InteractAction::Hover`], [`InteractAction::FocusWithin`] and
    /// [`InteractAction::Press`].
    pub watch: bool,
    /// Reports [`InteractAction::Nav`] (and handles those keys).
    pub nav_keys: bool,
    /// Reports [`InteractAction::Escape`] (and handles it).
    pub escape: bool,
    /// Reports [`InteractAction::Typed`] for printable keys (and handles them).
    pub type_ahead: bool,
    /// Reports clicks and navigation keys with modifiers ([`InteractAction::ActivateWith`],
    /// [`InteractAction::NavWith`], [`InteractAction::SelectAll`]): multi-selection.
    pub modifiers: bool,
}

/// Accessibility state of an interactive node.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InteractState {
    /// Selected (tabs, rows).
    pub selected: Option<bool>,
    /// Checked (check menu items).
    pub checked: Option<bool>,
    /// Expanded (tree items, submenu items).
    pub expanded: Option<bool>,
    /// Nesting level, starting at 1 (tree items).
    pub level: Option<usize>,
    /// Opens a menu (submenu items, menu buttons).
    pub has_popup: bool,
    /// Text for screen readers (tooltips, form errors).
    pub description: Option<String>,
    /// Name for screen readers (form field labels).
    pub label: Option<String>,
}

/// Applies the accessible state of a node (the label; the rest has no use without a screen
/// reader).
pub(crate) fn set_state(node: taffy::NodeId, state: &InteractState) {
    with_tree(|t| {
        if !t.exists(node) {
            return;
        }
        if let Some(l) = state.label.as_deref() {
            t.set_label(node, Some(Rc::from(l)));
        }
        t.set_a11y(
            node,
            crate::tree::A11yState {
                checked: state.checked,
                selected: state.selected,
                expanded: state.expanded,
                level: state.level,
                has_popup: state.has_popup,
                description: state.description.clone(),
                numeric: None,
                live: None,
            },
        );
    });
}

fn nav_key(key: &Key) -> Option<NavKey> {
    Some(match key {
        Key::Named(NamedKey::ArrowUp) => NavKey::Up,
        Key::Named(NamedKey::ArrowDown) => NavKey::Down,
        Key::Named(NamedKey::ArrowLeft) => NavKey::Left,
        Key::Named(NamedKey::ArrowRight) => NavKey::Right,
        Key::Named(NamedKey::Home) => NavKey::Home,
        Key::Named(NamedKey::End) => NavKey::End,
        Key::Named(NamedKey::PageUp) => NavKey::PageUp,
        Key::Named(NamedKey::PageDown) => NavKey::PageDown,
        _ => return None,
    })
}

fn modifiers_of(p: &Ptr) -> Modifiers {
    let mut m = Modifiers::empty();
    if p.shift {
        m |= Modifiers::SHIFT;
    }
    if p.ctrl {
        m |= Modifiers::CONTROL;
    }
    if p.alt {
        m |= Modifiers::ALT;
    }
    if p.meta {
        m |= Modifiers::META;
    }
    m
}

/// Makes `child`'s node interactive. `on` receives what happens to it.
pub(crate) fn interact(
    child: Element,
    role: Role,
    flags: InteractFlags,
    state: InteractState,
    on: impl FnMut(&InteractAction) + 'static,
) -> Element {
    let node = child.id;
    let on = Rc::new(RefCell::new(on));
    let owner = deltaui_reactive::Owner::current();
    let send: Rc<dyn Fn(InteractAction)> = {
        let on = on.clone();
        Rc::new(move |a: InteractAction| {
            // The node outlives its component for a moment (removal reports focus and hover
            // leaving): by then its signals are gone.
            if owner.is_some_and(|o| o.is_disposed()) {
                return;
            }
            // A handler can cause its own reentry (opening a menu while one is closing).
            if let Ok(mut f) = on.try_borrow_mut() {
                f(&a);
            }
        })
    };
    set_state(node, &state);
    // Press modifiers and click count, read when the click arrives.
    let last_press: Rc<Cell<(Modifiers, u8)>> = Rc::new(Cell::new((Modifiers::empty(), 1)));
    let clicks: Rc<Cell<Option<(Instant, Point, u8)>>> = Rc::new(Cell::new(None));
    let long_fired = Rc::new(Cell::new(false));
    let press_id = Rc::new(Cell::new(0u32));

    with_tree(|t| {
        t.set_interactive(node);
        // A generic wrapper doesn't take over the role of what it wraps (a text input).
        if role != Role::GenericContainer || t.role_of(node).is_none() {
            t.set_role(node, role);
        }
        if flags.focusable {
            t.set_focusable(node, true);
        }
        if flags.keep_focus {
            t.set_keep_focus(node, true);
        }
        let mut h = t.handlers_mut(node);

        if flags.activate {
            let (send, last_press, long_fired) =
                (send.clone(), last_press.clone(), long_fired.clone());
            let prev = h.click.take();
            h.click = Some(Rc::new(move || {
                if long_fired.replace(false) {
                    return;
                }
                let (mods, mut count) = last_press.get();
                if crate::input::KEYBOARD_ACTIVATION.with(|k| k.get()) {
                    count = 0;
                }
                if flags.modifiers {
                    send(InteractAction::ActivateWith(count, mods));
                } else {
                    send(InteractAction::Activate(count));
                }
                if let Some(p) = &prev {
                    p();
                }
            }));
            // Cursor stays an arrow for rows; widgets set their own.
        }

        // Presses: modifiers, click count, the long press.
        if flags.activate || flags.context_menu || flags.watch {
            let (send, last_press, clicks, long_fired, press_id) = (
                send.clone(),
                last_press.clone(),
                clicks.clone(),
                long_fired.clone(),
                press_id.clone(),
            );
            let prev = h.observe.take();
            h.observe = Some(Rc::new(move |e: &Ptr| {
                if let Some(p) = &prev {
                    p(e);
                }
                match e.phase {
                    Phase::Down if e.button == 0 => {
                        let now = Instant::now();
                        let at = Point::new(e.wx, e.wy);
                        let count = match clicks.get() {
                            Some((t, p, n))
                                if now.duration_since(t) < MULTI_CLICK
                                    && (p - at).hypot() < 6.0 =>
                            {
                                n.saturating_add(1)
                            }
                            _ => 1,
                        };
                        clicks.set(Some((now, at, count)));
                        last_press.set((modifiers_of(e), count));
                        long_fired.set(false);
                        if flags.watch {
                            send(InteractAction::Press);
                        }
                        if flags.context_menu && e.touch {
                            let id = press_id.get().wrapping_add(1);
                            press_id.set(id);
                            let (send, long_fired, press_id) =
                                (send.clone(), long_fired.clone(), press_id.clone());
                            deltaui_reactive::timeout(LONG_PRESS, move || {
                                if press_id.get() == id {
                                    long_fired.set(true);
                                    crate::input::cancel_press();
                                    crate::haptics::haptic(crate::haptics::Haptic::LongPress);
                                    send(InteractAction::ContextMenu {
                                        at,
                                        keyboard: false,
                                    });
                                }
                            });
                        }
                    }
                    Phase::Move if e.touch => {
                        // A finger that moved is scrolling, not pressing.
                        if (Point::new(e.x, e.y) - Point::new(0.0, 0.0))
                            .hypot()
                            .is_nan()
                        {
                            return false;
                        }
                    }
                    Phase::Up | Phase::Cancel => press_id.set(press_id.get().wrapping_add(1)),
                    _ => {}
                }
                false
            }));
        }

        if flags.context_menu {
            let send = send.clone();
            h.secondary = Some(Rc::new(move |at: Point| {
                send(InteractAction::ContextMenu {
                    at,
                    keyboard: false,
                })
            }));
        }

        if flags.watch || flags.focus_on_hover {
            let send = send.clone();
            let prev = h.hover.take();
            h.hover = Some(Rc::new(move |hov| {
                if let Some(p) = &prev {
                    p(hov);
                }
                if hov && flags.focus_on_hover {
                    crate::input::focus(node);
                }
                if flags.watch {
                    send(InteractAction::Hover(hov));
                }
            }));
        }
        if flags.watch {
            let send = send.clone();
            let prev = h.focus_within.take();
            h.focus_within = Some(Rc::new(move |f| {
                send(InteractAction::FocusWithin(f));
                if let Some(p) = &prev {
                    p(f);
                }
            }));
        }
        if flags.focusable {
            let send = send.clone();
            let prev = h.focus.take();
            h.focus = Some(Rc::new(move |f| {
                if let Some(p) = &prev {
                    p(f);
                }
                send(InteractAction::Focus(f));
            }));
        }

        if flags.nav_keys
            || flags.escape
            || flags.type_ahead
            || flags.context_menu
            || flags.modifiers
        {
            let send = send.clone();
            let prev = h.key.take();
            h.key = Some(Rc::new(move |k: &ui_events::keyboard::KeyboardEvent| {
                if let Some(p) = &prev
                    && p(k)
                {
                    return true;
                }
                if k.state != KeyState::Down {
                    return false;
                }
                let m = &k.modifiers;
                let shift_f10 = k.key == Key::Named(NamedKey::F10) && m.shift();
                if flags.context_menu && (k.key == Key::Named(NamedKey::ContextMenu) || shift_f10) {
                    let at = with_tree(|t| t.rect_of(node).center());
                    send(InteractAction::ContextMenu { at, keyboard: true });
                    return true;
                }
                if flags.escape && k.key == Key::Named(NamedKey::Escape) {
                    send(InteractAction::Escape);
                    return true;
                }
                let action_mod = if cfg!(target_os = "macos") {
                    m.meta()
                } else {
                    m.ctrl()
                };
                if flags.modifiers
                    && action_mod
                    && matches!(&k.key, Key::Character(c) if c.eq_ignore_ascii_case("a"))
                {
                    send(InteractAction::SelectAll);
                    return true;
                }
                if flags.type_ahead
                    && !action_mod
                    && !m.alt()
                    && let Key::Character(text) = &k.key
                    && text != " "
                {
                    send(InteractAction::Typed(text.to_string()));
                    return true;
                }
                if flags.nav_keys
                    && let Some(nav) = nav_key(&k.key)
                {
                    if flags.modifiers {
                        send(InteractAction::NavWith(nav, *m));
                    } else {
                        send(InteractAction::Nav(nav));
                    }
                    return true;
                }
                false
            }));
        }
    });
    let _ = TOUCH_SLOP;
    child
}
