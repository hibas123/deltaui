//! Dialogs, drawers and menus stay clear of the soft keyboard and the system's bars.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{Edge, Insets};

const KEYBOARD: Insets = Insets {
    left: 0.0,
    top: 40.0,
    right: 0.0,
    bottom: 300.0,
};

/// The top and bottom of the text `label` in the window.
fn extent(h: &Harness, label: &str) -> (f64, f64) {
    let node = h.find_text(label).expect("the text shows");
    let w = h.widget(node);
    let rect = w
        .ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box());
    (rect.y0, rect.y1)
}

fn center((top, bottom): (f64, f64)) -> f64 {
    (top + bottom) / 2.0
}

#[test]
fn a_dialog_is_centered_in_what_the_keyboard_leaves_free() {
    let mut h = Harness::with_size(360, 800, || {
        let open = signal(true);
        modal(open, || text("in the dialog"))
    });
    h.pump();
    assert!((center(extent(&h, "in the dialog")) - 400.0).abs() < 1.5);
    // Opened while the dialog shows.
    h.set_safe_area(KEYBOARD);
    h.pump();
    assert!((center(extent(&h, "in the dialog")) - 270.0).abs() < 1.5);
    h.set_safe_area(Insets::default());
    h.pump();
    assert!((center(extent(&h, "in the dialog")) - 400.0).abs() < 1.5);
}

#[test]
fn an_open_drawer_follows_the_bars() {
    let mut h = Harness::with_size(360, 800, || {
        let open = signal(true);
        drawer(open, Edge::Left, || column(text("in the drawer")))
    });
    h.pump();
    h.pump_settled();
    let before = extent(&h, "in the drawer").0;
    h.set_safe_area(KEYBOARD);
    h.pump();
    let after = extent(&h, "in the drawer").0;
    assert!((after - before - 40.0).abs() < 1.5, "{before} {after}");
}

#[test]
fn a_popover_does_not_open_behind_the_keyboard() {
    let mut h = Harness::with_size(360, 800, || {
        let open = signal(false);
        let anchor = button("open").on_click(move || open.set(true)).build();
        let id = anchor.id();
        column((
            spacer().style(|s| s.height(440.0)),
            anchor,
            popover(open, id, || {
                text("in the popover").style(|s| s.height(100.0))
            }),
        ))
    });
    h.set_safe_area(KEYBOARD);
    h.pump();
    h.click_text("open");
    h.pump();
    let (_, bottom) = extent(&h, "in the popover");
    assert!(bottom <= 500.0, "{bottom}");
}
