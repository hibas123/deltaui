//! The "Theme editor" page: editing a token changes the theme, copying puts Rust code on the
//! clipboard.

use std::future::Future;
use std::task::{Context, Poll, Waker};

use nativegui::masonry::widgets::TextArea;
use nativegui::testing::Harness;

fn read_clipboard() -> Option<String> {
    let mut future = Box::pin(nativegui::clipboard::read_text());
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
    nativegui::set_theme(nativegui::Theme::dark());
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
    h.press_char("a", nativegui::Modifiers::CONTROL);
    h.type_text("#ff0000");
    // The theme follows after a short pause (see the debounce in the page).
    h.pump_until(std::time::Duration::from_secs(2), |_| {
        let c = nativegui::theme().border.to_rgba8();
        (c.r, c.g, c.b) == (255, 0, 0)
    });
    let accent = nativegui::theme().border.to_rgba8();
    assert_eq!((accent.r, accent.g, accent.b), (255, 0, 0), "{accent:?}");

    // Copy the theme: the clipboard holds Rust code with the new color.
    h.click_text("Copy theme");
    let copied = read_clipboard().expect("something was copied");
    assert!(copied.starts_with("Theme {"), "{copied}");
    assert!(copied.contains("border: hex(0xff0000),"), "{copied}");
    assert!(copied.contains("radius: 6.0,"), "{copied}");
    nativegui::set_theme(nativegui::Theme::dark());
}

#[test]
fn dragging_in_the_picker_restyles_only_once_things_settle() {
    use nativegui::prelude::*;
    use std::cell::Cell;
    use std::rc::Rc;

    nativegui::set_theme(nativegui::Theme::dark());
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
        .find_all::<nativegui::masonry::widgets::Canvas>()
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
    nativegui::set_theme(nativegui::Theme::dark());
}
