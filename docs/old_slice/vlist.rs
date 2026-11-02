//! A virtualized list: only the rows near the viewport exist as nodes. Rows are built by user
//! code (which creates signals and effects), so syncing happens between frames, never while the
//! tree is borrowed.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use deltaui_reactive::{Owner, effect};
use taffy::prelude::*;

use crate::build::*;
use crate::tree::with_tree;

struct VList {
    viewport: NodeId,
    content: NodeId,
    row_h: f32,
    count: Rc<dyn Fn() -> usize>,
    build: Rc<dyn Fn(usize) -> N>,
    rows: BTreeMap<usize, (NodeId, Owner)>,
    last_count: usize,
}

thread_local! {
    static LISTS: RefCell<Vec<VList>> = const { RefCell::new(Vec::new()) };
}

const OVERSCAN: usize = 3;

/// A scrolling list of `count()` rows of `row_h` px, `w` x `h` px in size. `build(i)` makes row `i`.
pub fn virtual_list(w: f32, h: f32, row_h: f32, count: impl Fn() -> usize + 'static, build: impl Fn(usize) -> N + 'static) -> N {
    let count: Rc<dyn Fn() -> usize> = Rc::new(count);
    let content = with_tree(|t| {
        let id = t.container(
            taffy::Style { position: Position::Relative, size: Size { width: percent(1.0), height: length(0.0) }, flex_shrink: 0.0, ..Default::default() },
            &[],
        );
        id
    });
    let viewport = scroll(N(content)).size(w, h);
    let n = count();
    with_tree(|t| t.style_mut(content, |s| s.size.height = length(n as f32 * row_h)));
    LISTS.with(|l| {
        l.borrow_mut().push(VList { viewport: viewport.0, content, row_h, count: count.clone(), build: Rc::new(build), rows: BTreeMap::new(), last_count: n })
    });
    // Count changes (filtering) are noticed by `sync_virtual` each frame; this effect only wakes
    // the host when the count signal changes.
    effect(move || {
        let _ = count();
    });
    viewport
}

/// Brings every virtual list in line with its scroll position and count. Call before a frame.
pub fn sync_virtual() {
    let n = LISTS.with(|l| l.borrow().len());
    for i in 0..n {
        // Take the list's data out so row builders may create further lists or nodes.
        let (viewport, content, row_h, count, build) = LISTS.with(|l| {
            let l = l.borrow();
            let v = &l[i];
            (v.viewport, v.content, v.row_h, v.count.clone(), v.build.clone())
        });
        let total = count();
        let (scroll, vh) = with_tree(|t| t.scroll_info(viewport));
        let first = ((scroll / row_h as f64).floor() as usize).saturating_sub(OVERSCAN);
        let last = (((scroll + vh) / row_h as f64).ceil() as usize + OVERSCAN).min(total);
        let (count_changed, stale): (bool, Vec<usize>) = LISTS.with(|l| {
            let l = l.borrow();
            let v = &l[i];
            (v.last_count != total, v.rows.keys().copied().filter(|r| *r < first || *r >= last).collect())
        });
        if count_changed {
            with_tree(|t| t.style_mut(content, |s| s.size.height = length(total as f32 * row_h)));
        }
        // Rows beyond a shrunken count or outside the window go; a changed count rebuilds all.
        let drop_all = count_changed;
        let doomed: Vec<(NodeId, Owner)> = LISTS.with(|l| {
            let mut l = l.borrow_mut();
            let v = &mut l[i];
            v.last_count = total;
            let keys: Vec<usize> = if drop_all { v.rows.keys().copied().collect() } else { stale };
            keys.into_iter().filter_map(|k| v.rows.remove(&k)).collect()
        });
        for (node, owner) in doomed {
            owner.dispose();
            with_tree(|t| t.remove_subtree(node));
        }
        for r in first..last {
            if LISTS.with(|l| l.borrow()[i].rows.contains_key(&r)) {
                continue;
            }
            let owner = Owner::new_root();
            let row = owner.with(|| build(r));
            let row = row.position_abs(r as f32 * row_h, row_h);
            with_tree(|t| t.add_child(content, row.0));
            LISTS.with(|l| l.borrow_mut()[i].rows.insert(r, (row.0, owner)));
        }
    }
}
