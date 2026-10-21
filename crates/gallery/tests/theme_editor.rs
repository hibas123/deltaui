//! The "Theme editor" page: editing a token changes the theme, copying puts Rust code on the
//! clipboard.

use std::future::Future;
use std::task::{Context, Poll, Waker};

use deltaui::masonry::widgets::TextArea;
use deltaui::testing::Harness;

fn read_clipboard() -> Option<String> {
    let mut future = Box::pin(deltaui::clipboard::read_text());
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(text) => text,
        Poll::Pending => panic!("the clipboard read is pending"),
    }
}

#[test]
fn edit_a_color_and_copy_the_theme() {
    deltaui::set_theme(deltaui::Theme::dark());
    let mut h = Harness::with_size(980, 1300, gallery::app);
    h.click_text("Theme editor");
    if let Ok(dir) = std::env::var("SNAPSHOT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        h.render().save(format!("{dir}/theme_editor.png")).unwrap();
    }

    // Select the border token and type a new color into the hex field of the picker.
    h.click_text("border");
    // The hex field is the text input showing the token's color.
    let hex = h
        .find_all::<TextArea<true>>()
        .into_iter()
        .find(|id| {
            h.widget(*id).downcast::<TextArea<true>>().is_some_and(|w| {
                // Other pages (hidden) have color pickers too.
                !w.ctx().is_stashed() && w.inner().text().to_string().starts_with('#')
            })
        })
        .expect("hex field");
    h.focus(hex);
    h.press_char("a", deltaui::Modifiers::CONTROL);
    h.type_text("#ff0000");
    // The theme follows after a short pause (see the debounce in the page).
    h.pump_until(std::time::Duration::from_secs(2), |_| {
        let c = deltaui::theme().border.to_rgba8();
        (c.r, c.g, c.b) == (255, 0, 0)
    });
    let accent = deltaui::theme().border.to_rgba8();
    assert_eq!((accent.r, accent.g, accent.b), (255, 0, 0), "{accent:?}");

    // Copy the theme: the clipboard holds Rust code with the new color.
    h.click_text("Copy theme");
    let copied = read_clipboard().expect("something was copied");
    assert!(copied.starts_with("Theme {"), "{copied}");
    assert!(copied.contains("border: hex(0xff0000),"), "{copied}");
    assert!(copied.contains("radius: 6.0,"), "{copied}");
    deltaui::set_theme(deltaui::Theme::dark());
}

#[test]
fn dragging_in_the_picker_restyles_only_once_things_settle() {
    use deltaui::prelude::*;
    use std::cell::Cell;
    use std::rc::Rc;

    deltaui::set_theme(deltaui::Theme::dark());
    let changes = Rc::new(Cell::new(0usize));
    let counter = changes.clone();
    let mut h = Harness::with_size(980, 1300, move || {
        let counter = counter.clone();
        effect(move || {
            let _ = theme();
            counter.set(counter.get() + 1);
        });
        gallery::app()
    });
    h.click_text("Theme editor");
    h.click_text("border");
    let before = changes.get();
    // Drag across the saturation/brightness area in many small steps.
    let area: Vec<_> = h
        .find_all::<deltaui::masonry::widgets::Canvas>()
        .into_iter()
        .filter(|id| !h.widget(*id).ctx().is_stashed())
        .collect();
    let rect = {
        let w = h.widget(area[0]);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    h.drag(
        (rect.x0 + 10.0, rect.y0 + 10.0),
        (rect.x1 - 10.0, rect.y1 - 10.0),
        60,
    );
    h.pump_until(std::time::Duration::from_secs(2), |_| {
        changes.get() > before
    });
    let during = changes.get() - before;
    assert!(
        during <= 3,
        "the theme was applied {during} times during one drag"
    );
    deltaui::set_theme(deltaui::Theme::dark());
}

#[test]
fn switching_to_cybercore_after_zeroing_the_radius_lays_out() {
    deltaui::set_theme(deltaui::Theme::dark());
    let mut h = Harness::with_size(980, 1300, gallery::app);
    h.click_text("Theme editor");
    deltaui::update_theme(|t| t.radius = 0.0);
    settle(&mut h);
    h.click_text("Start from cybercore");
    settle(&mut h);
    for label in [
        "Start from dark",
        "Start from light",
        "Start from cybercore",
        "Copy theme",
        "Button",
    ] {
        if let Some(id) = h.find_text(label) {
            h.hover(id);
            settle(&mut h);
        }
    }
    for page in ["Inputs", "Menus & tabs", "More widgets", "Overlays"] {
        h.click_text(page);
        settle(&mut h);
        h.click_text("Theme editor");
        settle(&mut h);
    }
    deltaui::set_theme(deltaui::Theme::dark());
}

/// Lets the debounced theme changes of the page happen.
fn settle(h: &mut Harness) {
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(80));
        h.pump();
    }
}

