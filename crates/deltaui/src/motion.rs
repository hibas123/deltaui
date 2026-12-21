//! Motion: how styles move from one look to the next (MIS-09, VIS-03).
//!
//! A [`Transition`] on a style makes changes of its colors, opacity, transform, corner radius
//! and shadow fade instead of snapping: from hover, press and focus states, from a style closure
//! that reads a signal, and in and out with [`Style::enter`](crate::Style::enter) and
//! [`Style::exit`](crate::Style::exit). Styles with states and no transition of their own use the
//! theme's [`Motion::state`]. Everything snaps while [`reduced_motion`] is on.

use std::cell::RefCell;
use std::time::Duration;

use deltaui_reactive::{Easing, Owner, Signal};

/// How a style change moves: how long it takes and along which curve.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let selected = signal(false);
/// container(text("Row")).style(move |s| {
///     s.background(if selected.get() { theme().accent } else { theme().surface })
///         .transition(theme().motion.state)
/// })
/// # }; }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    /// How long the change takes.
    pub duration: Duration,
    /// How the change speeds up and slows down.
    pub easing: Easing,
}

impl Transition {
    /// No movement: changes snap (turns off the theme's default for a style).
    pub const NONE: Transition = Transition {
        duration: Duration::ZERO,
        easing: Easing::Linear,
    };

    /// A transition of `duration` along `easing`.
    pub const fn new(duration: Duration, easing: Easing) -> Self {
        Self { duration, easing }
    }

    /// A transition of `ms` milliseconds that slows down at the end (ease-out).
    pub const fn millis(ms: u64) -> Self {
        Self::new(Duration::from_millis(ms), Easing::EaseOut)
    }

    /// Whether it moves at all.
    pub fn moves(&self) -> bool {
        !self.duration.is_zero()
    }

    /// The eased progress (0–1) after `elapsed`.
    pub(crate) fn progress(&self, elapsed: Duration) -> f64 {
        if !self.moves() {
            return 1.0;
        }
        self.easing
            .apply(elapsed.as_secs_f64() / self.duration.as_secs_f64())
    }
}

/// The theme's motion tokens (part of [`Theme`](crate::Theme)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// Hover, press and focus changes of every style with states, and color changes of the
    /// built-in widgets (120 ms, ease-out).
    pub state: Transition,
    /// Things that move or change size: a switch's knob, a drawer, a popup (200 ms, ease-out).
    pub movement: Transition,
    /// Things that appear and go away: dialogs, menus, toasts (160 ms, ease-out).
    pub presence: Transition,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            state: Transition::millis(120),
            movement: Transition::millis(200),
            presence: Transition::millis(160),
        }
    }
}

impl Motion {
    /// No motion at all: everything snaps.
    pub const NONE: Motion = Motion {
        state: Transition::NONE,
        movement: Transition::NONE,
        presence: Transition::NONE,
    };
}

thread_local! {
    static REDUCED: RefCell<Option<Signal<bool>>> = const { RefCell::new(None) };
}

/// Whether the user asked for less motion (reactive): the system's "reduce motion" setting
/// where the host reports one (`prefers-reduced-motion` in browsers), `DELTAUI_REDUCED_MOTION=1`,
/// or [`set_reduced_motion`]. While it is on, transitions, enter and exit animations snap, and
/// [`motion_tween`] jumps to its target.
pub fn reduced_motion() -> Signal<bool> {
    REDUCED.with(|r| {
        *r.borrow_mut().get_or_insert_with(|| {
            let on = std::env::var("DELTAUI_REDUCED_MOTION")
                .is_ok_and(|v| !v.is_empty() && v != "0" && v != "false");
            // Outlives every component.
            Owner::new_root().with(|| Signal::new(on))
        })
    })
}

/// Turns reduced motion on or off for the app (an in-app setting; the system's setting is
/// reported again when it changes).
pub fn set_reduced_motion(on: bool) {
    reduced_motion().set_if_changed(on);
}

