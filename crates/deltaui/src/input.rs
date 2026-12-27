//! Input: hit testing, pointer routing with capture, hover/press/focus state, keyboard
//! traversal. Handlers never run while the tree is borrowed: routing collects them first.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use kurbo::{Point, Rect, Vec2};
use taffy::prelude::*;
use ui_events::keyboard::KeyboardEvent;
use ui_events::keyboard::{Key, KeyState, NamedKey};

use crate::tree::*;

type Call = Box<dyn FnOnce()>;

/// Maximum initial touch-fling speed per axis in logical pixels per second.
const MAX_FLING_SPEED: f64 = 6500.0;

/// Modifier keys held during an event.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

fn run(calls: Vec<Call>) {
    for c in calls {
        c();
    }
}

impl Tree {
    fn interactive(n: &Node) -> bool {
        n.h().any()
            || n.block
            || n.focusable
            || n.cursor != Cursor::Default
            || n.style
                .variants
                .iter()
                .any(|(v, _)| *v == crate::style::Variant::Hovered)
    }

    /// `at`: where the parent sits, unrounded, from the layout root (see `Tree::rounded_at`).
    fn hit_in(
        &self,
        id: NodeId,
        origin: Vec2,
        at: (f64, f64),
        x: f64,
        y: f64,
        any: bool,
    ) -> Option<NodeId> {
        let mut out = Vec::new();
        self.collect_in(id, origin, at, x, y, any, false, &mut out);
        out.first().copied()
    }

    /// Pushes the nodes under (x, y) onto `out`, topmost first: only the first one unless
    /// `all`. Returns true when the search is over.
    #[allow(clippy::too_many_arguments)]
    fn collect_in(
        &self,
        id: NodeId,
        origin: Vec2,
        at: (f64, f64),
        x: f64,
        y: f64,
        any: bool,
        all: bool,
        out: &mut Vec<NodeId>,
    ) -> bool {
        let n = self.node(id);
        if !n.shown {
            return false;
        }
        let l = self.rounded_at(id, at);
        let at = self.unrounded_below(at, id);
        let (x0, y0) = (
            origin.x + l.location.x as f64,
            origin.y + l.location.y as f64,
        );
        // A moved, scaled or rotated node (and what is in it) is hit where it is drawn.
        let (x, y) = match self.layer_transform_of(
            id,
            Rect::from_origin_size((x0, y0), (l.size.width as f64, l.size.height as f64)),
        ) {
            Some(t) => {
                let p = t.inverse() * Point::new(x, y);
                (p.x, p.y)
            }
            None => (x, y),
        };
        let inside =
            x >= x0 && x < x0 + l.size.width as f64 && y >= y0 && y < y0 + l.size.height as f64;
        if n.clip && !inside {
            return false;
        }
        // Nothing below reaches beyond Taffy's overflow box (from the padding box's corner),
        // unless it is moved by a transform: skip the subtree when the point is outside it.
        if !inside && !n.ink_below {
            let o = l.scrollable_overflow_rect;
            let (bx, by) = (x0 + l.border.left as f64, y0 + l.border.top as f64);
            if !(x >= bx + o.left() as f64
                && x < bx + o.right() as f64
                && y >= by + o.top() as f64
                && y < by + o.bottom() as f64)
            {
                return false;
            }
        }
        let child_origin = Vec2::new(x0 - n.scroll.0, y0 - n.scroll.1);
        for c in n.children.iter().rev() {
            if self.collect_in(*c, child_origin, at, x, y, any, all, out) {
                return true;
            }
        }
        if inside && (any || Self::interactive(n) || self.watches_hover(id)) {
            out.push(id);
            return !all;
        }
        false
    }

    /// The deepest interactive node under (x, y), layers first.
    pub fn hit(&self, win: WinId, x: f64, y: f64) -> Option<NodeId> {
        self.hit_with(win, x, y, false)
    }

    /// The deepest node at all under (x, y).
    pub fn hit_any(&self, win: WinId, x: f64, y: f64) -> Option<NodeId> {
        self.hit_with(win, x, y, true)
    }

    fn hit_with(&self, win: WinId, x: f64, y: f64, any: bool) -> Option<NodeId> {
        let w = self.win(win);
        for l in w.layers.iter().rev() {
            if let Some(h) = self.hit_in(
                l.root,
                Vec2::new(l.pos.0 as f64, l.pos.1 as f64),
                (0.0, 0.0),
                x,
                y,
                any,
            ) {
                // The bare root of a layer (a modal's scrim) covers the window's title bar and
                // borders, which keep working: moving, minimizing and resizing don't depend on
                // the app.
                if h == l.root
                    && let Some(c) = self.chrome_hit(w.root, x, y, any)
                {
                    return Some(c);
                }
                return Some(h);
            }
        }
        self.hit_in(w.root, Vec2::ZERO, (0.0, 0.0), x, y, any)
    }

    /// What is under (x, y) in the window's own frame (see `Node::chrome`), if anything.
    fn chrome_hit(&self, root: NodeId, x: f64, y: f64, any: bool) -> Option<NodeId> {
        let h = self.hit_in(root, Vec2::ZERO, (0.0, 0.0), x, y, any)?;
        self.chain(Some(h))
            .iter()
            .any(|i| self.node(*i).chrome)
            .then_some(h)
    }

    fn chain(&self, id: Option<NodeId>) -> Vec<NodeId> {
        let mut v = Vec::new();
        let mut cur = id;
        while let Some(i) = cur {
            v.push(i);
            cur = self.node(i).parent;
        }
        v
    }

    /// Invalidates what a changed state flag (hovered, pressed, focused) affects: the node if
    /// its look depends on state (style variants, or a custom drawing that gets the state), the
    /// custom leaves below that draw in its state and, where its colors depend on state, the
    /// text below. A row or card without variants around a hovered button keeps its scene.
    fn state_changed(&mut self, id: NodeId) {
        let has_variants = self.node(id).style.has_variants();
        let draws_state =
            matches!(self.taffy.get_node_context(id), Some(Ctx::Custom(c)) if c.draw.is_some());
        if has_variants || draws_state {
            self.node_mut(id).scene = None;
        }
        for c in self.node(id).children.clone() {
            if matches!(self.taffy.get_node_context(c), Some(Ctx::Custom(cu)) if cu.inherit) {
                self.node_mut(c).scene = None;
            }
        }
        if has_variants {
            self.invalidate_text_below(id);
        }
    }

    fn set_hot(&mut self, win: WinId, new: Option<NodeId>, calls: &mut Vec<Call>) {
        let old = self.win(win).hovered;
        if old == new {
            return;
        }
        let (a, b) = (self.chain(old), self.chain(new));
        for id in a.iter().filter(|i| !b.contains(i)) {
            self.before_state_change(*id, crate::Variant::Hovered);
            self.node_mut(*id).hot = false;
            self.sync_interaction(*id, Interaction::Hovered);
            self.state_changed(*id);
            if let Some(h) = self.node(*id).h().hover.clone() {
                calls.push(Box::new(move || h(false)));
            }
        }
        for id in b.iter().filter(|i| !a.contains(i)) {
            self.before_state_change(*id, crate::Variant::Hovered);
            self.node_mut(*id).hot = true;
            self.sync_interaction(*id, Interaction::Hovered);
            self.state_changed(*id);
            if let Some(h) = self.node(*id).h().hover.clone() {
                calls.push(Box::new(move || h(true)));
            }
        }
        self.win_mut(win).hovered = new;
        self.update_cursor(win);
    }

