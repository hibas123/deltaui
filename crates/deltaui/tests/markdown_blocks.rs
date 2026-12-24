//! Views in place of pictures and code blocks in the Markdown editor.
#![cfg(all(feature = "testing", feature = "markdown-editor"))]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;

struct Setup {
    h: Harness,
    value: Signal<String>,
    handle: MarkdownHandle,
    /// How often a view was built.
    built: Rc<Cell<usize>>,
    /// The height of the pictures.
    height: Signal<f64>,
    clicks: Rc<RefCell<Vec<String>>>,
}

fn setup(initial: &str, live: bool) -> Setup {
    let value = signal(initial.to_string());
    let height = signal(100.0);
    let handle = MarkdownHandle::new();
    let built = Rc::new(Cell::new(0));
    let clicks: Rc<RefCell<Vec<String>>> = Rc::default();
    let (inner, n, seen) = (handle.clone(), built.clone(), clicks.clone());
    let h = Harness::with_size(400, 300, move || {
        markdown_editor(value)
            .handle(&inner)
            .live_preview(live)
            .blocks(move |block| {
                let view = match block {
                    MarkdownBlock::Image {
                        target: LinkTarget::Wiki { target, .. },
                        ..
                    } => text(format!("picture {target}"))
                        .style(move |s| s.height(height.get()))
                        .into_any(),
                    MarkdownBlock::Code { language, code } if language == "count" => {
                        let seen = seen.clone();
                        column((
                            text(move || format!("{} lines", code.get().lines().count())),
                            button("Copy")
                                .on_click(move || seen.borrow_mut().push(code.get_untracked())),
                        ))
                        .into_any()
                    }
                    _ => return None,
                };
                n.set(n.get() + 1);
                Some(view)
            })
            .style(|s| {
                s.fill_width()
                    .height(300.0)
                    .padding(0.0)
                    .border(0.0, Color::TRANSPARENT)
            })
    });
    let mut s = Setup {
        h,
        value,
        handle,
        built,
        height,
        clicks,
    };
    s.h.pump_settled();
    s
}

impl Setup {
    fn rect(&self, label: &str) -> kurbo::Rect {
        let id = self
            .h
            .find_text(label)
            .unwrap_or_else(|| panic!("{label:?} not shown: {:?}", self.h.all_texts()));
        self.h.rect_of(id)
    }

    fn shot(&mut self, name: &str) {
        if let Ok(dir) = std::env::var("SNAPSHOT_DIR") {
            let image = self.h.render();
            image.save(format!("{dir}/blocks_{name}.png")).unwrap();
        }
    }

    fn line(&self) -> usize {
        let at = self.handle.selection().start;
        self.value.get_untracked()[..at].matches('\n').count()
    }
}

const TEXT: &str =
    "above\n![[a.png]]\nbetween\n```count\none\ntwo\n```\n```rust\nlet x = 1;\n```\nbelow";

#[test]
fn views_take_the_place_of_their_text() {
    let mut s = setup(TEXT, true);
    s.shot("closed");
    assert_eq!(s.built.get(), 2);
    let (picture, code) = (s.rect("picture a.png"), s.rect("2 lines"));
    // One line above it, one between.
    assert!((15.0..25.0).contains(&picture.y0), "{picture:?}");
    assert!((15.0..25.0).contains(&(code.y0 - picture.y1)), "{code:?}");
    // With the caret in it, the text shows above the view.
    s.handle.focus();
    s.handle.select(8..8);
    s.h.pump_settled();
    s.shot("open");
    let open = s.rect("picture a.png");
    assert!((15.0..25.0).contains(&(open.y0 - picture.y0)), "{open:?}");
    s.handle.select(0..0);
    s.h.pump_settled();
    assert_eq!(s.rect("picture a.png"), picture);
    assert_eq!(s.built.get(), 2, "the views stay");
}

