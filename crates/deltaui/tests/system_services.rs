//! MIS-07: clipboard images, notifications and the system settings an app can follow.

use deltaui::clipboard::{self, ClipboardImage};
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn checker() -> ClipboardImage {
    let mut rgba = Vec::new();
    for y in 0..4u8 {
        for x in 0..3u8 {
            rgba.extend([
                x * 80,
                y * 60,
                200,
                if (x + y) % 2 == 0 { 255 } else { 128 },
            ]);
        }
    }
    ClipboardImage::new(3, 4, rgba).unwrap()
}

#[test]
fn an_image_survives_png() {
    let image = checker();
    let png = image.to_png();
    assert_eq!(&png[1..4], b"PNG");
    assert_eq!(ClipboardImage::from_png(&png), Some(image));
    assert!(
        ClipboardImage::new(2, 2, vec![0; 15]).is_none(),
        "wrong length"
    );
    assert!(ClipboardImage::from_png(b"not a png").is_none());
}

#[test]
fn images_go_on_the_clipboard_and_come_back() {
    // The harness has no system clipboard: the image stays in the app, as text does.
    let read = signal(None::<ClipboardImage>);
    let mut h = Harness::new(move || {
        button("Copy").on_click(move || {
            clipboard::write_image(checker());
            spawn_local(async move { read.set(clipboard::read_image().await) });
        })
    });
    h.click_text("Copy");
    h.pump_until(Duration::from_secs(2), |_| read.get_untracked().is_some());
    assert_eq!(read.get_untracked(), Some(checker()));
}

#[test]
fn notifications_stay_inside_the_harness() {
    let h = Harness::new(|| text(""));
    assert!(deltaui::notifications_allowed());
    deltaui::notify(deltaui::Notification::new("Download").body("1 of 2").id(7)).unwrap();
    deltaui::notify(deltaui::Notification::new("Download").body("2 of 2").id(7)).unwrap();
    deltaui::notify(deltaui::Notification::new("Other")).unwrap();
    assert_eq!(
        h.notifications(),
        [
            (7, "Download".to_string(), "2 of 2".to_string()),
            (0, "Other".to_string(), String::new())
        ],
        "the same id replaces"
    );
    deltaui::cancel_notification(7);
    assert_eq!(h.notifications().len(), 1);
}

#[test]
fn the_accent_follows_the_desktop() {
    let theme_accent = signal(Color::BLACK);
    let _h = Harness::new(move || {
        deltaui::follow_system_accent();
        effect(move || theme_accent.set(theme().accent));
        text("")
    });
    // Nothing reported: the theme keeps its own accent.
    assert_eq!(theme_accent.get_untracked(), Theme::dark().accent);
    let green = deltaui::hex(0x3a944a);
    deltaui::accent_color().set(Some(green));
    assert_eq!(theme_accent.get_untracked(), green);
    let t = theme_untracked_for_test();
    assert_ne!(t.accent_hover, green);
    assert_eq!(
        t.on_accent,
        Color::WHITE,
        "white reads well enough on green"
    );
    deltaui::accent_color().set(Some(deltaui::hex(0xf6d32d)));
    assert_eq!(
        theme_untracked_for_test().on_accent,
        Color::BLACK,
        "but not on yellow"
    );
    deltaui::accent_color().set(None);
    set_theme(Theme::dark());
}

fn theme_untracked_for_test() -> Theme {
    deltaui::reactive::untrack(theme)
}
