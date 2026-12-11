//! Gestures on any view: tap, long press, drag and pinch.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! # let content = text("Drag me");
//! # let offset = signal(deltaui::kurbo::Vec2::ZERO);
//! # let zoom = signal(1.0);
//! container(content)
//!     .on_tap(|tap| println!("tapped {} times at {:?}", tap.count, tap.position))
//!     .on_drag(move |d| offset.update(|o| *o += d.delta))
//!     .on_pinch(move |p| zoom.update(|z| *z *= p.scale))
//! # }; }
//! ```
//!
//! If a child that handles the pointer itself (a button, slider, text field) is pressed,
//! the gesture belongs to that child: dragging a slider inside a draggable card moves the
//! slider, not the card.

use deltaui_reactive::Instant;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use kurbo::{Point, Vec2};

use crate::tree::*;
use crate::view::{Element, View};

/// Movement (logical px) before a press becomes a drag.
const DRAG_THRESHOLD: f64 = 4.0;
/// The same for a finger, which never holds as still as a mouse (Android's own is 8 dp).
const TOUCH_DRAG_THRESHOLD: f64 = 8.0;
/// How far a finger may roll and still tap, on a view that has nothing to drag.
const TOUCH_TAP_SLOP: f64 = 16.0;
/// How long a press must be held for a long press.
const LONG_PRESS: Duration = Duration::from_millis(500);
/// Taps this close in time count as a double tap.
const MULTI_TAP: Duration = Duration::from_millis(450);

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
    /// Whether a finger made it (`false` for a mouse or pen).
    pub touch: bool,
}

// --- MARK: Recognizer

#[derive(Clone, Copy, Default)]
pub(crate) struct GestureFlags {
    pub(crate) press: bool,
    pub(crate) tap: bool,
    pub(crate) long_press: bool,
    pub(crate) long_press_end: bool,
    pub(crate) drag: bool,
    pub(crate) pinch: bool,
    /// Drags also start on children that took the pointer for clicks (draggable rows and
    /// tabs). Plain `on_drag` leaves such children alone (sliders inside a card).
    pub(crate) drag_through: bool,
}

struct Press {
    pointer: u64,
    start: Point,
    last: Point,
    dragging: bool,
    long_pressed: bool,
    child_owned: bool,
    id: u32,
}

#[derive(Default)]
struct State {
    press: Option<Press>,
    touches: Vec<(u64, Point)>,
    pinch_distance: Option<f64>,
    last_tap: Option<(Instant, Point, u8)>,
    next_id: u32,
}

type Handler<E> = Option<Box<dyn FnMut(E)>>;

fn distance(touches: &[(u64, Point)]) -> Option<(f64, Point)> {
    match touches {
        [(_, a), (_, b), ..] => Some(((*a - *b).hypot(), a.midpoint(*b))),
        _ => None,
    }
}

/// A view with gesture handlers. Created by [`ViewExt::on_tap`](crate::ViewExt::on_tap) and
/// friends; chaining more handlers adds them to the same gesture area.
pub struct Gestures<V> {
    inner: V,
    drag_through: bool,
    press: Handler<Point>,
    tap: Handler<TapEvent>,
    long_press: Handler<Point>,
    long_press_end: Handler<Point>,
    drag: Handler<DragEvent>,
    pinch: Handler<PinchEvent>,
    mods: crate::view::Mods,
}