    /// Takes the window's cursor from what is under the pointer.
    pub(crate) fn update_cursor(&mut self, win: WinId) {
        let cursor = self
            .chain(self.win(win).hovered)
            .into_iter()
            .map(|i| self.node(i).cursor)
            .find(|c| *c != Cursor::Default)
            .unwrap_or(Cursor::Default);
        self.win_mut(win).cursor = cursor;
    }

    fn set_active(&mut self, win: WinId, new: Option<NodeId>) {
        let old = self.win(win).pressed;
        if old == new {
            return;
        }
        let (a, b) = (self.chain(old), self.chain(new));
        for id in a.iter().filter(|i| !b.contains(i)) {
            self.before_state_change(*id, crate::Variant::Pressed);
            self.node_mut(*id).active = false;
            self.state_changed(*id);
        }
        for id in b.iter().filter(|i| !a.contains(i)) {
            self.before_state_change(*id, crate::Variant::Pressed);
            self.node_mut(*id).active = true;
            self.state_changed(*id);
        }
        self.win_mut(win).pressed = new;
    }

    fn set_focus_inner(&mut self, win: WinId, new: Option<NodeId>, calls: &mut Vec<Call>) {
        let old = self.win(win).focused;
        if old == new {
            return;
        }
        let (a, b) = (self.chain(old), self.chain(new));
        for id in a.iter().filter(|i| !b.contains(i)) {
            self.before_state_change(*id, crate::Variant::Focused);
            self.node_mut(*id).focus_within = false;
            self.sync_interaction(*id, Interaction::FocusWithin);
            self.state_changed(*id);
            if let Some(h) = self.node(*id).h().focus_within.clone() {
                calls.push(Box::new(move || h(false)));
            }
        }
        // After a touch, a ring would stay on a button nobody uses the keyboard for (text fields
        // keep theirs: they show where typing goes).
        let hidden = self.win(win).touch && new.is_some_and(|t| self.node(t).h().text.is_none());
        for id in b.iter().filter(|i| !a.contains(i)) {
            self.before_state_change(*id, crate::Variant::Focused);
            self.node_mut(*id).focus_within = true;
            self.sync_interaction(*id, Interaction::FocusWithin);
            self.node_mut(*id).focus_hidden = hidden;
            self.state_changed(*id);
            if let Some(h) = self.node(*id).h().focus_within.clone() {
                calls.push(Box::new(move || h(true)));
            }
        }
        if let Some(o) = old {
            self.node_mut(o).own_focus = false;
            self.sync_interaction(o, Interaction::Focused);
            if let Some(h) = self.node(o).h().focus.clone() {
                calls.push(Box::new(move || h(false)));
            }
        }
        if let Some(n) = new {
            self.node_mut(n).own_focus = true;
            self.sync_interaction(n, Interaction::Focused);
            if let Some(h) = self.node(n).h().focus.clone() {
                calls.push(Box::new(move || h(true)));
            }
        }
        self.win_mut(win).focused = new;
    }

    /// Forgets hover, press, capture and focus on nodes that go away or are hidden.
    pub(crate) fn drop_interaction_state(&mut self, gone: &[NodeId]) {
        let mut sink = Vec::new();
        for win in 0..self.wins.len() {
            if self.wins[win].is_none() {
                continue;
            }
            let (h, p, c, f) = {
                let w = self.win(win);
                (w.hovered, w.pressed, w.captured.clone(), w.focused)
            };
            if h.is_some_and(|x| gone.contains(&x)) {
                self.set_hot(win, None, &mut sink);
            }
            if p.is_some_and(|x| gone.contains(&x)) {
                self.set_active(win, None);
            }
            if c.iter().any(|(x, _)| gone.contains(x)) {
                // The source of a drag keeps the pointer while it is only hidden: the
                // drag goes on elsewhere.
                let dragging = crate::widgets::dnd_source();
                self.win_mut(win)
                    .captured
                    .retain(|(x, _)| !gone.contains(x) || Some(*x) == dragging);
            }
            if let Some(x) = f.filter(|x| gone.contains(x)) {
                let was_text_input = self.node(x).h().text.is_some();
                self.set_focus_inner(win, None, &mut sink);
                // The field's own focus handler is dropped with it (below), so it can't tell
                // the on-screen keyboard to go away: do it here. A field that takes the focus
                // later brings the keyboard back.
                if was_text_input {
                    crate::ime::set_active(Some(win), false, Default::default());
                }
            }
        }
        // Focus handlers of removed nodes are dropped with them.
        drop(sink);
    }

    pub(crate) fn drop_focus_if_disabled(&mut self, id: NodeId) {
        let all = self.descendants(id);
        let mut sink = Vec::new();
        for win in 0..self.wins.len() {
            if self.wins[win]
                .as_ref()
                .is_some_and(|w| w.focused.is_some_and(|f| all.contains(&f)))
            {
                self.set_focus_inner(win, None, &mut sink);
            }
        }
        // Called with the tree borrowed (from `set_disabled`): the focus handlers run after.
        crate::tree::after_tree(sink);
    }

    pub fn focused(&self, win: WinId) -> Option<NodeId> {
        self.win(win).focused
    }

    pub fn cursor(&self, win: WinId) -> Cursor {
        self.win(win).cursor
    }

    /// The focus target for a node: itself, or the closest focusable ancestor.
    fn focus_target(&self, id: Option<NodeId>) -> Option<NodeId> {
        let mut cur = id;
        while let Some(i) = cur {
            let n = self.node(i);
            if n.focusable && !self.is_disabled(i) && self.visible(i) {
                return Some(i);
            }
            cur = n.parent;
        }
        None
    }

    /// The first focusable node in or at `id`.
    pub fn first_focusable(&self, id: NodeId) -> Option<NodeId> {
        self.walk(id).into_iter().find(|i| {
            let n = self.node(*i);
            n.focusable && !self.is_disabled(*i) && self.visible(*i)
        })
    }

    /// Nodes Tab goes through, in order, restricted to the topmost layer.
    fn tab_order(&self, win: WinId) -> Vec<NodeId> {
        let w = self.win(win);
        let root = w.layers.last().map(|l| l.root).unwrap_or(w.root);
        self.walk(root)
            .into_iter()
            .filter(|i| {
                let n = self.node(*i);
                n.focusable && n.tab_stop && !self.is_disabled(*i) && self.visible(*i)
            })
            .collect()
    }

    /// The thumb's (start, length) on one axis of a scroll area, relative to the area's box.
    pub(crate) fn bar_span(
        &self,
        id: NodeId,
        vertical: bool,
        look: &crate::scrollbar::Look,
    ) -> Option<(f64, f64)> {
        let (mx, my) = self.scroll_max(id);
        let r = self.rect_of(id);
        let s = self.node(id).scroll;
        if vertical {
            look.thumb_span(r.height(), my, s.1)
        } else {
            look.thumb_span(r.width(), mx, s.0)
        }
    }

    /// Whether (x, y) is on the bar of a scroll area in the chain of `hit`; the area, the axis
    /// and where along the thumb it was grabbed.
    fn bar_hit(&self, hit: Option<NodeId>, x: f64, y: f64) -> Option<(NodeId, bool, f64)> {
        for id in self.chain(hit) {
            let Ok(s) = self.taffy.style(id) else {
                continue;
            };
            let (sx, sy) = (
                s.overflow.x == taffy::Overflow::Scroll,
                s.overflow.y == taffy::Overflow::Scroll,
            );
            if !(sx || sy) || !self.node(id).clip {
                continue;
            }
            let r = self.rect_of(id);
            let look = crate::scrollbar::Look::current();
            let zone = look.grab_zone;
            let grab = |rel: f64, (start, len): (f64, f64)| {
                if rel >= start && rel <= start + len {
                    rel - start
                } else {
                    len / 2.0
                }
            };
            if sy
                && x >= r.x1 - zone
                && x <= r.x1
                && let Some(span) = self.bar_span(id, true, &look)
            {
                return Some((id, true, grab(y - r.y0, span)));
            }
            if sx
                && y >= r.y1 - zone
                && y <= r.y1
                && let Some(span) = self.bar_span(id, false, &look)
            {
                return Some((id, false, grab(x - r.x0, span)));
            }
        }
        None
    }

