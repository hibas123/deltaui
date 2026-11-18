//! A slider changes when pressed or dragged, not when the mouse only passes over it.

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn hovering_over_a_slider_leaves_its_value() {
    let mut v = None;
    let mut h = Harness::with_size(300, 100, || {
        let value = signal(0.5);
        v = Some(value);
        column((slider(value, 0.0..=1.0).style(|s| s.width(200.0)),))
    });
    let value = v.unwrap();
    let r = h.rect_of(h.find_role(deltaui::accesskit::Role::Slider)[0]);
    let y = r.center().y;
    h.mouse_move((r.x0 + 10.0, y));
    h.mouse_move((r.x1 - 10.0, y));
    assert_eq!(value.get_untracked(), 0.5, "a hover changes nothing");

    // A drag does, and stops at the release.
    h.drag((r.center().x, y), (r.x1 - 5.0, y), 4);
    let dragged = value.get_untracked();
    assert!(dragged > 0.9, "{dragged}");
    h.mouse_move((r.x0 + 10.0, y));
    assert_eq!(value.get_untracked(), dragged);
}