impl<V> Gestures<V> {
    pub(crate) fn new(inner: V) -> Self {
        Self {
            mods: Default::default(),
            inner,
            drag_through: false,
            press: None,
            tap: None,
            long_press: None,
            long_press_end: None,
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

    /// Called when a press that [`on_long_press`](Self::on_long_press) reported is released
    /// (or cancelled): "hold to do something" ends here. A held press stays a long press when
    /// the pointer moves, so this always follows a long press.
    pub fn on_long_press_end(mut self, f: impl FnMut(Point) + 'static) -> Self {
        self.long_press_end = Some(Box::new(f));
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

fn call<E: Copy>(h: &RefCell<Handler<E>>, e: E) {
    // Handlers may re-enter (a drag handler that sets a signal that rebuilds the view).
    let taken = h.borrow_mut().take();
    if let Some(mut f) = taken {
        f(e);
        let mut slot = h.borrow_mut();
        if slot.is_none() {
            *slot = Some(f);
        }
    }
}

impl<V: View> crate::view::Widget for Gestures<V> {
    fn build_node(self) -> Element {
        let element = self.inner.build();
        let node = element.id;
        let flags = GestureFlags {
            press: self.press.is_some(),
            tap: self.tap.is_some(),
            long_press: self.long_press.is_some(),
            long_press_end: self.long_press_end.is_some(),
            drag: self.drag.is_some(),
            pinch: self.pinch.is_some(),
            drag_through: self.drag_through,
        };
        let cells = Rc::new((
            RefCell::new(self.press),
            RefCell::new(self.tap),
            RefCell::new(self.long_press),
            RefCell::new(self.drag),
            RefCell::new(self.pinch),
            RefCell::new(self.long_press_end),
        ));
        let state = Rc::new(RefCell::new(State::default()));

        let observe: PointerFn = {
            let (cells, state) = (cells.clone(), state.clone());
            Rc::new(move |e: &Ptr| {
                let pos = Point::new(e.x, e.y);
                let win = Point::new(e.wx, e.wy);
                match e.phase {
                    Phase::Down => {
                        if e.button != 0 {
                            return false;
                        }
                        // A child that handles the pointer owns taps and long presses; dragging
                        // still works from it where asked.
                        if e.owned && !(flags.drag && flags.drag_through) {
                            return false;
                        }
                        if flags.pinch && e.touch {
                            let mut s = state.borrow_mut();
                            s.touches.push((e.id, pos));
                            if let Some((d, _)) = distance(&s.touches) {
                                // Second finger: this is a pinch now, not a drag or tap.
                                let dragging = s.press.as_ref().is_some_and(|p| p.dragging);
                                let ended = s.press.take();
                                s.pinch_distance = Some(d);
                                drop(s);
                                if let (true, Some(p)) = (dragging, ended) {
                                    call(
                                        &cells.3,
                                        DragEvent {
                                            phase: DragPhase::End,
                                            position: pos,
                                            window_position: win,
                                            delta: Vec2::ZERO,
                                            total: pos - p.start,
                                        },
                                    );
                                }
                                return true;
                            }
                        }
                        let mut s = state.borrow_mut();
                        if s.press.is_none() {
                            s.next_id += 1;
                            let id = s.next_id;
                            s.press = Some(Press {
                                pointer: e.id,
                                start: pos,
                                last: pos,
                                dragging: false,
                                long_pressed: false,
                                child_owned: e.owned,
                                id,
                            });
                            drop(s);
                            if flags.press {
                                call(&cells.0, pos);
                            }
                            if flags.long_press && !e.owned {
                                let (state, cells) = (state.clone(), cells.clone());
                                deltaui_reactive::timeout(LONG_PRESS, move || {
                                    let fire = {
                                        let mut s = state.borrow_mut();
                                        match &mut s.press {
                                            Some(p)
                                                if p.id == id && !p.dragging && !p.long_pressed =>
                                            {
                                                p.long_pressed = true;
                                                Some(p.start)
                                            }
                                            _ => None,
                                        }
                                    };
                                    if let Some(at) = fire {
                                        crate::haptics::haptic(crate::haptics::Haptic::LongPress);
                                        call(&cells.2, at);
                                    }
                                });
                            }
                        }
                    }
                    Phase::Move => {
                        let mut s = state.borrow_mut();
                        if let Some(t) = s.touches.iter_mut().find(|(id, _)| *id == e.id) {
                            t.1 = pos;
                        }
                        if let (Some(last), Some((d, center))) =
                            (s.pinch_distance, distance(&s.touches))
                        {
                            s.pinch_distance = Some(d);
                            drop(s);
                            if last > 0.0 && d > 0.0 {
                                call(
                                    &cells.4,
                                    PinchEvent {
                                        scale: d / last,
                                        center,
                                    },
                                );
                            }
                            return true;
                        }
                        let Some(p) = &mut s.press else { return false };
                        if p.pointer != e.id {
                            return false;
                        }
                        let delta = pos - p.last;
                        p.last = pos;
                        let mut started = false;
                        let threshold = match (e.touch, flags.drag) {
                            (false, _) => DRAG_THRESHOLD,
                            (true, true) => TOUCH_DRAG_THRESHOLD,
                            (true, false) => TOUCH_TAP_SLOP,
                        };
                        if !p.dragging && !p.long_pressed && (pos - p.start).hypot() > threshold {
                            if !flags.drag {
                                // Moved too far for a tap or long press.
                                s.press = None;
                                return false;
                            }
                            p.dragging = true;
                            started = true;
                        }
                        let (start, total, dragging) = (p.start, pos - p.start, p.dragging);
                        drop(s);
                        if started {
                            crate::input::cancel_press();
                            call(
                                &cells.3,
                                DragEvent {
                                    phase: DragPhase::Start,
                                    position: start,
                                    window_position: win,
                                    delta: Vec2::ZERO,
                                    total: Vec2::ZERO,
                                },
                            );
                        }
                        if dragging {
                            call(
                                &cells.3,
                                DragEvent {
                                    phase: DragPhase::Move,
                                    position: pos,
                                    window_position: win,
                                    delta,
                                    total,
                                },
                            );
                        }
                    }
                    Phase::Up | Phase::Cancel => {
                        let mut s = state.borrow_mut();
                        s.touches.retain(|(id, _)| *id != e.id);
                        if s.touches.len() < 2 {
                            s.pinch_distance = None;
                        }
                        let Some(p) = s.press.take_if(|p| p.pointer == e.id) else {
                            return false;
                        };
                        if p.dragging {
                            drop(s);
                            let phase = if e.phase == Phase::Up {
                                DragPhase::End
                            } else {
                                DragPhase::Cancel
                            };
                            call(
                                &cells.3,
                                DragEvent {
                                    phase,
                                    position: pos,
                                    window_position: win,
                                    delta: Vec2::ZERO,
                                    total: pos - p.start,
                                },
                            );
                        } else if p.long_pressed {
                            drop(s);
                            if flags.long_press_end {
                                call(&cells.5, p.start);
                            }
                        } else if flags.tap
                            && e.phase == Phase::Up
                            && !p.long_pressed
                            && !p.child_owned
                        {
                            let now = Instant::now();
                            let count = match s.last_tap {
                                Some((t, at, n))
                                    if now.duration_since(t) < MULTI_TAP
                                        && (at - win).hypot() < 6.0 =>
                                {
                                    n.saturating_add(1)
                                }
                                _ => 1,
                            };
                            s.last_tap = Some((now, win, count));
                            drop(s);
                            call(
                                &cells.1,
                                TapEvent {
                                    position: pos,
                                    count,
                                    touch: e.touch,
                                },
                            );
                        }
                    }
                }
                false
            })
        };
        let pinch = flags.pinch.then(|| {
            let cells = cells.clone();
            Rc::new(move |scale: f64, x: f64, y: f64| {
                call(
                    &cells.4,
                    PinchEvent {
                        scale,
                        center: Point::new(x, y),
                    },
                );
                true
            }) as Rc<dyn Fn(f64, f64, f64) -> bool>
        });
        with_tree(|t| {
            if flags.drag {
                let drag = &mut t.node_mut(node).drag_gesture;
                *drag = Some(drag.unwrap_or(false) || flags.drag_through);
            }
            let mut h = t.handlers_mut(node);
            h.observe = match h.observe.take() {
                None => Some(observe),
                // Gestures chained on the same view (a draggable that also taps).
                Some(prev) => Some(Rc::new(move |e: &Ptr| {
                    prev(e);
                    observe(e)
                })),
            };
            if pinch.is_some() {
                h.pinch = pinch;
            }
        });
        element
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[V: View] Gestures<V>);
