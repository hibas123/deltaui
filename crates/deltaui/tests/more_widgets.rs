//! Range slider, wrap, chips, tag input, breadcrumbs, pagination, banners, accordion,
//! stepper, drawer.

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

#[test]
fn range_slider_drags_and_keys() {
    let mut state = None;
    let mut h = Harness::with_size(320, 100, || {
        let (low, high) = (signal(20.0), signal(80.0));
        state = Some((low, high));
        column((range_slider(low, high, 0.0..=100.0)
            .step(1.0)
            .style(|s| s.width(256.0)),))
        .style(|s| s.padding(16.0))
    });
    let (low, high) = state.unwrap();
    let slider = h.find_all::<deltaui::raw::RangeSliderWidget>()[0];
    let rect = {
        let w = h.widget(slider);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    snapshot(&mut h, "range_slider");
    // Drag the high thumb (at 80%) to 50%.
    let x_of = |v: f64| rect.x0 + 8.0 + v / 100.0 * (rect.width() - 16.0);
    h.drag(
        (x_of(80.0), rect.center().y),
        (x_of(50.0), rect.center().y),
        6,
    );
    assert_eq!(high.get_untracked(), 50.0);
    assert_eq!(low.get_untracked(), 20.0);
    // It can't pass the low thumb.
    h.drag(
        (x_of(50.0), rect.center().y),
        (x_of(5.0), rect.center().y),
        6,
    );
    assert_eq!(high.get_untracked(), 20.0);
    // Keys move the active thumb; Space switches.
    h.press_key(NamedKey::End);
    assert_eq!(high.get_untracked(), 100.0);
    h.press_char(" ", Modifiers::empty());
    h.press_key(NamedKey::ArrowLeft);
    assert_eq!(low.get_untracked(), 19.0);
}

#[test]
fn tags_chips_and_wrap() {
    let mut state = None;
    let mut h = Harness::with_size(320, 260, || {
        let tags = signal(vec!["rust".to_string(), "gui".to_string()]);
        let only_open = signal(false);
        state = Some((tags, only_open));
        column((
            tag_input(tags),
            wrap((
                chip("Open")
                    .selected(move || only_open.get())
                    .on_click(move || only_open.update(|o| *o = !*o)),
                chip("Closed"),
                chip("A long chip that wraps"),
                chip("Another one"),
            )),
        ))
        .style(|s| s.padding(16.0).gap(12.0).width(280.0))
    });
    let (tags, only_open) = state.unwrap();
    let input = h.find_all::<masonry::widgets::TextInput>()[0];
    h.focus(input);
    h.type_text("wayland");
    h.press_key(NamedKey::Enter);
    assert_eq!(tags.get_untracked(), ["rust", "gui", "wayland"]);
    h.type_text("web,");
    assert_eq!(
        tags.get_untracked().last().map(String::as_str),
        Some("web"),
        "comma adds"
    );
    h.press_key(NamedKey::Backspace);
    assert_eq!(
        tags.get_untracked().len(),
        3,
        "backspace in the empty input removes the last"
    );
    snapshot(&mut h, "tags");
    // Removing a chip.
    let remove = h.find_all::<deltaui::raw::IconWidget>()[0];
    h.click(remove);
    assert_eq!(tags.get_untracked(), ["gui", "wayland"]);
    // Filter chip toggles.
    h.click_text("Open");
    assert!(only_open.get_untracked());
    // The wrap layout put the long chips on a new line.
    let y = |h: &Harness, label: &str| {
        let id = h.find_text(label).unwrap();
        (h.widget(id).ctx().window_transform() * masonry::kurbo::Point::ORIGIN).y
    };
    assert!(y(&h, "Another one") > y(&h, "Open"));
}

#[test]
fn breadcrumbs_and_pagination() {
    let mut state = None;
    let mut h = Harness::with_size(520, 200, || {
        let path = signal(vec!["Home", "Projects", "2026", "deltaui", "src"]);
        let page = signal(6usize);
        state = Some((path, page));
        column((
            breadcrumbs(
                move || {
                    path.get()
                        .into_iter()
                        .enumerate()
                        .map(|(i, p)| (i, p.to_string()))
                        .collect()
                },
                move |i| path.update(|p| p.truncate(i + 1)),
            ),
            pagination(page, || 20),
        ))
        .style(|s| s.padding(16.0).gap(16.0))
    });
    let (path, page) = state.unwrap();
    snapshot(&mut h, "breadcrumbs_pagination");
    // The middle collapsed into "…".
    assert!(h.find_text("Projects").is_none());
    assert!(h.find_text("deltaui").is_some());
    h.click_text("…");
    h.click_text("Projects");
    assert_eq!(path.get_untracked(), ["Home", "Projects"]);
    h.click_text("Home");
    assert_eq!(path.get_untracked(), ["Home"]);
    // Pagination: 1 … 5 6 7 … 20.
    assert!(
        h.find_text("5").is_some() && h.find_text("7").is_some() && h.find_text("20").is_some()
    );
    assert!(h.find_text("10").is_none());
    h.click_text("7");
    assert_eq!(page.get_untracked(), 7);
    h.click_text("20");
    assert_eq!(page.get_untracked(), 20);
}

#[test]
fn banners_accordion_stepper() {
    let mut state = None;
    let mut h = Harness::with_size(480, 420, || {
        let shown = signal(true);
        let open = signal(Some(0usize));
        let step = signal(1usize);
        let retried = signal(false);
        state = Some((shown, open, step, retried));
        column((
            show(
                move || shown.get(),
                move || {
                    banner(BannerKind::Warning, "You're offline.")
                        .action("Retry", move || retried.set(true))
                        .on_dismiss(move || shown.set(false))
                },
            ),
            accordion(open)
                .section("Shipping", || text("Ship to Berlin"))
                .section("Payment", || text("Pay by card")),
            stepper(step, ["Account", "Profile", "Done"]),
        ))
        .style(|s| s.padding(16.0).gap(16.0).width(440.0))
    });
    let (shown, open, step, retried) = state.unwrap();
    snapshot(&mut h, "banner_accordion_stepper");
    h.click_text("Retry");
    assert!(retried.get_untracked());
    let dismiss = h.find_all::<deltaui::raw::IconWidget>()[0];
    h.click(dismiss);
    assert!(!shown.get_untracked());
    assert!(h.find_text("Ship to Berlin").is_some());
    h.click_text("Payment");
    assert_eq!(open.get_untracked(), Some(1));
    assert!(h.find_text("Ship to Berlin").is_none(), "only one open");
    assert!(h.find_text("Pay by card").is_some());
    h.click_text("Payment");
    assert_eq!(open.get_untracked(), None);
    // Clicking a done step goes back; future steps don't react.
    h.click_text("Done");
    assert_eq!(step.get_untracked(), 1);
    h.click_text("Account");
    assert_eq!(step.get_untracked(), 0);
}

#[test]
fn drawer_slides_in_and_closes() {
    let mut state = None;
    let mut h = Harness::with_size(500, 300, || {
        let open = signal(false);
        state = Some(open);
        column((
            button("Menu").on_click(move || open.set(true)),
            drawer(open, Edge::Left, || {
                column((text("Inbox"), text("Settings")))
            }),
        ))
        .style(|s| s.padding(16.0))
    });
    let open = state.unwrap();
    h.click_text("Menu");
    assert!(h.find_text("Settings").is_some());
    h.animate(300);
    let x = {
        let id = h.find_text("Inbox").unwrap();
        (h.widget(id).ctx().window_transform() * masonry::kurbo::Point::ORIGIN).x
    };
    assert!(
        (0.0..40.0).contains(&x),
        "docked at the left edge after sliding in: {x}"
    );
    snapshot(&mut h, "drawer");
    h.press_key(NamedKey::Escape);
    assert!(!open.get_untracked());
}

#[test]
fn pagination_wraps_instead_of_overflowing() {
    let mut h = Harness::with_size(240, 120, || {
        column((pagination(signal(10usize), || 20),)).style(|s| s.padding(8.0).width(240.0))
    });
    snapshot(&mut h, "pagination_narrow");
    let right = h
        .find_all::<masonry::widgets::Button>()
        .into_iter()
        .map(|id| {
            let w = h.widget(id);
            w.ctx()
                .window_transform()
                .transform_rect_bbox(w.ctx().border_box())
                .x1
        })
        .fold(0.0, f64::max);
    assert!(right <= 240.0, "buttons stay inside the box: {right}");
}

#[test]
fn stepper_fills_the_width() {
    let mut h = Harness::with_size(420, 80, || {
        column((stepper(signal(1usize), ["Account", "Profile", "Done"]),))
            .style(|s| s.padding(8.0).width(420.0))
    });
    snapshot(&mut h, "stepper_wide");
    let done = h.find_text("Done").unwrap();
    let w = h.widget(done);
    let right = w
        .ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box())
        .x1;
    assert!(right > 380.0, "the last step sits at the far end: {right}");
}

