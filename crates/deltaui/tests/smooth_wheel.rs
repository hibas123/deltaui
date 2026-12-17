//! A mouse wheel glides to where its notches lead; a touchpad's steps are applied as they are.

use deltaui::NodeId;
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn page() -> (Harness, NodeId, NodeId) {
    let mut ids = None;
    let h = Harness::with_size(400, 300, || {
        let inner = scroll(column(
            (0..30)
                .map(|i| text(format!("inner {i}")))
                .collect::<Vec<_>>(),
        ))
        .style(|s| s.height(100.0))
        .build();
        let outer = scroll(column((
            inner,
            column(
                (0..60)
                    .map(|i| text(format!("row {i}")))
                    .collect::<Vec<_>>(),
            ),
        )))
        .style(|s| s.height(300.0))
        .build();
        ids = Some((outer.id(), inner.id()));
        outer
    });
    let (outer, inner) = ids.unwrap();
    (h, outer, inner)
}

#[test]
fn a_notch_glides_instead_of_jumping() {
    let (mut h, outer, _) = page();
    h.render();
    h.mouse_move((380.0, 250.0));
    h.scroll_wheel_notch(0.0, 120.0);
    let first = h.scroll_offset(outer).1;
    assert!(first < 120.0, "not there in the first frame: {first}");
    let mut last = first;
    for _ in 0..4 {
        h.animate(16);
        let now = h.scroll_offset(outer).1;
        assert!(now >= last, "never goes back: {last} -> {now}");
        last = now;
    }
    assert!(last > first && last < 120.0, "on its way: {last}");
    h.animate(600);
    assert_eq!(h.scroll_offset(outer).1, 120.0, "ends exactly there");
}

#[test]
fn notches_that_follow_each_other_add_up() {
    let (mut h, outer, _) = page();
    h.render();
    h.mouse_move((380.0, 250.0));
    for _ in 0..3 {
        h.scroll_wheel_notch(0.0, 48.0);
        h.animate(16);
    }
    h.animate(600);
    assert_eq!(h.scroll_offset(outer).1, 144.0);
}

#[test]
fn a_touchpad_step_applies_at_once() {
    let (mut h, outer, _) = page();
    h.render();
    h.mouse_move((380.0, 250.0));
    h.scroll_wheel(0.0, 30.0);
    assert_eq!(h.scroll_offset(outer).1, 30.0);
}

#[test]
fn an_area_at_its_end_passes_the_notch_on_to_the_one_around_it() {
    let (mut h, outer, inner) = page();
    h.render();
    h.mouse_move(h.rect_of(inner).center());
    // The inner list is 30 rows long; far more than its end.
    for _ in 0..40 {
        h.scroll_wheel_notch(0.0, 48.0);
        h.animate(16);
    }
    h.animate(600);
    assert!(h.scroll_offset(inner).1 > 0.0);
    assert!(
        h.scroll_offset(outer).1 > 0.0,
        "the outer page scrolled after the inner list was at its end"
    );
}
