//! A virtualized list: only the items in (and near) the viewport exist as nodes.
//!
//! The viewport is a scroll area with one content box as tall as all items together (measured
//! rows count with their real height, the others with the average); built items sit in it at
//! absolute positions. A layout hook builds and drops items as the scroll offset moves.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use deltaui_reactive::{Effect, Memo, Owner};
use taffy::Style as TStyle;
use taffy::prelude::*;

use crate::tree::*;
use crate::view::{Element, View};

/// How far (px) beyond the viewport items are kept built.
const OVERSCAN: f64 = 240.0;
/// The most rows kept built at once. A viewport that is laid out far taller than its window
/// (a parent that doesn't constrain it) would otherwise build every row of a huge list; this
/// makes such a layout slow to look at instead of unresponsive.
const MAX_BUILT: usize = 2_000;
/// The height assumed for rows that were never measured.
const DEFAULT_ROW: f64 = 32.0;

/// Controls a virtual list: scrolling to rows and finding their nodes.
#[derive(Clone)]
pub(crate) struct VirtualCtl(Rc<State>);

enum Scroll {
    /// Row at the top of the viewport.
    To(usize),
    /// Row anywhere in the viewport (scrolls the least).
    IntoView(usize),
}

struct State {
    viewport: NodeId,
    content: NodeId,
    len: Memo<usize>,
    avg: Cell<f64>,
    calibrated: Cell<bool>,
    measured: RefCell<BTreeMap<usize, f64>>,
    /// Running sums of how much the measured rows differ from the average (index, sum up to and
    /// including it), so that a row's top is a binary search; rebuilt when the measurements or
    /// the average change.
    prefix: RefCell<Option<(f64, Vec<(usize, f64)>)>>,
    built: RefCell<BTreeMap<usize, (Owner, NodeId)>>,
    pending: Cell<Option<Scroll>>,
    /// Called when a row has been built.
    on_built: RefCell<Option<Rc<dyn Fn(usize, NodeId)>>>,
    fit: Option<(usize, f64)>,
}

impl State {
    /// The offset of row `i`'s top.
    fn top(&self, i: usize) -> f64 {
        let avg = self.avg.get();
        let mut cache = self.prefix.borrow_mut();
        if cache.as_ref().is_none_or(|(a, _)| *a != avg) {
            let mut sum = 0.0;
            let m = self.measured.borrow();
            let sums: Vec<(usize, f64)> = m
                .iter()
                .map(|(i, h)| {
                    sum += h - avg;
                    (*i, sum)
                })
                .collect();
            *cache = Some((avg, sums));
        }
        let sums = &cache.as_ref().unwrap().1;
        // The sum over the measured rows before `i`.
        let before = sums.partition_point(|(k, _)| *k < i);
        let delta = if before == 0 { 0.0 } else { sums[before - 1].1 };
        i as f64 * avg + delta
    }

    fn height_of(&self, i: usize) -> f64 {
        self.measured
            .borrow()
            .get(&i)
            .copied()
            .unwrap_or(self.avg.get())
    }

    /// The row containing offset `y`.
    fn row_at(&self, y: f64, len: usize) -> usize {
        if len == 0 {
            return 0;
        }
        let (mut lo, mut hi) = (0usize, len - 1);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if self.top(mid) <= y {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        lo
    }
}

impl VirtualCtl {
    /// Scrolls so that row `index` is at the top.
    pub(crate) fn scroll_to(&self, index: usize) {
        self.0.pending.set(Some(Scroll::To(index)));
        let v = self.0.viewport;
        with_tree(|t| {
            if t.exists(v) {
                t.invalidate_layout(v);
            }
        });
    }

    /// Scrolls just enough to show row `index`.
    pub(crate) fn scroll_into_view(&self, index: usize) {
        self.0.pending.set(Some(Scroll::IntoView(index)));
        let v = self.0.viewport;
        with_tree(|t| {
            if t.exists(v) {
                t.invalidate_layout(v);
            }
        });
    }