/// A signal that follows `target` in `transition` (a theme token such as
/// `theme().motion.movement`), jumping there under [`reduced_motion`]. For things a style
/// transition can't animate: positions inside a custom drawing, sizes.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let open = signal(false);
/// let height = motion_tween(|| theme().motion.movement, move || if open.get() { 240.0 } else { 0.0 });
/// container(empty()).style(move |s| s.height(height.get()))
/// # }; }
/// ```
pub fn motion_tween(
    transition: impl Fn() -> Transition + 'static,
    target: impl Fn() -> f64 + 'static,
) -> Signal<f64> {
    use deltaui_reactive::{Effect, Instant, sleep, spawn_local, untrack};
    let value = Signal::new(untrack(&target));
    let reduced = reduced_motion();
    Effect::new(move || {
        let to = target();
        let tr = transition();
        let from = value.get_untracked();
        if from == to {
            return;
        }
        if reduced.get_untracked() || !tr.moves() {
            value.set(to);
            return;
        }
        // The task belongs to this effect: a new target cancels the running one.
        spawn_local(async move {
            let start = Instant::now();
            loop {
                let t = start.elapsed();
                if t >= tr.duration {
                    value.set(to);
                    break;
                }
                value.set(from + (to - from) * tr.progress(t));
                sleep(Duration::from_millis(16)).await;
            }
        });
    });
    value
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn report_reduced_motion(on: bool) {
    set_reduced_motion(on);
}

// ---- The tree's side: nodes on their way from one look to the next

use std::collections::HashMap;

use deltaui_reactive::Instant;
use kurbo::{Affine, Rect, Vec2};
use taffy::NodeId;

use crate::style::Style;
use crate::tree::Tree;

/// A node moving from the look it had to the one it has now.
pub(crate) struct NodeMotion {
    /// What it looked like when the change began (possibly halfway through another one).
    from: Style,
    start: Instant,
    transition: Transition,
    /// It was removed and moves to its [`Style::exit`] look before it goes.
    exit: bool,
}

/// Where a node with an exit look was last painted: what `Tree::paint` got for it.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub(crate) origin: Vec2,
    pub(crate) at: (f64, f64),
    pub(crate) clip: Rect,
    pub(crate) xf: Affine,
}

/// A removed node that is still painted while it moves to its exit look.
pub(crate) struct Ghost {
    pub(crate) root: NodeId,
    pub(crate) place: Place,
    /// It was in a layer (a popup, a dialog): it is painted over the layers.
    pub(crate) over_layers: bool,
}

/// The tree's motion state.
#[derive(Default)]
pub(crate) struct Moving {
    /// The theme's tokens.
    tokens: Motion,
    /// Reduced motion: everything snaps.
    reduced: bool,
    /// Nodes painted in motion in the last frame.
    pub(crate) nodes: Vec<NodeId>,
    /// Where the nodes with an exit look were painted last.
    pub(crate) places: HashMap<NodeId, Place>,
}

impl Tree {
    /// Follows the theme's motion tokens and the reduced motion setting.
    pub(crate) fn set_motion(&mut self, tokens: Motion, reduced: bool) {
        self.moving.tokens = tokens;
        self.moving.reduced = reduced;
    }

    /// The transition changes of a node with `style` move with, if any.
    fn transition_for(&self, style: &Style) -> Option<Transition> {
        if self.moving.reduced {
            return None;
        }
        let t = style
            .transition
            .or_else(|| style.has_variants().then_some(self.moving.tokens.state))?;
        t.moves().then_some(t)
    }

    /// The transition of `style`'s enter and exit looks.
    fn presence_for(&self, style: &Style) -> Option<Transition> {
        if self.moving.reduced {
            return None;
        }
        let t = style.transition.unwrap_or(self.moving.tokens.presence);
        t.moves().then_some(t)
    }

