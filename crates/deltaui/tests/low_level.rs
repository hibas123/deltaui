//! `clip()`, `NodeRef` and the `low_level` module (API-07).

use deltaui::low_level::with_tree;
use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{NodeRef, rect_of};

#[test]
fn node_ref_gives_the_rect_of_a_view() {
    let second = NodeRef::new();
    let r = second.clone();
    assert!(second.rect().is_none());
    let mut h = Harness::with_size(300, 200, move || {
        column((
            container(empty()).style(|s| s.size(100.0, 40.0)),
            container(empty())
                .style(|s| s.size(50.0, 30.0))
                .node_ref(&r),
        ))
    });
    h.pump_settled();
    let rect = second.rect().expect("built");
    assert_eq!((rect.width(), rect.height()), (50.0, 30.0));
    assert!(rect.y0 >= 40.0, "below the first: {rect:?}");
    assert_eq!(rect_of(second.id().unwrap()), Some(rect));
}

#[test]
fn clip_cuts_a_label_at_its_width() {
    let mut h = Harness::with_size(300, 100, || {
        row((
            text("A rather long label that does not fit")
                .clip()
                .style(|s| s.width(60.0)),
            text("next"),
        ))
    });
    h.pump_settled();
    let label = h
        .find_text("A rather long label that does not fit")
        .unwrap();
    assert_eq!(h.rect_of(label).width(), 60.0);
    assert_eq!(
        with_tree(|t| t.text_overflow(label)),
        Some(deltaui::Overflow::Ellipsis)
    );
}

#[test]
fn a_stale_id_is_not_another_node() {
    let show_it = signal(true);
    let first = NodeRef::new();
    let r = first.clone();
    let mut h = Harness::with_size(200, 100, move || {
        let r = r.clone();
        dynamic(
            move || show_it.get(),
            move |on| {
                if on {
                    text("old").node_ref(&r).into_any()
                } else {
                    text("new").into_any()
                }
            },
        )
    });
    h.pump_settled();
    let old = first.id().unwrap();
    show_it.set(false);
    h.pump_settled();
    assert!(first.id().is_none());
    assert!(rect_of(old).is_none());
    assert!(!with_tree(|t| t.exists(old)));
}
