//! Action helpers: `button.action`, `Action::on_result`, `confirm(..).then` (CON-04).

use std::cell::RefCell;
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::reactive::{UiSender, action, ui_channel};
use deltaui::testing::Harness;

#[test]
fn a_button_runs_an_action_once_at_a_time() {
    let senders: Rc<RefCell<Vec<UiSender<()>>>> = Rc::default();
    let results = Rc::new(RefCell::new(Vec::new()));
    let (s, r) = (senders.clone(), results.clone());
    let mut h = Harness::with_size(300, 100, move || {
        let s = s.clone();
        let r = r.clone();
        let run = action(move |n: u32| {
            let (tx, mut rx) = ui_channel::<()>();
            s.borrow_mut().push(tx);
            async move {
                rx.recv().await;
                n * 2
            }
        })
        .on_result(move |v| r.borrow_mut().push(*v));
        button("Go").action(run, 21)
    });
    h.pump_settled();
    let go = h.find_text("Go").unwrap();
    h.click(go);
    h.pump_settled();
    assert_eq!(senders.borrow().len(), 1);
    // While it runs, a second click does nothing.
    h.click(go);
    h.pump_settled();
    assert_eq!(senders.borrow().len(), 1);
    senders.borrow()[0].send(()).ok();
    h.pump_settled();
    assert_eq!(*results.borrow(), vec![42]);
    h.click(go);
    h.pump_settled();
    assert_eq!(senders.borrow().len(), 2);
}

#[test]
fn confirm_then_runs_only_when_confirmed() {
    let done = signal(0);
    let mut h = Harness::with_size(500, 400, move || {
        button("Delete")
            .on_click(move || deltaui::confirm("Delete it?").then(move || done.update(|d| *d += 1)))
    });
    h.pump_settled();
    h.click(h.find_text("Delete").unwrap());
    h.pump_settled();
    h.click(h.find_text("Cancel").unwrap());
    h.pump_settled();
    assert_eq!(done.get_untracked(), 0);
    h.click(h.find_text("Delete").unwrap());
    h.pump_settled();
    h.click(h.find_text("OK").unwrap());
    h.pump_settled();
    assert_eq!(done.get_untracked(), 1);
}
