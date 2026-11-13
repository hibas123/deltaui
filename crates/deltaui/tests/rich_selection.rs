//! Selecting rendered text (rich text, Markdown): a drag, Ctrl+C, a selection that runs through
//! several blocks, and a long press on a touch screen.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{SelectionGroup, selectable_markdown, selectable_rich_text, span};
use kurbo::Point;
use ui_events::keyboard::Modifiers;

fn read_clipboard(h: &mut Harness) -> Option<String> {
    let result = std::rc::Rc::new(std::cell::RefCell::new(None));
    let r = result.clone();
    spawn_local(async move {
        *r.borrow_mut() = deltaui::clipboard::read_text().await;
    });
    h.pump();
    result.take()
}

fn setup() -> Harness {
    Harness::with_size(400, 300, move || {
        let group = SelectionGroup::new();
        column((
            selectable_markdown(&group, "First paragraph here\n\nSecond paragraph here"),
            selectable_rich_text(&group, [span("Third "), span("block").bold()]),
        ))
        .style(|s| s.padding(16.0).gap(8.0))
    })
}

#[test]
fn a_drag_selects_and_ctrl_c_copies_it() {
    let mut h = setup();
    h.render();
    // Over the first line, from its start to a bit further.
    h.drag(Point::new(17.0, 28.0), Point::new(80.0, 28.0), 6);
    h.press_char("c", Modifiers::CONTROL);
    let copied = read_clipboard(&mut h).expect("something was copied");
    assert!(
        !copied.is_empty() && "First paragraph here".starts_with(copied.trim_end()),
        "{copied:?}"
    );
}

#[test]
fn a_drag_runs_through_several_blocks() {
    let mut h = setup();
    h.render();
    h.drag(Point::new(17.0, 28.0), Point::new(60.0, 250.0), 12);
    h.press_char("c", Modifiers::CONTROL);
    let copied = read_clipboard(&mut h).expect("something was copied");
    assert!(copied.contains("First paragraph here"), "{copied:?}");
    assert!(copied.contains("Second paragraph here"), "{copied:?}");
    assert!(copied.contains('\n'), "blocks are separated: {copied:?}");
}

#[test]
fn ctrl_a_selects_everything_in_the_group() {
    let mut h = setup();
    h.render();
    h.click_at((17.0, 28.0));
    h.press_char("a", Modifiers::CONTROL);
    h.press_char("c", Modifiers::CONTROL);
    let copied = read_clipboard(&mut h).expect("something was copied");
    assert!(copied.contains("First paragraph here"));
    assert!(copied.contains("Second paragraph here"));
    assert!(copied.contains("Third block"));
}

#[test]
fn a_long_press_selects_a_word() {
    let mut h = setup();
    h.render();
    let at = Point::new(30.0, 28.0);
    h.touch_down(0, at);
    h.animate(700);
    h.touch_up(0, at);
    assert!(h.find_text("Copy").is_some(), "the toolbar shows");
}

#[test]
fn a_plain_click_selects_nothing() {
    let mut h = setup();
    h.render();
    h.click_at((30.0, 28.0));
    h.press_char("c", Modifiers::CONTROL);
    let copied = read_clipboard(&mut h);
    assert!(copied.as_ref().is_none_or(|c| c.is_empty()), "{copied:?}");
}

#[test]
fn a_finger_that_drags_over_selectable_text_scrolls_and_selects_nothing() {
    use kurbo::Vec2;
    let mut h = Harness::with_size(300, 300, move || {
        let group = SelectionGroup::new();
        scroll(column((
            selectable_markdown(&group, "Some text to press on"),
            container(text("filler")).style(|s| s.height(1000.0)),
        )))
        .style(|s| s.padding(0.0))
    });
    h.render();
    let y_of = |h: &Harness| {
        let r = h.rect_of(h.find_text("filler").unwrap());
        r.y0
    };
    let before = y_of(&h);
    let from = Point::new(30.0, 12.0);
    h.touch_down(0, from);
    for step in 1..=6 {
        h.touch_move(0, from - Vec2::new(0.0, 15.0 * step as f64));
    }
    h.touch_up(0, from - Vec2::new(0.0, 90.0));
    h.animate(700);
    assert!(
        before - y_of(&h) > 60.0,
        "the content scrolled: {before} -> {}",
        y_of(&h)
    );
    assert!(h.find_text("Copy").is_none(), "nothing got selected");
}