#[test]
fn every_page_survives_theme_switches() {
    use deltaui::Theme;
    deltaui::set_theme(Theme::dark());
    let mut h = Harness::with_size(980, 1300, gallery::app);
    let square = Theme {
        radius: 0.0,
        ..Theme::dark()
    };
    for page in [
        "Counter",
        "Inputs",
        "Forms",
        "Layout",
        "To-dos",
        "Big lists",
        "Async",
        "Overlays",
        "Menus & tabs",
        "Table & tree",
        "More widgets",
        "Visuals & media",
        "Canvas",
        "Gestures & drop",
        "Windows",
        "Theme editor",
    ] {
        if h.find_text(page).is_none() {
            continue;
        }
        h.click_text(page);
        settle(&mut h);
        for theme in [
            square.clone(),
            Theme::cybercore(),
            Theme::light(),
            Theme::dark(),
        ] {
            deltaui::set_theme(theme);
            settle(&mut h);
        }
    }
    deltaui::set_theme(Theme::dark());
}

#[test]
fn buttons_in_a_dialog_keep_their_own_label_colors() {
    use deltaui::masonry::properties::ContentColor;
    let mut h = Harness::with_size(980, 700, gallery::app);
    deltaui::set_theme(deltaui::Theme::cybercore());
    settle(&mut h);
    h.click_text("Overlays");
    h.click_text("Open dialog");
    settle(&mut h);
    let t = deltaui::Theme::cybercore();
    let cancel = h.find_text("Cancel").unwrap();
    assert_eq!(
        h.inherited_property::<ContentColor>(cancel),
        ContentColor::new(t.accent)
    );
    deltaui::set_theme(deltaui::Theme::dark());
}

#[test]
fn hovering_an_options_item_keeps_its_text_readable() {
    use deltaui::masonry::properties::ContentColor;
    let mut h = Harness::with_size(980, 700, gallery::app);
    // The app picks its theme while it is built.
    deltaui::set_theme(deltaui::Theme::cybercore());
    settle(&mut h);
    h.click_text("Overlays");
    h.click_text("Options");
    settle(&mut h);
    let t = deltaui::Theme::cybercore();
    let copy = h.find_text("Copy").unwrap();
    h.hover(copy);
    settle(&mut h);
    // The item has its own hover background, so the theme's dark hover text (made for the
    // theme's bright hover fill) must not apply.
    assert_eq!(
        h.inherited_property::<ContentColor>(copy),
        ContentColor::new(t.accent)
    );
    deltaui::set_theme(deltaui::Theme::dark());
}

#[test]
fn the_theme_choice_survives_the_sidebar_being_rebuilt() {
    // A narrow window shows the sidebar in a drawer that is built each time it opens.
    let mut h = Harness::with_size(420, 800, gallery::app);
    deltaui::set_theme(deltaui::Theme::dark());
    settle(&mut h);
    let open_drawer = |h: &mut Harness| {
        let bar = h.find_all::<deltaui::masonry::widgets::Button>();
        // The menu button is the first button in the top bar.
        h.click(bar[0]);
        settle(h);
    };
    open_drawer(&mut h);
    h.click_text("Cybercore");
    // The switch is next to its label: the label alone doesn't toggle it, so use the switch.
    let switches = h.find_all::<deltaui::masonry::widgets::Switch>();
    // Dark, Cybercore and the FPS switch come last, in that order.
    h.click(switches[switches.len() - 2]);
    settle(&mut h);
    assert_eq!(deltaui::theme().accent, deltaui::Theme::cybercore().accent);
    // Close the drawer by picking a page, open it again: the theme must still be Cybercore.
    h.click_text("Inputs");
    settle(&mut h);
    open_drawer(&mut h);
    assert_eq!(deltaui::theme().accent, deltaui::Theme::cybercore().accent);
    deltaui::set_theme(deltaui::Theme::dark());
}
