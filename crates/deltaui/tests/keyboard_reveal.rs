//! Android host, step 1: the focused field goes above the soft keyboard when it comes up.
//!
//! On Android the window's root pads its content by the safe area; the harness has no such
//! root, so these views size their scroll area the same way (`above_keyboard`).

use deltaui::prelude::*;
use deltaui::testing::Harness;

/// A scroll area above a block as tall as the keyboard: the room the Android root leaves when
/// it pads the window's content by the safe area.
fn above_keyboard(content: impl deltaui::IntoChild) -> impl View {
    let window = use_window();
    column((
        scroll(content).style(|s| s.fill_width().fill_height()),
        empty().style(move |s| s.height(window.safe_area().bottom)),
    ))
    .style(|s| s.fill_width().fill_height().gap(0.0))
}

#[test]
fn the_focused_field_scrolls_above_the_keyboard() {
    let field = NodeRef::new();
    let f = field.clone();
    let mut h = Harness::with_size(360, 640, move || {
        let rows: Vec<_> = (0..12)
            .map(|i| text(format!("Row {i}")).into_any())
            .collect();
        above_keyboard(column((
            column(rows).style(|s| s.gap(30.0)),
            text_input(signal(String::new())).node_ref(&f),
        )))
    });
    h.pump_settled();
    let id = field.id().unwrap();
    h.click(id);
    let before = field.rect().unwrap();
    assert!(before.y1 <= 640.0, "{before:?}");
    assert!(
        before.y1 > 340.0,
        "the field should start where the keyboard will be: {before:?}"
    );

    // The keyboard takes the lower 300 px.
    h.set_safe_area(deltaui::Insets {
        bottom: 300.0,
        ..Default::default()
    });
    h.render();
    let after = field.rect().unwrap();
    assert!(after.y1 <= 340.0 && after.y0 >= 0.0, "{after:?}");

    // The keyboard going away again scrolls nothing back.
    h.set_safe_area(deltaui::Insets::default());
    h.render();
    assert!(field.rect().unwrap().y1 <= 640.0);
}

#[test]
fn nothing_scrolls_without_a_focused_field() {
    let first = NodeRef::new();
    let f = first.clone();
    let mut h = Harness::with_size(360, 640, move || {
        let rows: Vec<_> = (0..30)
            .map(|i| text(format!("Row {i}")).into_any())
            .collect();
        above_keyboard(column((text("Top").node_ref(&f), column(rows))))
    });
    h.pump_settled();
    let top = first.rect().unwrap().y0;
    h.set_safe_area(deltaui::Insets {
        bottom: 300.0,
        ..Default::default()
    });
    h.render();
    assert_eq!(first.rect().unwrap().y0, top);
}
