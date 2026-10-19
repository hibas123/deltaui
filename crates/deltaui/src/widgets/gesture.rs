//! Gestures on any view: tap, long press, drag and pinch.
//!
//! ```ignore
//! container(content)
//!     .on_tap(|tap| println!("tapped {} times at {:?}", tap.count, tap.position))
//!     .on_drag(move |d| offset.update(|o| *o += d.delta))
//!     .on_pinch(move |p| zoom.update(|z| *z *= p.scale))
//! ```
//!
//! If a child that handles the pointer itself (a button, slider, text field) is pressed,
//! the gesture belongs to that child: dragging a slider inside a draggable card moves the
//! slider, not the card.

use std::any::TypeId;

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, EventCtx, LayoutCtx, MeasureCtx, NewWidget, PaintCtx,
    PointerButtonEvent, PointerEvent, PointerGesture, PointerGestureEvent, PointerId,
    PointerScrollEvent, PointerState, PointerUpdate, PropertiesMut, PropertiesRef, RegisterCtx,
    ScrollDelta, UpdateCtx, Widget, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Size, Vec2};
use masonry::layout::{LenReq, Length};

use crate::bridge;
use crate::view::{Element, View};

/// Movement (logical px) before a press becomes a drag.
const DRAG_THRESHOLD: f64 = 4.0;
/// How long a press must be held for a long press.
const LONG_PRESS_NS: u64 = 500_000_000;

// --- MARK: Events

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The phase of a [`DragEvent`].
pub enum DragPhase {
    /// The pointer moved past the drag threshold.
    Start,
    /// The pointer moved during the drag.
    Move,
    /// The pointer was released.
    End,
    /// The drag was interrupted (e.g. the window lost focus).
    Cancel,
}

/// A drag gesture. Positions are relative to the view; `window_position` is relative to
/// the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragEvent {
    /// Which part of the drag this is.
    pub phase: DragPhase,
    /// Pointer position relative to the view.
    pub position: Point,
    /// Pointer position relative to the window.
    pub window_position: Point,
    /// Movement since the previous event.
    pub delta: Vec2,
    /// Movement since the drag started.
    pub total: Vec2,
}

/// A pinch (zoom) gesture: two fingers, a touchpad pinch, or Ctrl + mouse wheel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinchEvent {
    /// Zoom factor relative to the previous event (> 1 zooms in).
    pub scale: f64,
    /// The pinch center, relative to the view.
    pub center: Point,
}

/// A tap (click) on the view itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TapEvent {
    /// Where the tap happened, relative to the view.
    pub position: Point,
    /// 1 for a single tap, 2 for a double tap, …
    pub count: u8,
}

/// The action emitted by [`GestureWidget`].
#[derive(Clone, Copy, Debug)]
pub enum GestureAction {
    /// The view was pressed (before any drag threshold).
    Press(Point),
    /// A tap or click.
    Tap(TapEvent),
    /// A long press at the given position.
    LongPress(Point),
    /// A drag step.
    Drag(DragEvent),
    /// A pinch step.
    Pinch(PinchEvent),
}

// --- MARK: Widget

#[derive(Clone, Copy, Default)]
pub(crate) struct GestureFlags {
    pub(crate) press: bool,
    pub(crate) tap: bool,
    pub(crate) long_press: bool,
    pub(crate) drag: bool,
    pub(crate) pinch: bool,
    /// Drags also start on children that took the pointer for clicks (draggable rows and
    /// tabs). Plain `on_drag` leaves such children alone (sliders inside a card).
    pub(crate) drag_through: bool,
}

struct Press {
    pointer: Option<PointerId>,
    start: Point,
    last: Point,
    dragging: bool,
    held_ns: u64,
    long_pressed: bool,
    /// A child took the pointer: only dragging is ours.
    child_owned: bool,
}

/// Wraps a child and turns pointer input on it into gestures.
pub struct GestureWidget {
    child: WidgetPod<dyn Widget>,
    flags: GestureFlags,
    press: Option<Press>,
    /// Active touch points for pinching (pointer, local position).
    touches: Vec<(Option<PointerId>, Point)>,
    pinch_distance: Option<f64>,
}

impl GestureWidget {
    pub(crate) fn new(child: NewWidget<dyn Widget>, flags: GestureFlags) -> Self {
        Self {
            child: child.to_pod(),
            flags,
            press: None,
            touches: Vec::new(),
            pinch_distance: None,
        }
    }

    fn local(ctx: &EventCtx<'_>, state: &PointerState) -> Point {
        ctx.local_position(state.position)
    }

    fn drag_event(
        ctx: &EventCtx<'_>,
        phase: DragPhase,
        press: &Press,
        delta: Vec2,
    ) -> GestureAction {
        GestureAction::Drag(DragEvent {
            phase,
            position: press.last,
            window_position: ctx.window_transform() * press.last,
            delta,
            total: press.last - press.start,
        })
    }

    fn touch_distance(&self) -> Option<(f64, Point)> {
        let [(_, a), (_, b)] = self.touches.get(..2)?.try_into().ok()?;
        Some((a.distance(b), a.midpoint(b)))
    }

