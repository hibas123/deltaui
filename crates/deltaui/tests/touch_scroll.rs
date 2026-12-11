//! Scrolling by dragging a finger.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use kurbo::{Point, Vec2};

fn center(h: &Harness, id: deltaui::NodeId) -> Point {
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

#[test]
fn pulling_down_at_the_top_refreshes() {
    let mut slots = None;
    let mut h = Harness::with_size(300, 400, || {
        let (calls, busy) = (signal(0), signal(false));
        slots = Some((calls, busy));
        scroll(column((
            text("First"),
            container(text("filler")).style(|s| s.height(1000.0)),
        )))
        .pull_to_refresh(
            move || {
                calls.update(|c| *c += 1);
                busy.set(true);
            },
            move || busy.get(),
        )
    });
    let (calls, busy) = slots.unwrap();
    let rest = center(&h, h.find_text("First").unwrap()).y;

    // A short pull follows the finger and springs back without refreshing.
    h.touch_down(0, (150.0, 100.0));
    for y in (110..=150).step_by(10) {
        h.touch_move(0, (150.0, y as f64));
    }
    h.animate(16);
    assert!(
        center(&h, h.find_text("First").unwrap()).y > rest + 5.0,
        "content follows the pull"
    );
    h.touch_up(0, (150.0, 150.0));
    h.animate(600);
    assert_eq!(calls.get_untracked(), 0);
    assert!(
        (center(&h, h.find_text("First").unwrap()).y - rest).abs() < 1.0,
        "springs back"
    );

    // A long pull refreshes once and rests while the work runs.
    h.touch_down(0, (150.0, 100.0));
    for y in (110..=380).step_by(10) {
        h.touch_move(0, (150.0, y as f64));
    }
    h.touch_up(0, (150.0, 380.0));
    h.animate(600);
    assert_eq!(calls.get_untracked(), 1);
    let held = center(&h, h.find_text("First").unwrap()).y;
    assert!(
        held > rest + 30.0,
        "rests below the top while refreshing: {held} vs {rest}"
    );

    // Done: the content returns.
    busy.set(false);
    h.pump();
    h.animate(600);
    assert!((center(&h, h.find_text("First").unwrap()).y - rest).abs() < 1.0);

    // Scrolling down from the top still scrolls (a drag upward is not a pull).
    h.touch_down(0, (150.0, 300.0));
    for y in (100..300).rev().step_by(20) {
        h.touch_move(0, (150.0, y as f64));
    }
    h.touch_up(0, (150.0, 100.0));
    h.animate(500);
    assert!(center(&h, h.find_text("First").unwrap()).y < rest - 20.0);
    assert_eq!(calls.get_untracked(), 1);
}

#[test]
fn a_fast_timestamped_flick_keeps_its_speed_and_glides() {
    use deltaui::low_level::{Phase, PointerEvent, pointer};

    let mut h = Harness::with_size(300, 300, || {
        scroll(container(text("filler")).style(|s| s.height(3000.0)))
    });
    let win = h.window();
    let send = |phase, y, ms| {
        pointer(
            win,
            PointerEvent {
                phase,
                x: 150.0,
                y,
                button: 0,
                touch: true,
                id: 0,
                mods: Default::default(),
                time_ns: 1_000_000_000 + ms * 1_000_000,
            },
        );
    };
    // Four 20 px moves 8 ms apart, delivered together like a burst of Android events.
    send(Phase::Down, 250.0, 0);
    for (i, y) in [230.0, 210.0, 190.0, 170.0].into_iter().enumerate() {
        send(Phase::Move, y, (i as u64 + 1) * 8);
    }
    send(Phase::Up, 170.0, 36);
    let area = h.scrollers()[0];
    let released = h.scroll_offset(area).1;
    h.animate(16);
    let first_frame = h.scroll_offset(area).1 - released;
    assert!((35.0..41.0).contains(&first_frame), "{first_frame}");
    h.animate(384);
    let distance = h.scroll_offset(area).1 - released;
    assert!(distance > 550.0, "fling slowed too quickly: {distance}");

    // A faster flick starts at the 6500 px/s limit instead of the sampled 7500 px/s.
    send(Phase::Down, 250.0, 500);
    for (i, y) in [190.0, 130.0, 70.0, 10.0].into_iter().enumerate() {
        send(Phase::Move, y, 500 + (i as u64 + 1) * 8);
    }
    send(Phase::Up, 10.0, 536);
    let released = h.scroll_offset(area).1;
    h.animate(16);
    let first_frame = h.scroll_offset(area).1 - released;
    assert!((100.0..103.0).contains(&first_frame), "{first_frame}");
}

#[test]
fn kinetic_scroll_moves_every_eight_ms_and_stops_on_touch() {
    let mut h = Harness::with_size(300, 300, || {
        scroll(container(text("filler")).style(|s| s.height(3000.0)))
    });
    let filler = h.find_text("filler").unwrap();
    h.touch_down(0, (150.0, 250.0));
    for y in [230.0, 210.0, 190.0, 170.0] {
        h.animate(8);
        h.touch_move(0, (150.0, y));
    }
    h.touch_up(0, (150.0, 170.0));
    let mut previous = center(&h, filler).y;
    for _ in 0..4 {
        h.animate(8);
        let y = center(&h, filler).y;
        assert!(
            y < previous - 1.0,
            "fling missed a frame: {previous} -> {y}"
        );
        previous = y;
    }
    h.touch_down(1, (150.0, 120.0));
    let stopped = center(&h, filler).y;
    h.animate(40);
    assert_eq!(center(&h, filler).y, stopped);
}