#[test]
fn a_view_stays_while_its_code_is_edited() {
    let mut s = setup(TEXT, true);
    s.handle.focus();
    let at = TEXT.find("two").unwrap();
    s.handle.select(at..at);
    s.h.type_text("a");
    s.h.press_key(NamedKey::Enter);
    s.h.pump_settled();
    s.rect("3 lines");
    s.handle.select(0..0);
    s.h.press_key(NamedKey::Enter);
    s.h.pump_settled();
    s.rect("3 lines");
    assert_eq!(s.built.get(), 2);
    // Without its end it is a block no more.
    let text = s.value.get().replace("two\n```", "two");
    s.value.set(text);
    s.h.pump_settled();
    assert!(s.h.find_text("3 lines").is_none());
    s.rect("picture a.png");
    s.value.set(String::new());
    s.h.pump_settled();
    assert!(s.h.find_text("picture a.png").is_none());
}

#[test]
fn a_click_opens_the_text_but_a_button_keeps_it() {
    let mut s = setup(TEXT, true);
    let r = s.rect("picture a.png");
    s.h.click_at((r.x0 + 5.0, r.y0 + 50.0));
    s.h.pump_settled();
    assert_eq!(s.line(), 1);
    s.h.click_text("Copy");
    s.h.pump_settled();
    assert_eq!(*s.clicks.borrow(), ["one\ntwo"]);
    assert_eq!(s.line(), 1);
    // The keys are the button's now.
    s.h.press_char(" ", Modifiers::empty());
    s.h.type_text("x");
    s.h.press_key(NamedKey::Enter);
    assert_eq!(s.value.get(), TEXT);
    let r = s.rect("2 lines");
    s.h.click_at((r.x0 + 2.0, r.y0 + 2.0));
    s.h.pump_settled();
    assert_eq!(s.line(), 4);
}

#[test]
fn the_caret_goes_through_every_line() {
    let mut s = setup(TEXT, true);
    s.handle.focus();
    s.handle.select(0..0);
    let last = TEXT.matches('\n').count();
    for n in 0..last {
        assert_eq!(s.line(), n);
        s.h.press_key(NamedKey::ArrowDown);
        s.h.pump_settled();
    }
    for n in (0..last).rev() {
        s.h.press_key(NamedKey::ArrowUp);
        s.h.pump_settled();
        assert_eq!(s.line(), n);
    }
    // Backspace below a picture joins the lines, and the text is all there.
    let at = TEXT.find("between").unwrap();
    s.handle.select(at..at);
    s.h.press_key(NamedKey::Backspace);
    s.h.pump_settled();
    assert!(s.value.get().starts_with("above\n![[a.png]]between\n"));
    assert!(s.h.find_text("picture a.png").is_none());
    let all = if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };
    s.h.press_char("z", all);
    s.h.press_char("a", all);
    s.h.pump_settled();
    s.shot("selected");
    s.h.press_key(NamedKey::Delete);
    assert_eq!(s.value.get(), "");
}

#[test]
fn views_scroll_with_the_text() {
    let lines: String = (0..30).map(|n| format!("line {n}\n")).collect();
    let mut s = setup(&format!("![[a.png]]\n{lines}![[b.png]]"), true);
    let (a, b) = (s.rect("picture a.png"), s.rect("picture b.png"));
    assert!(b.y0 > 600.0, "{a:?} {b:?}");
    s.h.mouse_move((50.0, 150.0));
    s.h.scroll_wheel(0.0, 200.0);
    s.h.pump_settled();
    assert_eq!(s.rect("picture a.png").y0, a.y0 - 200.0);
    assert_eq!(s.rect("picture b.png").y0, b.y0 - 200.0);
    // Taller above: what is on the screen stays there.
    s.height.set(150.0);
    s.h.pump_settled();
    assert_eq!(s.rect("picture b.png").y0, b.y0 - 200.0);
    s.h.scroll_wheel(0.0, 9999.0);
    s.h.pump_settled();
    let end = s.rect("picture b.png");
    assert!((end.y1 - 300.0).abs() < 2.0, "{end:?}");
    s.shot("scrolled");
}

#[test]
fn without_live_preview_there_is_only_text() {
    let s = setup(TEXT, false);
    assert_eq!(s.built.get(), 0);
}
