//! Headless end-to-end tests of the reactive layer driving real Masonry widgets.

use std::time::Duration;

use next_core::Element;
use next_core::prelude::*;
use next_core::testing::Harness;
use masonry::properties::{Background, BorderColor};

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

#[test]
fn counter_updates_only_what_changed() {
    let mut ids = None;
    let mut h = Harness::new(|| {
        let count = signal(0);
        let big = memo(move || count.get() >= 3);
        let label = text(move || format!("Count: {}", count.get()))
            .font_size(28.0)
            .build();
        let plus = button("+")
            .on_click(move || count.update(|c| *c += 1))
            .build();
        let reset = button("Reset")
            .on_click(move || count.set(0))
            .disabled(move || count.get() == 0)
            .build();
        let hint = show(move || big.get(), || text("big!")).build();
        ids = Some((label.id(), plus.id(), reset.id(), hint.id()));
        column((label, row((plus, reset)).style(|s| s.gap(8.0)), hint)).style(move |s| {
            s.padding(16.0).gap(12.0).border(
                2.0,
                if big.get() {
                    rgb(239, 68, 68)
                } else {
                    rgb(80, 80, 90)
                },
            )
        })
    });
    let (label, plus, reset, hint) = ids.unwrap();

    assert_eq!(h.text_of(label), "Count: 0");
    assert!(h.is_disabled(reset));
    assert!(h.texts(hint).is_empty());
    snapshot(&mut h, "counter_0");

    h.click(plus);
    h.click(plus);
    assert_eq!(h.text_of(label), "Count: 2");
    assert!(!h.is_disabled(reset));

    h.click(plus);
    assert_eq!(h.texts(hint), ["big!"]);
    snapshot(&mut h, "counter_3");

    h.click(reset);
    assert_eq!(h.text_of(label), "Count: 0");
    assert!(h.texts(hint).is_empty());
}

#[test]
fn keyed_list_keeps_and_reorders_items() {
    let mut ids = None;
    let renders = std::rc::Rc::new(std::cell::Cell::new(0));
    let r = renders.clone();
    let mut h = Harness::new(|| {
        let items = signal(vec![1, 2, 3]);
        let list = for_each(
            move || items.get(),
            |n| *n,
            move |n| {
                r.set(r.get() + 1);
                text(format!("item {n}"))
            },
        )
        .build();
        let reverse = button("reverse")
            .on_click(move || items.update(|l| l.reverse()))
            .build();
        let push = button("push")
            .on_click(move || items.update(|l| l.push(l.len() as i32 + 1)))
            .build();
        let pop_front = button("pop")
            .on_click(move || {
                items.update(|l| {
                    l.remove(0);
                })
            })
            .build();
        ids = Some((list.id(), reverse.id(), push.id(), pop_front.id()));
        column((list, row((reverse, push, pop_front))))
    });
    let (list, reverse, push, pop_front) = ids.unwrap();

    assert_eq!(h.texts(list), ["item 1", "item 2", "item 3"]);
    h.click(reverse);
    assert_eq!(h.texts(list), ["item 3", "item 2", "item 1"]);
    h.click(push);
    assert_eq!(h.texts(list), ["item 3", "item 2", "item 1", "item 4"]);
    h.click(pop_front);
    assert_eq!(h.texts(list), ["item 2", "item 1", "item 4"]);
    // 3 initial + 1 pushed: reordering and removing never re-renders existing items.
    assert_eq!(renders.get(), 4);
}

#[test]
fn text_input_and_checkbox_are_two_way_bound() {
    let mut ids = None;
    let mut signals = None;
    let mut h = Harness::new(|| {
        let draft = signal(String::new());
        let done = signal(false);
        let submitted = signal(String::new());
        signals = Some((draft, done, submitted));
        let input = text_input(draft)
            .placeholder("type here")
            .on_submit(move |t| submitted.set(t))
            .build();
        let echo = text(move || format!("draft = {:?}", draft.get())).build();
        let check = checkbox(done, move || if done.get() { "done" } else { "open" }).build();
        let clear = button("clear")
            .on_click(move || draft.set(String::new()))
            .build();
        ids = Some((input.id(), echo.id(), check.id(), clear.id()));
        column((input, echo, check, clear)).style(|s| s.padding(16.0).gap(8.0))
    });
    let (input, echo, check, clear) = ids.unwrap();
    let (draft, done, submitted) = signals.unwrap();

    h.focus(input);
    h.type_text("hello");
    assert_eq!(draft.get_untracked(), "hello");
    assert_eq!(h.text_of(echo), "draft = \"hello\"");

    h.press_key(masonry::core::keyboard::NamedKey::Enter);
    assert_eq!(submitted.get_untracked(), "hello");

    h.click(check);
    assert!(done.get_untracked());
    assert_eq!(h.text_of(check), "done");
    snapshot(&mut h, "form");

    // Signal → widget direction.
    h.click(clear);
    assert_eq!(h.text_of(echo), "draft = \"\"");
    assert_eq!(h.input_text(input), "");
}

#[test]
fn resource_loads_asynchronously_and_cancels_stale_fetches() {
    let mut ids = None;
    let mut h = Harness::new(|| {
        let id = signal(1u32);
        let user = resource(
            move || id.get(),
            |id| {
                unblock(move || {
                    std::thread::sleep(Duration::from_millis(50));
                    format!("user {id}")
                })
            },
        );
        let label = text(move || match user.get() {
            None => "loading".to_string(),
            Some(name) if user.loading() => format!("{name} (refreshing)"),
            Some(name) => name,
        })
        .build();
        let next = button("next")
            .on_click(move || id.update(|i| *i += 1))
            .build();
        ids = Some((label.id(), next.id()));
        column((label, next))
    });
    let (label, next) = ids.unwrap();
    let timeout = Duration::from_secs(5);

    assert_eq!(h.text_of(label), "loading");
    h.pump_until(timeout, |h| h.text_of(label) == "user 1");
    h.click(next);
    h.click(next);
    assert_eq!(h.text_of(label), "user 1 (refreshing)");
    // The fetch for id 2 was cancelled; we go straight to 3.
    h.pump_until(timeout, |h| h.text_of(label) == "user 3");
}

