//! A dialog can close while its text field still has the keyboard focus. The focus leaves the
//! field after it was disposed, which must not panic (it closed the Android app).

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn closing_a_modal_with_a_focused_field_does_not_panic() {
    let open = signal(true);
    let query = signal(String::new());
    let mut h = Harness::with_size(400, 300, move || {
        modal(open, move || {
            column((
                text_input(query).placeholder("Search").autofocus(),
                button(text("Pick")).on_click(move || open.set(false)),
            ))
        })
    });
    h.pump();
    h.type_text("ab");
    assert_eq!(query.get_untracked(), "ab", "the field had the focus");
    h.click_text("Pick");
    h.pump();
    assert!(!open.get_untracked());
}

#[test]
fn closing_a_modal_by_a_signal_while_the_field_is_focused_does_not_panic() {
    let open = signal(true);
    let query = signal(String::new());
    let mut h = Harness::with_size(400, 300, move || {
        modal(open, move || {
            text_input(query).placeholder("Search").autofocus()
        })
    });
    h.pump();
    h.type_text("x");
    open.set(false);
    h.pump();
    h.pump();
}

#[test]
fn the_focus_going_back_behind_a_closing_modal_does_not_panic() {
    let open = signal(false);
    let query = signal(String::new());
    let draft = signal(String::new());
    let mut h = Harness::with_size(400, 300, move || {
        column((
            text_input(draft).placeholder("Message"),
            button(text("Models")).on_click(move || open.set(true)),
            modal(open, move || {
                column((
                    text_input(query).placeholder("Search").autofocus(),
                    button(text("Pick")).on_click(move || open.set(false)),
                ))
            }),
        ))
    });
    let message = h.find_role(deltaui::accesskit::Role::TextInput)[0];
    h.click(message);
    h.type_text("hi");
    assert_eq!(
        draft.get_untracked(),
        "hi",
        "the message field had the focus"
    );
    h.click_text("Models");
    h.pump();
    h.type_text("ab");
    assert_eq!(
        query.get_untracked(),
        "ab",
        "the search field had the focus"
    );
    h.click_text("Pick");
    // The focus goes back to the message field.
    h.pump();
    h.pump();
    assert!(!open.get_untracked());
}
