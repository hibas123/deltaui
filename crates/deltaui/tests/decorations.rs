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

#[test]
fn the_wheel_scrolls_content_below_the_resize_borders() {
    // The borders are an invisible layer over the whole window: the wheel must get through.
    let mut h = Harness::with_decorations(480, 320, "My tool", || {
        scroll(column(
            (0..60)
                .map(|i| text(format!("Row {i}")))
                .collect::<Vec<_>>(),
        ))
        .style(|s| s.fill_width().fill_height())
    });
    let area = h.scrollers()[0];
    assert!(h.scroll_max(area).1 > 0.0);
    h.mouse_move((240.0, 160.0));
    h.scroll_wheel(0.0, 120.0);
    assert!(h.scroll_offset(area).1 > 0.0);
}

#[test]
fn a_modal_does_not_take_the_title_bar_and_the_borders_away() {
    // The scrim covers the whole window, the title bar included: closing, dragging and
    // resizing must still work.
    let open = signal(true);
    let h = Harness::with_decorations(480, 320, "My tool", move || {
        column((
            text("Content"),
            modal(open, || card(text("Really?")).style(|s| s.padding(20.0))),
        ))
    });
    assert!(h.find_text("Really?").is_some());
    let mut h = h;
    // A border under the scrim keeps its cursor.
    h.mouse_move((240.0, 1.0));
    assert_eq!(h.cursor(), Cursor::ResizeV);
    let close = h.find_label("Close").unwrap();
    h.click(close);
    assert!(h.has_exited());
}
