//! Overlays: modal dialogs, popovers and the floating layer that menus, tooltips and
//! toasts are built on.

use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui_reactive::{Effect, Owner, Signal, untrack};
use masonry::accesskit::{Node, Role};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, ChildrenIds, EventCtx, Layer, LayoutCtx, MeasureCtx, NewWidget, PaintCtx,
    PointerButtonEvent, PointerEvent, PropertiesMut, PropertiesRef, PropertySet, RegisterCtx,
    TextEvent, UpdateCtx, Widget, WidgetId, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Rect, Size, Vec2};
use masonry::layout::{Dim, LayoutSize, LenReq, Length, SizeDef};
use masonry::properties::{Background, Dimensions};

use crate::bridge;
use crate::view::{Element, View};
use crate::widgets::empty;

/// Emitted by overlay widgets when the user dismisses them (click outside, Escape).
#[derive(Debug)]
pub struct Dismissed;

// --- MARK: Backdrop widget

/// Fills the window, dims it and centers its child. Clicking the backdrop itself (not the
/// child) or pressing Escape emits [`Dismissed`].
struct Backdrop {
    child: WidgetPod<dyn Widget>,
    /// Docked to an edge (drawers) instead of centered.
    edge: Option<Edge>,
    /// Slide-in progress 0..=1 for edges.
    progress: f64,
    /// Space the system's bars (and the on-screen keyboard) take: a centered child stays out
    /// of it.
    insets: crate::window::Insets,
    /// A finger on a drawer: dragging it toward its edge closes it.
    drag: Option<DrawerDrag>,
    /// How far the drawer is out of the window while a finger drags it or it settles
    /// (0 = fully shown, 1 = hidden); `None` while it just sits there or slides in.
    dragged_hidden: Option<f64>,
    /// Where a released drawer settles: 0 (back) or 1 (away, then dismissed).
    settle: Option<f64>,
    /// The drawer's size along its edge's axis (px).
    extent: f64,
}

/// A touch that may become a drag of a drawer.
struct DrawerDrag {
    start: Point,
    last: Point,
    last_time: u64,
    active: bool,
    /// Speed toward the edge (px/s).
    velocity: f64,
    /// `hidden` when the drag began.
    from: f64,
}

/// Pixels a finger must move before it drags a drawer.
const DRAWER_SLOP: f64 = 10.0;

thread_local! {
    /// The centered backdrops (modals) that are open, to tell them when the insets change.
    static BACKDROPS: RefCell<Vec<WidgetId>> = const { RefCell::new(Vec::new()) };
}

impl Backdrop {
    /// Direction of "toward the edge" as a unit vector.
    fn toward_edge(edge: Edge) -> Vec2 {
        match edge {
            Edge::Left => Vec2::new(-1.0, 0.0),
            Edge::Right => Vec2::new(1.0, 0.0),
            Edge::Bottom => Vec2::new(0.0, 1.0),
        }
    }

