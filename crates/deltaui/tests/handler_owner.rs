//! Event handlers run inside the component they were attached in (INC-04): `use_window`,
//! `use_context` and `on_cleanup` work in them as in the component body.

use std::cell::RefCell;
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui_reactive::{on_cleanup, provide_context, use_context};

#[derive(Clone)]
struct Name(&'static str);

#[test]
fn handlers_see_the_window_and_the_context_of_their_component() {
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let shown = signal(true);
    let l = log.clone();
    let mut h = Harness::with_size(300, 200, move || {
        let l = l.clone();
        show(
            move || shown.get(),
            move || {
                provide_context(Name("panel"));
                let (l1, l2) = (l.clone(), l.clone());
                let text = signal(String::new());
                column((
                    button("Size").on_click(move || {
                        let size = use_window().size();
                        let name = use_context::<Name>().map_or("none", |n| n.0);
                        l1.borrow_mut()
                            .push(format!("{}x{} {name}", size.width, size.height));
                        let l = l1.clone();
                        on_cleanup(move || l.borrow_mut().push("cleanup".into()));
                    }),
                    text_input(text).on_submit(move |t| {
                        let width = use_window().size().width;
                        l2.borrow_mut().push(format!("submit {t} {width}"));
                    }),
                ))
            },
        )
    });

    let button = h.find_text("Size").unwrap();
    h.click(button);
    assert_eq!(log.borrow().as_slice(), ["300x200 panel"]);

    // Enter on the focused button activates it through the key path.
    h.focus(button);
    h.press_key(NamedKey::Enter);
    assert_eq!(log.borrow().len(), 2);

    let field = h.inputs()[0];
    h.focus(field);
    h.type_text("hi");
    h.press_key(NamedKey::Enter);
    assert_eq!(log.borrow().last().unwrap(), "submit hi 300");

    // Cleanups registered in a handler belong to the component and run when it goes.
    assert!(!log.borrow().iter().any(|s| s == "cleanup"));
    shown.set(false);
    h.pump();
    assert_eq!(log.borrow().iter().filter(|s| *s == "cleanup").count(), 2);
}
