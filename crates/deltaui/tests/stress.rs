//! Randomized stress test for tree edits that arrive together: the tree's roots change, its
//! selection and expansion change, and one `dynamic` is edited twice in the same frame.
//! (FGraph saw a `Flex … children_ids()` panic about one run in four; this keeps the class
//! of bug covered.)

use std::collections::HashSet;

use deltaui::prelude::*;
use deltaui::reactive::{Signal, batch};
use deltaui::testing::Harness;

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as u32) % n
    }
}

fn children(n: &u32) -> Vec<u32> {
    if *n < 40 {
        vec![n * 2, n * 2 + 1]
    } else {
        vec![]
    }
}

#[test]
fn tree_roots_selection_and_dynamic_edits_in_one_frame() {
    for seed in 0..40u64 {
        let mut rng = Rng(seed + 1);
        let roots = Signal::new(vec![1u32, 2]);
        let selected = Signal::new(None::<u32>);
        let expanded = Signal::new(HashSet::<u32>::new());
        let mode = Signal::new(0u32);
        let mut h = Harness::with_size(400, 600, move || {
            column((
                tree(
                    move || roots.get(),
                    children,
                    |n: &u32| text(format!("node {n}")),
                )
                .selection(selected)
                .expanded(expanded),
                dynamic(
                    move || mode.get(),
                    move |m| {
                        if m % 2 == 0 {
                            column((text(format!("even {m}")), checkbox(Signal::new(false), "x")))
                                .into_any()
                        } else {
                            text(format!("odd {m}")).into_any()
                        }
                    },
                ),
            ))
        });
        for _ in 0..60 {
            batch(|| {
                for _ in 0..1 + rng.next(3) {
                    match rng.next(5) {
                        0 => roots.set((0..1 + rng.next(4)).map(|_| 1 + rng.next(30)).collect()),
                        1 => selected.set(Some(1 + rng.next(60))),
                        2 => expanded.update(|e| {
                            e.insert(1 + rng.next(30));
                        }),
                        3 => expanded.update(|e| e.clear()),
                        _ => {
                            // two edits of one `dynamic` in a frame
                            mode.set(rng.next(6));
                            mode.set(rng.next(6));
                        }
                    }
                }
            });
            h.pump();
        }
    }
}