    /// Dragging a drawer with a finger: it follows the finger toward its edge, and is
    /// dismissed when let go past halfway (or flicked).
    fn drawer_touch(&mut self, ctx: &mut EventCtx<'_>, event: &PointerEvent, edge: Edge) {
        use masonry::core::{PointerType, PointerUpdate};
        let dir = Self::toward_edge(edge);
        let scale = ctx.scale_factor();
        match *event {
            PointerEvent::Down(PointerButtonEvent {
                ref pointer,
                ref state,
                ..
            }) if pointer.pointer_type == PointerType::Touch
                && self.progress >= 1.0
                && self.settle.is_none() =>
            {
                let at = Point::new(state.position.x / scale, state.position.y / scale);
                self.drag = Some(DrawerDrag {
                    start: at,
                    last: at,
                    last_time: state.time,
                    active: false,
                    velocity: 0.0,
                    from: self.dragged_hidden.unwrap_or(0.0),
                });
            }
            PointerEvent::Move(PointerUpdate {
                ref pointer,
                ref current,
                ..
            }) if pointer.pointer_type == PointerType::Touch && self.drag.is_some() => {
                let at = Point::new(current.position.x / scale, current.position.y / scale);
                let mut drag = self.drag.take().unwrap();
                let moved = at - drag.start;
                let along = moved.dot(dir);
                if !drag.active {
                    // Mostly toward the edge: a drawer drag. Anything else is a scroll or a tap.
                    if along > DRAWER_SLOP && along > moved.dot(Vec2::new(dir.y, dir.x)).abs() {
                        drag.active = true;
                        ctx.capture_pointer_override();
                    }
                }
                if drag.active {
                    let dt = current.time.saturating_sub(drag.last_time) as f64 / 1e9;
                    if dt > 0.0 {
                        let speed = (at - drag.last).dot(dir) / dt;
                        drag.velocity = drag.velocity * 0.4 + speed * 0.6;
                    }
                    drag.last = at;
                    drag.last_time = current.time;
                    let extent = self.extent.max(1.0);
                    self.dragged_hidden =
                        Some((drag.from + along.max(0.0) / extent).clamp(0.0, 1.0));
                    ctx.request_layout();
                    ctx.set_handled();
                }
                self.drag = Some(drag);
            }
            PointerEvent::Up(PointerButtonEvent { ref pointer, .. })
                if pointer.pointer_type == PointerType::Touch =>
            {
                if let Some(drag) = self.drag.take()
                    && drag.active
                {
                    let hidden = self.dragged_hidden.unwrap_or(0.0);
                    // Flicked toward the edge, or dragged past halfway.
                    let away = drag.velocity > 600.0 || (hidden > 0.5 && drag.velocity > -600.0);
                    self.settle = Some(if away { 1.0 } else { 0.0 });
                    ctx.request_anim_frame();
                    ctx.set_handled();
                }
            }
            PointerEvent::Cancel(_) if self.drag.take().is_some_and(|d| d.active) => {
                self.settle = Some(0.0);
                ctx.request_anim_frame();
            }
            _ => {}
        }
    }

    fn set_insets(this: &mut masonry::core::WidgetMut<'_, Self>, insets: crate::window::Insets) {
        if this.widget.insets != insets {
            this.widget.insets = insets;
            this.ctx.request_layout();
        }
    }
}

/// Tells the open modals about new insets (the status bar, the keyboard coming and going).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn update_backdrop_insets(insets: crate::window::Insets) {
    bridge::queue_tree_op(move |tree| {
        // Forget the ones that are gone.
        let ids: Vec<WidgetId> = BACKDROPS.with(|b| {
            let mut b = b.borrow_mut();
            b.retain(|id| tree.widget(*id).is_some());
            b.clone()
        });
        for id in ids {
            tree.edit_widget(
                id,
                Box::new(move |mut widget| {
                    let mut backdrop = widget.downcast::<Backdrop>();
                    Backdrop::set_insets(&mut backdrop, insets);
                }),
            );
        }
    });
}

/// Where a drawer docks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// The left side, full height.
    Left,
    /// The right side, full height.
    Right,
    /// The bottom, full width (a bottom sheet).
    Bottom,
}

/// How long a drawer takes to slide in.
const SLIDE_NS: f64 = 180_000_000.0;

