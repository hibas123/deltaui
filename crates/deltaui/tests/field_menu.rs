//! Desktop text-field conventions (MIS-05): the context menu, page and paragraph keys, the
//! primary selection.
#![cfg(feature = "testing")]

use deltaui::NodeId;
use deltaui::accesskit::Role;
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn action() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    }
}

/// The menu entry showing `label`.
fn item(h: &Harness, label: &str) -> NodeId {
    h.find_role(Role::MenuItem)
        .into_iter()
        .find(|i| h.texts(*i).iter().any(|t| t == label))
        .unwrap_or_else(|| panic!("no menu entry {label:?}"))
}

fn field(initial: &str, area: bool) -> (Harness, Signal<String>, NodeId) {
    field_sized(initial, area, 200)
}

fn field_sized(initial: &str, area: bool, height: u32) -> (Harness, Signal<String>, NodeId) {
    let value = signal(initial.to_string());
    let h = Harness::with_size(400, height, move || {
        if area {
            text_area(value).build()
        } else {
            text_input(value).build()
        }
    });
    let id = h.inputs()[0];
    (h, value, id)
}

#[test]
fn right_click_opens_the_menu_and_its_entries_act_on_the_field() {
    let (mut h, value, id) = field("hello world", false);
    h.right_click(id);
    assert!(h.focused().is_some(), "the field took the focus");
    // Nothing selected and nothing typed: only paste and select all apply.
    for label in ["Undo", "Redo", "Cut", "Copy"] {
        assert!(h.is_disabled(item(&h, label)), "{label} is disabled");
    }
    assert!(!h.is_disabled(item(&h, "Paste")));
    h.click(item(&h, "Select all"));
    assert!(h.find_role(Role::MenuItem).is_empty(), "the menu closed");

    // A right-click inside the selection keeps it: cut takes all of it.
    h.right_click(id);
    assert!(!h.is_disabled(item(&h, "Cut")));
    h.click(item(&h, "Cut"));
    assert_eq!(value.get(), "");

    // Paste brings it back, undo takes it out again.
    h.right_click(id);
    h.click(item(&h, "Paste"));
    h.pump();
    assert_eq!(value.get(), "hello world");
    h.right_click(id);
    h.click(item(&h, "Undo"));
    assert_eq!(value.get(), "");
    h.right_click(id);
    h.click(item(&h, "Redo"));
    assert_eq!(value.get(), "hello world");
}

#[test]
fn a_right_click_outside_the_selection_moves_the_caret() {
    let (mut h, value, id) = field("hello world", false);
    h.focus(id);
    h.press_char("a", action());
    // Far right of the field, past the text: the caret goes to the end.
    let r = h.rect_of(id);
    h.right_click_at((r.x1 - 4.0, r.center().y));
    h.press_key(NamedKey::Escape);
    h.type_text("!");
    assert_eq!(
        value.get(),
        "!",
        "the selection was kept (it ends where the click was)"
    );
    let (mut h, value, id) = field("hello world", false);
    h.focus(id);
    h.press_key_with(NamedKey::ArrowRight, Modifiers::SHIFT);
    let r = h.rect_of(id);
    h.right_click_at((r.x1 - 4.0, r.center().y));
    h.press_key(NamedKey::Escape);
    h.type_text("!");
    assert_eq!(value.get(), "hello world!");
}

#[test]
fn the_menu_key_opens_the_menu_on_its_first_enabled_entry() {
    let (mut h, _, id) = field("text", false);
    h.focus(id);
    h.press_key(NamedKey::ContextMenu);
    // Undo, redo, cut and copy don't apply: the first entry that does has the focus.
    assert_eq!(h.focused(), Some(item(&h, "Paste")));
}

#[test]
fn a_read_only_field_offers_copy_and_select_all() {
    let value = signal(String::from("fixed"));
    let mut h = Harness::with_size(400, 200, move || text_input(value).read_only());
    let id = h.inputs()[0];
    h.right_click(id);
    let labels: Vec<String> = h
        .find_role(Role::MenuItem)
        .into_iter()
        .flat_map(|i| h.texts(i))
        .filter(|t| ["Undo", "Redo", "Cut", "Copy", "Paste", "Select all"].contains(&t.as_str()))
        .collect();
    assert_eq!(labels, ["Copy", "Select all"]);
}

#[test]
fn page_down_moves_by_the_visible_height_and_ctrl_down_by_paragraph() {
    let text: Vec<String> = (0..100).map(|i| format!("line {i}")).collect();
    let (mut h, value, id) = field(&text.join("\n"), true);
    h.focus(id);
    h.press_key_with(NamedKey::Home, action());
    h.press_key(NamedKey::PageDown);
    h.type_text("X");
    let line = value.get().lines().position(|l| l.contains('X')).unwrap();
    assert!(
        (3..15).contains(&line),
        "a page down is a few lines: {line}"
    );
    h.press_key(NamedKey::PageUp);
    h.type_text("Y");
    assert!(value.get().starts_with("Y") || value.get().lines().next().unwrap().contains('Y'));

    let paragraph = if cfg!(target_os = "macos") {
        Modifiers::ALT
    } else {
        Modifiers::CONTROL
    };
    let (mut h, value, id) = field("one two\nthree\nfour", true);
    h.focus(id);
    h.press_key_with(NamedKey::Home, action());
    h.press_key_with(NamedKey::ArrowDown, paragraph);
    h.press_key_with(NamedKey::ArrowDown, paragraph);
    h.type_text("X");
    assert_eq!(value.get(), "one two\nthree\nXfour");
    h.press_key_with(NamedKey::ArrowLeft, Modifiers::empty());
    h.press_key_with(NamedKey::ArrowUp, paragraph);
    h.type_text("Y");
    assert_eq!(value.get(), "one two\nYthree\nXfour");
}

#[cfg(target_os = "linux")]
#[test]
fn selected_text_is_pasted_with_the_middle_button() {
    let source = signal(String::from("primary"));
    let target = signal(String::from("x"));
    let mut h = Harness::with_size(400, 200, move || {
        column((text_input(source), text_input(target)))
    });
    let (a, b) = (h.inputs()[0], h.inputs()[1]);
    h.focus(a);
    h.press_char("a", action());
    h.animate(200);
    let r = h.rect_of(b);
    h.middle_click_at((r.x1 - 4.0, r.center().y));
    h.pump();
    assert_eq!(target.get(), "xprimary");
}

#[test]
#[ignore = "writes a screenshot: FIELD_MENU_SHOT=path cargo test -- --ignored"]
fn screenshot() {
    let Ok(path) = std::env::var("FIELD_MENU_SHOT") else {
        return;
    };
    let (mut h, _, id) = field_sized("hello world", false, 320);
    h.focus(id);
    h.press_key_with(NamedKey::ArrowLeft, action() | Modifiers::SHIFT);
    let r = h.rect_of(id);
    h.right_click_at((r.x0 + 120.0, r.center().y));
    h.render().save(path).unwrap();
}
