//! The split view's divider moves when dragged, not when the pointer only passes over it.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{NodeId, kurbo::Point};

fn panes() -> (Harness, NodeId) {
    let mut left = None;
    let h = Harness::with_size(400, 200, || {
        let l = container(text("left")).build();
        left = Some(l.id());
        split(l, container(text("right"))).style(|s| s.fill_width().fill_height())
    });
    (h, left.unwrap())
}

#[test]
fn hovering_over_the_divider_doesnt_move_it() {
    let (mut h, left) = panes();
    let before = h.rect_of(left).width();
    let x = h.rect_of(left).x1 + 3.0;
    h.mouse_move(Point::new(x, 100.0));
    h.mouse_move(Point::new(x + 1.0, 100.0));
    h.mouse_move(Point::new(x - 1.0, 120.0));
    h.pump();
    assert_eq!(h.rect_of(left).width(), before);
}

#[test]
fn dragging_the_divider_moves_it_and_releasing_stops_it() {
    let (mut h, left) = panes();
    let x = h.rect_of(left).x1 + 3.0;
    h.drag(Point::new(x, 100.0), Point::new(100.0, 100.0), 4);
    h.pump();
    let dragged = h.rect_of(left).width();
    assert!((dragged - 100.0).abs() < 8.0, "follows the drag: {dragged}");
    // After the release, moving over the divider leaves it where it is.
    h.mouse_move(Point::new(105.0, 100.0));
    h.mouse_move(Point::new(140.0, 100.0));
    h.pump();
    assert_eq!(h.rect_of(left).width(), dragged);
}

#[test]
fn a_pane_that_scrolls_keeps_scrolling() {
    let mut h = Harness::with_size(400, 200, || {
        let long = column(
            (0..50)
                .map(|i| text(format!("Row {i}")).into_any())
                .collect::<Vec<_>>(),
        );
        split(scroll(long), container(text("right"))).style(|s| s.fill_width().fill_height())
    });
    let scroller = h
        .scrollers()
        .into_iter()
        .next()
        .expect("the left pane scrolls");
    assert!(h.scroll_max(scroller).1 > 500.0);
    h.mouse_move(Point::new(50.0, 100.0));
    h.scroll_wheel(0.0, 300.0);
    h.animate(100);
    assert!(h.scroll_offset(scroller).1 > 0.0);
}

#[test]
fn a_moved_divider_is_reported() {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let reports = seen.clone();
    let mut left = None;
    let mut h = Harness::with_size(400, 200, || {
        let l = container(text("left")).build();
        left = Some(l.id());
        split(l, container(text("right")))
            .on_resize(move |f| reports.borrow_mut().push(f))
            .style(|s| s.fill_width().fill_height())
    });
    let x = h.rect_of(left.unwrap()).x1 + 3.0;
    h.mouse_move(Point::new(x, 100.0));
    h.pump();
    assert!(seen.borrow().is_empty(), "nothing moved yet");
    h.drag(Point::new(x, 100.0), Point::new(100.0, 100.0), 4);
    h.pump();
    let last = *seen.borrow().last().expect("reported");
    assert!((last - 0.25).abs() < 0.03, "{last}");
}