    fn cancel(&mut self, ctx: &mut EventCtx<'_>) {
        if let Some(press) = self.press.take()
            && press.dragging
        {
            let action = Self::drag_event(ctx, DragPhase::Cancel, &press, Vec2::ZERO);
            ctx.submit_action::<GestureAction>(action);
        }
        self.touches.clear();
        self.pinch_distance = None;
    }
}

impl Widget for GestureWidget {
    type Action = GestureAction;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        match event {
            PointerEvent::Down(PointerButtonEvent { pointer, state, .. }) => {
                // A child that handles the pointer (button, slider, …) owns taps and long
                // presses; dragging still works from it (moving away cancels its click).
                let child_owned = ctx
                    .pointer_capture_target_id()
                    .is_some_and(|id| id != ctx.widget_id());
                if child_owned && !(self.flags.drag && self.flags.drag_through) {
                    return;
                }
                let pos = Self::local(ctx, state);
                if self.flags.pinch {
                    self.touches.push((pointer.pointer_id, pos));
                    if let Some((distance, _)) = self.touch_distance() {
                        // Second finger: this is a pinch now, not a drag or tap.
                        if let Some(press) = &mut self.press
                            && press.dragging
                        {
                            let action = Self::drag_event(ctx, DragPhase::End, press, Vec2::ZERO);
                            ctx.submit_action::<GestureAction>(action);
                        }
                        self.press = None;
                        self.pinch_distance = Some(distance);
                        return;
                    }
                }
                if self.press.is_none() {
                    self.press = Some(Press {
                        pointer: pointer.pointer_id,
                        start: pos,
                        last: pos,
                        dragging: false,
                        held_ns: 0,
                        long_pressed: false,
                        child_owned,
                    });
                    if !child_owned {
                        ctx.capture_pointer();
                    }
                    if self.flags.long_press && !child_owned {
                        ctx.request_anim_frame();
                    }
                    if self.flags.press {
                        ctx.submit_action::<GestureAction>(GestureAction::Press(pos));
                    }
                }
            }
            PointerEvent::Move(PointerUpdate {
                pointer, current, ..
            }) => {
                let pos = Self::local(ctx, current);
                if let Some(touch) = self
                    .touches
                    .iter_mut()
                    .find(|(id, _)| *id == pointer.pointer_id)
                {
                    touch.1 = pos;
                }
                if let (Some(last), Some((distance, center))) =
                    (self.pinch_distance, self.touch_distance())
                {
                    if last > 0.0 && distance > 0.0 {
                        let action = GestureAction::Pinch(PinchEvent {
                            scale: distance / last,
                            center,
                        });
                        ctx.submit_action::<GestureAction>(action);
                    }
                    self.pinch_distance = Some(distance);
                    ctx.set_handled();
                    return;
                }
                let Some(press) = &mut self.press else { return };
                if press.pointer != pointer.pointer_id {
                    return;
                }
                let delta = pos - press.last;
                press.last = pos;
                if !press.dragging && (pos - press.start).hypot() > DRAG_THRESHOLD {
                    if !self.flags.drag {
                        // Moved too far for a tap or long press.
                        self.press = None;
                        return;
                    }
                    press.dragging = true;
                    let start = Press {
                        last: press.start,
                        ..*press
                    };
                    // A child that captured the pointer keeps it; its events still reach us
                    // on their way up.
                    let action = Self::drag_event(ctx, DragPhase::Start, &start, Vec2::ZERO);
                    ctx.submit_action::<GestureAction>(action);
                }
                if press.dragging {
                    let action = Self::drag_event(ctx, DragPhase::Move, press, delta);
                    ctx.submit_action::<GestureAction>(action);
                    ctx.set_handled();
                }
            }
            PointerEvent::Up(PointerButtonEvent { pointer, state, .. }) => {
                self.touches.retain(|(id, _)| *id != pointer.pointer_id);
                if self.touches.len() < 2 {
                    self.pinch_distance = None;
                }
                let Some(press) = self.press.take_if(|p| p.pointer == pointer.pointer_id) else {
                    return;
                };
                if press.dragging {
                    let action = Self::drag_event(ctx, DragPhase::End, &press, Vec2::ZERO);
                    ctx.submit_action::<GestureAction>(action);
                } else if self.flags.tap && !press.long_pressed && !press.child_owned {
                    let action = GestureAction::Tap(TapEvent {
                        position: Self::local(ctx, state),
                        count: state.count.max(1),
                    });
                    ctx.submit_action::<GestureAction>(action);
                }
            }
            PointerEvent::Cancel(_) => self.cancel(ctx),
            // Losing the pointer mid-press means the system took it over (e.g. an OS drag
            // started); the release will never reach us.
            PointerEvent::Leave(info)
                if self
                    .press
                    .as_ref()
                    .is_some_and(|p| p.pointer == info.pointer_id) =>
            {
                self.cancel(ctx)
            }
            PointerEvent::Gesture(PointerGestureEvent {
                gesture: PointerGesture::Pinch(delta),
                state,
                ..
            }) if self.flags.pinch => {
                let action = GestureAction::Pinch(PinchEvent {
                    scale: 1.0 + f64::from(*delta),
                    center: Self::local(ctx, state),
                });
                ctx.submit_action::<GestureAction>(action);
                ctx.set_handled();
            }
            PointerEvent::Scroll(PointerScrollEvent { delta, state, .. })
                if self.flags.pinch && (state.modifiers.ctrl() || state.modifiers.meta()) =>
            {
                // Ctrl + wheel zooms, like in browsers and image viewers.
                let dy = match delta {
                    ScrollDelta::PageDelta(_, y) | ScrollDelta::LineDelta(_, y) => {
                        f64::from(*y) * 40.0
                    }
                    ScrollDelta::PixelDelta(p) => p.y,
                };
                let action = GestureAction::Pinch(PinchEvent {
                    scale: (dy * 0.002).exp(),
                    center: Self::local(ctx, state),
                });
                ctx.submit_action::<GestureAction>(action);
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn on_anim_frame(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, interval: u64) {
        let Some(press) = &mut self.press else { return };
        if press.dragging || press.long_pressed || !self.flags.long_press {
            return;
        }
        press.held_ns += interval;
        if press.held_ns >= LONG_PRESS_NS {
            press.long_pressed = true;
            crate::haptics::haptic(crate::haptics::Haptic::LongPress);
            ctx.submit_action::<GestureAction>(GestureAction::LongPress(press.start));
        } else {
            ctx.request_anim_frame();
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

// --- MARK: View

type Handler<E> = Option<Box<dyn FnMut(E)>>;

/// A view with gesture handlers. Created by [`ViewExt::on_tap`](crate::ViewExt::on_tap) and
/// friends; chaining more handlers adds them to the same gesture area.
pub struct Gestures<V> {
    inner: V,
    drag_through: bool,
    press: Handler<Point>,
    tap: Handler<TapEvent>,
    long_press: Handler<Point>,
    drag: Handler<DragEvent>,
    pinch: Handler<PinchEvent>,
}

impl<V> Gestures<V> {
    pub(crate) fn new(inner: V) -> Self {
        Self {
            inner,
            drag_through: false,
            press: None,
            tap: None,
            long_press: None,
            drag: None,
            pinch: None,
        }
    }

    /// Lets drags start on children that handle clicks themselves (buttons, rows, tabs).
    pub(crate) fn drag_through(mut self) -> Self {
        self.drag_through = true;
        self
    }

    /// Called when the view is pressed, before it is known whether this becomes a tap or drag.
    pub(crate) fn on_press(mut self, f: impl FnMut(Point) + 'static) -> Self {
        self.press = Some(Box::new(f));
        self
    }

    /// Called on a tap or click (`count` tells single from double taps).
    pub fn on_tap(mut self, f: impl FnMut(TapEvent) + 'static) -> Self {
        self.tap = Some(Box::new(f));
        self
    }

    /// Called when the view is pressed and held for half a second.
    pub fn on_long_press(mut self, f: impl FnMut(Point) + 'static) -> Self {
        self.long_press = Some(Box::new(f));
        self
    }

    /// Called for every step of a drag (start, moves, end).
    pub fn on_drag(mut self, f: impl FnMut(DragEvent) + 'static) -> Self {
        self.drag = Some(Box::new(f));
        self
    }

    /// Called while pinching (two fingers, touchpad pinch or Ctrl + wheel).
    pub fn on_pinch(mut self, f: impl FnMut(PinchEvent) + 'static) -> Self {
        self.pinch = Some(Box::new(f));
        self
    }
}

impl<V: View> View for Gestures<V> {
    fn build(self) -> Element {
        let element = self.inner.build();
        let flags = GestureFlags {
            press: self.press.is_some(),
            tap: self.tap.is_some(),
            long_press: self.long_press.is_some(),
            drag: self.drag.is_some(),
            pinch: self.pinch.is_some(),
            drag_through: self.drag_through,
        };
        let widget = NewWidget::new(GestureWidget::new(element.widget, flags));
        let (mut press, mut tap, mut long_press, mut drag, mut pinch) =
            (self.press, self.tap, self.long_press, self.drag, self.pinch);
        bridge::on_typed_action::<GestureAction>(widget.id(), move |action| match *action {
            GestureAction::Press(p) => press.as_mut().into_iter().for_each(|f| f(p)),
            GestureAction::Tap(e) => tap.as_mut().into_iter().for_each(|f| f(e)),
            GestureAction::LongPress(p) => long_press.as_mut().into_iter().for_each(|f| f(p)),
            GestureAction::Drag(e) => drag.as_mut().into_iter().for_each(|f| f(e)),
            GestureAction::Pinch(e) => pinch.as_mut().into_iter().for_each(|f| f(e)),
        });
        Element {
            widget: widget.erased(),
            flex: element.flex,
            align: element.align,

            absent: false,
        }
    }
}
