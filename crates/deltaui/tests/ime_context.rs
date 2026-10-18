//! The text before the caret is the on-screen keyboard's context for predictions.

use deltaui::ime::last_context;
use deltaui::prelude::*;
use deltaui::testing::Harness;
use masonry::core::keyboard::NamedKey;
use masonry::widgets::TextInput;

#[test]
fn the_keyboard_gets_the_text_before_the_caret() {
    let value = signal(String::from("Hello wor"));
    let mut h = Harness::with_size(400, 200, move || {
        column((text_input(value),)).style(|s| s.padding(16.0))
    });
    let input = h.find_all::<TextInput>()[0];

    // Focusing the field gives the keyboard the text up to the caret (at the start: nothing)...
    h.focus(input);
    h.pump();
    h.animate(32);
    assert_eq!(last_context().as_deref(), Some(""));
    // ...and moving the caret to the end gives all of it.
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
    let input = h.find_all::<TextInput>()[0];
    h.focus(input);
    h.press_key(NamedKey::End);
    assert_eq!(last_context().map(|c| c.chars().count()), Some(256));
}