impl Widget for Backdrop {
    type Action = Dismissed;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        if let Some(edge) = self.edge {
            self.drawer_touch(ctx, event, edge);
            if ctx.is_handled() {
                return;
            }
        }
        if let PointerEvent::Down(_) = event
            && ctx.target() == ctx.widget_id()
        {
            ctx.submit_action::<Dismissed>(Dismissed);
            ctx.set_handled();
        }
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        if let TextEvent::Keyboard(key) = event
            && key.state == KeyState::Down
            && key.key == Key::Named(NamedKey::Escape)
        {
            ctx.submit_action::<Dismissed>(Dismissed);
            ctx.set_handled();
        }
    }

    fn accepts_focus(&self) -> bool {
        // Focused on open, so Escape reaches it even without focusable content.
        true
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
        ctx.compute_length(
            &mut self.child,
            len_req.into(),
            context_size,
            axis,
            cross_length,
        )
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        // A centered child stays inside the window minus the insets.
        let i = if self.edge.is_none() {
            self.insets
        } else {
            crate::window::Insets::default()
        };
        let inner = Size::new(
            (size.width - i.left - i.right).max(0.0),
            (size.height - i.top - i.bottom).max(0.0),
        );
        // Content-sized, but never larger than the room.
        let preferred = ctx.compute_size(&mut self.child, SizeDef::MAX, inner.into());
        let child_size = if preferred.width > inner.width || preferred.height > inner.height {
            ctx.compute_size(&mut self.child, SizeDef::fit(inner), inner.into())
        } else {
            preferred
        };
        let Some(edge) = self.edge else {
            ctx.run_layout(&mut self.child, child_size);
            let origin =
                ((inner - child_size).to_vec2() * 0.5).to_point() + Vec2::new(i.left, i.top);
            ctx.place_child(&mut self.child, origin);
            return;
        };
        // Docked: full height (or width) along the edge, sliding in.
        let child_size = match edge {
            Edge::Left | Edge::Right => Size::new(child_size.width, size.height),
            Edge::Bottom => Size::new(size.width, child_size.height),
        };
        ctx.run_layout(&mut self.child, child_size);
        self.extent = match edge {
            Edge::Left | Edge::Right => child_size.width,
            Edge::Bottom => child_size.height,
        };
        let hidden = self
            .dragged_hidden
            .unwrap_or(1.0 - self.progress * (2.0 - self.progress)); // ease out
        let origin = match edge {
            Edge::Left => Point::new(-child_size.width * hidden, 0.0),
            Edge::Right => Point::new(size.width - child_size.width * (1.0 - hidden), 0.0),
            Edge::Bottom => Point::new(0.0, size.height - child_size.height * (1.0 - hidden)),
        };
        ctx.place_child(&mut self.child, origin);
    }

    fn update(
        &mut self,
        ctx: &mut UpdateCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &masonry::core::Update,
    ) {
        if matches!(event, masonry::core::Update::WidgetAdded) && self.edge.is_some() {
            ctx.request_anim_frame();
        }
    }

    fn on_anim_frame(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, interval: u64) {
        // A released drawer slides to where it's going.
        if let Some(target) = self.settle {
            let hidden = self.dragged_hidden.unwrap_or(0.0);
            let step = interval as f64 / SLIDE_NS;
            let next = if target > hidden {
                (hidden + step).min(target)
            } else {
                (hidden - step).max(target)
            };
            self.dragged_hidden = Some(next);
            ctx.request_layout();
            if (next - target).abs() < f64::EPSILON {
                self.settle = None;
                if target >= 1.0 {
                    ctx.submit_action::<Dismissed>(Dismissed);
                } else {
                    self.dragged_hidden = None;
                }
            } else {
                ctx.request_anim_frame();
            }
            return;
        }
        if self.edge.is_none() || self.progress >= 1.0 {
            return;
        }
        self.progress = (self.progress + interval as f64 / SLIDE_NS).min(1.0);
        ctx.request_layout();
        if self.progress < 1.0 {
            ctx.request_anim_frame();
        }
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accessibility_role(&self) -> Role {
        Role::Dialog
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        node.set_modal();
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.child.id()])
    }
}

// --- MARK: Floating layer

/// Where a [`FloatingLayer`] puts its content relative to the anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Side {
    /// Below the anchor (flips above if there's no room).
    Below,
    /// Above the anchor (flips below if there's no room).
    Above,
    /// Right of the anchor (flips left if there's no room).
    Right,
    /// Centered at the bottom of the window (the anchor is ignored).
    WindowBottom,
}

/// Placement of a [`FloatingLayer`]'s content; rects are in window coordinates.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placement {
    pub(crate) anchor: Rect,
    pub(crate) side: Side,
    pub(crate) gap: f64,
    /// Centered on the anchor instead of aligned to its start.
    pub(crate) center: bool,
}

impl Placement {
    pub(crate) fn new(anchor: Rect, side: Side) -> Self {
        Self {
            anchor,
            side,
            gap: 4.0,
            center: false,
        }
    }

