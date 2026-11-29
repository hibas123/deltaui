//! A text field mirrored in a platform field (the web's `<input>`): what the browser changed in
//! it comes back to the field as one edit (MIS-03).
#![cfg(feature = "testing")]

use deltaui::low_level::mirror_input;
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn undo(h: &mut Harness) {
    let action = if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };
    h.press_char("z", action);
}

#[test]
fn backspace_autocorrect_and_typing_from_an_on_screen_keyboard() {
    let value = signal(String::from("hello"));
    let mut h = Harness::with_size(400, 200, move || text_input(value));
    let field = h.inputs()[0];
    h.focus(field);

    // Gboard in Chrome: Backspace is no key event, the browser's field just lost a letter.
    assert!(mirror_input(field, "hell", (4, 4)));
    h.pump();
    assert_eq!(value.get(), "hell");

    // Autocorrect replaces a word before the caret.
    mirror_input(field, "hell teh ", (9, 9));
    mirror_input(field, "hell the ", (9, 9));
    h.pump();
    assert_eq!(value.get(), "hell the ");

    // Letters typed one by one are one undo step, like keys.
    mirror_input(field, "hell the c", (10, 10));
    mirror_input(field, "hell the ca", (11, 11));
    mirror_input(field, "hell the cat", (12, 12));
    h.pump();
    undo(&mut h);
    assert_eq!(value.get(), "hell the ");

    // Nothing changed: nothing happens.
    assert!(!mirror_input(field, "hell the ", (9, 9)));
}

#[test]
fn the_selection_follows_the_browsers_field() {
    let value = signal(String::from("one two"));
    let mut h = Harness::with_size(400, 200, move || text_input(value));
    let field = h.inputs()[0];
    h.focus(field);
    // The browser's caret moved to after "one" (a tap on its own field, a keyboard's cursor key).
    assert!(mirror_input(field, "one two", (3, 3)));
    h.type_text("!");
    assert_eq!(value.get(), "one! two");
}

#[test]
fn utf16_offsets_and_wide_characters() {
    let value = signal(String::from("a😀b"));
    let mut h = Harness::with_size(400, 200, move || text_input(value));
    let field = h.inputs()[0];
    h.focus(field);
    // "😀" is two UTF-16 units: the caret after it is at 3.
    mirror_input(field, "a😀xb", (4, 4));
    h.pump();
    assert_eq!(value.get(), "a😀xb");
    h.type_text("y");
    assert_eq!(value.get(), "a😀xyb");
}

#[test]
fn autofill_fills_fields_without_the_focus_and_passwords() {
    let user = signal(String::new());
    let pass = signal(String::new());
    let mut h = Harness::with_size(400, 200, move || {
        column((
            text_input(user).autofill(Autofill::Username),
            password_input(pass),
        ))
    });
    let (name_field, pass_field) = (h.inputs()[0], h.inputs()[1]);
    // The password manager fills both at once; neither has the focus.
    assert!(mirror_input(name_field, "alice", (5, 5)));
    assert!(mirror_input(pass_field, "s3cret", (6, 6)));
    h.pump();
    assert_eq!(user.get(), "alice");
    assert_eq!(pass.get(), "s3cret");
    // The password field edits its real text, not the bullets it shows.
    h.focus(pass_field);
    mirror_input(pass_field, "s3cre", (5, 5));
    h.pump();
    assert_eq!(pass.get(), "s3cre");
}

#[test]
fn a_single_line_field_gets_no_line_breaks() {
    let value = signal(String::new());
    let mut h = Harness::with_size(400, 200, move || text_input(value));
    let field = h.inputs()[0];
    mirror_input(field, "a\nb", (3, 3));
    h.pump();
    assert_eq!(value.get(), "a b");
}

#[test]
fn keyboard_kinds() {
    use deltaui::ime::last_keyboard;
    let mail = signal(String::new());
    let note = signal(String::new());
    let count = signal(3);
    let mut h = Harness::with_size(400, 300, move || {
        column((
            text_input(mail).kind(InputKind::Email),
            text_area(note),
            number_input(count, 0..=10),
            text_input(note)
                .capitalize(Capitalize::Words)
                .autocorrect(false),
        ))
    });
    let inputs = h.inputs();
    h.focus(inputs[0]);
    h.pump();
    assert_eq!(
        last_keyboard(),
        Some((InputKind::Email, Capitalize::None, false)),
        "an e-mail address: no capitals, no corrections"
    );
    h.focus(inputs[1]);
    h.pump();
    assert_eq!(
        last_keyboard(),
        Some((InputKind::Text, Capitalize::Sentences, true)),
        "a text area: sentences, corrections"
    );
    // The number field's editor is a spin button.
    let number = h.find_role(deltaui::accesskit::Role::SpinButton)[0];
    h.focus(number);
    h.pump();
    assert_eq!(last_keyboard().map(|k| k.0), Some(InputKind::Number));
    h.focus(inputs[2]);
    h.pump();
    assert_eq!(
        last_keyboard(),
        Some((InputKind::Text, Capitalize::Words, false))
    );
}

#[test]
fn secrets_are_not_for_the_keyboard_to_learn() {
    use deltaui::ime::last_learning;
    let (name, code, secret) = (
        signal(String::new()),
        signal(String::new()),
        signal(String::new()),
    );
    let mut h = Harness::with_size(400, 300, move || {
        column((
            text_input(name),
            text_area(code).learning(false),
            password_input(secret),
        ))
    });
    let learns = |h: &mut Harness, field: usize| {
        let input = h.inputs()[field];
        h.focus(input);
        h.pump();
        last_learning()
    };
    assert_eq!(learns(&mut h, 0), Some(true));
    assert_eq!(learns(&mut h, 1), Some(false));
    assert_eq!(learns(&mut h, 2), Some(false));
    // Shown, a password is as secret as before.
    let eye = h.find_role(deltaui::accesskit::Role::Button)[0];
    h.click(eye);
    h.pump();
    assert_eq!(learns(&mut h, 2), Some(false));
}