fn drawer_x(h: &Harness) -> f64 {
    let id = h.find_text("Inbox").unwrap();
    (h.widget(id).ctx().window_transform() * masonry::kurbo::Point::ORIGIN).x
}

fn open_drawer(open_slot: &mut Option<Signal<bool>>) -> Harness {
    Harness::with_size(500, 300, || {
        let open = signal(false);
        *open_slot = Some(open);
        column((
            button("Menu").on_click(move || open.set(true)),
            drawer(open, Edge::Left, || {
                column((text("Inbox"), text("Settings")))
            }),
        ))
        .style(|s| s.padding(16.0))
    })
}

#[test]
fn a_drawer_follows_a_finger_and_closes_when_dragged_away() {
    let mut slot = None;
    let mut h = open_drawer(&mut slot);
    let open = slot.unwrap();
    h.click_text("Menu");
    h.animate(300);
    let shown = drawer_x(&h);

    // Dragged a little to the left: it follows the finger and springs back when let go.
    h.touch_down(0, (200.0, 150.0));
    h.touch_move(0, (170.0, 150.0));
    h.touch_move(0, (150.0, 150.0));
    h.animate(16);
    assert!(
        drawer_x(&h) < shown - 20.0,
        "follows the finger: {} vs {shown}",
        drawer_x(&h)
    );
    h.touch_up(0, (150.0, 150.0));
    h.animate(400);
    assert!(open.get_untracked(), "a short drag doesn't close it");
    assert!((drawer_x(&h) - shown).abs() < 1.0, "springs back");

    // Dragged most of the way: it slides out and is dismissed.
    h.touch_down(0, (250.0, 150.0));
    for x in (60..250).rev().step_by(30) {
        h.touch_move(0, (x as f64, 150.0));
    }
    h.touch_up(0, (60.0, 150.0));
    h.animate(500);
    assert!(!open.get_untracked(), "a long drag closes it");
}

#[test]
fn tag_input_with_suggestions_takes_them_and_still_accepts_free_text() {
    let mut state = None;
    let mut h = Harness::with_size(360, 300, || {
        let tags = signal(vec!["gui".to_string()]);
        state = Some(tags);
        column((tag_input_with(tags, |q| {
            ["gui", "graph", "grpc", "rust"]
                .iter()
                .filter(|k| !q.is_empty() && k.starts_with(q))
                .map(|k| k.to_string())
                .collect()
        }),))
        .style(|s| s.padding(16.0).gap(12.0).width(300.0))
    });
    let tags = state.unwrap();
    let input = h.find_all::<masonry::widgets::TextInput>()[0];
    h.focus(input);
    h.type_text("g");
    assert!(h.find_text("graph").is_some() && h.find_text("grpc").is_some());
    h.click_text("grpc");
    assert_eq!(tags.get_untracked(), ["gui", "grpc"]);
    // Free text still becomes a tag.
    h.type_text("zig");
    h.press_key(NamedKey::Enter);
    assert_eq!(tags.get_untracked(), ["gui", "grpc", "zig"]);
}