    /// The content's origin for a window of size `win`; content never leaves the window.
    fn origin(&self, child: Size, win: Size) -> Point {
        let (a, w, h, gap) = (self.anchor, child.width, child.height, self.gap);
        let fits_below = a.y1 + gap + h <= win.height - EDGE;
        let fits_above = a.y0 - gap - h >= EDGE;
        let fits_right = a.x1 + gap + w <= win.width - EDGE;
        let fits_left = a.x0 - gap - w >= EDGE;
        let (x, y) = match self.side {
            Side::Below => {
                let below = fits_below || !fits_above;
                let y = if below { a.y1 + gap } else { a.y0 - gap - h };
                let x = if self.center {
                    a.center().x - w / 2.0
                } else if a.x0 + w <= win.width - EDGE {
                    a.x0
                } else {
                    // Align the right edges instead (e.g. a menu button at the window edge).
                    a.x1 - w
                };
                (x, y)
            }
            Side::Above => {
                let above = fits_above || !fits_below;
                let y = if above { a.y0 - gap - h } else { a.y1 + gap };
                let x = if self.center {
                    a.center().x - w / 2.0
                } else if a.x0 + w <= win.width - EDGE {
                    a.x0
                } else {
                    a.x1 - w
                };
                (x, y)
            }
            Side::Right => {
                let x = if fits_right || !fits_left {
                    a.x1 + gap
                } else {
                    a.x0 - gap - w
                };
                let y = if a.y0 + h <= win.height - EDGE {
                    a.y0
                } else {
                    a.y1 - h
                };
                (x, y)
            }
            Side::WindowBottom => ((win.width - w) / 2.0, win.height - 4.0 * EDGE - h),
        };
        Point::new(
            x.clamp(EDGE, (win.width - EDGE - w).max(EDGE)),
            y.clamp(EDGE, (win.height - EDGE - h).max(EDGE)),
        )
    }
}

/// Distance kept from the window edges.
const EDGE: f64 = 4.0;

/// Content rects of layers that belong together (a menu and its submenus): a press in any
/// of them doesn't dismiss the others.
pub(crate) type LayerGroup = Rc<RefCell<Vec<(WidgetId, Rect)>>>;

/// A window-sized layer that places its content next to an anchor, keeping it inside the
/// window. Only the content takes pointer input; everything else reaches the app below.
pub(crate) struct FloatingLayer {
    child: WidgetPod<dyn Widget>,
    placement: Placement,
    /// Emit [`Dismissed`] on presses outside the content (and the anchor and group).
    dismiss_outside: bool,
    /// Emit [`Dismissed`] on Escape.
    escape: bool,
    /// The content takes pointer input (`false` for tooltips).
    interactive: bool,
    group: Option<LayerGroup>,
    role: Role,
    content: Rect,
    id: Option<WidgetId>,
    /// At least as wide as the anchor (dropdown lists).
    match_anchor_width: bool,
}

impl FloatingLayer {
    pub(crate) fn new(child: NewWidget<dyn Widget>, placement: Placement) -> Self {
        Self {
            child: child.to_pod(),
            placement,
            dismiss_outside: true,
            escape: true,
            interactive: true,
            group: None,
            role: Role::GenericContainer,
            content: Rect::ZERO,
            id: None,
            match_anchor_width: false,
        }
    }

    /// Moves a shown layer to a new anchor (window coordinates).
    pub(crate) fn set_anchor(this: &mut masonry::core::WidgetMut<'_, Self>, anchor: Rect) {
        if this.widget.placement.anchor != anchor {
            this.widget.placement.anchor = anchor;
            this.ctx.request_layout();
        }
    }

    pub(crate) fn match_anchor_width(mut self) -> Self {
        self.match_anchor_width = true;
        self
    }

    pub(crate) fn passive(mut self) -> Self {
        self.interactive = false;
        self.dismiss_outside = false;
        self.escape = false;
        self
    }

    pub(crate) fn persistent(mut self) -> Self {
        self.dismiss_outside = false;
        self.escape = false;
        self
    }

    pub(crate) fn group(mut self, group: LayerGroup) -> Self {
        self.group = Some(group);
        self
    }

    pub(crate) fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }

    /// As a layer root: fills the window.
    pub(crate) fn into_root(self) -> NewWidget<dyn Widget> {
        NewWidget::new(self)
            .with_props(PropertySet::new().with(Dimensions::new(Dim::Stretch, Dim::Stretch)))
            .erased()
    }
}

impl Drop for FloatingLayer {
    fn drop(&mut self) {
        if let (Some(group), Some(id)) = (&self.group, self.id) {
            group.borrow_mut().retain(|(other, _)| *other != id);
        }
    }
}

