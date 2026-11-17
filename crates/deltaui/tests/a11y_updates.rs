//! A running screen reader gets what changed in the accessibility tree, not all of it after
//! every frame (PERF-08), and those updates add up to the whole tree.
#![cfg(feature = "testing")]

use std::collections::{HashMap, HashSet};

use deltaui::accesskit::{Node, NodeId as AkId, TreeUpdate};
use deltaui::prelude::*;
use deltaui::testing::Harness;

/// The nodes reachable from the root of a tree kept from updates.
fn reachable(nodes: &HashMap<AkId, Node>, root: AkId) -> HashMap<AkId, Node> {
    let mut out = HashMap::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if let Some(n) = nodes.get(&id)
            && out.insert(id, n.clone()).is_none()
        {
            stack.extend(n.children().iter().copied());
        }
    }
    out
}

/// A change made to the app between two updates.
type Step = Box<dyn Fn(&mut Harness)>;

fn apply(model: &mut HashMap<AkId, Node>, update: TreeUpdate) {
    for (id, node) in update.nodes {
        model.insert(id, node);
    }
}

#[test]
fn only_what_changed_is_sent_and_it_adds_up_to_the_tree() {
    let count = signal(0u32);
    let rows = signal((0..50u32).collect::<Vec<_>>());
    let mut h = Harness::with_size(400, 300, move || {
        column((
            text(move || format!("count {}", count.get())),
            button("add").on_click(move || count.update(|c| *c += 1)),
            scroll(column(for_each(
                move || rows.get(),
                |i| *i,
                |i| row((text(format!("row {i}")), button("ok"))),
            ))),
        ))
    });
    h.pump();
    let full = h.accessibility_tree();
    let root = full.tree.as_ref().unwrap().root;
    let total = full.nodes.len();
    let mut model: HashMap<AkId, Node> = HashMap::new();
    apply(&mut model, full);

    let quiet = h.accessibility_changes();
    assert!(quiet.tree.is_none());
    assert!(quiet.nodes.is_empty(), "nothing changed, nothing is sent");

    count.set(1);
    h.pump();
    let one = h.accessibility_changes();
    assert!(
        !one.nodes.is_empty() && one.nodes.len() <= 2,
        "a changed text sends itself, not the {total} nodes: {}",
        one.nodes.len()
    );
    apply(&mut model, one);

    // Several kinds of change; after each the updates add up to the whole tree.
    let steps: Vec<Step> = vec![
        Box::new(move |_| rows.update(|r| r.reverse())),
        Box::new(move |_| rows.update(|r| r.truncate(20))),
        Box::new(|h| h.scroll_wheel(0.0, 120.0)),
        Box::new(move |_| rows.update(|r| r.insert(3, 99))),
        Box::new(|h| h.click_text("add")),
    ];
    for (i, step) in steps.iter().enumerate() {
        step(&mut h);
        h.pump();
        apply(&mut model, h.accessibility_changes());
        let whole = h.accessibility_tree();
        let expected: HashMap<AkId, Node> = whole.nodes.into_iter().collect();
        let got = reachable(&model, root);
        let ids = |m: &HashMap<AkId, Node>| m.keys().copied().collect::<HashSet<_>>();
        assert_eq!(ids(&got), ids(&expected), "step {i}: the same nodes");
        for (id, node) in &expected {
            assert!(got[id] == *node, "step {i}: node {id:?} is up to date");
        }
        // `accessibility_tree` sent everything again: the model follows.
        model = expected;
    }
}