    /// The scroll area a finger pressing `hit` would scroll: the closest one with something to
    /// scroll (or that refreshes), unless a control that handles drags itself is in between.
    fn touch_scroll_area(&self, hit: Option<NodeId>) -> Option<NodeId> {
        let mut child_owns_press = false;
        let mut drag_blocked = false;
        for id in self.chain(hit) {
            let is_scroll_area = self.is_scroll_area(id);
            if is_scroll_area {
                let (mx, my) = self.scroll_max(id);
                if mx > 0.5 || my > 0.5 || crate::widgets::touch::can_pull(id) {
                    return Some(id);
                }
            }
            let node = self.node(id);
            if !drag_blocked
                && node
                    .drag_gesture
                    .is_some_and(|through| through || !child_owns_press)
            {
                return None;
            }
            let handlers = node.h();
            if handlers.own_scroll.as_ref().is_some_and(|f| f(self)) {
                return Some(id);
            }
            if handlers.pointer.is_some() && !node.touch_scroll_through {
                return None;
            }
            // Match the observer's press ownership and stop considering gestures beyond a block.
            child_owns_press |= handlers.click.is_some() || handlers.pointer.is_some();
            drag_blocked |= node.block && !is_scroll_area;
        }
        None
    }

    /// The handler that scrolls `id`, if it does that itself.
    pub(crate) fn own_scroll_handler(&self, id: NodeId) -> Option<WheelFn> {
        let handlers = self.node(id).h();
        handlers.own_scroll.as_ref()?;
        handlers.wheel.clone()
    }

    /// The closest scroll area around `area` that can scroll along the x axis (`sideways`) or
    /// the y axis, unless a control that handles drags itself is in between.
    fn outer_scroll_area(&self, area: NodeId, sideways: bool) -> Option<NodeId> {
        for id in self.chain(self.node(area).parent) {
            if self.is_scroll_area(id) {
                let (mx, my) = self.scroll_max(id);
                if (if sideways { mx } else { my }) > 0.5 {
                    return Some(id);
                }
            }
            let node = self.node(id);
            if node.drag_gesture.is_some()
                || (node.h().pointer.is_some() && !node.touch_scroll_through)
            {
                return None;
            }
        }
        None
    }

    /// Scrolls `area` with a finger that moved by (dx, dy): the content follows the finger.
    fn drag_scroll(&mut self, area: NodeId, dx: f64, dy: f64) {
        let mut dy = dy;
        if self.node(area).scroll.1 <= 0.0 {
            let (offset, rest) = crate::widgets::touch::pull_by(area, dy);
            if let Some(o) = offset {
                let s = self.node(area).scroll;
                self.set_scroll_raw(area, (s.0, o));
            }
            dy = rest;
        }
        let s = self.node(area).scroll;
        if s.1 < 0.0 {
            return;
        }
        self.scroll_to(area, s.0 - dx, s.1 - dy);
    }

    /// Moves the dragged thumb to the pointer.
    fn drag_bar(&mut self, x: f64, y: f64) {
        let Some((id, vertical, grab)) = self.bar_drag else {
            return;
        };
        if !self.exists(id) {
            self.bar_drag = None;
            return;
        }
        let look = crate::scrollbar::Look::current();
        let Some((_, len)) = self.bar_span(id, vertical, &look) else {
            return;
        };
        let r = self.rect_of(id);
        let (mx, my) = self.scroll_max(id);
        let (view, max) = if vertical {
            (r.height(), my)
        } else {
            (r.width(), mx)
        };
        let pos = if vertical { y - r.y0 } else { x - r.x0 } - grab;
        let at = look.offset_for(view, len, max, pos);
        let s = self.node(id).scroll;
        if vertical {
            self.scroll_to(id, s.0, at);
        } else {
            self.scroll_to(id, at, s.1);
        }
    }