impl Widget for FloatingLayer {
    type Action = Dismissed;

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        if let TextEvent::Keyboard(key) = event
            && self.escape
            && key.state == KeyState::Down
            && key.key == Key::Named(NamedKey::Escape)
        {
            ctx.submit_action::<Dismissed>(Dismissed);
            ctx.set_handled();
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
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let context_size = LayoutSize::maybe(axis.cross(), cross_length);
        ctx.compute_length(
            &mut self.child,
            len_req.into(),
            context_size,
            axis,
            cross_length,
        )
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        let room = Size::new(
            (size.width - 2.0 * EDGE).max(0.0),
            (size.height - 2.0 * EDGE).max(0.0),
        );
        let preferred = ctx.compute_size(&mut self.child, SizeDef::MAX, room.into());
        let mut child_size = if preferred.width > room.width || preferred.height > room.height {
            ctx.compute_size(&mut self.child, SizeDef::fit(room), room.into())
        } else {
            preferred
        };
        if self.match_anchor_width {
            child_size.width = child_size
                .width
                .max(self.placement.anchor.width())
                .min(room.width);
        }
        ctx.run_layout(&mut self.child, child_size);
        let origin = self.placement.origin(child_size, size);
        ctx.place_child(&mut self.child, origin);
        // The layer sits at the window origin, so local coordinates are window coordinates.
        self.content = Rect::from_origin_size(origin, child_size);
        let id = ctx.widget_id();
        self.id = Some(id);
        if let Some(group) = &self.group {
            let mut group = group.borrow_mut();
            group.retain(|(other, _)| *other != id);
            group.push((id, self.content));
        }
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accepts_pointer_interaction(&self) -> bool {
        false
    }

    fn propagates_pointer_interaction(&self) -> bool {
        self.interactive
    }

    fn accessibility_role(&self) -> Role {
        self.role
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.child.id()])
    }

    fn as_layer(&mut self) -> Option<&mut dyn Layer> {
        Some(self)
    }
}

impl Layer for FloatingLayer {
    fn capture_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        if !self.dismiss_outside {
            return;
        }
        if let PointerEvent::Down(PointerButtonEvent { state, .. }) = event {
            let pos = ctx.window_transform() * ctx.local_position(state.position);
            let in_group = self
                .group
                .as_ref()
                .is_some_and(|g| g.borrow().iter().any(|(_, rect)| rect.contains(pos)));
            if !self.content.contains(pos) && !self.placement.anchor.contains(pos) && !in_group {
                ctx.submit_action::<Dismissed>(Dismissed);
            }
        }
    }
}

// --- MARK: Views

/// The root widget of a layer, where to put it, and what to focus once it's shown.
pub(crate) struct LayerRoot {
    pub(crate) widget: NewWidget<dyn Widget>,
    pub(crate) pos: Point,
    pub(crate) focus: Option<WidgetId>,
}

impl LayerRoot {
    pub(crate) fn new(widget: NewWidget<dyn Widget>) -> Self {
        Self {
            widget,
            pos: Point::ORIGIN,
            focus: None,
        }
    }

    pub(crate) fn focus(mut self, id: WidgetId) -> Self {
        self.focus = Some(id);
        self
    }
}

/// A shown layer: its root id and the widget focused before it opened.
type LayerSlot = Rc<Cell<Option<(WidgetId, Option<WidgetId>)>>>;

fn remove_layer(slot: &LayerSlot) {
    let slot = slot.clone();
    bridge::queue_tree_op(move |tree| {
        let Some((id, previous_focus)) = slot.take() else {
            return;
        };
        let focused = tree.focused(id);
        tree.remove_layer(id);
        // Focus was inside the layer: give it back to where it came from.
        if let (Some(focused), Some(previous)) = (focused, previous_focus)
            && !tree.has_widget(focused)
        {
            tree.focus(previous);
        }
    });
}