    /// The look a node moves to: its style in its current state (and its exit look if it was
    /// removed).
    fn target_style(&self, id: NodeId) -> Style {
        let style = self.resolved_style(id);
        match (&self.node(id).motion, &self.node(id).style.exit) {
            (Some(m), Some(exit)) if m.exit => style.merged(exit),
            _ => style,
        }
    }

    /// The look a node is painted with now: its style, or on the way there.
    pub(crate) fn displayed_style(&self, id: NodeId) -> Style {
        let Some(m) = &self.node(id).motion else {
            return self.resolved_style(id);
        };
        let target = self.target_style(id);
        let elapsed = m.start.elapsed();
        if elapsed >= m.transition.duration {
            return target;
        }
        m.from.toward(&target, m.transition.progress(elapsed))
    }

    /// Starts a motion from the node's current look, before a change of its state or style.
    fn begin_motion(&mut self, id: NodeId, transition: Transition, exit: bool) {
        let from = self.displayed_style(id);
        self.node_mut(id).motion = Some(Box::new(NodeMotion {
            from,
            start: Instant::now(),
            transition,
            exit,
        }));
    }

    /// Called before the hover, press or focus flag (`state`) of `id` changes.
    pub(crate) fn before_state_change(&mut self, id: NodeId, state: crate::Variant) {
        let n = self.node(id);
        if !n.painted || !n.style.variants.iter().any(|(v, _)| *v == state) {
            return;
        }
        if let Some(t) = self.transition_for(&n.style) {
            self.begin_motion(id, t, false);
        }
    }

    /// Called before the style of `id` is replaced by `new`.
    pub(crate) fn before_style_change(&mut self, id: NodeId, new: &Style) {
        let n = self.node(id);
        if !n.painted {
            return;
        }
        if n.style.same_paint(new) && n.style.same_layer(new) {
            return;
        }
        if let Some(t) = self.transition_for(new) {
            self.begin_motion(id, t, false);
        }
    }

    /// Called after a style with an enter look was set on a node that was never painted.
    pub(crate) fn begin_enter(&mut self, id: NodeId) {
        let n = self.node(id);
        let Some(enter) = n.style.enter.as_deref() else {
            return;
        };
        if n.painted || n.motion.is_some() {
            return;
        }
        let Some(transition) = self.presence_for(&n.style) else {
            return;
        };
        let from = self.resolved_style(id).merged(enter);
        self.node_mut(id).motion = Some(Box::new(NodeMotion {
            from,
            start: Instant::now(),
            transition,
            exit: false,
        }));
    }

    /// Instead of removing `id` (in `win`), keeps it painted where it was while it moves to its
    /// exit look. False when it has none, or can't (never painted, reduced motion).
    pub(crate) fn begin_exit(&mut self, id: NodeId, win: usize) -> bool {
        let n = self.node(id);
        if n.motion.as_ref().is_some_and(|m| m.exit) {
            return true; // already going
        }
        if n.style.exit.is_none() || !n.painted || !self.window_alive(win) {
            return false;
        }
        let Some(&place) = self.moving.places.get(&id) else {
            return false;
        };
        let Some(transition) = self.presence_for(&n.style) else {
            return false;
        };
        let mut top = id;
        while let Some(p) = self.node(top).parent {
            top = p;
        }
        let over_layers = self.win(win).root != top;
        // The owner may already be gone. A style change can invalidate even a
        // cached leaf midway through the exit. Move its recording out of the
        // invalidation path and never invoke its drawing or measure closures again.
        let gone = self.descendants(id);
        for &child in &gone {
            self.theme_of.remove(&child);
            if let Some(ctx @ crate::tree::Ctx::Custom(_)) = self.taffy.get_node_context_mut(child)
            {
                let cached = self.nodes[crate::tree::ix(child)]
                    .as_mut()
                    .and_then(|n| n.scene.take());
                *ctx = crate::tree::Ctx::Frozen(Box::new(cached.map(|s| s.0).unwrap_or_default()));
            }
        }
        self.drop_interaction_state(&gone);
        self.begin_motion(id, transition, true);
        self.detach(id);
        self.win_mut(win).ghosts.push(Ghost {
            root: id,
            place,
            over_layers,
        });
        self.mark_window_dirty(win);
        true
    }