    pub(crate) fn route_pointer(&mut self, win: WinId, ev: PointerEvent) -> Vec<Call> {
        let mut calls: Vec<Call> = Vec::new();
        self.mods = ev.mods;
        let (x, y) = (ev.x, ev.y);
        let hit = self.hit(win, x, y);
        let glided = (ev.phase == Phase::Down)
            .then(|| self.win_mut(win).fling.take())
            .flatten()
            .map(|f| f.area());
        // Scroll bar thumbs: pressing the bar of a scroll area grabs it.
        match ev.phase {
            Phase::Down if ev.button == 0 => {
                // (A bar drag whose release got lost ends here.)
                if self.bar_pointer == ev.id {
                    self.bar_drag = None;
                }
                if self.bar_drag.is_none()
                    && let Some(grab) = self.bar_hit(hit, x, y)
                {
                    self.bar_drag = Some(grab);
                    self.bar_pointer = ev.id;
                    self.drag_bar(x, y);
                    // The thumb shows that it is held.
                    self.mark_window_dirty(win);
                    return calls;
                }
            }
            Phase::Move if self.bar_drag.is_some() && self.bar_pointer == ev.id => {
                self.drag_bar(x, y);
                return calls;
            }
            Phase::Up | Phase::Cancel if self.bar_drag.is_some() && self.bar_pointer == ev.id => {
                self.bar_drag = None;
                self.mark_window_dirty(win);
                return calls;
            }
            _ => {}
        }
        // A finger that drags over a scroll area scrolls it (and cancels the press it started).
        if ev.touch {
            match ev.phase {
                Phase::Down if ev.button == 0 => {
                    // A finger that goes down while another is thought to be scrolling: the
                    // other one's release got lost (or it is a second finger); the newest wins,
                    // so a missed Up can't leave touch scrolling dead.
                    if let Some(old) = self.touch_scroll.take() {
                        let area = old.area;
                        calls.push(Box::new(move || crate::widgets::touch::pull_end(area)));
                    }
                    if let Some(area) = self.touch_scroll_area(hit) {
                        // A finger that stops a gliding text isn't a tap in it.
                        let stops = glided == Some(area) && self.own_scroll_handler(area).is_some();
                        self.touch_scroll = Some(TouchScroll {
                            id: ev.id,
                            area,
                            start: (x, y),
                            last: (x, y),
                            moved: stops,
                            samples: Vec::new(),
                        });
                        if stops {
                            return calls;
                        }
                        crate::widgets::touch::pull_begin(area);
                    }
                }
                Phase::Move if self.touch_scroll.as_ref().is_some_and(|t| t.id == ev.id) => {
                    let mut ts = self.touch_scroll.take().unwrap();
                    let mut cross_axis = !ts.moved && {
                        // A drag along an axis the area can't scroll on belongs to whatever
                        // gesture is around it (a pager that swipes between pages).
                        let (dx, dy) = ((x - ts.start.0).abs(), (y - ts.start.1).abs());
                        let (mx, my) = if self.own_scroll_handler(ts.area).is_some() {
                            (0.0, f64::INFINITY)
                        } else {
                            self.scroll_max(ts.area)
                        };
                        if dx > dy {
                            mx <= 0.5
                        } else {
                            my <= 0.5 && !crate::widgets::touch::can_pull(ts.area)
                        }
                    };
                    if !ts.moved && (x - ts.start.0).hypot(y - ts.start.1) <= 10.0 {
                        // Not decided yet: gestures around the area wait for it, or they would
                        // start a drag that the scrolling then cancels.
                        self.touch_scroll = Some(ts);
                        return calls;
                    }
                    // A scroll area further out may go that way: a sideways one around a list.
                    let sideways = (x - ts.start.0).abs() > (y - ts.start.1).abs();
                    if cross_axis && let Some(outer) = self.outer_scroll_area(ts.area, sideways) {
                        let area = std::mem::replace(&mut ts.area, outer);
                        calls.push(Box::new(move || crate::widgets::touch::pull_end(area)));
                        cross_axis = false;
                    }
                    if cross_axis {
                        let area = ts.area;
                        calls.push(Box::new(move || crate::widgets::touch::pull_end(area)));
                    } else {
                        if !ts.moved {
                            // From now on the finger scrolls: what it pressed is let go.
                            calls.extend(self.route_pointer(
                                win,
                                PointerEvent {
                                    phase: Phase::Cancel,
                                    ..ev
                                },
                            ));
                            ts.moved = true;
                        }
                        let (dx, dy) = (x - ts.last.0, y - ts.last.1);
                        ts.last = (x, y);
                        ts.samples.push((event_secs(&ev), dx, dy));
                        if ts.samples.len() > 6 {
                            ts.samples.remove(0);
                        }
                        if let Some(scroll) = self.own_scroll_handler(ts.area) {
                            calls.push(Box::new(move || {
                                scroll(-dx, -dy);
                            }));
                        } else {
                            self.drag_scroll(ts.area, dx, dy);
                        }
                        self.touch_scroll = Some(ts);
                        return calls;
                    }
                }
                Phase::Up | Phase::Cancel
                    if self.touch_scroll.as_ref().is_some_and(|t| t.id == ev.id) =>
                {
                    let ts = self.touch_scroll.take().unwrap();
                    let area = ts.area;
                    let moved = ts.moved;
                    let now = event_secs(&ev);
                    let recent: Vec<_> =
                        ts.samples.iter().filter(|(t, ..)| now - *t < 0.1).collect();
                    calls.push(Box::new(move || crate::widgets::touch::pull_end(area)));
                    if moved {
                        if ev.phase == Phase::Up && recent.len() >= 2 {
                            let span = recent.last().unwrap().0 - recent[0].0;
                            // Hardware timestamps measure the gesture even when moves arrive in
                            // bursts. For untimed events keep a conservative minimum instead.
                            let span = if ev.time_ns != 0 && span > 0.0 {
                                span.max(0.008)
                            } else {
                                span.max(0.05)
                            };
                            let (sx, sy) = recent[1..]
                                .iter()
                                .fold((0.0, 0.0), |a, (_, dx, dy)| (a.0 + dx, a.1 + dy));
                            let v = (
                                (sx / span).clamp(-MAX_FLING_SPEED, MAX_FLING_SPEED),
                                (sy / span).clamp(-MAX_FLING_SPEED, MAX_FLING_SPEED),
                            );
                            calls.push(Box::new(move || crate::widgets::touch::fling(area, v)));
                        }
                        return calls;
                    }
                }
                _ => {}
            }
        }
        let local = |t: &Tree, id: NodeId| {
            let r = t.rect_of(id);
            (x - r.x0, y - r.y0)
        };
        let mk = |t: &Tree, id: NodeId, phase: Phase| {
            let (lx, ly) = local(t, id);
            Ptr {
                phase,
                x: lx,
                y: ly,
                wx: x,
                wy: y,
                button: ev.button,
                touch: ev.touch,
                id: ev.id,
                owned: false,
                shift: ev.mods.shift,
                ctrl: ev.mods.ctrl,
                alt: ev.mods.alt,
                meta: ev.mods.meta,
            }
        };
        match ev.phase {
            Phase::Down => {
                // Layers (menus, dropdowns) close when the pointer goes down outside of them.
                let mut dismissed = Vec::new();
                for l in self.win(win).layers.iter().rev() {
                    let b = &l.behavior;
                    if let Some(f) = &b.dismiss_outside {
                        let in_group = b.group.as_ref().is_some_and(|g| {
                            g.borrow()
                                .iter()
                                .any(|g| self.exists(*g) && self.inside_layer(*g, &[], hit))
                        });
                        if !self.inside_layer(l.root, &b.keep, hit) && !in_group {
                            dismissed.push(f.clone());
                        }
                    }
                    // A modal layer takes everything: layers below it don't see the press.
                    if self.node(l.root).block {
                        break;
                    }
                }
                for f in dismissed {
                    calls.push(Box::new(move || f()));
                }
                self.set_hot(win, hit, &mut calls);
                let mut chain = self.chain(hit);
                // A blocking node (a dialog inside its scrim) keeps presses from reaching what
                // is above it.
                if let Some(i) = chain.iter().position(|i| self.node(*i).block) {
                    chain.truncate(i + 1);
                }
                if ev.button == 2
                    && let Some(h) = chain
                        .iter()
                        .find_map(|i| self.node(*i).h().secondary.clone().map(|h| (*i, h)))
                {
                    let p = Point::new(x, y);
                    calls.push(Box::new(move || (h.1)(p)));
                    return calls;
                }
                // Observers (gestures) see the press and what follows. A scroll area blocks
                // presses from what is above it, but not from gestures there (a pager around a
                // list).
                let owner_depth = chain.iter().position(|i| {
                    let n = self.node(*i);
                    n.h().click.is_some() || n.h().pointer.is_some()
                });
                let mut observed = chain.clone();
                let mut above = chain
                    .last()
                    .copied()
                    .filter(|top| self.is_scroll_area(*top))
                    .and_then(|top| self.node(top).parent);
                while let Some(id) = above {
                    observed.push(id);
                    if self.node(id).block && !self.is_scroll_area(id) {
                        break;
                    }
                    above = self.node(id).parent;
                }
                for (depth, id) in observed.iter().enumerate() {
                    if let Some(h) = self.node(*id).h().observe.clone() {
                        let mut p = mk(self, *id, Phase::Down);
                        p.owned = owner_depth.is_some_and(|d| d < depth);
                        calls.push(Box::new(move || {
                            h(&p);
                        }));
                        self.win_mut(win).observing.push((*id, ev.id));
                    }
                }
                self.win_mut(win).touch = ev.touch;
                let target = self.focus_target(hit);
                // A tap on a button (any control that isn't a text field) while a text field has
                // the focus leaves the focus there, as on Android: the keyboard stays open, and the
                // window doesn't shrink back under the finger, which made the release miss the
                // button. A tap on nothing focusable still ends the editing.
                let typing = self
                    .win(win)
                    .focused
                    .is_some_and(|f| self.node(f).h().text.is_some());
                let keep_typing =
                    ev.touch && typing && target.is_some_and(|t| self.node(t).h().text.is_none());
                if keep_typing && let Some(field) = self.win(win).focused {
                    // The word being composed is part of the text before the button acts on it.
                    calls.push(Box::new(move || end_composition(field)));
                }
                // What a finger may be about to scroll takes the focus itself when it is a tap:
                // otherwise the keyboard would come up with every scrolling.
                let scrolls = target.is_some()
                    && self.touch_scroll.as_ref().is_some_and(|s| {
                        s.id == ev.id
                            && Some(s.area) == target
                            && self.own_scroll_handler(s.area).is_some()
                    });
                let keep = keep_typing || scrolls || chain.iter().any(|i| self.node(*i).keep_focus);
                if !keep {
                    self.set_focus_inner(win, target, &mut calls);
                    // A tap on a button doesn't leave a focus ring on it (text fields keep theirs).
                    if ev.touch
                        && let Some(t) = target.filter(|t| self.node(*t).h().text.is_none())
                    {
                        for id in self.chain(Some(t)) {
                            self.node_mut(id).focus_hidden = true;
                            self.state_changed(id);
                        }
                    }
                }
                let click_target = chain
                    .iter()
                    .copied()
                    .find(|i| self.node(*i).h().click.is_some() && !self.is_disabled(*i));
                self.set_active(win, click_target.or(hit));
                // Each pointer has its own press; one whose release got lost ends here.
                self.win_mut(win).captured.retain(|(_, p)| *p != ev.id);
                self.press_target.retain(|(p, _)| *p != ev.id);
                if ev.button == 0
                    && let Some(t) = click_target
                {
                    self.press_target.push((ev.id, t));
                }
                for id in chain {
                    if self.is_disabled(id) {
                        break;
                    }
                    // A button in the text of a Markdown editor keeps its press.
                    if self.node(id).h().text.is_some() && click_target.is_some_and(|t| t != id) {
                        break;
                    }
                    if let Some(h) = self.node(id).h().pointer.clone() {
                        let p = mk(self, id, Phase::Down);
                        calls.push(Box::new(move || {
                            h(&p);
                        }));
                        // A pointer handler gets the moves and the release that follow.
                        self.win_mut(win).captured.push((id, ev.id));
                        self.press_target.retain(|(p, _)| *p != ev.id);
                        break;
                    }
                }
            }
            Phase::Move => {
                for (id, pid) in self.win(win).observing.clone() {
                    if pid == ev.id
                        && self.exists(id)
                        && let Some(h) = self.node(id).h().observe.clone()
                    {
                        let p = mk(self, id, Phase::Move);
                        calls.push(Box::new(move || {
                            h(&p);
                        }));
                    }
                }
                let captured = self.win(win).captured.iter().find(|(_, p)| *p == ev.id);
                if let Some(&(cap, _)) = captured {
                    if self.exists(cap)
                        && let Some(h) = self.node(cap).h().pointer.clone()
                    {
                        let p = mk(self, cap, Phase::Move);
                        calls.push(Box::new(move || {
                            h(&p);
                        }));
                    }
                    return calls;
                }
                self.set_hot(win, hit, &mut calls);
                for id in self.chain(hit) {
                    if let Some(h) = self.node(id).h().pointer.clone() {
                        let p = mk(self, id, Phase::Move);
                        calls.push(Box::new(move || {
                            h(&p);
                        }));
                        break;
                    }
                }
            }
            Phase::Up | Phase::Cancel => {
                for (id, pid) in self.win(win).observing.clone() {
                    if pid == ev.id
                        && self.exists(id)
                        && let Some(h) = self.node(id).h().observe.clone()
                    {
                        let p = mk(self, id, ev.phase);
                        calls.push(Box::new(move || {
                            h(&p);
                        }));
                    }
                }
                self.win_mut(win).observing.retain(|(_, pid)| *pid != ev.id);
                let captured = {
                    let caps = &mut self.win_mut(win).captured;
                    let i = caps.iter().position(|(_, p)| *p == ev.id);
                    i.map(|i| caps.remove(i))
                };
                if let Some((cap, _)) = captured
                    && self.exists(cap)
                    && let Some(h) = self.node(cap).h().pointer.clone()
                {
                    let p = mk(self, cap, ev.phase);
                    calls.push(Box::new(move || {
                        h(&p);
                    }));
                }
                let target = self
                    .press_target
                    .iter()
                    .position(|(p, _)| *p == ev.id)
                    .map(|i| self.press_target.remove(i).1);
                // Another finger still holding a button keeps it pressed.
                let still = self.press_target.last().map(|(_, t)| *t);
                self.set_active(win, still.filter(|t| self.exists(*t)));
                self.set_hot(win, if ev.touch { None } else { hit }, &mut calls);
                if ev.phase == Phase::Up
                    && let Some(t) = target
                {
                    let chain = self.chain(hit);
                    if chain.contains(&t)
                        && self.exists(t)
                        && let Some(h) = self.node(t).h().click.clone()
                    {
                        calls.push(Box::new(move || h()));
                    }
                }
            }
        }
        calls
    }

