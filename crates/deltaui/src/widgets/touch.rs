//! Touch behavior of scroll areas: kinetic scrolling after a flick and pull to refresh.
//!
//! Dragging a finger over a scroll area is routed by the input layer; this module keeps what
//! comes after: the glide of a flick, and the pull of a refresh area (the content follows the
//! finger down at the top, springs back, or rests while the work runs).

use deltaui_reactive::Instant;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use deltaui_reactive::Signal;
use taffy::NodeId;

use crate::tree::with_tree;

/// How far (px, after resistance) the content has to be pulled for a refresh.
const THRESHOLD: f64 = 70.0;
/// Where the content rests while refreshing.
const REST: f64 = 56.0;
/// How much of the finger's movement a pull follows.
const RESISTANCE: f64 = 0.5;

struct Pull {
    on_refresh: Rc<dyn Fn()>,
    refreshing: Box<dyn Fn() -> bool>,
    /// How far the content is pulled down (px).
    pull: f64,
    held: bool,
    triggered: bool,
    animating: Signal<bool>,
}

thread_local! {
    static PULLS: RefCell<HashMap<NodeId, Pull>> = RefCell::new(HashMap::new());
}

pub(crate) fn attach_pull_to_refresh(
    scroll: NodeId,
    on_refresh: Rc<dyn Fn()>,
    refreshing: Box<dyn Fn() -> bool>,
) {
    PULLS.with(|p| {
        p.borrow_mut().insert(
            scroll,
            Pull {
                on_refresh,
                refreshing,
                pull: 0.0,
                held: false,
                triggered: false,
                animating: Signal::new(false),
            },
        );
    });
    deltaui_reactive::on_cleanup(move || {
        PULLS.with(|p| p.borrow_mut().remove(&scroll));
    });
}

pub(crate) fn can_pull(area: NodeId) -> bool {
    PULLS.with(|p| p.borrow().contains_key(&area))
}

fn set_offset(area: NodeId, pull: f64) {
    with_tree(|t| {
        if t.exists(area) {
            let s = t.node(area).scroll;
            // Scrolled down into the content, the pull has nothing to show (and settling it
            // must not throw the page back to the top).
            if s.1 > 0.0 {
                return;
            }
            t.set_scroll_raw(area, (s.0, -pull));
        }
    });
}

/// The finger went down on `area`.
pub(crate) fn pull_begin(area: NodeId) {
    PULLS.with(|p| {
        if let Some(pull) = p.borrow_mut().get_mut(&area) {
            pull.held = true;
            pull.triggered = false;
        }
    });
}

/// The finger moved by `dy` at the top of `area` (or back up while pulled). Returns the new
/// offset of the content (negative scroll) and the part of the movement the pull did not use.
pub(crate) fn pull_by(area: NodeId, dy: f64) -> (Option<f64>, f64) {
    PULLS.with(|p| {
        let mut p = p.borrow_mut();
        let Some(pull) = p.get_mut(&area) else {
            return (None, dy);
        };
        if dy <= 0.0 && pull.pull <= 0.0 {
            return (None, dy);
        }
        let new = (pull.pull + dy * RESISTANCE).max(0.0);
        let used_px = (new - pull.pull) / RESISTANCE;
        pull.pull = new;
        (Some(-new), dy - used_px)
    })
}

/// The finger lifted: refresh if pulled far enough, then settle.
pub(crate) fn pull_end(area: NodeId) {
    let animating = PULLS.with(|p| {
        let mut p = p.borrow_mut();
        let pull = p.get_mut(&area)?;
        pull.held = false;
        if pull.pull >= THRESHOLD && !pull.triggered {
            pull.triggered = true;
            (pull.on_refresh.clone())();
        }
        Some(pull.animating)
    });
    let Some(animating) = animating else { return };
    if animating.get_untracked() {
        return;
    }
    animating.set(true);
    // The settle animation belongs to whoever lifted the finger, not to the scroll area: the
    // area (and its `animating` signal) may be gone by the next tick (a tap on a row that
    // navigates away), so the loop is stopped by its own signal.
    let running = Signal::new(true);
    deltaui_reactive::interval_while(
        move || running.get(),
        Duration::from_millis(16),
        move || {
            if animating.is_disposed() {
                running.set(false);
                return;
            }
            let done = PULLS.with(|p| {
                let mut p = p.borrow_mut();
                let Some(pull) = p.get_mut(&area) else {
                    return Some(0.0);
                };
                if pull.held {
                    return None;
                }
                let target = if pull.triggered && (pull.refreshing)() {
                    REST
                } else {
                    0.0
                };
                if target == 0.0 {
                    pull.triggered = false;
                }
                pull.pull += (target - pull.pull) * 0.3;
                if (target - pull.pull).abs() < 0.5 {
                    pull.pull = target;
                    Some(target)
                } else {
                    set_offset_later(area, pull.pull);
                    None
                }
            });
            if let Some(final_pull) = done {
                set_offset(area, final_pull);
                // A refresh that is still running keeps the content resting; poll until it ends.
                let still = PULLS.with(|p| p.borrow().get(&area).is_some_and(|x| x.triggered));
                if !still {
                    animating.set(false);
                    running.set(false);
                }
            }
        },
    );
}

fn set_offset_later(area: NodeId, pull: f64) {
    set_offset(area, pull);
}

/// Lets a flicked scroll area glide on: `velocity` in px/s (finger direction, as dragged).
pub(crate) fn fling(area: NodeId, velocity: (f64, f64)) {
    if with_tree(|t| t.exists(area) && t.node(area).scroll.1 < 0.0)
        || PULLS.with(|p| p.borrow().get(&area).is_some_and(|x| x.pull > 0.0))
    {
        return;
    }
    let speed = velocity.0.hypot(velocity.1);
    if speed < 120.0 {
        return;
    }
    let state = Rc::new(RefCell::new((velocity, Instant::now())));
    let running = Signal::new(true);
    deltaui_reactive::interval_while(
        move || running.get(),
        Duration::from_millis(16),
        move || {
            let (v, last) = *state.borrow();
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f64().min(0.05);
            let alive = with_tree(|t| {
                // (A pulled refresh area has a negative offset; the pull owns it.)
                if !t.exists(area) || t.bar_drag.is_some() || t.node(area).scroll.1 < 0.0 {
                    return false;
                }
                // The finger drags content: the content moves with the velocity.
                t.scroll_by(area, -v.0 * dt, -v.1 * dt);
                true
            });
            let decay = 0.92f64.powf(dt * 60.0);
            let v = (v.0 * decay, v.1 * decay);
            *state.borrow_mut() = (v, now);
            if !alive || v.0.hypot(v.1) < 30.0 {
                running.set(false);
            }
        },
    );
}