    /// Starts the exit of `id` if it has an exit look (see [`begin_exit`](Self::begin_exit)).
    pub(crate) fn exit_if_styled(&mut self, id: NodeId) -> bool {
        if self.node(id).style.exit.is_none() {
            return false;
        }
        self.window_of(id)
            .is_some_and(|win| self.begin_exit(id, win))
    }

    /// At the start of a frame: what moved in the last one is painted again, with its scene
    /// (and the text below, if its color moves) built anew.
    pub(crate) fn step_motion(&mut self) {
        let nodes = std::mem::take(&mut self.moving.nodes);
        for id in nodes {
            if !self.exists(id) {
                continue;
            }
            let Some(m) = &self.node(id).motion else {
                continue;
            };
            let target = self.target_style(id);
            let paint = !m.from.same_paint(&target);
            let color = m.from.color != target.color;
            if paint {
                self.scroll_layer_note(id);
                self.nodes[crate::tree::ix(id)].as_mut().unwrap().scene = None;
            }
            if color {
                self.invalidate_text_below(id);
            }
        }
    }

    /// After a node was painted: notes it for the next frame while it moves, and forgets the
    /// motion once it arrived (its scene was built at the target). A ghost keeps its motion: it
    /// is removed when it arrived.
    pub(crate) fn after_paint_motion(&mut self, id: NodeId) {
        let n = self.nodes[crate::tree::ix(id)].as_mut().unwrap();
        n.painted = true;
        let Some(m) = &n.motion else {
            return;
        };
        if m.start.elapsed() < m.transition.duration {
            self.moving.nodes.push(id);
        } else if !m.exit {
            n.motion = None;
        }
    }

    /// Whether something is moving: the next frame has to be drawn.
    #[cfg_attr(
        not(any(target_arch = "wasm32", target_os = "android")),
        allow(dead_code)
    )]
    pub(crate) fn in_motion(&self) -> bool {
        !self.moving.nodes.is_empty() || self.wins.iter().flatten().any(|w| !w.ghosts.is_empty())
    }

    /// After a frame was handed to the host: the windows with nodes in motion are drawn again.
    pub(crate) fn keep_moving(&mut self) {
        for i in 0..self.moving.nodes.len() {
            let id = self.moving.nodes[i];
            if self.exists(id) {
                self.note_dirty(id);
            }
        }
        for w in 0..self.wins.len() {
            if self.wins[w].as_ref().is_some_and(|w| !w.ghosts.is_empty()) {
                self.mark_window_dirty(w);
            }
        }
    }

    /// Paints the ghosts of `win` (those over the layers, or those below them) and removes the
    /// ones that arrived.
    pub(crate) fn paint_ghosts(
        &mut self,
        win: usize,
        over_layers: bool,
        out: &mut imaging::record::Scene,
    ) {
        let mut i = 0;
        while i < self.win(win).ghosts.len() {
            let g = &self.win(win).ghosts[i];
            if g.over_layers != over_layers {
                i += 1;
                continue;
            }
            let (root, p) = (g.root, g.place);
            self.paint(root, p.origin, p.at, p.clip, p.xf, out);
            let arrived = self
                .node(root)
                .motion
                .as_ref()
                .is_none_or(|m| m.start.elapsed() >= m.transition.duration);
            if arrived {
                self.win_mut(win).ghosts.remove(i);
                self.remove_subtree(root);
                self.mark_window_dirty(win);
            } else {
                i += 1;
            }
        }
    }

    /// Where `id` was painted, if it has an exit look.
    pub(crate) fn note_place(&mut self, id: NodeId, place: Place) {
        if self.node(id).style.exit.is_some() {
            self.moving.places.insert(id, place);
        }
    }
}
