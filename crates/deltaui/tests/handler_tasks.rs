//! Work started by a click belongs to the component of the click: it ends with it, and code
//! after an `.await` never meets its signals disposed. Menus and toasts close on the click; what
//! their entries start runs in the component that opened them.

use std::time::Duration;

use deltaui::prelude::*;
use deltaui::testing::Harness;

/// A short wait, like reading the clipboard or asking a server.
async fn later() {
    sleep(Duration::from_millis(20)).await;
}

#[test]
fn a_menu_entry_can_start_work_that_outlives_the_menu() {
    let done = signal(false);
    let mut h = Harness::with_size(400, 300, move || {
        menu_button("File", move || {
            menu().item("Save", move || {
                spawn_local(async move {
                    later().await;
                    done.set(true);
                });
            })
        })
    });
    h.click_text("File");
    h.click_text("Save");
    assert!(
        h.find_role(deltaui::accesskit::Role::MenuItem).is_empty(),
        "the menu closed"
    );
    h.pump_until(Duration::from_secs(2), |_| done.get_untracked());
}

#[test]
fn a_toast_action_can_start_work_that_outlives_the_toast() {
    let done = signal(false);
    let mut h = Harness::with_size(400, 300, move || {
        button("delete").on_click(move || {
            toast(Toast::new("Deleted").action("Undo", move || {
                spawn_local(async move {
                    later().await;
                    done.set(true);
                });
            }))
        })
    });
    h.click_text("delete");
    h.click_text("Undo");
    assert!(h.find_text("Deleted").is_none(), "the toast closed");
    h.pump_until(Duration::from_secs(2), |_| done.get_untracked());
}

#[test]
fn a_click_task_ends_with_its_component() {
    let shown = signal(true);
    let resumed = signal(false);
    let mut h = Harness::with_size(400, 300, move || {
        show(
            move || shown.get(),
            move || {
                // The component's own state, gone with it.
                let mine = signal(0);
                button("go").on_click(move || {
                    spawn_local(async move {
                        later().await;
                        mine.set(1);
                        resumed.set(true);
                    });
                    shown.set(false);
                })
            },
        )
    });
    h.click_text("go");
    h.pump();
    assert!(h.find_text("go").is_none());
    // Long enough for the task: it doesn't resume (it would panic on `mine`).
    std::thread::sleep(Duration::from_millis(40));
    h.animate(100);
    assert!(!resumed.get_untracked());
}