#[test]
fn style_variants_react_to_hover_and_press() {
    let mut id = None;
    let mut h = Harness::new(|| {
        let b: Element = button("Hover me")
            .style(|s| {
                s.background(rgb(10, 10, 10))
                    .hovered(|s| s.background(rgb(20, 20, 20)))
                    .pressed(|s| s.background(rgb(30, 30, 30)))
            })
            .build();
        id = Some(b.id());
        column((b,)).style(|s| s.padding(20.0))
    });
    let id = id.unwrap();
    let bg = |h: &Harness| h.property::<Background>(id);

    assert_eq!(bg(&h), Background::Color(rgb(10, 10, 10)));
    h.hover(id);
    assert_eq!(bg(&h), Background::Color(rgb(20, 20, 20)));
    h.mouse_down();
    assert_eq!(bg(&h), Background::Color(rgb(30, 30, 30)));
    h.mouse_up();
    h.mouse_move((470.0, 390.0));
    assert_eq!(bg(&h), Background::Color(rgb(10, 10, 10)));
    // Theme layers that the custom style doesn't override still apply: the click focused
    // the button, so it shows the theme's focus border.
    assert_eq!(
        h.property::<BorderColor>(id),
        BorderColor::new(theme().focus)
    );
}

#[test]
fn theme_switch_restyles_everything() {
    let mut ids = None;
    let mut h = Harness::new(|| {
        let plain = button("plain").build();
        let custom = button("custom")
            .style(|s| {
                s.border(2.0, theme().accent)
                    .hovered(|s| s.background(theme().accent_hover))
            })
            .build();
        ids = Some((plain.id(), custom.id()));
        column((plain, custom)).style(|s| s.padding(16.0))
    });
    let (plain, custom) = ids.unwrap();
    assert_eq!(
        h.property::<Background>(plain),
        Background::Color(Theme::dark().control)
    );
    assert_eq!(
        h.property::<BorderColor>(custom),
        BorderColor::new(Theme::dark().accent)
    );
    snapshot(&mut h, "theme_dark");

    set_theme(Theme::light());
    h.pump();
    assert_eq!(
        h.property::<Background>(plain),
        Background::Color(Theme::light().control)
    );
    assert_eq!(
        h.property::<BorderColor>(custom),
        BorderColor::new(Theme::light().accent)
    );
    snapshot(&mut h, "theme_light");
    set_theme(Theme::dark());
}

#[test]
fn text_color_is_inherited() {
    use masonry::properties::ContentColor;
    let mut ids = None;
    let mut h = Harness::new(|| {
        let items = signal(vec![1]);
        let primary = button("Primary").style(|s| s.color(rgb(255, 0, 0))).build();
        let own = text("own").style(|s| s.color(rgb(0, 255, 0))).build();
        let list = for_each(move || items.get(), |n| *n, |n| text(format!("item {n}"))).build();
        let add = button("add")
            .on_click(move || items.update(|l| l.push(l.len() + 1)))
            .build();
        ids = Some((primary.id(), own.id(), add.id()));
        column((primary, column((own, list)), add)).style(|s| s.color(rgb(0, 0, 255)))
    });
    let (primary, own, add) = ids.unwrap();
    let color_of = |h: &Harness, label: &str| {
        h.inherited_property::<ContentColor>(h.find_text(label).unwrap())
            .color
    };

    // The button's own color wins over the outer column's.
    assert_eq!(color_of(&h, "Primary"), rgb(255, 0, 0));
    assert_eq!(
        h.inherited_property::<ContentColor>(own).color,
        rgb(0, 255, 0)
    );
    assert_eq!(color_of(&h, "item 1"), rgb(0, 0, 255));
    // Items added later inherit as well.
    h.click(add);
    assert_eq!(color_of(&h, "item 2"), rgb(0, 0, 255));
    let _ = primary;
}

#[test]
fn identical_styles_share_one_stack() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let show_list = signal(true);
        s = Some(show_list);
        show(
            move || show_list.get(),
            || {
                column(
                    (0..200)
                        .map(|i| {
                            button(text(format!("b{i}"))).style(|s| {
                                s.color(rgb(250, 250, 250))
                                    .background(rgb(10, 10, 10))
                                    .hovered(|s| s.background(rgb(20, 20, 20)))
                            })
                        })
                        .collect::<Vec<_>>(),
                )
            },
        )
    });
    let show_list = s.unwrap();
    let base = h.shared_style_stacks();
    assert!(
        base <= 2,
        "200 identical styles should share stacks, got {base}"
    );

    // Hover variant still applies per widget.
    let b7 = h.find_role(masonry::accesskit::Role::Button)[7];
    h.hover(b7);
    assert_eq!(
        h.property::<Background>(b7),
        Background::Color(rgb(20, 20, 20))
    );
    let b8 = h.find_role(masonry::accesskit::Role::Button)[8];
    assert_eq!(
        h.property::<Background>(b8),
        Background::Color(rgb(10, 10, 10))
    );

    // Removing the widgets releases the shared stacks.
    show_list.set(false);
    h.pump();
    assert_eq!(h.shared_style_stacks(), 0);
}
