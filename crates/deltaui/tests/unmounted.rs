//! Nodes that are built but never mounted are freed with the owner they were built in (INC-07).

use deltaui::low_level::with_tree;
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn nodes() -> usize {
    with_tree(|t| t.node_count())
}

#[test]
fn views_built_but_never_shown_are_freed_with_their_component() {
    let shown = signal(false);
    let mut h = Harness::with_size(300, 200, move || {
        column((
            text("page"),
            show(
                move || shown.get(),
                || {
                    // Built and dropped: never part of the tree.
                    for i in 0..1000 {
                        let _ = row((text(format!("item {i}")), button("x"))).build();
                    }
                    text("panel")
                },
            ),
        ))
    });
    h.pump_settled();
    let before = nodes();

    shown.set(true);
    h.pump_settled();
    assert!(
        nodes() > before + 1000,
        "the unmounted views exist while their component does"
    );

    shown.set(false);
    h.pump_settled();
    assert_eq!(nodes(), before, "they go with it");
}

#[test]
fn a_view_built_in_a_handler_is_freed_with_the_component() {
    let shown = signal(true);
    let mut h = Harness::with_size(300, 200, move || {
        show(
            move || shown.get(),
            || {
                button("Build").on_click(|| {
                    for _ in 0..100 {
                        let _ = text("unused").build();
                    }
                })
            },
        )
    });
    h.pump_settled();
    let before = nodes();
    let button = h.find_text("Build").unwrap();
    h.click(button);
    assert_eq!(nodes(), before + 100);
    shown.set(false);
    h.pump_settled();
    assert!(nodes() < before, "the button and the 100 texts are gone");
}
