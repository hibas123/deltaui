//! Multiple windows.

use deltaui::prelude::*;
use deltaui::properties::Background;
use deltaui::testing::Harness;

#[test]
fn portal_parent_rejects_bad_identifiers_before_import() {
    let _h = Harness::new(|| {
        let dialog = use_window();
        for parent in [
            "",
            "wayland",
            "wayland:",
            "wayland:bad\0handle",
            &format!("wayland:{}", "a".repeat(4096)),
        ] {
            assert_eq!(
                dialog.set_transient_parent(parent, true),
                Err(ParentWindowError::InvalidHandle)
            );
        }
        assert_eq!(
            dialog.set_transient_parent("x11:deadbeef", false),
            Err(ParentWindowError::Unsupported)
        );
        #[cfg(target_os = "linux")]
        assert_eq!(
            dialog.set_transient_parent("wayland:opaque:identifier", false),
            Err(ParentWindowError::WindowUnavailable)
        );
        text("Dialog")
    });
}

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
    let id = h.find_role(accesskit::Role::Button)[0];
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

#[test]
fn window_handle_reports_size_focus_and_applies_changes() {
    let mut handle = None;
    let mut h = Harness::with_size(500, 400, || {
        let win = use_window();
        handle = Some(win);
        column((
            text(move || format!("{:.0}x{:.0}", win.width(), win.height())),
            text(move || {
                if win.is_focused() {
                    "focused"
                } else {
                    "unfocused"
                }
            }),
            button("Compact").on_click(move || win.set_size(320.0, 240.0)),
            button("Maximize").on_click(move || win.set_maximized(true)),
        ))
    });
    let win = handle.unwrap();
    assert!(h.find_text("500x400").is_some());
    assert_eq!(win.scale_factor(), 1.0);

    // Resized by the user / window manager.
    h.resize(640, 480);
    assert!(h.find_text("640x480").is_some());

    // Resized by the app.
    h.click_text("Compact");
    assert_eq!(win.size(), deltaui::kurbo::Size::new(320.0, 240.0));
    assert!(h.find_text("320x240").is_some());

    // Focus.
    h.set_window_focus(false);
    assert!(h.find_text("unfocused").is_some());
    h.set_window_focus(true);
    assert!(h.find_text("focused").is_some());

    // Maximize and position (reported back by the backend).
    assert!(!win.is_maximized());
    h.click_text("Maximize");
    assert!(win.is_maximized());
    assert_eq!(win.position(), None);
    win.set_position(10.0, 20.0);
    h.pump();
    assert_eq!(win.position(), Some(deltaui::kurbo::Point::new(10.0, 20.0)));
}

#[test]
fn each_window_has_its_own_handle() {
    let mut h = Harness::new(|| {
        let open = signal(true);
        column((
            text(move || format!("main {:.0}", use_window().width())),
            window(open, WindowOptions::new("Tool").size(300.0, 200.0), || {
                let win = use_window();
                column((
                    text(move || format!("tool {:.0}x{:.0}", win.width(), win.height())),
                    button("Grow").on_click(move || win.set_size(360.0, 260.0)),
                ))
            }),
        ))
    });
    assert!(h.find_text("main 480").is_some());
    h.switch_to_window("Tool");
    assert!(h.find_text("tool 300x200").is_some());
    h.click_text("Grow");
    assert!(h.find_text("tool 360x260").is_some());
    h.switch_to_window("main");
    assert!(h.find_text("main 480").is_some());
}

/// MIS-06: fullscreen, modal windows and window icons.
#[test]
fn fullscreen_modal_and_icons() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let win = use_window();
        let dialog = signal(false);
        let tool = signal(false);
        s = Some((win, dialog));
        column((
            text(move || {
                if win.is_fullscreen() {
                    "full"
                } else {
                    "windowed"
                }
            }),
            window(dialog, WindowOptions::new("Confirm").modal(true), || {
                text("Sure?")
            }),
            window(
                tool,
                WindowOptions::new("Tool")
                    .decorations(false)
                    .level(WindowLevel::AlwaysOnTop),
                || window_drag_area(text("Tool bar")),
            ),
            button("Tool").on_click(move || tool.set(true)),
        ))
    });
    let (win, dialog) = s.unwrap();
    assert!(h.find_text("windowed").is_some());
    win.set_fullscreen(true);
    h.pump();
    assert!(win.is_fullscreen() && h.find_text("full").is_some());
    win.set_fullscreen(false);
    h.pump();
    assert!(!win.is_fullscreen());

    dialog.set(true);
    h.pump();
    assert_eq!(h.modal_parent("Confirm").as_deref(), Some("main"));
    h.click_text("Tool");
    assert_eq!(h.modal_parent("Tool"), None, "not modal");
    // The drag area is built in a window (it needs the window's handle).
    h.switch_to_window("Tool");
    assert!(h.find_text("Tool bar").is_some());

    // Icons: RGBA of the right length, or a PNG.
    assert!(WindowIcon::from_rgba(vec![0; 16], 2, 2).is_ok());
    assert!(WindowIcon::from_rgba(vec![0; 15], 2, 2).is_err());
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 4]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let icon = WindowIcon::from_png(&png).unwrap();
    assert_eq!(
        icon,
        WindowIcon::from_rgba([1, 2, 3, 4].repeat(6), 3, 2).unwrap()
    );
    assert!(WindowIcon::from_png(b"not a png").is_err());
}

#[test]
fn a_modal_window_dims_the_window_it_belongs_to() {
    let mut s = None;
    let mut h = Harness::with_size(300, 200, || {
        let open = signal(false);
        s = Some(open);
        column((
            text("main"),
            window(open, WindowOptions::new("Confirm").modal(true), || {
                text("Sure?")
            }),
        ))
        .style(|s| s.fill_width().fill_height().background(Color::WHITE))
    });
    let open = s.unwrap();
    let corner = |h: &mut Harness| h.render().get_pixel(250, 150).0[0];
    assert_eq!(corner(&mut h), 255);

    open.set(true);
    h.animate(400);
    assert_eq!(h.modal_parent("Confirm").as_deref(), Some("main"));
    h.switch_to_window("main");
    let dimmed = corner(&mut h);
    assert!(dimmed < 200, "the main window is dimmed: {dimmed}");

    open.set(false);
    h.animate(400);
    assert_eq!(
        corner(&mut h),
        255,
        "and clear again once the modal window is closed"
    );
}

#[test]
fn a_window_can_be_kept_open() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let window = use_window();
        let allow = signal(false);
        let asked = signal(0);
        window.on_close_request(move || {
            asked.update(|a| *a += 1);
            allow.get()
        });
        s = Some((allow, asked));
        button("Quit").on_click(move || window.close())
    });
    let (allow, asked) = s.unwrap();

    // Neither the close button of the system nor the app's own gets past a no.
    h.close_active_window();
    h.click_text("Quit");
    assert!(!h.has_exited());
    assert_eq!(asked.get_untracked(), 2);

    allow.set(true);
    h.click_text("Quit");
    assert!(h.has_exited());
    assert_eq!(asked.get_untracked(), 3);
}

#[test]
fn a_close_check_ends_with_its_component() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let guarded = signal(true);
        s = Some(guarded);
        column(show(
            move || guarded.get(),
            || {
                use_window().on_close_request(|| false);
                text("guarded")
            },
        ))
    });
    let guarded = s.unwrap();
    h.close_active_window();
    assert!(!h.has_exited());
    guarded.set(false);
    h.pump();
    h.close_active_window();
    assert!(h.has_exited());
}
