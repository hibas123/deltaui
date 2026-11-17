//! Undo and redo in text fields (MIS-01).
#![cfg(feature = "testing")]

use deltaui::prelude::*;
use deltaui::testing::Harness;

/// Ctrl on Linux and Windows, Cmd on macOS.
fn action() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    }
}

fn field(initial: &str, area: bool) -> (Harness, Signal<String>) {
    let value = signal(initial.to_string());
    let mut h = Harness::with_size(400, 200, move || {
        if area {
            text_area(value).build()
        } else {
            text_input(value).build()
        }
    });
    let id = h.inputs()[0];
    h.focus(id);
    h.press_key_with(NamedKey::End, action());
    (h, value)
}

fn undo(h: &mut Harness) {
    h.press_char("z", action());
}

fn redo(h: &mut Harness) {
    h.press_char("z", action() | Modifiers::SHIFT);
}

#[test]
fn typing_is_undone_a_word_at_a_time_and_redone() {
    let (mut h, value) = field("", false);
    h.type_text("hello world");
    undo(&mut h);
    assert_eq!(value.get(), "hello ");
    undo(&mut h);
    assert_eq!(value.get(), "");
    undo(&mut h);
    assert_eq!(value.get(), "", "nothing more to undo");
    redo(&mut h);
    assert_eq!(value.get(), "hello ");
    h.press_char("y", action());
    assert_eq!(value.get(), "hello world", "Ctrl+Y redoes as well");
    redo(&mut h);
    assert_eq!(value.get(), "hello world", "nothing more to redo");
}

#[test]
fn a_run_of_backspaces_is_one_step_and_a_caret_move_ends_a_step() {
    let (mut h, value) = field("", false);
    h.type_text("abc");
    h.press_key(NamedKey::ArrowLeft);
    h.press_key(NamedKey::ArrowRight); // the caret moved: deleting is a new step
    for _ in 0..3 {
        h.press_key(NamedKey::Backspace);
    }
    assert_eq!(value.get(), "");
    undo(&mut h);
    assert_eq!(value.get(), "abc");
    undo(&mut h);
    assert_eq!(value.get(), "");
}

#[test]
fn a_pause_starts_a_new_step() {
    let (mut h, value) = field("", false);
    h.type_text("ab");
    h.animate(1_100);
    h.type_text("cd");
    undo(&mut h);
    assert_eq!(value.get(), "ab");
}

#[test]
fn replacing_a_selection_restores_text_and_selection() {
    let (mut h, value) = field("one\ntwo\nthree", true);
    h.press_char("a", action());
    h.type_text("x");
    assert_eq!(value.get(), "x");
    undo(&mut h);
    assert_eq!(value.get(), "one\ntwo\nthree");
    // The selection is back: typing replaces all of it again.
    h.type_text("y");
    assert_eq!(value.get(), "y");
}

#[test]
fn undo_after_a_new_edit_has_no_redo() {
    let (mut h, value) = field("", false);
    h.type_text("ab");
    undo(&mut h);
    h.type_text("c");
    redo(&mut h);
    assert_eq!(value.get(), "c");
}

#[test]
fn a_value_set_from_code_starts_the_history_over() {
    let (mut h, value) = field("", false);
    h.type_text("draft");
    value.set("sent".into());
    h.pump();
    undo(&mut h);
    assert_eq!(value.get(), "sent");
}

#[test]
fn a_password_field_has_no_history() {
    let value = signal(String::new());
    let mut h = Harness::with_size(400, 200, move || password_input(value));
    let id = h.inputs()[0];
    h.focus(id);
    h.type_text("secret");
    undo(&mut h);
    assert_eq!(value.get(), "secret");
}

#[test]
fn a_composed_word_is_one_step() {
    let (mut h, value) = field("", false);
    h.type_text("I ");
    deltaui::low_level::preedit(h.window(), "wor", Some((3, 3)));
    deltaui::low_level::preedit(h.window(), "word", Some((4, 4)));
    deltaui::low_level::commit_text(h.window(), "word");
    h.pump();
    assert_eq!(value.get(), "I word");
    undo(&mut h);
    assert_eq!(value.get(), "I ");
}
