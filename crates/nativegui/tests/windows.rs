//! Multiple windows.

use masonry::properties::Background;
use nativegui::prelude::*;
use nativegui::testing::Harness;

#[test]
fn open_share_state_and_close() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let open = signal(false);
        let count = signal(0);
        s = Some((open, count));
        column((
            button("Open settings").on_click(move || open.set(true)),
            text(move || format!("main sees {}", count.get())),
            window(
                open,
                WindowOptions::new(move || format!("Settings ({})", count.get()))
                    .size(300.0, 200.0),
                move || {
                    column((
                        button("Increment").on_click(move || count.update(|c| *c += 1)),
                        button("Done").on_click(close_window),
                    ))
                },
            ),
        ))
    });
    let (open, count) = s.unwrap();
    assert_eq!(h.window_titles(), ["main"]);

    h.click_text("Open settings");
    assert!(open.get_untracked());
    assert_eq!(h.window_titles(), ["main", "Settings (0)"]);
    // Clicking the button again doesn't open a second window.
    h.click_text("Open settings");
    assert_eq!(h.window_titles().len(), 2);

    // State is shared: the second window updates the main window, the title is reactive.
    h.switch_to_window("Settings (0)");
    h.click_text("Increment");
    assert_eq!(count.get_untracked(), 1);
    assert_eq!(h.window_titles(), ["Settings (1)", "main"]);
    h.switch_to_window("main");
    assert!(h.find_text("main sees 1").is_some());

    // close_window() from inside the window.
    h.switch_to_window("Settings (1)");
    h.click_text("Done");
    assert!(!open.get_untracked());
    assert_eq!(h.window_titles(), ["main"]);

    // The OS close button sets the signal to false.
    open.set(true);
    h.pump();
    h.switch_to_window("Settings (1)");
    h.close_active_window();
    assert!(!open.get_untracked());
    assert_eq!(h.window_titles(), ["main"]);
    assert!(!h.has_exited());

    // Closing the main window quits.
    h.close_active_window();
    assert!(h.has_exited());
}

#[test]
fn window_closes_with_its_component_and_owns_its_overlays() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let show_panel = signal(true);
        let dialog = signal(false);
        s = Some((show_panel, dialog));
        show(
            move || show_panel.get(),
            move || {
                let open = signal(true);
                window(open, WindowOptions::new("Tool"), move || {
                    column((
                        button("Ask").on_click(move || dialog.set(true)),
                        modal(dialog, || text("Inside the tool window")),
                    ))
                })
            },
        )
    });
    let (show_panel, dialog) = s.unwrap();
    assert_eq!(h.window_titles(), ["main", "Tool"]);

    // A modal opened from the tool window appears in the tool window.
    h.switch_to_window("Tool");
    h.click_text("Ask");
    assert!(dialog.get_untracked());
    assert!(h.find_text("Inside the tool window").is_some());
    h.switch_to_window("main");
    assert!(h.find_text("Inside the tool window").is_none());

    // Removing the component that declared the window closes it.
    show_panel.set(false);
    h.pump();
    assert_eq!(h.window_titles(), ["main"]);
}

#[test]
fn theme_applies_to_all_windows() {
    let mut h = Harness::new(|| {
        let open = signal(true);
        window(open, WindowOptions::new("Second"), || button("Themed"))
    });
    h.switch_to_window("Second");
    let id = h.find_all::<masonry::widgets::Button>()[0];
    assert_eq!(
        h.property::<Background>(id),
        Background::Color(Theme::dark().control)
    );
    set_theme(Theme::light());
    h.pump();
    assert_eq!(
        h.property::<Background>(id),
        Background::Color(Theme::light().control)
    );
    set_theme(Theme::dark());
    h.pump();
}