    /// Scrolls the nearest scroll area under the pointer, or calls the nearest wheel handler.
    ///
    /// `smooth`: the wheel moves in notches (a mouse), so a scroll area glides to where it
    /// leads instead of jumping (see `smooth_scroll`).
    pub(crate) fn route_wheel(
        &mut self,
        win: WinId,
        x: f64,
        y: f64,
        (dx, dy): (f64, f64),
        smooth: bool,
        calls: &mut Vec<Call>,
    ) -> bool {
        // Layers are tried from the top: a layer that has nothing to scroll under the pointer
        // (a tooltip, a toast, a popup's empty margin) lets the wheel through to what is below,
        // unless it blocks the pointer (a modal's scrim).
        // Within a layer every node under the pointer is tried, topmost first: an overlay that
        // covers a scroll area without scrolling itself (the invisible resize borders of a
        // custom window frame) must not hide it.
        let w = self.win(win);
        let mut starts: Vec<(Vec<NodeId>, bool)> = Vec::new();
        for l in w.layers.iter().rev() {
            let mut hits = Vec::new();
            self.collect_in(
                l.root,
                Vec2::new(l.pos.0 as f64, l.pos.1 as f64),
                (0.0, 0.0),
                x,
                y,
                true,
                true,
                &mut hits,
            );
            let blocks = !hits.is_empty() && self.node(l.root).block;
            starts.push((hits, blocks));
        }
        let mut hits = Vec::new();
        self.collect_in(w.root, Vec2::ZERO, (0.0, 0.0), x, y, true, true, &mut hits);
        starts.push((hits, true));
        for (hits, blocks) in starts {
            for hit in hits {
                if self.wheel_from(Some(hit), x, y, (dx, dy), smooth, calls) {
                    return true;
                }
            }
            if blocks {
                break;
            }
        }
        false
    }

    fn wheel_from(
        &mut self,
        start: Option<NodeId>,
        x: f64,
        y: f64,
        (dx, dy): (f64, f64),
        smooth: bool,
        calls: &mut Vec<Call>,
    ) -> bool {
        let mut cur = start;
        // Ctrl + wheel zooms where something listens for pinches.
        if self.mods.ctrl || self.mods.meta {
            let mut c = cur;
            while let Some(id) = c {
                if let Some(h) = self.node(id).h().pinch.clone() {
                    let r = self.rect_of(id);
                    let (lx, ly) = (x - r.x0, y - r.y0);
                    let scale = (-dy * 0.002).exp();
                    calls.push(Box::new(move || {
                        h(scale, lx, ly);
                    }));
                    return true;
                }
                c = self.node(id).parent;
            }
        }
        while let Some(id) = cur {
            if let Some(h) = self.node(id).h().wheel.clone() {
                // The handler runs outside the tree; when it has nothing (more) to scroll (a
                // short text field, one at its end), the wheel goes on to the areas around it.
                let parent = self.node(id).parent;
                calls.push(Box::new(move || {
                    if !h(dx, dy) {
                        let mut more = Vec::new();
                        with_tree(|t| {
                            let parent = parent.filter(|p| t.exists(*p));
                            t.wheel_from(parent, x, y, (dx, dy), smooth, &mut more)
                        });
                        run(more);
                    }
                }));
                return true;
            }
            let s = self.taffy.style(id).unwrap();
            let (sx, sy) = (
                s.overflow.x == taffy::Overflow::Scroll,
                s.overflow.y == taffy::Overflow::Scroll,
            );
            if sx || sy {
                let (mx, my) = self.scroll_max(id);
                // A gliding area counts from where it is going: the notches that follow each
                // other add up, and one that has reached its end passes the wheel on.
                let cur_s = self.scroll_target(id);
                let wants_y =
                    sy && my > 0.0 && ((dy > 0.0 && cur_s.1 < my) || (dy < 0.0 && cur_s.1 > 0.0));
                let wants_x =
                    sx && mx > 0.0 && ((dx > 0.0 && cur_s.0 < mx) || (dx < 0.0 && cur_s.0 > 0.0));
                if wants_y || wants_x {
                    let (dx, dy) = (if sx { dx } else { 0.0 }, if sy { dy } else { 0.0 });
                    return if smooth {
                        self.smooth_scroll(id, dx, dy)
                    } else {
                        self.scroll_by(id, dx, dy)
                    };
                }
            }
            cur = self.node(id).parent;
        }
        false
    }

