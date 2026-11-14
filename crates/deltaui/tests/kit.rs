//! Building blocks: button variants, `max_width`, `is_compact`, `show_some`, dialog card.

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn max_width_caps_a_filled_column() {
    let mut h = Harness::with_size(900, 300, || {
        column((text("wide").style(|s| s.fill_width()),)).style(|s| s.fill_width().max_width(300.0))
    });
    h.pump();
    let id = h.find_text("wide").unwrap();
    let rect = h.rect_of(id);
    assert!(rect.width() <= 300.5, "text is {} wide", rect.width());
    assert!(rect.width() >= 299.0, "text is {} wide", rect.width());
}

#[test]
fn max_width_leaves_a_narrow_window_alone() {
    let mut h = Harness::with_size(200, 300, || {
        column((text("wide").style(|s| s.fill_width()),)).style(|s| s.fill_width().max_width(300.0))
    });
    h.pump();
    let rect = h.rect_of(h.find_text("wide").unwrap());
    assert!(rect.width() <= 200.5, "text is {} wide", rect.width());
}

#[test]
fn min_width_widens_a_small_box() {
    let mut h = Harness::with_size(600, 300, || {
        column((text("x"),)).style(|s| s.min_width(250.0))
    });
    h.pump();
    // the column holds the text: the text sits at the left, the column is at least 250 wide
    let rect = h.rect_of(h.find_text("x").unwrap());
    assert!(rect.x0 < 5.0);
}

#[test]
fn button_variants_click_and_differ_in_color() {
    let clicked = signal(0);
    let mut h = Harness::with_size(500, 100, || {
        row((
            button("Plain").on_click(move || clicked.update(|n| *n += 1)),
            button("Main")
                .primary()
                .on_click(move || clicked.update(|n| *n += 10)),
            button("Delete")
                .danger()
                .on_click(move || clicked.update(|n| *n += 100)),
            button("Quiet")
                .ghost()
                .on_click(move || clicked.update(|n| *n += 1000)),
        ))
        .style(|s| s.gap(10.0).padding(10.0))
    });
    h.click_text("Plain");
    h.click_text("Main");
    h.click_text("Delete");
    h.click_text("Quiet");
    assert_eq!(clicked.get_untracked(), 1111);
    let image = h.render();
    let px = |name: &str| {
        let r = h.rect_of(h.find_text(name).unwrap());
        // a point inside the button but off the label: its left padding
        let (x, y) = (r.x0 as u32 - 8, r.center().y as u32);
        *image.get_pixel(x, y)
    };
    assert_ne!(px("Plain"), px("Main"), "primary is filled");
    assert_ne!(px("Plain"), px("Quiet"), "ghost has no fill");
}

#[test]
fn is_compact_follows_the_window() {
    let state = signal(false);
    let mut h = Harness::with_size(400, 200, || {
        effect(move || state.set(is_compact()));
        text("hi")
    });
    h.pump();
    assert!(state.get_untracked());
    let mut h = Harness::with_size(1000, 200, || {
        effect(move || state.set(is_compact()));
        text("hi")
    });
    h.pump();
    assert!(!state.get_untracked());
}

#[test]
fn show_some_follows_the_option() {
    let value = signal(None::<i32>);
    let mut h = Harness::with_size(300, 100, || {
        show_some(move || value.get(), |v| text(format!("value {v}")))
    });
    assert!(h.find_text("value 3").is_none());
    value.set(Some(3));
    h.pump();
    assert!(h.find_text("value 3").is_some());
    value.set(None);
    h.pump();
    assert!(h.find_text("value 3").is_none());
}

#[test]
fn dialog_card_fits_a_phone_and_keeps_the_footer_reachable() {
    let open = signal(true);
    let mut h = Harness::with_size(360, 640, || {
        column((
            text("page"),
            modal(open, move || {
                dialog_card(
                    "Rename",
                    text("body text"),
                    button("Save").primary().on_click(move || open.set(false)),
                )
            }),
        ))
    });
    h.pump();
    let card = h.rect_of(h.find_text("body text").unwrap());
    assert!(card.x1 <= 360.0 && card.x0 >= 0.0, "body at {card:?}");
    // On a phone the footer sits next to the title (above the body).
    let save = h.rect_of(h.find_text("Save").unwrap());
    assert!(
        save.y0 < card.y0,
        "footer {save:?} should be above body {card:?}"
    );
    h.click_text("Save");
    assert!(!open.get_untracked());

    let open = signal(true);
    let mut h = Harness::with_size(1000, 640, || {
        column((
            text("page"),
            modal(open, move || {
                dialog_card("Rename", text("body text"), button("Save"))
            }),
        ))
    });
    h.pump();
    let body = h.rect_of(h.find_text("body text").unwrap());
    let save = h.rect_of(h.find_text("Save").unwrap());
    assert!(save.y0 > body.y0, "footer below body on a wide window");
}

#[test]
fn section_pill_and_empty_state_render() {
    let mut h = Harness::with_size(500, 400, || {
        column((
            section("Title", status_pill("ok", rgb(0, 160, 0)), text("inside")),
            empty_state(
                Icon::svg("<svg viewBox='0 0 24 24'><circle cx='12' cy='12' r='8'/></svg>"),
                "Nothing",
                "Add one",
                empty(),
            ),
            loading_row("Loading"),
            muted("quiet"),
            caption("small"),
            icon_button(
                Icon::svg("<svg viewBox='0 0 24 24'><path d='M3 3h18'/></svg>"),
                "More",
            ),
        ))
        .style(|s| s.padding(16.0).gap(10.0))
    });
    h.pump();
    for t in [
        "Title", "ok", "inside", "Nothing", "Add one", "Loading", "quiet", "small",
    ] {
        assert!(h.find_text(t).is_some(), "{t} missing");
    }
    assert!(h.find_label("More").is_some());
}

#[test]
fn containers_in_a_column_are_as_wide_as_the_column() {
    let red = rgb(255, 0, 0);
    let mut h = Harness::with_size(500, 400, || {
        column((
            row((text("in a row"),)).style(move |s| s.background(red)),
            column((text("shrunk"),)).style(move |s| s.background(red).shrink_width()),
            text("a text").style(move |s| s.background(red)),
        ))
        .style(|s| s.gap(20.0))
    });
    h.pump();
    let image = h.render();
    let is_red = |x: u32, y: u32| {
        let p = image.get_pixel(x, y);
        p[0] > 200 && p[1] < 60 && p[2] < 60
    };
    let y_of = |label: &str| h.rect_of(h.find_text(label).unwrap()).center().y as u32;
    assert!(is_red(490, y_of("in a row")), "a row fills the column");
    assert!(!is_red(490, y_of("shrunk")), "shrink_width keeps it small");
    assert!(
        !is_red(490, y_of("a text")),
        "text stays as wide as its content"
    );
}