/// Shared logic: show `content` in a layer while `open` is true. `make_root` wraps the
/// content into the layer's root widget and picks its position (it may inspect the tree).
pub(crate) fn layer_view(
    open: Signal<bool>,
    make_root: impl Fn(Element, &mut dyn bridge::WidgetTree) -> Option<LayerRoot> + 'static,
    content: Rc<dyn Fn() -> Element>,
) -> Element {
    let parent = Owner::current();
    // Overlays open in the window of the component that created them.
    let window_root = crate::window::current_window_root();
    let current: Rc<Cell<Option<(Owner, LayerSlot)>>> = Rc::default();
    let make_root = Rc::new(make_root);
    let on_close = current.clone();
    deltaui_reactive::on_cleanup(move || {
        if let Some((owner, slot)) = on_close.take() {
            owner.dispose();
            remove_layer(&slot);
        }
    });
    Effect::new(move || {
        let is_open = open.get();
        untrack(|| {
            if let Some((owner, slot)) = current.take() {
                owner.dispose();
                remove_layer(&slot);
            }
            if !is_open {
                return;
            }
            let owner = match parent {
                Some(p) if !p.is_disposed() => p.with(Owner::new),
                _ => Owner::new_root(),
            };
            let element = owner.with(|| content());
            let slot: LayerSlot = Rc::default();
            let (make_root, op_slot) = (make_root.clone(), slot.clone());
            let element = Cell::new(Some(element));
            let window_root = window_root.clone();
            bridge::queue_tree_op(move |tree| {
                if owner.is_disposed() {
                    return;
                }
                let Some(element) = element.take() else {
                    return;
                };
                let Some(root) = make_root(element, tree) else {
                    return;
                };
                let id = root.widget.id();
                owner.with(|| {
                    bridge::on_typed_action::<Dismissed>(id, move |_| open.set(false));
                });
                let near = window_root.as_ref().and_then(|w| w.get());
                let previous_focus = near.and_then(|near| tree.focused(near));
                op_slot.set(Some((id, previous_focus)));
                tree.add_layer(near, root.widget, root.pos);
                if let Some(focus) = root.focus {
                    tree.focus(focus);
                }
            });
            current.set(Some((owner, slot)));
        });
    });
    empty()
}

/// The window rect of widget `id`.
pub(crate) fn window_rect(tree: &mut dyn bridge::WidgetTree, id: WidgetId) -> Option<Rect> {
    let widget = tree.widget(id)?;
    Some(
        widget
            .ctx()
            .window_transform()
            .transform_rect_bbox(widget.ctx().border_box()),
    )
}

/// A panel sliding in from `edge` while `open` is true, above a dimmed app. Clicking
/// outside or pressing Escape closes it.
///
/// ```ignore
/// ui! {
///     drawer(menu_open, Edge::Left, || ui! {
///         column { link("Home", go_home), link("Settings", settings) }
///     })
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// drawer(menu_open, Edge::Left, || column((link("Home", go_home), link("Settings", settings))))
/// ```
pub fn drawer<V: View>(
    open: Signal<bool>,
    edge: Edge,
    content: impl Fn() -> V + 'static,
) -> DrawerView {
    let content: Rc<dyn Fn() -> Element> = Rc::new(move || {
        let inset = crate::window::safe_area_now();
        let window = crate::window::current_window_handle();
        crate::view::ViewExt::style(content(), move |s| {
            let t = crate::theme::theme();
            let pad = crate::space(16.0);
            // Docked to a screen edge: keep clear of the system bars.
            s.padding_each(
                pad + inset.top,
                pad + inset.right,
                pad + inset.bottom,
                pad + inset.left,
            )
            .background(t.surface)
            .color(t.text)
            // 300 px, but a strip of 56 px stays free to tap outside, in a narrow window too.
            .width(crate::window::fit_width(window, 300.0, 28.0))
        })
        .build()
    });
    DrawerView {
        open,
        edge,
        content,
        swipe_open: false,
    }
}

/// A drawer; see [`drawer`].
pub struct DrawerView {
    open: Signal<bool>,
    edge: Edge,
    content: Rc<dyn Fn() -> Element>,
    swipe_open: bool,
}

impl DrawerView {
    /// Also opens when a finger swipes in from the drawer's screen edge (touch screens). It
    /// follows the finger when closing: drag the open drawer toward its edge. On Android with
    /// gesture navigation the system takes swipes from the left and right edges for Back; a
    /// drawer on the left is then opened from a bit further in, or by the menu button.
    pub fn swipe_open(mut self) -> Self {
        self.swipe_open = true;
        self
    }
}

