//! `window()` on the web and Android: a floating panel with a title bar and a close button
//! (INC-02). The panel is reachable in tests as `window_panel`.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{Element, window_panel};

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

/// The panel: the box around the title bar (title → bar → panel).
fn panel_rect(h: &Harness, title: &str) -> kurbo::Rect {
    let title = h.find_texts(title).into_iter().last().unwrap();
    let panel = deltaui::low_level::with_tree(|t| t.parent(t.parent(title).unwrap()).unwrap());
    h.rect_of(panel)
}

fn app(open: Signal<bool>) -> impl FnOnce() -> Element {
    move || {
        column((
            button("Settings").on_click(move || open.set(true)),
            window_panel(
                open,
                WindowOptions::new("Settings").size(300.0, 900.0),
                || {
                    let width = use_window().size().width;
                    column((
                        text(format!("in a window {width} wide")),
                        button("Done").on_click(close_window),
                    ))
                },
            ),
        ))
        .build()
    }
}

#[test]
fn the_size_asked_for_is_the_content_area() {
    let open = signal(true);
    let mut h = Harness::with_size(600, 600, move || {
        window_panel(open, WindowOptions::new("Small").size(240.0, 120.0), || {
            column((text("a"), text("b")))
        })
    });
    h.pump_settled();
    let panel = panel_rect(&h, "Small");
    let title = h.find_text("Small").unwrap();
    let bar = h.rect_of(deltaui::low_level::with_tree(|t| t.parent(title).unwrap()));
    let below_title = panel.y1 - bar.y1;
    assert!(
        (115.0..=125.0).contains(&below_title),
        "about 120 px under the title bar: {below_title} ({panel:?})"
    );
}

#[test]
fn a_window_opens_as_a_panel_that_fits_the_screen_and_closes() {
    let open = signal(false);
    let mut h = Harness::with_size(400, 500, app(open));
    assert!(h.find_text("in a window 400 wide").is_none());

    h.click_text("Settings");
    h.pump_settled();
    assert!(open.get_untracked());
    let line = h
        .find_text("in a window 400 wide")
        .expect("the content shows");
    // The title bar: the title and a close button.
    assert_eq!(
        h.find_texts("Settings").len(),
        2,
        "the button and the title"
    );
    // 900 px tall asked for, the screen is 500: the panel fits inside.
    let panel = panel_rect(&h, "Settings");
    let content = h.rect_of(line);
    assert!(panel.contains(content.origin()));
    assert!(panel.y0 >= 16.0 && panel.y1 <= 484.0, "{panel:?}");
    assert!((panel.width() - 300.0).abs() < 1.0, "{panel:?}");
    snapshot(&mut h, "window_panel");

    // The close button.
    let close = h.find_label("Close").expect("a close button");
    h.click(close);
    h.pump_settled();
    assert!(!open.get_untracked());
    assert!(h.find_text("in a window 400 wide").is_none());

    // Escape (Back on Android).
    open.set(true);
    h.pump_settled();
    h.press_key(NamedKey::Escape);
    h.pump_settled();
    assert!(!open.get_untracked());

    // close_window() inside closes the panel, not the app.
    open.set(true);
    h.pump_settled();
    h.click_text("Done");
    h.pump_settled();
    assert!(!open.get_untracked());
    assert!(!h.has_exited());
}
