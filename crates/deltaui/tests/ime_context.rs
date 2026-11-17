//! The text before the caret is the on-screen keyboard's context for predictions.

use deltaui::ime::last_context;
use deltaui::prelude::*;
use deltaui::testing::Harness;
use ui_events::keyboard::NamedKey;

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

/// The input method is on while a text field has the focus, and its candidates open at the
/// caret, or under the word being composed (MIS-02).
#[test]
fn the_input_method_follows_the_focused_fields_caret() {
    use deltaui::ime::last_request;
    let value = signal(String::from("ab"));
    let secret = signal(String::new());
    let mut h = Harness::with_size(400, 200, move || {
        column((text_input(value), button("OK"), password_input(secret)))
            .style(|s| s.padding(16.0).gap(8.0))
    });
    let (field, pass) = (h.inputs()[0], h.inputs()[1]);
    let field_rect = h.rect_of(field);

    h.focus(field);
    h.pump();
    let (on, area, password) = last_request();
    assert_eq!((on, password), (Some(true), Some(false)));
    let caret = area.expect("the caret's area");
    assert!(
        field_rect.contains(caret.center()),
        "{caret:?} in {field_rect:?}"
    );

    h.type_text("cd");
    let moved = last_request().1.unwrap();
    assert!(
        moved.x0 > caret.x0,
        "the caret moved right: {moved:?} after {caret:?}"
    );

    deltaui::low_level::preedit(h.window(), "word", Some((4, 4)));
    h.pump();
    let word = last_request().1.unwrap();
    assert!(
        word.width() > 10.0,
        "the area covers the composed word: {word:?}"
    );
    assert!(
        (word.x0 - moved.x0).abs() < 1.0,
        "it starts where the caret was"
    );
    deltaui::low_level::preedit(h.window(), "", None);

    let ok = h.find_text("OK").unwrap();
    h.click(ok);
    assert_eq!(
        last_request().0,
        Some(false),
        "a button has the focus: no composing"
    );

    h.focus(pass);
    h.pump();
    assert_eq!(last_request().0, Some(true));
    assert_eq!(
        last_request().2,
        Some(true),
        "a password: the input method doesn't compose"
    );
}