    pub(crate) fn route_key(&mut self, win: WinId, ev: &KeyboardEvent) -> Vec<Call> {
        let mut calls: Vec<Call> = Vec::new();
        let w = self.win(win);
        let start = w
            .focused
            .or_else(|| w.layers.last().map(|l| l.root))
            .unwrap_or(w.root);
        for id in self.chain(Some(start)) {
            if self.is_disabled(id) {
                continue;
            }
            if let Some(h) = self.node(id).h().key.clone() {
                let ev = ev.clone();
                // Handlers decide; the first to return true consumes the event.
                calls.push(Box::new(move || {
                    KEY_CONSUMED.with(|c| {
                        if !c.get() && h(&ev) {
                            c.set(true);
                        }
                    });
                }));
            }
        }
        calls
    }

    /// Moves focus to the next (or previous) node in tab order.
    pub fn focus_next(&mut self, win: WinId, backwards: bool) -> Vec<Call> {
        let order = self.tab_order(win);
        let mut calls = Vec::new();
        if order.is_empty() {
            return calls;
        }
        let cur = self
            .win(win)
            .focused
            .and_then(|f| order.iter().position(|i| *i == f));
        let next = match (cur, backwards) {
            (Some(i), false) => order[(i + 1) % order.len()],
            (Some(i), true) => order[(i + order.len() - 1) % order.len()],
            (None, false) => order[0],
            (None, true) => order[order.len() - 1],
        };
        self.set_focus_inner(win, Some(next), &mut calls);
        calls
    }
}

thread_local! {
    static KEY_CONSUMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A pointer event for the window.
#[derive(Clone, Copy, Debug)]
pub struct PointerEvent {
    pub phase: Phase,
    pub x: f64,
    pub y: f64,
    pub button: u8,
    pub touch: bool,
    pub id: u64,
    pub mods: Mods,
    /// When the finger was really there (ns, any steady clock), or 0 when the platform does not say.
    /// Events arrive in bursts, so the time they are handled at is no measure of speed.
    pub time_ns: u64,
}

/// The time of a pointer event in seconds: the platform's, or the time it is handled at.
fn event_secs(ev: &PointerEvent) -> f64 {
    thread_local! {
        static EPOCH: deltaui_reactive::Instant = deltaui_reactive::Instant::now();
    }
    if ev.time_ns != 0 {
        ev.time_ns as f64 / 1e9
    } else {
        EPOCH.with(|e| e.elapsed().as_secs_f64())
    }
}

thread_local! {
    static LAST_INPUT: Cell<Option<deltaui_reactive::Instant>> = const { Cell::new(None) };
}

fn note_input() {
    LAST_INPUT.with(|l| l.set(Some(deltaui_reactive::Instant::now())));
}

/// How long the user has not used the keyboard, pointer or input method in any window of the
/// app, such as for locking it after a while. Counts from the first call if there was no input
/// yet. Input to other apps is not seen.
pub fn idle_time() -> std::time::Duration {
    let last = LAST_INPUT.with(|l| {
        let last = l.get().unwrap_or_else(deltaui_reactive::Instant::now);
        l.set(Some(last));
        last
    });
    deltaui_reactive::Instant::now().saturating_duration_since(last)
}

/// Routes a pointer event; returns whether anything may need a redraw.
pub fn pointer(win: WinId, ev: PointerEvent) {
    note_input();
    #[cfg(feature = "devtools")]
    if crate::devtools::pick_pointer(win, &ev) {
        return;
    }
    let calls = with_tree(|t| {
        if t.window_alive(win) {
            #[cfg(feature = "debug-overlay")]
            crate::debug::note_pointer(t, win, ev.x, ev.y);
            t.route_pointer(win, ev)
        } else {
            Vec::new()
        }
    });
    run(calls);
}

/// Scrolls or calls a wheel handler; returns whether something handled it.
pub fn wheel(win: WinId, x: f64, y: f64, dx: f64, dy: f64) -> bool {
    wheel_with(win, x, y, dx, dy, false)
}

/// Like [`wheel`], for a wheel that moves in notches (a mouse): scroll areas glide to where the
/// notches lead.
pub(crate) fn wheel_notched(win: WinId, x: f64, y: f64, dx: f64, dy: f64) -> bool {
    wheel_with(win, x, y, dx, dy, true)
}

fn wheel_with(win: WinId, x: f64, y: f64, dx: f64, dy: f64, smooth: bool) -> bool {
    note_input();
    let mut calls = Vec::new();
    let handled = with_tree(|t| {
        t.window_alive(win) && t.route_wheel(win, x, y, (dx, dy), smooth, &mut calls)
    });
    run(calls);
    handled
}

thread_local! {
    /// The key being routed comes from an on-screen keyboard (see [`key_from_soft_keyboard`]).
    static SOFT_KEY: Cell<bool> = const { Cell::new(false) };
}

/// Like [`key`], for a key an on-screen keyboard sent (Android's soft keyboard): fields can tell
/// it apart from a hardware keyboard's, as `text_area(..).submit_on_enter()` does for Enter.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn key_from_soft_keyboard(win: WinId, ev: &KeyboardEvent) -> bool {
    let was = SOFT_KEY.with(|s| s.replace(true));
    let handled = key(win, ev);
    SOFT_KEY.with(|s| s.set(was));
    handled
}

/// Whether the key being routed comes from an on-screen keyboard.
pub(crate) fn is_soft_keyboard_key() -> bool {
    SOFT_KEY.with(Cell::get)
}