    /// The node of row `index`, if it is built.
    pub(crate) fn node_of(&self, index: usize) -> Option<NodeId> {
        self.0.built.borrow().get(&index).map(|(_, n)| *n)
    }

    /// Called whenever a row was built (to focus a row that was scrolled to).
    pub(crate) fn on_built(&self, f: impl Fn(usize, NodeId) + 'static) {
        *self.0.on_built.borrow_mut() = Some(Rc::new(f));
    }
}

crate::view::element_view!(
    /// What [`virtual_list`] returns.
    VirtualListView
);

/// A list of `len()` items where only visible items are built. Items are identified by
/// index; read your data reactively inside `item` (e.g. `move || rows.get(i)` on a store).
/// With a `Memo<Vec<T>>`, use `rows.with(Vec::len)` and `rows.with(|v| v.get(i).cloned())`
/// so mounting a row only copies that item.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Store, Clone)] struct Row { name: String }
/// # fn main() { let _ = {
/// # let rows = store(Vec::<Row>::new());
/// ui! {
///     virtual_list(move || rows.len(), move |i| text(move || rows.get(i).map(|r| r.name.get()).unwrap_or_default()))
/// }
/// # }; }
/// ```
pub fn virtual_list<V: View>(
    len: impl deltaui_reactive::IntoReactive<usize> + 'static,
    item: impl Fn(usize) -> V + 'static,
) -> VirtualListView {
    let len = deltaui_reactive::IntoReactive::into_reactive(len).into_fn();
    VirtualListView::new(move || virtual_list_ctl(len, item, None).0)
}

/// A [`virtual_list`] that can be told which row to show: whenever `target` gives a row, the
/// list scrolls just enough to show it. `target` is read reactively.
pub fn virtual_list_following<V: View>(
    len: impl deltaui_reactive::IntoReactive<usize> + 'static,
    item: impl Fn(usize) -> V + 'static,
    target: impl Fn() -> Option<usize> + 'static,
) -> VirtualListView {
    let len = deltaui_reactive::IntoReactive::into_reactive(len).into_fn();
    VirtualListView::new(move || {
        let (element, ctl) = virtual_list_ctl(len, item, None);
        Effect::new(move || {
            if let Some(row) = target() {
                ctl.scroll_into_view(row);
            }
        });
        element
    })
}

pub(crate) fn virtual_list_ctl<V: View>(
    len: impl Fn() -> usize + 'static,
    item: impl Fn(usize) -> V + 'static,
    fit: Option<(usize, f64)>,
) -> (Element, VirtualCtl) {
    let parent = Owner::current();
    let len = Memo::new(len);
    let (viewport, content) = with_tree(|t| {
        let content = t.new_box(TStyle {
            display: Display::Block,
            position: Position::Relative,
            flex_shrink: 0.0,
            ..Default::default()
        });
        let viewport = t.new_box(TStyle {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::STRETCH,
            align_self: Some(AlignItems::STRETCH),
            flex_grow: if fit.is_some() { 0.0 } else { 1.0 },
            min_size: taffy::Size {
                width: length(0.0),
                height: length(0.0),
            },
            ..Default::default()
        });
        t.add_child(viewport, content);
        t.set_scrollable(viewport, false, true);
        (viewport, content)
    });
    let state = Rc::new(State {
        viewport,
        content,
        len,
        avg: Cell::new(fit.map(|f| f.1).unwrap_or(DEFAULT_ROW)),
        calibrated: Cell::new(false),
        measured: RefCell::default(),
        prefix: RefCell::default(),
        built: RefCell::default(),
        pending: Cell::new(None),
        on_built: RefCell::default(),
        fit,
    });
    let item = Rc::new(item);

    let hook = {
        let state = state.clone();
        Rc::new(move || sync(&state, parent, &*item))
    };
    let hook_id = add_layout_hook(hook);
    let cleanup_state = state.clone();
    deltaui_reactive::on_cleanup(move || {
        remove_layout_hook(hook_id);
        for (_, (owner, _)) in cleanup_state.built.take() {
            owner.dispose();
        }
    });
    // A new length needs a new pass.
    let s = state.clone();
    Effect::new(move || {
        s.len.get();
        with_tree(|t| {
            if t.exists(s.viewport) {
                t.invalidate_layout(s.viewport);
            }
        });
    });
    (Element::new(viewport), VirtualCtl(state))
}

fn sync<V: View>(state: &Rc<State>, parent: Option<Owner>, item: &dyn Fn(usize) -> V) -> bool {
    let (viewport, content) = (state.viewport, state.content);
    // Where are we? A list that isn't in a window yet (or any more) has nothing to do.
    let info = with_tree(|t| {
        if !t.exists(viewport) || t.window_of(viewport).is_none() || !t.visible(viewport) {
            return None;
        }
        let (_, vh) = t.size_of(viewport);
        let (_, sy) = t.scroll_offset(viewport);
        let built: Vec<(usize, f32)> = state
            .built
            .borrow()
            .iter()
            .map(|(i, (_, n))| (*i, t.size_of(*n).1))
            .collect();
        let content_h = t.size_of(content).1;
        Some((vh as f64, sy, built, content_h as f64))
    });
    let Some((vh, sy, built, content_h)) = info else {
        return false;
    };
    let mut changed = false;
    let len = state.len.get_untracked();

    // Measure.
    {
        let mut m = state.measured.borrow_mut();
        let mut any = false;
        for (i, h) in &built {
            let h = *h as f64;
            let different = m
                .get(i)
                .map_or(h != state.avg.get(), |old| (old - h).abs() > 0.4);
            if *i < len && h > 0.0 && (!state.calibrated.get() || different) {
                m.insert(*i, h);
                any = true;
            }
        }
        if any && !state.calibrated.replace(true) {
            let mean = (m.values().sum::<f64>() / m.len() as f64).max(1.0);
            state.avg.set(mean);
            m.retain(|_, h| (*h - mean).abs() > 0.4);
        }
        if m.last_key_value().is_some_and(|(i, _)| *i >= len) {
            m.split_off(&len);
            any = true;
        }
        if any {
            state.prefix.take();
            changed = true;
        }
    }

    // Sizes of the content and (in fit mode) the viewport.
    let total = state.top(len);
    if (total - content_h).abs() > 0.4 {
        with_tree(|t| {
            t.set_base(content, move |s| s.size.height = length(total as f32));
        });
        changed = true;
    }
    if let Some((max_rows, _)) = state.fit {
        let want = total.min(max_rows as f64 * state.avg.get());
        if (want - vh).abs() > 0.4 {
            with_tree(|t| {
                t.set_base(viewport, move |s| s.size.height = length(want as f32));
            });
            changed = true;
        }
    }

    // A requested scroll waits until the content has its final height.
    let mut sy = sy;
    if !changed && let Some(req) = state.pending.take() {
        let target = match req {
            Scroll::To(i) => state.top(i.min(len.saturating_sub(1))),
            Scroll::IntoView(i) => {
                let i = i.min(len.saturating_sub(1));
                let (a, b) = (state.top(i), state.top(i) + state.height_of(i));
                if a < sy {
                    a
                } else if b > sy + vh {
                    b - vh
                } else {
                    sy
                }
            }
        };
        if (target - sy).abs() > 0.1 {
            with_tree(|t| t.scroll_to(viewport, 0.0, target));
            sy = with_tree(|t| t.scroll_offset(viewport).1);
            changed = true;
        }
    }

    // Which rows should exist.
    let (lo, hi) = if len == 0 || vh <= 0.0 {
        (0, 0)
    } else {
        let overscan = if crate::scroll_layer::enabled() {
            vh
        } else {
            OVERSCAN
        };
        let lo = state.row_at((sy - overscan).max(0.0), len);
        let mut hi = state.row_at(sy + vh + overscan, len) + 1;
        hi = hi.min(len).min(lo + MAX_BUILT);
        (lo, hi)
    };
    let stale: Vec<usize> = state
        .built
        .borrow()
        .keys()
        .copied()
        .filter(|i| *i < lo || *i >= hi)
        .collect();
    for i in stale {
        if let Some((owner, node)) = state.built.borrow_mut().remove(&i) {
            owner.dispose();
            with_tree(|t| {
                if t.exists(node) {
                    // A row that is dropped leaves its pixels in the scroll tiles.
                    t.scroll_layers.virtualizing = true;
                    t.remove_subtree(node);
                    t.scroll_layers.virtualizing = false;
                }
            });
            changed = true;
        }
    }
    let mut fresh = Vec::new(); // ascending
    // Every row left in `built` is inside `lo..hi`, so a row's place among its siblings is
    // the number of rows of that range before it.
    let mut position = 0;
    for i in lo..hi {
        if state.built.borrow().contains_key(&i) {
            position += 1;
            continue;
        }
        fresh.push(i);
        let owner = match parent {
            Some(p) if !p.is_disposed() => p.with(Owner::new),
            _ => Owner::new_root(),
        };
        let element = owner.with(|| item(i).build());
        let node = element.id;
        // Rows entering from above must also precede the existing rows for keyboard
        // navigation and accessibility, since those follow tree order.
        with_tree(|t| {
            t.scroll_layers.fresh_row(node);
            t.scroll_layers.virtualizing = true;
            t.insert_child(content, position, node);
            t.scroll_layers.virtualizing = false;
        });
        state.built.borrow_mut().insert(i, (owner, node));
        position += 1;
        if let Some(f) = state.on_built.borrow().clone() {
            f(i, node);
        }
        changed = true;
    }
    // Position the rows.
    let rows: Vec<(usize, NodeId)> = state
        .built
        .borrow()
        .iter()
        .map(|(i, (_, n))| (*i, *n))
        .collect();
    with_tree(|t| {
        for (i, node) in rows {
            let y = state.top(i) as f32;
            if t.exists(node)
                && !(t.base_of(node).position == Position::Absolute
                    && t.base_of(node).inset.top == length(y))
            {
                // A new row is no change to the scroll tiles (the rows around it stay where
                // they are); one that moves is.
                t.scroll_layers.virtualizing = fresh.binary_search(&i).is_ok();
                t.set_base(node, move |s| {
                    s.position = Position::Absolute;
                    s.inset = taffy::Rect {
                        left: length(0.0),
                        right: length(0.0),
                        top: length(y),
                        bottom: auto(),
                    };
                });
                t.scroll_layers.virtualizing = false;
                changed = true;
            }
        }
        // Tiles are rendered where rows exist, and rows that come back may have other data.
        let offset = if t.exists(content) {
            f64::from(t.layout_of(content).location.y)
        } else {
            0.0
        };
        // Rows built just now have no layout yet: a tile would hold them empty.
        let settled: Vec<usize> = state
            .built
            .borrow()
            .keys()
            .copied()
            .filter(|i| fresh.binary_search(i).is_err())
            .collect();
        match (settled.first(), settled.last()) {
            (Some(first), Some(last)) => {
                t.scroll_layer_realized(
                    viewport,
                    offset + state.top(*first),
                    offset + state.top(*last + 1),
                );
            }
            _ => t.scroll_layer_realized(viewport, 0.0, 0.0),
        }
        for i in &fresh {
            let top = offset + state.top(*i);
            t.scroll_layer_damage(
                viewport,
                top,
                top + state.height_of(*i).max(state.avg.get()),
            );
        }
    });
    changed
}