impl View for DrawerView {
    fn build(self) -> Element {
        let (open, edge, content) = (self.open, self.edge, self.content);
        if self.swipe_open && edge != Edge::Bottom {
            // Android's Back gesture would take the swipe: ask for the strip.
            #[cfg(target_os = "android")]
            {
                crate::android::exclude_gesture_edge(edge == Edge::Right, true);
                deltaui_reactive::on_cleanup(move || {
                    crate::android::exclude_gesture_edge(edge == Edge::Right, false)
                });
            }
            crate::edge_swipe::on_edge_swipe(edge, move || {
                if open.get_untracked() {
                    return false;
                }
                open.set(true);
                true
            });
        }
        layer_view(
            open,
            move |element, _tree| {
                let root = backdrop_at(element, Some(edge));
                let id = root.id();
                Some(LayerRoot::new(root).focus(id))
            },
            Rc::new(move || content()),
        )
    }
}

/// A modal dialog shown above the app while `open` is true. Clicking outside of it or
/// pressing Escape closes it (sets `open` to false).
///
/// ```ignore
/// ui! {
///     modal(show_dialog, move || ui! {
///         card {
///             column {
///                 text("Delete?"),
///                 button("Yes", on_click: delete),
///             }
///         }
///     })
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// modal(show_dialog, move || card(column((text("Delete?"), button("Yes").on_click(delete)))))
/// ```
pub fn modal<V: View>(open: Signal<bool>, content: impl Fn() -> V + 'static) -> Element {
    layer_view(
        open,
        |element, _tree| {
            let root = backdrop(element);
            let id = root.id();
            Some(LayerRoot::new(root).focus(id))
        },
        Rc::new(move || content().build()),
    )
}

/// `element` centered on a dimmed, window-filling backdrop (closes on Escape or a click
/// outside).
pub(crate) fn backdrop(element: Element) -> NewWidget<dyn Widget> {
    backdrop_at(element, None)
}

/// Like [`backdrop`], docked to `edge` (drawers).
pub(crate) fn backdrop_at(element: Element, edge: Option<Edge>) -> NewWidget<dyn Widget> {
    let scrim = crate::theme::theme_with(|t| t.scrim_color());
    let widget = NewWidget::new(Backdrop {
        child: element.widget.to_pod(),
        edge,
        progress: if edge.is_some() { 0.0 } else { 1.0 },
        insets: crate::window::safe_area_now(),
        drag: None,
        dragged_hidden: None,
        settle: None,
        extent: 1.0,
    });
    if edge.is_none() {
        BACKDROPS.with(|b| b.borrow_mut().push(widget.id()));
    }
    widget
        .with_props(
            PropertySet::new()
                .with(Background::Color(scrim))
                .with(Dimensions::new(Dim::Stretch, Dim::Stretch)),
        )
        .erased()
}

/// A floating panel anchored below `anchor` while `open` is true. Clicking elsewhere or
/// pressing Escape closes it.
///
/// ```ignore
/// let open = signal(false);
/// let trigger = ui! { button("Menu", on_click: move || open.update(|o| *o = !*o)) }.build();
/// let anchor = trigger.id();
/// ui! {
///     column {
///         trigger,
///         popover(open, anchor, || ui! { column { button("Copy"), button("Paste") } }),
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// let open = signal(false);
/// let menu = button("Menu").on_click(move || open.update(|o| *o = !*o)).build();
/// let anchor = menu.id();
/// column((menu, popover(open, anchor, || column((button("Copy"), button("Paste"))))))
/// ```
pub fn popover<V: View>(
    open: Signal<bool>,
    anchor: WidgetId,
    content: impl Fn() -> V + 'static,
) -> Element {
    layer_view(
        open,
        move |element, tree| {
            let anchor_rect = window_rect(tree, anchor)?;
            let layer =
                FloatingLayer::new(element.widget, Placement::new(anchor_rect, Side::Below))
                    .role(Role::Dialog);
            Some(LayerRoot::new(layer.into_root()))
        },
        Rc::new(move || content().build()),
    )
}
