//! Two fingers at once: each keeps its own press and drag (INC-15).

use deltaui::prelude::*;
use deltaui::testing::Harness;
use kurbo::Point;

#[test]
fn two_fingers_drag_two_sliders_at_once() {
    let (a, b) = (signal(0.0), signal(0.0));
    let mut h = Harness::with_size(400, 200, move || {
        column((
            slider(a, 0.0..=100.0).style(|s| s.width(300.0)),
            slider(b, 0.0..=100.0).style(|s| s.width(300.0)),
        ))
        .style(|s| s.padding(20.0).gap(40.0))
    });
    let sliders = h.find_role(accesskit::Role::Slider);
    assert_eq!(sliders.len(), 2);
    let (ra, rb) = (h.rect_of(sliders[0]), h.rect_of(sliders[1]));
    let (ya, yb) = (ra.center().y, rb.center().y);
    let x = |r: kurbo::Rect, t: f64| r.x0 + r.width() * t;

    h.touch_down(1, Point::new(x(ra, 0.1), ya));
    h.touch_down(2, Point::new(x(rb, 0.1), yb));
    for step in 1..=10 {
        let t = 0.1 + 0.05 * f64::from(step);
        h.touch_move(1, Point::new(x(ra, t), ya));
        h.touch_move(2, Point::new(x(rb, 0.1 + 0.08 * f64::from(step)), yb));
    }
    h.touch_up(1, Point::new(x(ra, 0.6), ya));
    h.touch_up(2, Point::new(x(rb, 0.9), yb));
    let (va, vb) = (a.get_untracked(), b.get_untracked());
    assert!(
        (50.0..70.0).contains(&va),
        "first slider followed its finger: {va}"
    );
    assert!(
        (80.0..=100.0).contains(&vb),
        "second slider followed its finger: {vb}"
    );
}

#[test]
fn a_second_finger_does_not_steal_the_first_ones_button() {
    let (clicks_a, clicks_b) = (signal(0), signal(0));
    let mut h = Harness::with_size(400, 200, move || {
        row((
            button("A").on_click(move || clicks_a.update(|c| *c += 1)),
            button("B").on_click(move || clicks_b.update(|c| *c += 1)),
        ))
    });
    let pa = h.center_of(h.find_text("A").unwrap());
    let pb = h.center_of(h.find_text("B").unwrap());
    h.touch_down(1, pa);
    h.touch_down(2, pb);
    h.touch_up(2, pb);
    h.touch_up(1, pa);
    assert_eq!((clicks_a.get_untracked(), clicks_b.get_untracked()), (1, 1));
}
