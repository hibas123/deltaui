//! One callback convention: `FnMut` everywhere, `on_change(value)` on every input, the same
//! options on the three text fields (API-04).

use std::cell::RefCell;
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{Modifiers, NamedKey};

#[test]
fn inputs_report_user_changes_only() {
    let on = signal(false);
    let level = signal(0.0);
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let (l1, l2) = (log.clone(), log.clone());
    let mut h = Harness::with_size(300, 200, move || {
        let (l1, l2) = (l1.clone(), l2.clone());
        // `FnMut`: the closures keep a counter of their own.
        let mut switches = 0;
        column((
            switch(on).on_change(move |v| {
                switches += 1;
                l1.borrow_mut().push(format!("switch {v} {switches}"));
            }),
            slider(level, 0.0..=1.0)
                .style(|s| s.width(200.0))
                .on_change(move |v| l2.borrow_mut().push(format!("slider {v:.1}"))),
        ))
    });
    h.pump_settled();
    assert!(log.borrow().is_empty(), "building reports nothing");

    let switch = h.find_role(deltaui::accesskit::Role::Switch)[0];
    h.click(switch);
    assert_eq!(log.borrow().as_slice(), ["switch true 1"]);
    assert!(on.get_untracked());

    // A change from code is not a user change.
    on.set(false);
    level.set(0.5);
    h.pump_settled();
    assert_eq!(log.borrow().len(), 1);

    let slider = h.find_role(deltaui::accesskit::Role::Slider)[0];
    let r = h.rect_of(slider);
    h.click_at((r.x1 - 2.0, r.center().y));
    assert_eq!(log.borrow().last().unwrap(), "slider 1.0");
    assert_eq!(level.get_untracked(), 1.0);
}

#[test]
fn text_fields_share_their_options() {
    let notes = signal(String::new());
    let password = signal(String::new());
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let (l1, l2, l3) = (log.clone(), log.clone(), log.clone());
    let mut h = Harness::with_size(300, 300, move || {
        let (l1, l2, l3) = (l1.clone(), l2.clone(), l3.clone());
        column((
            text_area(notes)
                .on_change(move |t| l1.borrow_mut().push(format!("change {t:?}")))
                .on_submit(move |t| l2.borrow_mut().push(format!("submit {t:?}"))),
            password_input(password)
                .autofocus()
                .on_change(move |t| l3.borrow_mut().push(format!("password {t}"))),
        ))
    });
    h.pump_settled();
    let fields = h.inputs();
    // `autofocus` on the password field.
    assert_eq!(h.focused(), Some(fields[1]));
    h.type_text("pw");
    assert_eq!(log.borrow().last().unwrap(), "password pw");

    h.focus(fields[0]);
    h.type_text("a");
    h.press_key(NamedKey::Enter);
    h.type_text("b");
    assert_eq!(notes.get_untracked(), "a\nb");
    h.press_key_with(NamedKey::Enter, Modifiers::CONTROL);
    assert_eq!(log.borrow().last().unwrap(), "submit \"a\\nb\"");
    assert!(log.borrow().contains(&"change \"a\\n\"".to_string()));
}
