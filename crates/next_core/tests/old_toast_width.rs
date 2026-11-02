//! A toast is as wide as the window has room for, up to 360 px.

use next_core::prelude::*;
use next_core::testing::Harness;

const MESSAGE: &str = "A fairly long message that cannot fit on one line of a narrow window";

/// The horizontal extent of the toast showing `MESSAGE` in a window `width` wide.
fn toast_extent(width: u32) -> (f64, f64) {
    let mut h = Harness::with_size(width, 500, || {
        button("show")
            .on_click(|| toast(MESSAGE))
            .style(|s| s.padding(8.0))
    });
    h.click_text("show");
    h.pump();
    let label = h.find_text(MESSAGE).expect("the toast is shown");
    let w = h.widget(label);
    let rect = w
        .ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box());
    (rect.x0, rect.x1)
}

#[test]
fn a_toast_stays_inside_a_narrow_window_and_wraps() {
    let (x0, x1) = toast_extent(300);
    assert!(x0 >= 0.0 && x1 <= 300.0, "the text spans {x0}..{x1} of 300");
    // It wraps to what is left of the toast's room.
    assert!(x1 - x0 < 280.0, "{}", x1 - x0);
}

#[test]
fn a_toast_in_a_wide_window_is_at_most_360_px() {
    let (x0, x1) = toast_extent(1000);
    // The text is the toast without its padding, border and the accent mark.
    assert!(x1 - x0 <= 360.0, "{}", x1 - x0);
    assert!(x1 - x0 > 200.0, "{}", x1 - x0);
}
