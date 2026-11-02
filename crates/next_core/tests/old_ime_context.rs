//! The text before the caret is the on-screen keyboard's context for predictions.

use next_core::ime::last_context;
use next_core::prelude::*;
use next_core::testing::Harness;
use masonry::core::keyboard::NamedKey;

#[test]
fn the_keyboard_gets_the_text_before_the_caret() {
    let value = signal(String::from("Hello wor"));
    let mut h = Harness::with_size(400, 200, move || {
        column((text_input(value),)).style(|s| s.padding(16.0))
    });
    let input = h.inputs()[0];

    // Focusing the field gives the keyboard the text up to the caret (at the end)...
    h.focus(input);
    h.pump();
    assert_eq!(last_context().as_deref(), Some("Hello wor"));
    // ...and moving the caret to the start gives none of it.
    h.press_key(NamedKey::Home);
    assert_eq!(last_context().as_deref(), Some(""));
    h.press_key(NamedKey::End);
    assert_eq!(last_context().as_deref(), Some("Hello wor"));

    // Typing extends it...
    h.type_text("ld");
    assert_eq!(last_context().as_deref(), Some("Hello world"));

    // ...and moving the caret changes it.
    h.press_key(NamedKey::Home);
    assert_eq!(last_context().as_deref(), Some(""));
    h.press_key(NamedKey::ArrowRight);
    h.press_key(NamedKey::ArrowRight);
    assert_eq!(last_context().as_deref(), Some("He"));
}

#[test]
fn only_the_last_characters_are_given() {
    let long = "x".repeat(600);
    let value = signal(long);
    let mut h = Harness::with_size(400, 200, move || {
        column((text_input(value),)).style(|s| s.padding(16.0))
    });
    let input = h.inputs()[0];
    h.focus(input);
    h.press_key(NamedKey::End);
    assert_eq!(last_context().map(|c| c.chars().count()), Some(256));
}
