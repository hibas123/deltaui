//! Text arguments take `impl IntoText` everywhere, so they can follow a signal (API-02).

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{avatar, link, markdown};

#[test]
fn markdown_link_and_avatar_follow_their_text() {
    let answer = signal(String::from("Thinking"));
    let label = signal("Docs");
    let name = signal("Ada Lovelace");
    let mut h = Harness::with_size(400, 300, move || {
        column((
            markdown(move || answer.get()),
            link(move || label.get().to_string(), || {}),
            avatar(move || name.get().to_string()),
        ))
    });
    h.pump_settled();
    assert!(h.find_text("Thinking").is_some());
    assert!(h.find_text("Docs").is_some());
    assert!(h.find_text("AL").is_some());

    answer.set("Thinking about **it**".into());
    label.set("Guide");
    name.set("Grace Hopper");
    h.pump_settled();
    assert!(h.find_text("Thinking about it").is_some() || h.find_text("Thinking about ").is_some());
    assert!(h.find_text("Guide").is_some());
    assert!(h.find_text("GH").is_some());
}

#[test]
fn a_borrowed_string_is_text() {
    let name = String::from("borrowed");
    let mut h = Harness::with_size(300, 100, move || text(&name));
    h.pump_settled();
    assert!(h.find_text("borrowed").is_some());
}
