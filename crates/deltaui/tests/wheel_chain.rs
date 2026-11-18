//! A text field that has nothing (more) to scroll passes the wheel on to the scroll area it
//! lies in, so a page keeps scrolling while the pointer crosses a field.

use deltaui::NodeId;
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn page(long: bool) -> (Harness, NodeId, NodeId, NodeId) {
    let mut ids = None;
    let h = Harness::with_size(400, 300, || {
        let bio = signal(if long {
            (1..=40)
                .map(|i| format!("line {i}"))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            String::from("short")
        });
        let name = if long {
            "a name far too long for its field ".repeat(8)
        } else {
            String::new()
        };
        let field = text_input(signal(name)).build();
        let area = text_area(bio).style(|s| s.height(80.0)).build();
        let page = scroll(
            column((
                field,
                area,
                column(
                    (0..40)
                        .map(|i| text(format!("row {i}")))
                        .collect::<Vec<_>>(),
                ),
            ))
            .style(|s| s.gap(8.0)),
        )
        .style(|s| s.height(300.0))
        .build();
        ids = Some((page.id(), field.id(), area.id()));
        page
    });
    let (p, f, a) = ids.unwrap();
    (h, p, f, a)
}

#[test]
fn the_page_scrolls_over_an_empty_field() {
    for which in 0..2 {
        let (mut h, page, field, area) = page(false);
        h.render();
        let at = h.rect_of(if which == 0 { field } else { area }).center();
        h.mouse_move(at);
        h.scroll_wheel(0.0, 60.0);
        h.animate(400);
        assert!(
            h.scroll_offset(page).1 > 0.0,
            "field {which}: the page didn't scroll"
        );
    }
}

#[test]
fn a_long_text_area_scrolls_first_then_the_page() {
    let (mut h, page, _, area) = page(true);
    h.render();
    h.mouse_move(h.rect_of(area).center());
    h.scroll_wheel(0.0, 60.0);
    h.animate(400);
    assert_eq!(h.scroll_offset(page).1, 0.0, "the text area scrolls first");
    for _ in 0..40 {
        h.scroll_wheel(0.0, 120.0);
    }
    h.animate(400);
    assert!(h.scroll_offset(page).1 > 0.0, "at its end the page scrolls");
}

#[test]
fn a_long_line_scrolls_sideways_only_with_shift() {
    let (mut h, page, field, _) = page(true);
    h.render();
    h.mouse_move(h.rect_of(field).center());
    // Shift + wheel: the field scrolls along its line, the page stays.
    h.scroll_wheel_with(0.0, 60.0, deltaui::Modifiers::SHIFT);
    h.animate(400);
    assert_eq!(h.scroll_offset(page).1, 0.0, "Shift + wheel is the field's");
    // The wheel alone: the page.
    h.scroll_wheel(0.0, 60.0);
    h.animate(400);
    assert!(
        h.scroll_offset(page).1 > 0.0,
        "the wheel alone scrolls the page"
    );
}
