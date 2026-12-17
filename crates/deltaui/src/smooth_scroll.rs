//! Smooth scrolling for the mouse wheel.
//!
//! A mouse moves the wheel in notches; scrolling by a whole notch (48 px) in one frame looks
//! like a jump. A notch instead moves the *target* of the scroll area, and every frame the area
//! covers a share of the way that depends on the time passed (so it looks the same at any
//! refresh rate). Notches that follow each other add up. A touchpad sends small steps of its own
//! and is not smoothed.

use deltaui_reactive::Instant;
use taffy::NodeId;

use crate::tree::{Tree, WinId};

/// The time (s) in which the area covers 63 % of the way to its target: about 90 % after 160 ms.
const TAU: f64 = 0.07;
/// Closer than this (px) to the target, the area is there.
const SNAP: f64 = 0.5;

/// A scroll area on its way to where the wheel sent it.
pub(crate) struct Glide {
    area: NodeId,
    target: (f64, f64),
    /// Where the area was when it was moved last: if it is somewhere else, something else
    /// (a key, the scroll bar, the app) moved it, and the glide lets go.
    shown: (f64, f64),
    last: Instant,
}

impl Tree {
    /// Where the scroll area is going: its offset, or the end of its glide.
    pub(crate) fn scroll_target(&self, id: NodeId) -> (f64, f64) {
        self.window_of(id)
            .and_then(|win| self.win(win).glide.as_ref())
            .filter(|g| g.area == id)
            .map_or(self.node(id).scroll, |g| g.target)
    }

    /// Moves the target of the scroll area by `dx`, `dy`; the area glides there. Whether the
    /// target moved (it stops at the ends).
    pub(crate) fn smooth_scroll(&mut self, id: NodeId, dx: f64, dy: f64) -> bool {
        let Some(win) = self.window_of(id) else {
            return self.scroll_by(id, dx, dy);
        };
        let (mx, my) = self.scroll_max(id);
        let from = self.scroll_target(id);
        let target = (
            (from.0 + dx).clamp(0.0, mx.max(0.0)),
            (from.1 + dy).clamp(0.0, my.max(0.0)),
        );
        if target == from {
            return false;
        }
        let shown = self.node(id).scroll;
        let last = match &self.win(win).glide {
            Some(g) if g.area == id => g.last,
            _ => Instant::now(),
        };
        self.win_mut(win).glide = Some(Glide {
            area: id,
            target,
            shown,
            last,
        });
        self.mark_window_dirty(win);
        true
    }
}

/// Moves the gliding area a step towards its target, before a frame is laid out. Whether it
/// needs another frame.
pub(crate) fn advance(t: &mut Tree, win: WinId) -> bool {
    let Some(mut glide) = t.win_mut(win).glide.take() else {
        return false;
    };
    let area = glide.area;
    if !t.exists(area)
        || t.window_of(area) != Some(win)
        || t.bar_drag.is_some()
        || t.node(area).scroll != glide.shown
    {
        return false;
    }
    let (mx, my) = t.scroll_max(area);
    glide.target = (
        glide.target.0.min(mx.max(0.0)),
        glide.target.1.min(my.max(0.0)),
    );
    let now = Instant::now();
    let dt = now.duration_since(glide.last).as_secs_f64().min(0.05);
    let share = 1.0 - (-dt / TAU).exp();
    let step = |at: f64, to: f64| {
        let left = to - at;
        if left.abs() < SNAP {
            to
        } else {
            at + left * share
        }
    };
    t.scroll_to(
        area,
        step(glide.shown.0, glide.target.0),
        step(glide.shown.1, glide.target.1),
    );
    glide.shown = t.node(area).scroll;
    glide.last = now;
    // There: the frame being prepared shows the end, and no other is needed.
    if glide.shown == glide.target {
        return false;
    }
    t.win_mut(win).glide = Some(glide);
    true
}
