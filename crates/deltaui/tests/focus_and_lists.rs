//! `keep_focus`, the keyboard going away with its field, and the grouped list.

use std::cell::Cell;
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{GroupedListHandle, Listing, grouped_list};

#[test]
fn a_keep_focus_button_leaves_the_focus_on_the_field() {
    let value = signal(String::new());
    let (sent, plain) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (s, p) = (sent.clone(), plain.clone());
    let mut h = Harness::with_size(400, 200, move || {
        let (s, p) = (s.clone(), p.clone());
        column((
            text_input(value),
            button("Send")
                .on_click(move || s.set(s.get() + 1))
                .keep_focus(),
            button("Plain").on_click(move || p.set(p.get() + 1)),
        ))
        .style(|s| s.padding(16.0).gap(8.0))
    });
    let input = h.inputs()[0];
    h.focus(input);
    h.pump();

    h.click_text("Send");
    assert_eq!(sent.get(), 1, "the click still happens");
    assert_eq!(h.focused(), Some(input), "the field keeps the focus");

    h.click_text("Plain");
    assert_eq!(plain.get(), 1);
    assert_ne!(h.focused(), Some(input), "a normal button takes it");
}

#[test]
fn removing_the_focused_field_hides_the_keyboard() {
    let shown = signal(true);
    let value = signal(String::new());
    let mut h = Harness::with_size(400, 200, move || {
        column((show(move || shown.get(), move || text_input(value)),))
    });
    let input = h.inputs()[0];
    h.focus(input);
    h.pump();
    assert_eq!(deltaui::ime::last_active(), Some(true));

    shown.set(false);
    h.pump();
    assert_eq!(deltaui::ime::last_active(), Some(false));
}

#[derive(Clone, PartialEq)]
struct App(&'static str);

#[test]
fn grouped_list_groups_then_ranks_while_searching() {
    let query = signal(String::new());
    let handle = GroupedListHandle::new();
    let letters = handle.letters();
    let h2 = handle.clone();
    let mut h = Harness::with_size(400, 600, move || {
        let apps = vec![
            App("Zeta"),
            App("Ärger"),
            App("Camera"),
            App("Calendar"),
            App("Maps"),
        ];
        grouped_list(
            &h2,
            move || Listing::for_query(apps.clone(), &query.get(), |a| a.0.to_string()),
            |letter| text(format!("[{letter}]")),
            |app| text(app.0),
        )
    });
    h.pump();
    assert_eq!(letters.get(), ['A', 'C', 'M', 'Z']);
    assert!(h.find_text("[C]").is_some());
    // Alphabetical inside a group, `Ä` filed under `A`.
    let y = |label: &str| h.rect_of(h.find_text(label).unwrap()).y0;
    assert!(y("[A]") < y("Ärger") && y("Ärger") < y("[C]"));
    assert!(y("Calendar") < y("Camera"));

    // A query: one list, best match first, no headers, no letters for a rail.
    query.set("cam".into());
    h.pump();
    assert!(letters.get().is_empty());
    assert!(h.find_text("[C]").is_none());
    assert!(h.find_text("Camera").is_some());
    assert!(h.find_text("Zeta").is_none());

    // Back to groups, and jumping to one does not panic.
    query.set(String::new());
    h.pump();
    assert_eq!(letters.get().len(), 4);
    handle.jump('M');
    handle.jump('Q');
    h.pump();
}

#[test]
fn selectable_text_takes_the_focus_without_the_keyboard() {
    let value = signal(String::new());
    let mut h = Harness::with_size(400, 200, move || {
        column((
            selectable_text("You can select and copy this text."),
            text_input(value),
        ))
        .style(|s| s.padding(16.0).gap(8.0))
    });
    // A tap on the text (with a finger, as on a phone) focuses it for selecting.
    let at = kurbo::Point::new(40.0, 24.0);
    h.touch_down(0, at);
    h.touch_up(0, at);
    h.animate(400);
    assert!(h.focused().is_some(), "the text takes the focus");
    assert_ne!(
        deltaui::ime::last_active(),
        Some(true),
        "no keyboard for read-only text"
    );

    // A real field still brings the keyboard.
    let input = *h.inputs().last().unwrap();
    h.focus(input);
    h.pump();
    assert_eq!(deltaui::ime::last_active(), Some(true));
}
