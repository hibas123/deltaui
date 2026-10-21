//! A generic interactive wrapper: the building block of menu items, tabs, table and tree
//! rows, tooltips and context-menu areas.
//!
//! It reports what happens to its subtree as [`InteractAction`]s; the views decide what
//! that means. Background, border and padding come from its style like on any widget.

use std::any::TypeId;

use masonry::accesskit::{Action, Node, Role};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, AccessEvent, ChildrenIds, EventCtx, LayoutCtx, MeasureCtx, Modifiers, NewWidget,
    PaintCtx, PointerButton, PointerButtonEvent, PointerEvent, PointerType, PointerUpdate,
    PropertiesMut, PropertiesRef, RegisterCtx, TextEvent, Update, UpdateCtx, Widget, WidgetMut,
    WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Size};
use masonry::layout::{LayoutSize, LenReq, Length};

const LONG_PRESS_NS: u64 = 500_000_000;
const TOUCH_SLOP: f64 = 8.0;

/// A navigation key pressed while an [`InteractWidget`] had focus.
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

/// What happened to an [`InteractWidget`].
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
    /// The widget itself gained (`true`) or lost (`false`) focus.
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

/// Which behaviors an [`InteractWidget`] has.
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

/// Accessibility state of an [`InteractWidget`].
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

struct TouchPress {
    start: Point,
    held_ns: u64,
    fired: bool,
}

/// The widget behind menu items, tabs, rows, tooltips and context-menu areas.
pub struct InteractWidget {
    child: WidgetPod<dyn Widget>,
    role: Role,
    flags: InteractFlags,
    state: InteractState,
    touch: Option<TouchPress>,
    /// Modifiers held when the pointer went down.
    press_modifiers: Modifiers,
}

impl InteractWidget {
    pub(crate) fn new(
        child: NewWidget<dyn Widget>,
        role: Role,
        flags: InteractFlags,
        state: InteractState,
    ) -> Self {
        Self {
            child: child.to_pod(),
            role,
            flags,
            state,
            touch: None,
            press_modifiers: Modifiers::empty(),
        }
    }

    /// Updates the accessibility state.
    pub fn set_state(this: &mut WidgetMut<'_, Self>, state: InteractState) {
        if this.widget.state != state {
            this.widget.state = state;
            this.ctx.request_accessibility_update();
        }
    }

    fn context_menu_at_center(&self, ctx: &mut EventCtx<'_>) {
        let center = ctx.border_box().center();
        let at = ctx.window_transform() * Point::new(center.x, ctx.border_box().y1);
        ctx.submit_action::<InteractAction>(InteractAction::ContextMenu { at, keyboard: true });
    }
}

/// The class of an [`InteractWidget`] while the pointer is over it or one of its children.
pub(crate) const HOVERED_WITHIN: &str = "#hovered-within";

