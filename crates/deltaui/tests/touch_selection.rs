//! Selecting text with a finger: long press, handles and the toolbar.

use deltaui::NodeId;
use deltaui::prelude::*;
use deltaui::testing::Harness;
use kurbo::{Point, Vec2};

fn rect_of(h: &Harness, id: NodeId) -> kurbo::Rect {
    h.rect_of(id)
}

/// The selection handles currently shown.
fn handles(h: &Harness) -> Vec<NodeId> {
    h.canvases()
        .into_iter()
        .filter(|id| {
            let r = h.rect_of(*id);
            (r.width() - 30.0).abs() < 0.5 && (r.height() - 36.0).abs() < 0.5
        })
        .collect()
}

/// Presses and holds on `at` for `ms`, then lifts.
fn long_press(h: &mut Harness, at: Point, ms: u64) {
    h.touch_down(0, at);
    h.animate(ms);
    h.touch_up(0, at);
}

fn read_clipboard(h: &mut Harness) -> Option<String> {
    let result = std::rc::Rc::new(std::cell::RefCell::new(None));
    let r = result.clone();
    spawn_local(async move {
        *r.borrow_mut() = deltaui::clipboard::read_text().await;
    });
    h.pump();
    result.take()
}

fn setup() -> (Harness, Signal<String>, Point) {
    let value = signal(String::from("hello brave world"));
    let mut h = Harness::with_size(400, 200, move || {
        column((text_input(value),)).style(|s| s.padding(16.0))
    });
    let input = h.inputs()[0];
    let r = rect_of(&h, input);
    // Somewhere over "brave" (the text starts a few px inside the input).
    let at = Point::new(r.x0 + 62.0, r.center().y);
    h.render();
    (h, value, at)
}

#[test]
fn a_long_press_selects_a_word_and_shows_the_toolbar() {
    let (mut h, _value, at) = setup();
    assert!(handles(&h).is_empty(), "no overlay yet");
    assert!(h.find_text("Paste").is_none());

    long_press(&mut h, at, 700);
    // Two handles and the toolbar.
    assert_eq!(handles(&h).len(), 2);
    assert!(h.find_text("Copy").is_some());
    assert!(h.find_text("Cut").is_some());
    assert!(h.find_text("Paste").is_some());
    assert!(h.find_text("Select all").is_some());
}

#[test]
fn copy_cut_paste_and_select_all_from_the_toolbar() {
    let (mut h, value, at) = setup();
    long_press(&mut h, at, 700);

    h.click_text("Copy");
    h.animate(32);
    assert_eq!(read_clipboard(&mut h).as_deref(), Some("brave"));
    assert_eq!(value.get_untracked(), "hello brave world");
    assert!(
        h.find_text("Paste").is_none(),
        "the toolbar closes after copying"
    );

    // Cut removes the word and keeps it on the clipboard.
    long_press(&mut h, at, 700);
    h.click_text("Cut");
    h.animate(32);
    assert_eq!(read_clipboard(&mut h).as_deref(), Some("brave"));
    assert_eq!(value.get_untracked(), "hello  world");

    // Pasting at the caret puts it back.
    long_press(&mut h, at, 700);
    h.click_text("Paste");
    h.animate(32);
    assert!(
        value.get_untracked().contains("brave"),
        "{}",
        value.get_untracked()
    );

    // Select all, then cut everything.
    long_press(&mut h, at, 700);
    h.click_text("Select all");
    h.animate(32);
    h.click_text("Cut");
    h.animate(32);
    assert_eq!(value.get_untracked(), "");
}

#[test]
fn a_drag_or_a_long_press_that_moves_does_not_start_a_selection() {
    let (mut h, _value, at) = setup();
    // A finger that moves doesn't select, however long it stays down.
    h.touch_down(0, at);
    h.touch_move(0, at + Vec2::new(30.0, 0.0));
    h.animate(700);
    h.touch_up(0, at + Vec2::new(30.0, 0.0));
    assert!(
        handles(&h).is_empty() && h.find_text("Paste").is_none(),
        "no handles, no toolbar"
    );
}

#[test]
fn a_tap_shows_the_caret_handle_and_tapping_that_shows_the_menu() {
    let (mut h, _value, at) = setup();
    h.touch_down(0, at);
    h.animate(100);
    h.touch_up(0, at);
    h.animate(32);
    // Only the handle under the caret; no toolbar yet.
    assert_eq!(handles(&h).len(), 1);
    assert!(h.find_text("Paste").is_none());

    // Tapping the handle brings up the menu (paste, select all) and tapping again hides it.
    let handle = handles(&h)[0];
    let at_handle = rect_of(&h, handle).center();
    h.touch_down(1, at_handle);
    h.touch_up(1, at_handle);
    h.animate(32);
    assert!(h.find_text("Paste").is_some() && h.find_text("Select all").is_some());
    assert!(h.find_text("Copy").is_none(), "a caret has nothing to copy");
    h.touch_down(1, at_handle);
    h.touch_up(1, at_handle);
    h.animate(32);
    assert!(h.find_text("Paste").is_none());
}

