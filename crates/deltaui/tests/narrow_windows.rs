//! Widgets with a fixed comfortable width shrink in a window that has less room (a phone).

use deltaui::prelude::*;
use deltaui::testing::Harness;

/// The horizontal extent of the widget showing `label`.
fn extent(h: &Harness, label: &str) -> (f64, f64) {
    let id = h.find_text(label).unwrap_or_else(|| panic!("no {label:?}"));
    let w = h.widget(id);
    let rect = w
        .ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box());
    (rect.x0, rect.x1)
}

#[test]
fn a_dialog_fits_a_narrow_window() {
    let mut h = Harness::with_size(300, 600, || {
        button("ask")
            .on_click(|| {
                spawn_local(async {
                    confirm("Really delete all of it?")
                        .detail("This is a fairly long explanation that has to wrap in a narrow window.")
                        .await;
                });
            })
            .style(|s| s.padding(8.0))
    });
    h.click_text("ask");
    h.pump();
    // The buttons are at the right edge of the dialog (the title is on the left).
    let (_, right) = extent(&h, "OK");
    let (left, _) = extent(&h, "Really delete all of it?");
    assert!(right <= 300.0 && left >= 0.0, "{left}..{right} of 300");
}

#[test]
fn a_dialog_in_a_wide_window_is_400_px() {
    let mut h = Harness::with_size(1000, 600, || {
        button("ask").on_click(|| {
            spawn_local(async {
                confirm("Really delete all of it?").await;
            });
        })
    });
    h.click_text("ask");
    h.pump();
    let (left, _) = extent(&h, "Really delete all of it?");
    let (_, right) = extent(&h, "OK");
    // 400 px less the padding and border of the dialog (21 on both sides) and those of the OK
    // button (15 at its right): the dialog is not made narrower than it needs to be.
    assert!((right - left - 343.0).abs() < 3.0, "{}", right - left);
}

#[test]
fn a_drawer_leaves_room_to_tap_outside() {
    let mut h = Harness::with_size(250, 600, || {
        let open = signal(false);
        column((
            button("Menu").on_click(move || open.set(true)),
            drawer(open, Edge::Left, || {
                column((text("Drawer content"), divider()))
            }),
        ))
    });
    h.click_text("Menu");
    h.animate(400);
    // The divider fills the drawer's width.
    let line = h.find_all::<deltaui::masonry::widgets::Divider>()[0];
    let w = h.widget(line);
    let right = w
        .ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box())
        .x1;
    assert!(right <= 250.0 - 56.0, "the drawer reaches {right} of 250");
}
