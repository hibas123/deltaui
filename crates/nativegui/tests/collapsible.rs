//! Collapsible sections: the whole header toggles, the body doesn't.

use nativegui::prelude::*;
use nativegui::testing::Harness;

#[test]
fn header_label_toggles_and_state_is_bound() {
    let mut open_signal = None;
    let mut h = Harness::new(|| {
        let open = signal(false);
        open_signal = Some(open);
        column((
            collapsible("Details", true, text("Hidden details")).open(open),
            text(move || format!("open = {}", open.get())),
        ))
        .style(|s| s.padding(16.0))
    });
    let open = open_signal.unwrap();
    let details = h.find_text("Hidden details").unwrap();
    assert!(h.widget(details).ctx().is_stashed());

    // Clicking the title text (not just the chevron) opens it.
    let title = h.find_text("Details").unwrap();
    h.hover(title);
    h.mouse_down();
    h.mouse_up();
    assert!(open.get_untracked());
    assert!(!h.widget(details).ctx().is_stashed());
    assert!(h.find_text("open = true").is_some());

    // Clicking inside the body does not toggle.
    h.hover(details);
    h.mouse_down();
    h.mouse_up();
    assert!(open.get_untracked());

    // Keyboard: the header is focusable, Space toggles.
    h.hover(title);
    h.mouse_down();
    h.mouse_up();
    assert!(!open.get_untracked());
    h.press_char(" ", Modifiers::empty());
    assert!(open.get_untracked());

    // Signal → widget.
    open.set(false);
    h.pump();
    assert!(h.widget(details).ctx().is_stashed());

    // Screen readers activate it with a click action.
    let section = h.find_all::<nativegui::CollapsibleWidget>()[0];
    h.accessibility_click(section);
    assert!(open.get_untracked());
}