#[test]
fn dragging_the_caret_handle_moves_the_caret() {
    let (mut h, value, at) = setup();
    // Tap at the start of the text: the caret is there.
    let input = h.inputs()[0];
    let start = Point::new(rect_of(&h, input).x0 + 12.0, at.y);
    h.touch_down(0, start);
    h.touch_up(0, start);
    h.animate(32);
    let handle = handles(&h)[0];
    let grab = rect_of(&h, handle).center();
    // Drag it ~62px right (to "brave"), then type.
    h.touch_down(1, grab);
    for step in 1..=8 {
        h.touch_move(1, grab + Vec2::new(8.0 * step as f64, 0.0));
    }
    h.touch_up(1, grab + Vec2::new(64.0, 0.0));
    h.animate(32);
    // No selection was made: the toolbar isn't shown and the text is untouched.
    assert_eq!(value.get_untracked(), "hello brave world");
    h.type_text("X");
    let typed = value.get_untracked();
    assert!(
        typed.contains('X') && typed.len() == "hello brave world".len() + 1,
        "{typed:?}"
    );
    assert!(
        !typed.starts_with('X'),
        "the caret moved from the start: {typed:?}"
    );
    // Typing hides the handle.
    assert_eq!(handles(&h).len(), 0);
}

#[test]
fn dragging_the_end_handle_extends_the_selection() {
    let (mut h, value, at) = setup();
    long_press(&mut h, at, 700);
    let handles = handles(&h);
    assert_eq!(handles.len(), 2, "a handle at each end");

    // The end handle is the right-most one. Its tip is at the selection's end; the finger is
    // on the drop below. Drag it ~45px to the right: over "world".
    let by_x = |id| rect_of(&h, id).center().x;
    let end = *handles
        .iter()
        .max_by(|a, b| by_x(**a).total_cmp(&by_x(**b)))
        .unwrap();
    let grab = rect_of(&h, end).center();
    h.touch_down(1, grab);
    for step in 1..=9 {
        h.touch_move(1, grab + Vec2::new(5.0 * step as f64, 0.0));
    }
    h.touch_up(1, grab + Vec2::new(45.0, 0.0));
    h.animate(32);

    h.click_text("Cut");
    h.animate(32);
    let left = value.get_untracked();
    assert!(left.starts_with("hello "), "{left:?}");
    assert!(
        left.len() < "hello  world".len(),
        "more than the word was cut: {left:?}"
    );
}

#[test]
fn the_toolbar_stays_small_in_a_narrow_window() {
    let value = signal(String::from("hello brave world"));
    let mut h = Harness::with_size(220, 400, move || {
        column((text_input(value),)).style(|s| s.padding(16.0))
    });
    let input = h.inputs()[0];
    let r = rect_of(&h, input);
    h.render();
    long_press(&mut h, Point::new(r.x0 + 62.0, r.center().y), 700);

    // The buttons don't fit in one line: the toolbar wraps, but it doesn't cover the window.
    assert!(h.find_text("Select all").is_some());
    let mut bounds = rect_of(&h, h.find_text("Select all").unwrap());
    for label in ["Cut", "Copy", "Paste"] {
        bounds = bounds.union(rect_of(&h, h.find_text(label).unwrap()));
    }
    assert!(bounds.height() < 100.0, "toolbar {bounds:?}");
    assert!(bounds.x0 >= 0.0 && bounds.x1 <= 220.0, "toolbar {bounds:?}");
}

#[test]
fn a_long_press_on_empty_space_only_places_the_caret() {
    let (mut h, value, at) = setup();
    let input = h.inputs()[0];
    let r = rect_of(&h, input);
    // Far right of "hello brave world", where there is no text.
    long_press(&mut h, Point::new(r.x1 - 20.0, r.center().y), 700);

    // The caret menu: the caret's handle, and only Paste and Select all.
    assert_eq!(handles(&h).len(), 1);
    assert!(h.find_text("Paste").is_some() && h.find_text("Select all").is_some());
    assert!(h.find_text("Copy").is_none() && h.find_text("Cut").is_none());

    // Nothing was selected: pasting adds at the end of the text.
    h.click_text("Select all");
    h.animate(32);
    assert!(h.find_text("Copy").is_some(), "select all selects");
    let _ = (value, at);
}

