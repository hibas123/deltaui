//! A finger on text that is longer than its field.
#![cfg(all(feature = "testing", feature = "markdown-editor"))]

use std::cell::Cell;
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;

struct Setup {
    h: Harness,
    value: Signal<String>,
    handle: MarkdownHandle,
    presses: Rc<Cell<usize>>,
}

/// An editor with a picture of 100 px, on which there is a button, and `rest` below it.
fn setup(rest: &str) -> Setup {
    let value = signal(format!("![[a.png]]\n{rest}"));
    let handle = MarkdownHandle::new();
    let presses = Rc::new(Cell::new(0));
    let (inner, seen) = (handle.clone(), presses.clone());
    let h = Harness::with_size(400, 300, move || {
        markdown_editor(value)
            .handle(&inner)
            .blocks(move |_| {
                let seen = seen.clone();
                Some(
                    column((
                        text("picture"),
                        button("Open").on_click(move || seen.set(seen.get() + 1)),
                    ))
                    .style(|s| s.height(100.0)),
                )
            })
            .style(|s| s.fill_width().height(300.0))
    });
    let mut s = Setup {
        h,
        value,
        handle,
        presses,
    };
    s.h.pump_settled();
    s
}

fn lines(n: usize) -> String {
    (0..n).map(|n| format!("line {n}\n")).collect()
}

impl Setup {
    fn top(&self) -> f64 {
        let id = self.h.find_text("picture").unwrap();
        self.h.rect_of(id).y0
    }

    fn has_focus(&self) -> bool {
        self.h.focused().is_some()
    }

    fn caret(&self) -> usize {
        self.handle.selection().start
    }

    /// Slowly, so that nothing glides on.
    fn swipe(&mut self, from: (f64, f64), dy: f64) {
        self.h.touch_down(1, from);
        for n in 1..=10 {
            self.h
                .touch_move(1, (from.0, from.1 + dy * f64::from(n) / 10.0));
        }
        self.h.animate(300);
        self.h.touch_up(1, (from.0, from.1 + dy));
        self.h.pump_settled();
    }
}

#[test]
fn a_finger_scrolls_long_text_and_a_tap_sets_the_caret() {
    let mut s = setup(&lines(60));
    let (start, top) = (s.caret(), s.top());
    s.swipe((200.0, 250.0), -200.0);
    assert!((s.top() - (top - 200.0)).abs() < 1.0, "{} {top}", s.top());
    assert!(!s.has_focus(), "the keyboard stays away");
    assert_eq!(s.caret(), start);
    s.swipe((200.0, 50.0), 200.0);
    assert!((s.top() - top).abs() < 1.0);
    // No further than the start.
    s.swipe((200.0, 50.0), 200.0);
    assert!((s.top() - top).abs() < 1.0);

    s.swipe((200.0, 250.0), -200.0);
    let at = (200.0, 150.0);
    s.h.touch_down(1, at);
    assert!(!s.has_focus());
    s.h.touch_up(1, at);
    s.h.pump_settled();
    assert!(s.has_focus());
    assert!((20..200).contains(&s.caret()), "{}", s.caret());
    // With the focus it scrolls too, and the caret stays.
    let (caret, top) = (s.caret(), s.top());
    s.swipe((200.0, 250.0), -100.0);
    assert!((s.top() - (top - 100.0)).abs() < 1.0);
    assert_eq!(s.caret(), caret);
    s.h.type_text("x");
    assert_eq!(&s.value.get()[caret..=caret], "x");
}

#[test]
fn a_finger_scrolls_from_a_button_in_a_view_without_pressing_it() {
    let mut s = setup(&lines(60));
    let button = s.h.find_text("Open").unwrap();
    let c = s.h.rect_of(button).center();
    let top = s.top();
    s.swipe((c.x, c.y), -40.0);
    assert!((s.top() - (top - 40.0)).abs() < 1.0);
    assert_eq!(s.presses.get(), 0);
    let at = (c.x, c.y - 40.0);
    s.h.touch_down(1, at);
    s.h.touch_up(1, at);
    s.h.pump_settled();
    assert_eq!(s.presses.get(), 1);
}

#[test]
fn a_flick_glides_on_until_a_finger_stops_it() {
    let mut s = setup(&lines(400));
    s.h.touch_down(1, (200.0, 280.0));
    for n in 1..=8 {
        s.h.touch_move(1, (200.0, 280.0 - 25.0 * f64::from(n)));
    }
    s.h.touch_up(1, (200.0, 80.0));
    let let_go = s.top();
    s.h.animate(150);
    let later = s.top();
    assert!(later < let_go - 20.0, "{let_go} {later}");
    s.h.touch_down(1, (200.0, 150.0));
    s.h.touch_up(1, (200.0, 150.0));
    let stopped = s.top();
    s.h.animate(150);
    assert_eq!(s.top(), stopped);
    assert!(!s.has_focus(), "that was no tap in the text");
}

#[test]
fn pressing_and_holding_selects_a_word() {
    let mut s = setup(&lines(60));
    s.swipe((200.0, 250.0), -200.0);

    let x = 25.0;
    s.h.touch_down(1, (x, 150.0));
    s.h.animate(900);
    s.h.touch_up(1, (x, 150.0));
    s.h.pump_settled();
    let range = s.handle.selection();
    assert_eq!(&s.value.get()[range], "line");
    assert!(s.has_focus());
}

#[test]
fn checking_a_task_far_from_the_caret_stays_there() {
    let text: String = (0..60).map(|n| format!("- [ ] task {n}\n")).collect();
    let mut s = setup(&text);
    s.swipe((200.0, 280.0), -250.0);
    let top = s.top();
    for y in [100.0, 104.0, 108.0, 112.0, 116.0] {
        for x in [8.0, 14.0, 20.0, 26.0] {
            if !s.value.get().contains("[x]") {
                s.h.touch_down(1, (x, y));
                s.h.touch_up(1, (x, y));
                s.h.pump_settled();
            }
        }
    }
    assert!(s.value.get().contains("[x]"));
    assert!((s.top() - top).abs() < 1.0, "{} {top}", s.top());
}