/// Routes a key event: focused node and its ancestors first, then Tab traversal and the
/// Enter/Space activation of buttons. Returns whether it was used.
pub fn key(win: WinId, ev: &KeyboardEvent) -> bool {
    note_input();
    #[cfg(feature = "debug-overlay")]
    if crate::debug::key(ev) {
        return true;
    }
    #[cfg(feature = "devtools")]
    if crate::devtools::key(ev) {
        return true;
    }
    // The keyboard is in use: a focus a touch hid shows again.
    with_tree(|t| {
        if t.window_alive(win) {
            t.win_mut(win).touch = false;
            for id in t.chain(t.win(win).focused) {
                if t.node(id).focus_hidden {
                    t.node_mut(id).focus_hidden = false;
                    t.state_changed(id);
                }
            }
        }
    });
    with_tree(|t| {
        t.mods = Mods {
            shift: ev.modifiers.shift(),
            ctrl: ev.modifiers.ctrl(),
            alt: ev.modifiers.alt(),
            meta: ev.modifiers.meta(),
        };
    });
    if ev.state != KeyState::Down {
        // Key-up events go to handlers too (rare), but never trigger defaults.
        let calls = with_tree(|t| {
            if t.window_alive(win) {
                t.route_key(win, ev)
            } else {
                Vec::new()
            }
        });
        KEY_CONSUMED.with(|c| c.set(false));
        run(calls);
        return KEY_CONSUMED.with(|c| c.replace(false));
    }
    // Popups driven from a text field see navigation keys first.
    if let Key::Named(named) = &ev.key
        && crate::shortcuts::captured(*named, ev.modifiers)
    {
        return true;
    }
    KEY_CONSUMED.with(|c| c.set(false));
    let calls = with_tree(|t| {
        if t.window_alive(win) {
            t.route_key(win, ev)
        } else {
            Vec::new()
        }
    });
    run(calls);
    if KEY_CONSUMED.with(|c| c.replace(false)) {
        return true;
    }
    if matches!(&ev.key, Key::Named(NamedKey::Escape)) {
        let escape = with_tree(|t| {
            if !t.window_alive(win) {
                return None;
            }
            t.win(win)
                .layers
                .iter()
                .rev()
                .find_map(|l| l.behavior.on_escape.clone())
        });
        if let Some(f) = escape {
            f();
            return true;
        }
    }
    // Escape closes the top layer before shortcuts see it.
    let layer_escape = matches!(&ev.key, Key::Named(NamedKey::Escape));
    let _ = layer_escape;
    if crate::shortcuts::dispatch(ev) {
        return true;
    }
    match &ev.key {
        Key::Named(NamedKey::Tab) if !ev.modifiers.ctrl() && !ev.modifiers.alt() => {
            let calls = with_tree(|t| {
                if t.window_alive(win) {
                    t.focus_next(win, ev.modifiers.shift())
                } else {
                    Vec::new()
                }
            });
            run(calls);
            true
        }
        Key::Named(NamedKey::Enter) => activate(win),
        Key::Character(c) if c == " " => activate(win),
        _ => false,
    }
}

fn activate(win: WinId) -> bool {
    let click = with_tree(|t| {
        let mut cur = t.win(win).focused;
        while let Some(i) = cur {
            if let Some(h) = t.node(i).h().click.clone() {
                return Some(h);
            }
            cur = t.node(i).parent;
        }
        None
    });
    match click {
        Some(h) => {
            KEYBOARD_ACTIVATION.with(|k| k.set(true));
            h();
            KEYBOARD_ACTIVATION.with(|k| k.set(false));
            true
        }
        None => false,
    }
}