impl Widget for InteractWidget {
    type Action = InteractAction;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        match event {
            PointerEvent::Down(PointerButtonEvent {
                button,
                pointer,
                state,
            }) => {
                if self.flags.watch {
                    ctx.submit_action::<InteractAction>(InteractAction::Press);
                }
                self.press_modifiers = state.modifiers;
                let window_pos = ctx.window_transform() * ctx.local_position(state.position);
                if self.flags.context_menu && *button == Some(PointerButton::Secondary) {
                    ctx.submit_action::<InteractAction>(InteractAction::ContextMenu {
                        at: window_pos,
                        keyboard: false,
                    });
                    ctx.set_handled();
                    return;
                }
                if self.flags.context_menu && pointer.pointer_type == PointerType::Touch {
                    self.touch = Some(TouchPress {
                        start: window_pos,
                        held_ns: 0,
                        fired: false,
                    });
                    ctx.request_anim_frame();
                }
                // A child that handles the pointer itself (button, input) keeps it.
                let child_owns = ctx
                    .pointer_capture_target_id()
                    .is_some_and(|id| id != ctx.widget_id());
                if self.flags.activate
                    && !child_owns
                    && matches!(button, None | Some(PointerButton::Primary))
                {
                    ctx.capture_pointer();
                    if self.flags.focusable {
                        ctx.request_focus();
                    }
                    // Not marked as handled: a draggable around it still sees the press
                    // (parents that want the click check who captured the pointer).
                }
            }
            PointerEvent::Move(PointerUpdate { current, .. }) => {
                let window_pos = ctx.window_transform() * ctx.local_position(current.position);
                if let Some(touch) = &self.touch
                    && (window_pos - touch.start).hypot() > TOUCH_SLOP
                {
                    self.touch = None;
                }
                if self.flags.focus_on_hover && !ctx.has_focus_target() && ctx.is_hovered() {
                    ctx.request_focus();
                }
            }
            PointerEvent::Up(PointerButtonEvent { state, .. }) => {
                let long_pressed = self.touch.take().is_some_and(|t| t.fired);
                if self.flags.activate && ctx.is_active() && ctx.is_hovered() && !long_pressed {
                    let count = state.count.max(1);
                    let action = if self.flags.modifiers {
                        InteractAction::ActivateWith(count, self.press_modifiers)
                    } else {
                        InteractAction::Activate(count)
                    };
                    ctx.submit_action::<InteractAction>(action);
                }
                // Not marked as handled: a drag around it ends with this release.
            }
            PointerEvent::Cancel(_) | PointerEvent::Leave(_) => self.touch = None,
            _ => {}
        }
    }

    fn preserves_focus(&self) -> bool {
        self.flags.keep_focus
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        let TextEvent::Keyboard(key) = event else {
            return;
        };
        if key.state != KeyState::Down {
            return;
        }
        let shift_f10 = key.key == Key::Named(NamedKey::F10) && key.modifiers.shift();
        if self.flags.context_menu && (key.key == Key::Named(NamedKey::ContextMenu) || shift_f10) {
            self.context_menu_at_center(ctx);
            ctx.set_handled();
            return;
        }
        if self.flags.escape && key.key == Key::Named(NamedKey::Escape) {
            ctx.submit_action::<InteractAction>(InteractAction::Escape);
            ctx.set_handled();
            return;
        }
        if !ctx.is_focus_target() {
            return;
        }
        let action_mod = if cfg!(target_os = "macos") {
            key.modifiers.meta()
        } else {
            key.modifiers.ctrl()
        };
        if self.flags.modifiers
            && action_mod
            && matches!(&key.key, Key::Character(c) if c.eq_ignore_ascii_case("a"))
        {
            ctx.submit_action::<InteractAction>(InteractAction::SelectAll);
            ctx.set_handled();
            return;
        }
        if self.flags.activate
            && (key.key == Key::Named(NamedKey::Enter) || key.key == Key::Character(" ".into()))
        {
            let action = if self.flags.modifiers {
                InteractAction::ActivateWith(0, key.modifiers)
            } else {
                InteractAction::Activate(0)
            };
            ctx.submit_action::<InteractAction>(action);
            ctx.set_handled();
            return;
        }
        if self.flags.type_ahead
            && let Key::Character(text) = &key.key
            && !key.modifiers.ctrl()
            && !key.modifiers.alt()
            && !key.modifiers.meta()
            && text != " "
        {
            ctx.submit_action::<InteractAction>(InteractAction::Typed(text.to_string()));
            ctx.set_handled();
            return;
        }
        let plain = key.modifiers.is_empty();
        if self.flags.nav_keys && (plain || self.flags.modifiers) {
            let nav = match &key.key {
                Key::Named(NamedKey::ArrowUp) => NavKey::Up,
                Key::Named(NamedKey::ArrowDown) => NavKey::Down,
                Key::Named(NamedKey::ArrowLeft) => NavKey::Left,
                Key::Named(NamedKey::ArrowRight) => NavKey::Right,
                Key::Named(NamedKey::Home) => NavKey::Home,
                Key::Named(NamedKey::End) => NavKey::End,
                Key::Named(NamedKey::PageUp) => NavKey::PageUp,
                Key::Named(NamedKey::PageDown) => NavKey::PageDown,
                _ => return,
            };
            let action = if self.flags.modifiers {
                InteractAction::NavWith(nav, key.modifiers)
            } else {
                InteractAction::Nav(nav)
            };
            ctx.submit_action::<InteractAction>(action);
            ctx.set_handled();
        }
    }

    fn on_access_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &AccessEvent,
    ) {
        match event.action {
            Action::Click if self.flags.activate => {
                ctx.submit_action::<InteractAction>(InteractAction::Activate(0));
            }
            Action::ShowContextMenu if self.flags.context_menu => {
                self.context_menu_at_center(ctx);
            }
            _ => {}
        }
    }

    fn on_anim_frame(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, interval: u64) {
        let Some(touch) = &mut self.touch else { return };
        if touch.fired {
            return;
        }
        touch.held_ns += interval;
        if touch.held_ns >= LONG_PRESS_NS {
            touch.fired = true;
            crate::haptics::haptic(crate::haptics::Haptic::LongPress);
            ctx.submit_action::<InteractAction>(InteractAction::ContextMenu {
                at: touch.start,
                keyboard: false,
            });
        } else {
            ctx.request_anim_frame();
        }
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        match event {
            Update::ChildHoveredChanged(hovered) => {
                // `hovered` styles only match the widget under the pointer, which is usually
                // one of the children here: mark the whole widget (see `Variant::Hovered`).
                if *hovered {
                    ctx.add_class(HOVERED_WITHIN);
                } else {
                    ctx.remove_class(HOVERED_WITHIN);
                }
                if self.flags.watch {
                    ctx.submit_action::<InteractAction>(InteractAction::Hover(*hovered));
                }
            }
            Update::ChildFocusChanged(focused) if self.flags.watch => {
                ctx.submit_action::<InteractAction>(InteractAction::FocusWithin(*focused));
            }
            Update::FocusChanged(focused) => {
                ctx.submit_action::<InteractAction>(InteractAction::Focus(*focused));
            }
            _ => {}
        }
    }

    fn accepts_focus(&self) -> bool {
        self.flags.focusable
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
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let context_size = LayoutSize::maybe(axis.cross(), cross_length);
        // Content-sized like a button: rows inside would otherwise fill all offered space.
        if let LenReq::FitContent(space) = len_req {
            let natural = ctx.compute_length(
                &mut self.child,
                LenReq::MaxContent.into(),
                context_size,
                axis,
                cross_length,
            );
            if natural.get() <= space.get() {
                return natural;
            }
        }
        ctx.compute_length(
            &mut self.child,
            len_req.into(),
            context_size,
            axis,
            cross_length,
        )
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        ctx.run_layout(&mut self.child, size);
        ctx.place_child(&mut self.child, Point::ORIGIN);
        ctx.derive_baselines(&self.child);
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accessibility_role(&self) -> Role {
        self.role
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        if self.flags.activate {
            node.add_action(Action::Click);
        }
        if self.flags.context_menu {
            node.add_action(Action::ShowContextMenu);
        }
        let state = &self.state;
        if let Some(selected) = state.selected {
            node.set_selected(selected);
        }
        if let Some(checked) = state.checked {
            node.set_toggled(if checked {
                masonry::accesskit::Toggled::True
            } else {
                masonry::accesskit::Toggled::False
            });
        }
        if let Some(expanded) = state.expanded {
            node.set_expanded(expanded);
        }
        if let Some(level) = state.level {
            node.set_level(level);
        }
        if state.has_popup {
            node.set_has_popup(masonry::accesskit::HasPopup::Menu);
        }
        if matches!(self.role, Role::Status | Role::Log) {
            node.set_live(masonry::accesskit::Live::Polite);
        }
        if let Some(label) = &state.label {
            node.set_label(label.clone());
        }
        if let Some(description) = &state.description {
            node.set_description(description.clone());
        }
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.child.id()])
    }
}
