//! Dragging a slider (or another control that takes a drag) with a finger must not scroll the
//! page behind it, and must keep the control's drag going when the finger drifts sideways.

use next_core::prelude::*;
use next_core::testing::Harness;
use masonry::kurbo::Point;

fn center(h: &Harness, id: masonry::core::WidgetId) -> Point {
    let widget = h.widget(id);
    let ctx = widget.ctx();
    ctx.window_transform()
        .transform_rect_bbox(ctx.border_box())
        .center()
}

/// Drags a finger from `from` along `to` in small steps, as a thumb would.
fn drag(h: &mut Harness, from: Point, to: Point) {
    h.touch_down(0, from);
    for step in 1..=12 {
        let t = f64::from(step) / 12.0;
        h.touch_move(0, from + (to - from) * t);
    }
    h.touch_up(0, to);
    h.animate(300);
}

fn page(control: impl View + 'static) -> impl View {
    scroll(column((
        text("Top"),
        control,
        container(text("filler")).style(|s| s.height(1500.0)),
    )))
}

fn top_y(h: &Harness) -> f64 {
    center(h, h.find_text("Top").unwrap()).y
}

#[test]
fn dragging_a_slider_neither_scrolls_the_page_nor_drops_the_drag() {
    let mut slot = None;
    let mut h = Harness::with_size(300, 400, || {
        let value = signal(0.0);
        slot = Some(value);
        page(slider(value, 0.0..=100.0).style(|s| s.fill_width()))
    });
    let value = slot.unwrap();
    let before = top_y(&h);
    // The slider sits below "Top"; drag along it, drifting 150px down while doing so.
    let slider_at = {
        let id = h.find_role(masonry::accesskit::Role::Slider)[0];
        center(&h, id)
    };
    drag(
        &mut h,
        Point::new(40.0, slider_at.y),
        Point::new(260.0, slider_at.y + 150.0),
    );
    assert!(
        value.get_untracked() > 70.0,
        "the slider followed the finger: {}",
        value.get_untracked()
    );
    assert!(
        (top_y(&h) - before).abs() < 0.5,
        "the page didn't scroll: {} vs {before}",
        top_y(&h)
    );
}

#[test]
fn dragging_a_range_slider_does_not_scroll_the_page() {
    let mut slot = None;
    let mut h = Harness::with_size(300, 400, || {
        let (low, high) = (signal(10.0), signal(90.0));
        slot = Some((low, high));
        page(range_slider(low, high, 0.0..=100.0))
    });
    let (low, _high) = slot.unwrap();
    let before = top_y(&h);
    // The slider sits right below "Top".
    let at = Point::new(40.0, center(&h, h.find_text("Top").unwrap()).y + 30.0);
    drag(&mut h, at, Point::new(150.0, at.y + 150.0));
    assert!(
        low.get_untracked() > 30.0,
        "the thumb followed the finger: {}",
        low.get_untracked()
    );
    assert!((top_y(&h) - before).abs() < 0.5, "the page didn't scroll");
}

#[test]
fn dragging_in_a_color_picker_does_not_scroll_the_page() {
    let mut slot = None;
    let mut h = Harness::with_size(300, 500, || {
        let color = signal(rgb(59, 130, 246));
        slot = Some(color);
        page(color_picker(color))
    });
    let color = slot.unwrap();
    let before = top_y(&h);
    let start_color = color.get_untracked();
    // Into the saturation / value square (the first thing below "Top"), then down and sideways.
    let at = Point::new(120.0, center(&h, h.find_text("Top").unwrap()).y + 80.0);
    drag(&mut h, at, Point::new(200.0, at.y + 80.0));
    assert_ne!(
        color.get_untracked(),
        start_color,
        "the picker followed the finger"
    );
    assert!((top_y(&h) - before).abs() < 0.5, "the page didn't scroll");
}
