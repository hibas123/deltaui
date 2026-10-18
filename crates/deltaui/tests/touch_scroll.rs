//! Scrolling by dragging a finger.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use masonry::kurbo::{Point, Vec2};

fn center(h: &Harness, id: masonry::core::WidgetId) -> Point {
    let widget = h.widget(id);
    let ctx = widget.ctx();
    ctx.window_transform()
        .transform_rect_bbox(ctx.border_box())
        .center()
}

fn app(clicks: Signal<i32>) -> impl View {
    scroll(column((
        button("Tap").on_click(move || clicks.update(|c| *c += 1)),
        container(text("filler")).style(|s| s.height(1000.0)),
        text("Bottom"),
    )))
}

#[test]
fn dragging_a_finger_scrolls_the_content() {
    let clicks = signal(0);
    let mut h = Harness::with_size(300, 300, move || app(clicks));
    let before = center(&h, h.find_text("filler").unwrap());

    // Start on empty content, drag up by 120px.
    let from = Point::new(150.0, 200.0);
    h.touch_down(0, from);
    for step in 1..=6 {
        h.touch_move(0, from - Vec2::new(0.0, 20.0 * step as f64));
    }
    h.touch_up(0, from - Vec2::new(0.0, 120.0));

    let after = center(&h, h.find_text("filler").unwrap());
    assert!(
        before.y - after.y > 90.0,
        "content moved with the finger: {before:?} -> {after:?}"
    );
}

#[test]
fn a_tap_on_a_button_clicks_but_a_drag_from_it_only_scrolls() {
    let clicks = signal(0);
    let mut h = Harness::with_size(300, 300, move || app(clicks));
    let button = center(&h, h.find_text("Tap").unwrap());

    // A plain tap.
    h.touch_down(0, button);
    h.touch_up(0, button);
    assert_eq!(clicks.get_untracked(), 1);

    // A drag that starts on the button scrolls and doesn't click.
    let before = center(&h, h.find_text("filler").unwrap());
    h.touch_down(0, button);
    for step in 1..=6 {
        h.touch_move(0, button - Vec2::new(0.0, 15.0 * step as f64));
    }
    h.touch_up(0, button - Vec2::new(0.0, 90.0));
    let after = center(&h, h.find_text("filler").unwrap());
    assert!(
        before.y - after.y > 60.0,
        "scrolled: {before:?} -> {after:?}"
    );
    assert_eq!(clicks.get_untracked(), 1, "no click after a drag");
}

#[test]
fn dragging_a_finger_scrolls_a_virtual_list() {
    let mut h = Harness::with_size(300, 300, || {
        virtual_list(|| 100_000, |i| text(format!("Item {i}")))
            .style(|s| s.fill_width().fill_height())
    });
    h.render();
    assert!(h.find_text("Item 0").is_some());
    let first = center(&h, h.find_text("Item 0").unwrap());

    let from = Point::new(150.0, 250.0);
    h.touch_down(0, from);
    for step in 1..=10 {
        h.touch_move(0, from - Vec2::new(0.0, 20.0 * step as f64));
    }
    h.touch_up(0, from - Vec2::new(0.0, 200.0));

    // 200px further down: item 0 is gone (or far above), later items are visible.
    let moved = h
        .find_text("Item 0")
        .map(|id| center(&h, id).y < first.y - 150.0)
        .unwrap_or(true);
    assert!(moved, "list scrolled with the finger");
}
