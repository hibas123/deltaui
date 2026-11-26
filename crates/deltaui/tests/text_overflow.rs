//! Text never leaves its box by default: a label ends in "…", a paragraph wraps (and breaks a
//! word that is wider than the box); `Overflow::Grow` is the way to keep the width.

use deltaui::low_level::with_tree;
use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{Overflow, paragraph};

const LONG: &str = "A rather long label that does not fit";

fn width_of(h: &Harness, text: &str) -> f64 {
    h.rect_of(h.find_text(text).expect("text")).width()
}

#[test]
fn a_label_shrinks_to_the_room_beside_its_sibling() {
    let mut h = Harness::with_size(200, 100, || {
        row((text(LONG), button("OK"))).style(|s| s.width(200.0))
    });
    h.pump_settled();
    let label = h.find_text(LONG).unwrap();
    assert!(h.rect_of(label).width() < 190.0);
    assert_eq!(
        with_tree(|t| t.text_overflow(label)),
        Some(Overflow::Ellipsis)
    );
    // The button is still inside the row.
    assert!(h.rect_of(h.find_text("OK").unwrap()).x1 <= 200.0);
}

#[test]
fn a_label_keeps_its_width_when_there_is_room() {
    let mut h = Harness::with_size(600, 100, || text(LONG));
    h.pump_settled();
    assert!(width_of(&h, LONG) > 150.0);
}

#[test]
fn grow_keeps_the_width_of_the_text() {
    let mut h = Harness::with_size(120, 100, || {
        row((text(LONG).overflow(Overflow::Grow),)).style(|s| s.width(120.0))
    });
    h.pump_settled();
    assert!(width_of(&h, LONG) > 120.0);
}

#[test]
fn a_paragraph_wraps_and_breaks_a_long_word() {
    let word = "Supercalifragilisticexpialidocious_and_even_longer_than_the_box";
    let mut h = Harness::with_size(120, 400, move || {
        column((paragraph(word),)).style(|s| s.width(120.0))
    });
    h.pump_settled();
    let r = h.rect_of(h.find_text(word).unwrap());
    assert!(r.width() <= 120.5, "fits the box: {r:?}");
    assert!(r.height() > 30.0, "on several lines: {r:?}");
}

#[test]
fn a_paragraph_in_a_row_does_not_collapse_to_a_letter() {
    let text_ = "Some words that wrap";
    let mut h = Harness::with_size(300, 200, move || {
        row((
            paragraph(text_),
            container(empty()).style(|s| s.size(80.0, 20.0)),
        ))
    });
    h.pump_settled();
    assert!(width_of(&h, text_) > 60.0);
}