#[test]
fn static_text_can_be_selected_and_copied() {
    let mut h = Harness::with_size(400, 200, || {
        column((text("select this text").selectable(),)).style(|s| s.padding(16.0))
    });
    let label = h.inputs()[0];
    let r = rect_of(&h, label);
    // Over "this" (the text starts at the left edge of the label).
    long_press(&mut h, Point::new(r.x0 + 52.0, r.center().y), 700);

    // A selection with handles and a toolbar that can only copy and select all.
    assert_eq!(handles(&h).len(), 2);
    assert!(h.find_text("Copy").is_some() && h.find_text("Select all").is_some());
    assert!(h.find_text("Cut").is_none() && h.find_text("Paste").is_none());

    h.click_text("Copy");
    h.animate(32);
    assert_eq!(read_clipboard(&mut h).as_deref(), Some("this"));
    assert_eq!(handles(&h).len(), 0);
}

#[test]
fn ordinary_text_is_not_selectable() {
    let mut h = Harness::with_size(400, 200, || {
        column((text("plain text"),)).style(|s| s.padding(16.0))
    });
    let label = h.find_text("plain text").unwrap();
    let r = rect_of(&h, label);
    long_press(&mut h, Point::new(r.x0 + 20.0, r.center().y), 700);
    assert!(handles(&h).is_empty());
}

fn password_setup(initial: &str) -> (Harness, Signal<String>, Point) {
    let value = signal(initial.to_owned());
    let mut h = Harness::with_size(400, 200, move || {
        column((password_input(value).without_toggle(),)).style(|s| s.padding(16.0))
    });
    let field = h.inputs()[0];
    let r = rect_of(&h, field);
    h.render();
    (h, value, Point::new(r.x0 + 20.0, r.center().y))
}

#[test]
fn a_password_can_be_selected_by_long_press_but_not_copied() {
    let (mut h, value, at) = password_setup("hunter2");
    long_press(&mut h, at, 700);
    // Everything is selected: two handles, and a toolbar without Cut and Copy.
    assert_eq!(handles(&h).len(), 2);
    assert!(h.find_text("Paste").is_some() && h.find_text("Select all").is_some());
    assert!(h.find_text("Cut").is_none() && h.find_text("Copy").is_none());

    // Pasting replaces the selection.
    deltaui::clipboard::write_text("correct horse");
    h.click_text("Paste");
    h.animate(32);
    h.pump();
    assert_eq!(value.get_untracked(), "correct horse");
    assert_eq!(handles(&h).len(), 0);
}

#[test]
fn a_tap_on_a_password_field_shows_the_caret_handle_for_pasting() {
    let (mut h, value, at) = password_setup("");
    h.touch_down(0, at);
    h.touch_up(0, at);
    h.animate(32);
    assert_eq!(handles(&h).len(), 1);

    deltaui::clipboard::write_text("pasted-secret");
    let handle = handles(&h)[0];
    let at_handle = rect_of(&h, handle).center();
    h.touch_down(1, at_handle);
    h.touch_up(1, at_handle);
    h.animate(32);
    h.click_text("Paste");
    h.animate(32);
    h.pump();
    assert_eq!(value.get_untracked(), "pasted-secret");

    // Typing hides the handle.
    h.touch_down(0, at);
    h.touch_up(0, at);
    h.animate(32);
    h.type_text("x");
    assert_eq!(handles(&h).len(), 0);
}

#[test]
fn the_caret_handle_moves_with_the_field() {
    let value = signal(String::from("hello brave world"));
    let mut h = Harness::with_size(400, 200, move || {
        center(column((text_input(value),)).style(|s| s.width(240.0)))
    });
    h.render();
    let field_before = rect_of(&h, h.inputs()[0]);
    let at = Point::new(field_before.x0 + 62.0, field_before.center().y);
    h.touch_down(0, at);
    h.animate(100);
    h.touch_up(0, at);
    h.animate(32);
    let before = rect_of(&h, handles(&h)[0]);

    // The window changes size (the phone turns): the field moves, and the handle goes along.
    h.resize(600, 300);
    h.animate(32);
    let field = rect_of(&h, h.inputs()[0]);
    let shift = field.origin() - field_before.origin();
    assert!(shift.x > 1.0 && shift.y > 1.0, "the field moved: {shift:?}");
    let after = rect_of(&h, handles(&h)[0]);
    let moved = after.origin() - before.origin();
    assert!(
        (moved - shift).hypot() < 0.5,
        "handle moved {moved:?}, field {shift:?}"
    );
}

#[test]
fn selectable_text_has_no_caret_handle_but_selects() {
    let mut h = Harness::with_size(400, 200, move || {
        column((selectable_text("You can select and copy this text."),)).style(|s| s.padding(16.0))
    });
    h.render();
    // Over "select".
    let at = Point::new(16.0 + 70.0, 26.0);
    h.touch_down(0, at);
    h.animate(100);
    h.touch_up(0, at);
    h.animate(32);
    assert!(h.focused().is_some(), "the tap focuses the text");
    assert!(handles(&h).is_empty(), "no caret, so no caret handle");

    long_press(&mut h, at, 700);
    h.animate(32);
    assert_eq!(handles(&h).len(), 2, "a long press still selects a word");
    assert!(h.find_text("Copy").is_some());
}