thread_local! {
    /// Set while Enter/Space calls a click handler: the click count is 0 then.
    pub(crate) static KEYBOARD_ACTIVATION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Focuses `id` as soon as it is part of a window. A page built by `dynamic` is mounted a moment
/// after the build returns, so [`focus`] would fail there; this retries up to `tries` times.
pub fn focus_when_mounted(id: NodeId, tries: u32) {
    deltaui_reactive::spawn_local(async move {
        if !focus(id) && tries > 0 {
            focus_when_mounted(id, tries - 1);
        }
    });
}

/// Focuses `id` (or the first focusable node inside it).
pub fn focus(id: NodeId) -> bool {
    let mut calls = Vec::new();
    let ok = with_tree(|t| {
        if !t.exists(id) {
            return false;
        }
        let Some(win) = t.window_of(id) else {
            return false;
        };
        match t.first_focusable(id) {
            Some(target) => {
                t.set_focus_inner(win, Some(target), &mut calls);
                true
            }
            None => false,
        }
    });
    run(calls);
    ok
}

/// Removes keyboard focus from the window.
pub fn blur(win: WinId) {
    let mut calls = Vec::new();
    with_tree(|t| {
        if t.window_alive(win) {
            t.set_focus_inner(win, None, &mut calls);
        }
    });
    run(calls);
}

/// The focused node of a window.
pub fn focused_node(win: WinId) -> Option<NodeId> {
    with_tree(|t| {
        if t.window_alive(win) {
            t.focused(win)
        } else {
            None
        }
    })
}

/// Text from the input method (a committed composition, a paste by the system) for the focused
/// node. Returns whether a node took it.
pub fn commit_text(win: WinId, s: &str) -> bool {
    note_input();
    let handler = with_tree(|t| {
        if !t.window_alive(win) {
            return None;
        }
        let mut cur = t.win(win).focused;
        while let Some(i) = cur {
            if let Some(h) = t.node(i).h().text.clone() {
                return Some(h);
            }
            cur = t.node(i).parent;
        }
        None
    });
    match handler {
        Some(h) => {
            h(s);
            true
        }
        None => false,
    }
}

thread_local! {
    /// Text fields' "end the composition" handlers, by node (see [`register_end_composition`]).
    static END_COMPOSITION: std::cell::RefCell<std::collections::HashMap<NodeId, std::rc::Rc<dyn Fn()>>> =
        Default::default();
}

/// Registers what makes the text being composed in the field `id` regular text, until the
/// current owner is cleaned up.
pub(crate) fn register_end_composition(id: NodeId, f: std::rc::Rc<dyn Fn()>) {
    END_COMPOSITION.with(|m| m.borrow_mut().insert(id, f));
    deltaui_reactive::on_cleanup(move || {
        let _ = END_COMPOSITION.try_with(|m| m.borrow_mut().remove(&id));
    });
}

#[cfg(all(target_arch = "wasm32", feature = "markdown-editor"))]
type PasteImage = std::rc::Rc<dyn Fn(crate::clipboard::ClipboardImage)>;

#[cfg(all(target_arch = "wasm32", feature = "markdown-editor"))]
thread_local! {
    /// Who takes pasted pictures, by node.
    static PASTE_IMAGE: std::cell::RefCell<std::collections::HashMap<NodeId, PasteImage>> =
        Default::default();
}

/// Registers what takes a picture pasted while the field `id` has the focus, until the current
/// owner is cleaned up.
#[cfg(all(target_arch = "wasm32", feature = "markdown-editor"))]
pub(crate) fn register_paste_image(id: NodeId, f: PasteImage) {
    PASTE_IMAGE.with(|m| m.borrow_mut().insert(id, f));
    deltaui_reactive::on_cleanup(move || {
        let _ = PASTE_IMAGE.try_with(|m| m.borrow_mut().remove(&id));
    });
}

/// Who takes a picture pasted into window `win` now.
#[cfg(all(target_arch = "wasm32", feature = "markdown-editor"))]
pub(crate) fn paste_image_taker(win: WinId) -> Option<PasteImage> {
    let mut cur = with_tree(|t| t.window_alive(win).then(|| t.win(win).focused).flatten());
    while let Some(id) = cur {
        if let Some(f) = PASTE_IMAGE.with(|m| m.borrow().get(&id).cloned()) {
            return Some(f);
        }
        cur = with_tree(|t| t.node(id).parent);
    }
    None
}

/// Ends the composition in the text field `id` (or the field it belongs to), if any.
fn end_composition(id: NodeId) {
    let handler = with_tree(|t| {
        let mut cur = Some(id);
        while let Some(i) = cur {
            if !t.exists(i) {
                return None;
            }
            if let Some(h) = END_COMPOSITION.with(|m| m.borrow().get(&i).cloned()) {
                return Some(h);
            }
            cur = t.node(i).parent;
        }
        None
    });
    if let Some(h) = handler {
        h();
    }
}

/// A text field as a host that mirrors it in a platform field (the web's `<input>`) sees it:
/// its text and selection (byte offsets), and an edit.
#[derive(Clone)]
pub(crate) struct TextBridge {
    pub text: Rc<dyn Fn() -> String>,
    /// The selection: anchor and focus.
    pub selection: Rc<dyn Fn() -> (usize, usize)>,
    /// Replaces a byte range with a text, then selects (anchor, focus) in the new text.
    pub edit: Rc<dyn Fn(std::ops::Range<usize>, &str, (usize, usize))>,
    /// Counts the changes of text and selection, so a host copies them only when they change.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub revision: Rc<Cell<u64>>,
    /// Counts the texts the app put in (through the value), as opposed to edits by the user:
    /// a keyboard has to start over with such a text, as Android's own fields do on `setText`.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub replaced: Rc<Cell<u64>>,
    /// The keyboard for where the caret is: a Markdown editor asks for another one in code. It
    /// can only change with `revision`.
    pub keyboard: Rc<dyn Fn() -> crate::ime::Keyboard>,
    pub autofill: Option<crate::ime::Autofill>,
}

thread_local! {
    static BRIDGES: RefCell<HashMap<NodeId, TextBridge>> = RefCell::new(HashMap::new());
    /// Counts registrations and removals: the web host rebuilds its autofill form when it changes.
    static BRIDGE_GENERATION: Cell<u64> = const { Cell::new(0) };
}

/// Registers the text field `id` for hosts that mirror it, until the current owner is cleaned up.
pub(crate) fn register_text_bridge(id: NodeId, bridge: TextBridge) {
    BRIDGES.with(|m| m.borrow_mut().insert(id, bridge));
    BRIDGE_GENERATION.with(|g| g.set(g.get() + 1));
    deltaui_reactive::on_cleanup(move || {
        let _ = BRIDGES.try_with(|m| m.borrow_mut().remove(&id));
        let _ = BRIDGE_GENERATION.try_with(|g| g.set(g.get() + 1));
    });
}

/// The text field `id` (or the field it belongs to) as a host mirrors it.
pub(crate) fn text_bridge(id: NodeId) -> Option<(NodeId, TextBridge)> {
    with_tree(|t| {
        let mut cur = Some(id);
        while let Some(i) = cur {
            if !t.exists(i) {
                return None;
            }
            if let Some(b) = BRIDGES.with(|m| m.borrow().get(&i).cloned()) {
                return Some((i, b));
            }
            cur = t.node(i).parent;
        }
        None
    })
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn text_bridge_generation() -> u64 {
    BRIDGE_GENERATION.with(Cell::get)
}

/// All text fields with an autofill hint or a password.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn autofill_fields() -> Vec<(NodeId, TextBridge)> {
    let mut fields: Vec<_> = BRIDGES.with(|m| {
        m.borrow()
            .iter()
            .filter(|(_, b)| b.autofill.is_some() || (b.keyboard)().password)
            .map(|(id, b)| (*id, b.clone()))
            .collect()
    });
    fields.sort_by_key(|(id, _)| u64::from(*id));
    fields
}

/// The text field `id` is mirrored in a platform field whose value is now `value`, with the
/// selection `selection` (UTF-16 offsets, as browsers count): the difference becomes one edit of
/// the field. Typing, Backspace from an on-screen keyboard, autocorrect, a swiped word and the
/// browser's autofill all arrive this way. Returns whether the field changed.
pub fn mirror_input(id: NodeId, value: &str, selection: (u32, u32)) -> bool {
    let Some((_, bridge)) = text_bridge(id) else {
        return false;
    };
    let old = (bridge.text)();
    let sel = (
        utf16_to_byte(value, selection.0),
        utf16_to_byte(value, selection.1),
    );
    if old == value {
        if (bridge.selection)() != sel {
            (bridge.edit)(0..0, "", sel);
            return true;
        }
        return false;
    }
    let range = changed_part(&old, value);
    let inserted = &value[range.start..value.len() - (old.len() - range.end)];
    (bridge.edit)(range, inserted, sel);
    true
}

/// The part of `old` that is different in `value`: what is between the common start and the
/// common end.
pub(crate) fn changed_part(old: &str, value: &str) -> std::ops::Range<usize> {
    let prefix = old
        .char_indices()
        .zip(value.chars())
        .take_while(|((_, a), b)| a == b)
        .last()
        .map_or(0, |((i, a), _)| i + a.len_utf8());
    let max_suffix = (old.len() - prefix).min(value.len() - prefix);
    let suffix = old[prefix..]
        .chars()
        .rev()
        .zip(value[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .scan(0, |n, l| {
            *n += l;
            Some(*n)
        })
        .take_while(|n| *n <= max_suffix)
        .last()
        .unwrap_or(0);
    prefix..old.len() - suffix
}

/// The byte offset in `s` of the UTF-16 offset `at` (clamped to the end).
pub(crate) fn utf16_to_byte(s: &str, at: u32) -> usize {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        if units >= at as usize {
            return i;
        }
        units += c.len_utf16();
    }
    s.len()
}

/// The UTF-16 offset of the byte offset `at` in `s`.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn byte_to_utf16(s: &str, at: usize) -> u32 {
    s[..at.min(s.len())].encode_utf16().count() as u32
}

thread_local! {
    /// Text fields' "replace the whole text" handlers, by node (see [`register_replace_text`]).
    static REPLACE_TEXT: std::cell::RefCell<std::collections::HashMap<NodeId, std::rc::Rc<dyn Fn(&str)>>> =
        Default::default();
}

/// Registers what replaces the whole text of the text field `id` (a screen reader's or
/// automation's "set value"), until the current owner is cleaned up.
pub(crate) fn register_replace_text(id: NodeId, f: std::rc::Rc<dyn Fn(&str)>) {
    REPLACE_TEXT.with(|m| m.borrow_mut().insert(id, f));
    deltaui_reactive::on_cleanup(move || {
        let _ = REPLACE_TEXT.try_with(|m| m.borrow_mut().remove(&id));
    });
}

/// Replaces the text of the text field `id` (or of the field it belongs to) with `s`. Returns
/// whether there was one.
pub(crate) fn replace_text(id: NodeId, s: &str) -> bool {
    let handler = with_tree(|t| {
        let mut cur = Some(id);
        while let Some(i) = cur {
            if !t.exists(i) {
                return None;
            }
            if let Some(h) = REPLACE_TEXT.with(|m| m.borrow().get(&i).cloned()) {
                return Some(h);
            }
            cur = t.node(i).parent;
        }
        None
    });
    match handler {
        Some(h) => {
            h(s);
            true
        }
        None => false,
    }
}

/// A composition in progress (preedit text and the caret inside it) for the focused node.
pub fn preedit(win: WinId, s: &str, cursor: Option<(usize, usize)>) -> bool {
    note_input();
    let handler = with_tree(|t| {
        if !t.window_alive(win) {
            return None;
        }
        let mut cur = t.win(win).focused;
        while let Some(i) = cur {
            if let Some(h) = t.node(i).h().preedit.clone() {
                return Some(h);
            }
            cur = t.node(i).parent;
        }
        None
    });
    match handler {
        Some(h) => {
            h(s, cursor);
            true
        }
        None => false,
    }
}

/// Cancels the click of the presses in progress (a drag started on a button inside a card).
pub fn cancel_press() {
    with_tree(|t| {
        t.press_target.clear();
    });
}

/// Records the modifier keys (the host calls this when they change).
pub fn set_mods(mods: Mods) {
    with_tree(|t| t.mods = mods);
}

/// A touchpad pinch at (x, y) of the window: `scale` is the factor since the last event.
pub fn pinch(win: WinId, x: f64, y: f64, scale: f64) -> bool {
    note_input();
    let handler = with_tree(|t| {
        if !t.window_alive(win) {
            return None;
        }
        let mut cur = t.hit_any(win, x, y);
        while let Some(i) = cur {
            if let Some(h) = t.node(i).h().pinch.clone() {
                let r = t.rect_of(i);
                return Some((h, x - r.x0, y - r.y0));
            }
            cur = t.node(i).parent;
        }
        None
    });
    match handler {
        Some((h, lx, ly)) => h(scale, lx, ly),
        None => false,
    }
}
