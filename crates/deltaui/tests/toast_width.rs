//! A toast is as wide as the window has room for, up to 360 px.

use deltaui::prelude::*;
use deltaui::testing::Harness;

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

/// The toasts of a window go with it: nothing of them runs on after it closed, when the next
/// window's theme or size changes.
#[test]
fn a_closed_windows_toasts_go_with_it() {
    {
        let mut h = Harness::with_size(400, 300, || button("show").on_click(|| toast(MESSAGE)));
        h.click_text("show");
        h.pump();
        assert!(h.find_text(MESSAGE).is_some());
    }
    let mut h = Harness::with_size(400, 300, || text("next"));
    set_theme(Theme::dark());
    h.resize(500, 300);
    set_theme(Theme::light());
    h.pump();
    assert!(h.find_text(MESSAGE).is_none());
}

/// What is docked at the bottom (toasts, the devtools panel on a phone) stays above the soft
/// keyboard and the system's bars.
#[test]
fn a_toast_stays_above_the_keyboard() {
    let mut h = Harness::with_size(400, 800, || button("show").on_click(|| toast("Saved")));
    h.click_text("show");
    h.pump();
    let bottom = |h: &Harness| h.rect_of(h.find_text("Saved").unwrap()).y1;
    assert!(bottom(&h) > 700.0, "at the bottom: {}", bottom(&h));
    h.set_safe_area(deltaui::Insets {
        bottom: 300.0,
        ..Default::default()
    });
    assert!(bottom(&h) <= 500.0, "above the keyboard: {}", bottom(&h));
}
