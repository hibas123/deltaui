//! Lazy fonts, `on_first_frame` and `spawn_idle`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui::low_level::{TextStyle, shape};
use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{idle, on_first_frame, register_font_lazy, registered_fonts, spawn_idle};

static ROBOTO: &[u8] = include_bytes!("../assets/fonts/Roboto-Regular.ttf");

#[test]
fn a_lazy_font_loads_when_text_first_uses_its_family() {
    let loads = Rc::new(Cell::new(0));
    let l = loads.clone();
    let before = registered_fonts().len();
    register_font_lazy(&["Roboto"], move || {
        l.set(l.get() + 1);
        ROBOTO
    });
    assert_eq!(loads.get(), 0, "registering costs nothing");
    assert_eq!(registered_fonts().len(), before);

    // Text in another family doesn't load it.
    let _ = shape("hello", &TextStyle::default(), 1.0);
    assert_eq!(loads.get(), 0);

    let style = TextStyle {
        family: Some("Roboto"),
        ..TextStyle::default()
    };
    let _ = shape("hello", &style, 1.0);
    assert_eq!(loads.get(), 1);
    assert_eq!(registered_fonts().len(), before + 1);

    // Once.
    let _ = shape("again", &style, 1.0);
    assert_eq!(loads.get(), 1);
}

#[test]
fn first_frame_and_idle_tasks_run_in_order_and_with_their_component() {
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let l = log.clone();
    let mut h = Harness::with_size(200, 100, move || {
        let l = l.clone();
        let (a, b, c) = (l.clone(), l.clone(), l.clone());
        l.borrow_mut().push("build".into());
        on_first_frame(move || a.borrow_mut().push("first frame".into()));
        spawn_idle(async move {
            b.borrow_mut().push("idle 1".into());
            idle().await;
            b.borrow_mut().push("idle 1 again".into());
        });
        spawn_idle(async move { c.borrow_mut().push("idle 2".into()) });
        text("hi")
    });
    h.pump();
    let seen = log.borrow().clone();
    assert_eq!(seen[0], "build");
    assert!(seen.contains(&"first frame".to_string()));
    for step in ["idle 1", "idle 2", "idle 1 again"] {
        assert!(
            seen.contains(&step.to_string()),
            "{step} missing in {seen:?}"
        );
    }
    // One task goes on at a time: the second started before the first came back.
    let pos = |s: &str| seen.iter().position(|x| x == s).unwrap();
    assert!(pos("idle 1") < pos("idle 2") && pos("idle 2") < pos("idle 1 again"));
}
