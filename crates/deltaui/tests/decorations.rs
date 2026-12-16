//! Windows with custom decorations: a title bar in the theme with caption buttons and borders
//! to resize from.

use deltaui::Cursor;
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn app() -> impl View {
    column((text("Content"), button("Press")))
}

fn framed() -> Harness {
    Harness::with_decorations(480, 320, "My tool", app)
}

#[test]
fn the_title_bar_shows_the_title_and_the_caption_buttons() {
    let h = framed();
    assert!(h.find_text("My tool").is_some());
    assert!(h.find_text("Content").is_some());
    for name in ["Minimize", "Maximize", "Close"] {
        assert!(h.find_label(name).is_some(), "{name}");
    }
    assert!(h.find_label("Restore").is_none());
}

#[test]
fn maximizing_swaps_the_button_and_drops_the_resize_borders() {
    let mut h = framed();
    // Four edges and four corners.
    let grips = |h: &Harness| {
        [
            Cursor::ResizeH,
            Cursor::ResizeV,
            Cursor::ResizeNwse,
            Cursor::ResizeNesw,
        ]
        .iter()
        .map(|c| h.find_cursor(*c).len())
        .sum::<usize>()
    };
    assert_eq!(grips(&h), 8);
    let maximize = h.find_label("Maximize").unwrap();
    h.click(maximize);
    assert!(h.find_label("Restore").is_some());
    assert!(h.find_label("Maximize").is_none());
    assert_eq!(grips(&h), 0);
    let restore = h.find_label("Restore").unwrap();
    h.click(restore);
    assert!(h.find_label("Maximize").is_some());
    assert_eq!(grips(&h), 8);
}

#[test]
fn the_close_button_closes_the_window() {
    let mut h = framed();
    let close = h.find_label("Close").unwrap();
    h.click(close);
    assert!(h.has_exited());
}

#[test]
fn the_close_button_turns_red_under_the_pointer() {
    let mut h = framed();
    let close = h.find_label("Close").unwrap();
    let at = h.center_of(close);
    let corner = (at.x as u32 - 20, at.y as u32 - 12);
    let before = *h.render().get_pixel(corner.0, corner.1);
    h.mouse_move(at);
    let after = *h.render().get_pixel(corner.0, corner.1);
    assert_ne!(before, after);
    assert!(after[0] > after[2], "{after:?}"); // red, not grey
}
