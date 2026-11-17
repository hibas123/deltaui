//! `for_each` matches rows by key (PERF-06): any reordering, insertion and removal shows the
//! items in order, keeps the rows that stay (their nodes, state and focus) and disposes of the
//! rest, with neighbours before and after the list in the same column.
#![cfg(feature = "testing")]

use std::cell::Cell;
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;

/// The labels of the column's texts in the tree's order, checked to be top to bottom on screen.
fn shown(h: &Harness) -> Vec<String> {
    let texts = h.all_texts();
    let ys: Vec<f64> = texts
        .iter()
        .map(|s| h.rect_of(h.find_text(s).unwrap()).y0)
        .collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "laid out in order");
    texts
}

/// A tiny deterministic generator (no dependency for a test).
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

#[test]
fn random_edits_show_the_items_in_order() {
    let items = signal((0..20u32).collect::<Vec<_>>());
    let disposed = Rc::new(Cell::new(0usize));
    let built = Rc::new(Cell::new(0usize));
    let (d, b) = (disposed.clone(), built.clone());
    let mut h = Harness::with_size(300, 4000, move || {
        column((
            text("before"),
            for_each(
                move || items.get(),
                |i| *i,
                move |i| {
                    b.set(b.get() + 1);
                    let d = d.clone();
                    on_cleanup(move || d.set(d.get() + 1));
                    text(format!("item {i}"))
                },
            ),
            text("after"),
        ))
    });
    let mut rng = Lcg(7);
    let mut next = 20u32;
    for round in 0..300 {
        let ids_before: std::collections::HashMap<String, deltaui::NodeId> = h
            .all_texts()
            .into_iter()
            .map(|s| (s.clone(), h.find_text(&s).unwrap()))
            .collect();
        let old = items.get();
        let mut list = old.clone();
        match rng.next(6) {
            0 => list.reverse(),
            1 if !list.is_empty() => {
                let (a, b) = (rng.next(list.len()), rng.next(list.len()));
                let x = list.remove(a);
                list.insert(b.min(list.len()), x);
            }
            2 => {
                let at = rng.next(list.len() + 1);
                list.insert(at, next);
                next += 1;
            }
            3 if !list.is_empty() => {
                list.remove(rng.next(list.len()));
            }
            4 => {
                // Shuffle a stretch and drop some.
                for i in (1..list.len()).rev() {
                    list.swap(i, rng.next(i + 1));
                }
                list.retain(|_| rng.next(5) != 0);
                for _ in 0..rng.next(4) {
                    list.push(next);
                    next += 1;
                }
            }
            _ => {}
        }
        let (built_before, disposed_before) = (built.get(), disposed.get());
        items.set(list.clone());
        h.pump();
        let mut expected = vec!["before".to_string()];
        expected.extend(list.iter().map(|i| format!("item {i}")));
        expected.push("after".into());
        assert_eq!(shown(&h), expected, "round {round}");
        // Rows that stayed kept their nodes; only new keys were built, only gone ones disposed.
        let new_keys = list.iter().filter(|i| !old.contains(i)).count();
        let gone_keys = old.iter().filter(|i| !list.contains(i)).count();
        assert_eq!(built.get() - built_before, new_keys, "round {round}");
        assert_eq!(disposed.get() - disposed_before, gone_keys, "round {round}");
        for i in list.iter().filter(|i| old.contains(i)) {
            let label = format!("item {i}");
            assert_eq!(
                h.find_text(&label),
                ids_before.get(&label).copied(),
                "round {round}: {label} kept its node"
            );
        }
    }
    assert_eq!(h.all_texts().len(), items.get().len() + 2);
}

#[test]
fn a_moved_row_keeps_its_state_and_the_focus() {
    let items = signal(vec![1u32, 2, 3, 4]);
    let mut h = Harness::with_size(300, 400, move || {
        column(for_each(
            move || items.get(),
            |i| *i,
            |i| {
                let clicks = signal(0u32);
                button(text(move || format!("row {i}: {}", clicks.get())))
                    .on_click(move || clicks.update(|n| *n += 1))
            },
        ))
    });
    h.click_text("row 3: 0");
    h.click_text("row 3: 1");
    let three = h.find_text("row 3: 2").unwrap();
    let button = h.find_role(accesskit::Role::Button)[2];
    h.focus(button);
    items.set(vec![3, 4, 2, 1]);
    h.pump();
    assert_eq!(h.find_text("row 3: 2"), Some(three), "the clicks are kept");
    assert_eq!(
        h.focused(),
        Some(button),
        "the focus stays on the moved row"
    );
    assert!(
        h.rect_of(three).y0 < h.rect_of(h.find_text("row 1: 0").unwrap()).y0,
        "and it is first now"
    );
}

/// MIS-14: a keyed list that wraps onto several lines is `wrap(for_each(..))`; items keep their
/// nodes when others come and go.
#[test]
fn a_keyed_list_wraps() {
    let items = signal(vec![1, 2, 3, 4, 5, 6]);
    let mut h = deltaui::testing::Harness::with_size(200, 300, move || {
        wrap(for_each(
            move || items.get(),
            |i| *i,
            |i| text(format!("item{i}")).style(|s| s.width(80.0)),
        ))
        .gap(8.0)
    });
    let row_of = |h: &deltaui::testing::Harness, i: u32| {
        h.rect_of(h.find_text(&format!("item{i}")).unwrap()).y0
    };
    assert_eq!(row_of(&h, 1), row_of(&h, 2));
    assert!(row_of(&h, 3) > row_of(&h, 1), "two per line");
    let kept = h.find_text("item2").unwrap();
    items.update(|v| v.insert(0, 0));
    h.pump();
    assert_eq!(h.find_text("item2"), Some(kept), "kept its node");
    assert!(row_of(&h, 2) > row_of(&h, 0), "moved to the next line");
}
