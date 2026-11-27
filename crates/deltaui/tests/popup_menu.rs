//! A menu opened from code, at a point.

use deltaui::kurbo::Point;
use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{PopupMenu, popup_menu};

#[test]
fn it_opens_at_the_point_runs_the_entry_and_closes() {
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let entries = log.clone();
    let mut popup: Option<PopupMenu> = None;
    let mut h = Harness::with_size(400, 300, || {
        popup = Some(popup_menu(move || {
            let log = entries.clone();
            menu().item("Paste", move || log.borrow_mut().push("paste"))
        }));
        text("view")
    });
    let popup = popup.unwrap();
    assert!(h.find_text("Paste").is_none());
    popup.open_at(Point::new(150.0, 100.0));
    h.pump();
    let entry = h.find_text("Paste").expect("open");
    let rect = h.rect_of(entry);
    assert!(rect.x0 >= 150.0 && rect.x0 < 200.0, "{rect:?}");
    assert!(rect.y0 >= 100.0 && rect.y0 < 140.0, "{rect:?}");
    h.click(entry);
    h.pump();
    assert_eq!(*log.borrow(), ["paste"]);
    assert!(h.find_text("Paste").is_none());
    // And again, elsewhere.
    popup.open_at(Point::new(10.0, 200.0));
    h.pump();
    assert!(h.find_text("Paste").is_some());
}
