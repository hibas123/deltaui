use deltaui::testing::Harness;
use deltaui::*;

fn counter() -> impl View {
    let count = reactive::signal(0);
    column((
        text(move || format!("Count: {}", count.get()))
            .font_size(32.0)
            .bold(),
        row((
            button("−").on_click(move || count.update(|c| *c -= 1)),
            button("+").on_click(move || count.update(|c| *c += 1)),
        )),
    ))
    .style(|s| s.padding(24.0).gap(12.0))
}

fn snapshot(h: &mut Harness, name: &str) {
    if let Ok(dir) = std::env::var("SNAPSHOT_DIR") {
        h.render().save(format!("{dir}/{name}.png")).unwrap();
    }
}

#[test]
fn counter_counts() {
    let mut h = Harness::new(counter);
    snapshot(&mut h, "counter_0");
    assert!(h.find_text("Count: 0").is_some());
    h.click_text("+");
    h.click_text("+");
    assert!(h.find_text("Count: 2").is_some());
    h.click_text("−");
    assert!(h.find_text("Count: 1").is_some());
    snapshot(&mut h, "counter_1");
}

#[test]
fn controls_render() {
    let mut h = Harness::with_size(420, 360, || {
        let on = reactive::signal(true);
        let off = reactive::signal(false);
        let v = reactive::signal(0.4);
        let choice = reactive::signal(1usize);
        column((
            checkbox(on, "Checked"),
            checkbox(off, "Unchecked"),
            switch(on),
            switch(off),
            radio_group(choice, [(0usize, "One"), (1, "Two")]),
            slider(v, 0.0..=1.0),
            progress(move || Some(v.get())),
            progress(|| None),
            row((spinner(), badge("New"))),
            divider(),
        ))
        .style(|s| s.padding(16.0).gap(10.0))
    });
    h.click_text("Unchecked");
    snapshot(&mut h, "controls");
}

#[test]
fn text_fields() {
    let name = reactive::signal(String::new());
    let notes = reactive::signal(String::from("line one\nline two"));
    let pw = reactive::signal(String::new());
    let mut h = Harness::with_size(420, 360, move || {
        column((
            text_input(name).placeholder("Your name"),
            text_area(notes).placeholder("Notes"),
            password_input(pw).placeholder("Password"),
        ))
        .style(|s| s.padding(16.0).gap(10.0))
    });
    snapshot(&mut h, "fields_empty");
    h.click_at((100.0, 36.0));
    h.type_text("Ada Lovelace");
    assert_eq!(name.get(), "Ada Lovelace");
    h.press_key(ui_events::keyboard::NamedKey::Backspace);
    assert_eq!(name.get(), "Ada Lovelac");
    name.set("Set from outside".into());
    h.pump();
    h.type_text("!");
    assert_eq!(name.get(), "Set from outside!");
    h.press_key(ui_events::keyboard::NamedKey::Tab);
    h.press_key(ui_events::keyboard::NamedKey::Tab);
    h.type_text("secret");
    h.press_key(ui_events::keyboard::NamedKey::Backspace);
    assert_eq!(pw.get(), "secre");
    snapshot(&mut h, "fields_typed");
}

#[test]
fn modal_and_popover() {
    let open = reactive::signal(false);
    let pop = reactive::signal(false);
    let trigger = std::rc::Rc::new(std::cell::Cell::new(None));
    let t2 = trigger.clone();
    let mut h = Harness::with_size(420, 300, move || {
        let b = button("Menu")
            .on_click(move || pop.update(|p| *p = !*p))
            .build();
        t2.set(Some(b.id()));
        column((
            button("Open").on_click(move || open.set(true)),
            b,
            modal(open, move || {
                card(column((
                    text("Hello modal"),
                    button("Close").on_click(move || open.set(false)),
                )))
            }),
            popover(pop, trigger_id(&t2), || card(text("Popover text"))),
        ))
        .style(|s| s.padding(16.0).gap(10.0))
    });
    assert_eq!(h.layer_roots().len(), 1);
    h.click_text("Open");
    assert_eq!(h.layer_roots().len(), 2, "modal opened");
    snapshot(&mut h, "modal");
    h.press_key(ui_events::keyboard::NamedKey::Escape);
    assert!(!open.get());
    assert_eq!(h.layer_roots().len(), 1);
    h.click_text("Menu");
    assert_eq!(h.layer_roots().len(), 2, "popover opened");
    snapshot(&mut h, "popover");
    h.click_at((380.0, 280.0));
    assert!(!pop.get());
}

fn trigger_id(c: &std::rc::Rc<std::cell::Cell<Option<deltaui::NodeId>>>) -> deltaui::NodeId {
    c.get().unwrap()
}

#[test]
fn menus_and_gestures() {
    let picked = reactive::Signal::new(String::new());
    let taps = reactive::Signal::new(0);
    let mut h = Harness::new(move || {
        column((
            menu_button("File", move || {
                menu()
                    .item("Open", move || picked.set("open".into()))
                    .separator()
                    .item("Quit", move || picked.set("quit".into()))
            }),
            text("Tap me").on_tap(move |_| taps.update(|t| *t += 1)),
            text("Hover me").tooltip("Hint"),
            text("Ctx")
                .context_menu(move || menu().item("Copy", move || picked.set("copy".into()))),
        ))
    });
    h.click_text("File");
    assert!(h.find_text("Open").is_some());
    snapshot(&mut h, "menu_open");
    h.click_text("Quit");
    assert_eq!(picked.get(), "quit");
    assert!(h.find_text("Open").is_none());
    h.click_text("Tap me");
    assert_eq!(taps.get(), 1);
    let ctx = h.find_text("Ctx").unwrap();
    h.right_click(ctx);
    h.click_text("Copy");
    assert_eq!(picked.get(), "copy");
}

#[test]
fn virtual_list_scrolls() {
    let mut h = Harness::new(|| virtual_list(|| 10_000, |i| text(format!("Row {i}"))));
    let shown = h.all_texts();
    assert!(shown.contains(&"Row 0".to_string()), "{shown:?}");
    assert!(shown.len() < 60, "{}", shown.len());
    h.mouse_move((100.0, 100.0));
    for _ in 0..50 {
        h.scroll_wheel(0.0, 120.0);
    }
    let shown = h.all_texts();
    assert!(!shown.contains(&"Row 0".to_string()));
    assert!(shown.len() < 60);
    snapshot(&mut h, "virtual");
}

#[test]
fn a_virtual_list_follows_its_target() {
    use reactive::Signal;
    let slot = std::rc::Rc::new(std::cell::Cell::new(None));
    let made = slot.clone();
    let mut h = Harness::new(move || {
        let target = Signal::new(None);
        made.set(Some(target));
        deltaui::virtual_list_following(
            || 10_000,
            |i| text(format!("Row {i}")),
            move || target.get(),
        )
    });
    let target = slot.get().unwrap();
    for row in [5_000, 3, 9_999] {
        target.set(Some(row));
        h.pump();
        h.render();
        let shown = h.all_texts();
        assert!(shown.contains(&format!("Row {row}")), "{row}: {shown:?}");
        assert!(shown.len() < 60, "{}", shown.len());
    }
}

#[test]
fn tabs_dialogs_toast() {
    use reactive::Signal;
    let tab = Signal::new(0usize);
    let mut h = Harness::new(move || {
        column((
            tabs(tab)
                .tab(0usize, "One", || text("first body"))
                .tab(1usize, "Two", || text("second body")),
            button("Toast").on_click(|| toast("Saved!")),
            collapsible("More", text("hidden stuff")),
        ))
    });
    assert!(h.find_text("first body").is_some());
    h.click_text("Two");
    assert_eq!(tab.get(), 1);
    assert!(h.find_text("second body").is_some());
    h.click_text("Toast");
    assert!(h.find_text("Saved!").is_some());
    h.click_text("More");
    assert!(h.find_text("hidden stuff").is_none());
    snapshot(&mut h, "tabs_toast");
}

#[test]
fn table_and_tree() {
    use reactive::Signal;
    let selected = Signal::new(None::<u32>);
    let open = Signal::new(false);
    let mut h = Harness::new(move || {
        column((
            table(|| (0..200u32).collect::<Vec<_>>())
                .column(table_column("Id", |i: &u32| text(format!("id {i}"))).sort_by_key(|i| *i))
                .column(table_column("Double", |i: &u32| {
                    text(format!("x{}", i * 2))
                }))
                .selection(selected)
                .max_rows(5),
            tree(
                || vec![1u32],
                |n: &u32| {
                    if *n < 3 {
                        vec![n * 10, n * 10 + 1]
                    } else {
                        vec![]
                    }
                },
                |n: &u32| text(format!("node {n}")),
            ),
            checkbox(open, "x"),
        ))
    });
    assert!(h.find_text("id 0").is_some());
    snapshot(&mut h, "table_tree0");
    let _n3 = h.find_text("id 3").unwrap();
    h.click_text("id 3");
    assert_eq!(selected.get(), Some(3));
    h.click_text("Id");
    h.click_text("Id");
    assert!(h.find_text("id 199").is_some());
    assert!(h.find_text("node 1").is_some());
    snapshot(&mut h, "table_tree");
}

#[test]
fn dropdown_picks() {
    use reactive::Signal;
    let v = Signal::new(1u8);
    let mut h = Harness::new(move || {
        column((
            dropdown(v, [(1u8, "One"), (2u8, "Two"), (3u8, "Three")]),
            text("below"),
        ))
    });
    h.click_text("One");
    assert!(h.find_text("Three").is_some());
    snapshot(&mut h, "dropdown");
    h.click_text("Three");
    assert_eq!(v.get(), 3);
    assert!(h.find_text("Two").is_none());
}

#[test]
fn bars() {
    use reactive::Signal;
    let seg = Signal::new("a");
    let page = Signal::new(0u8);
    let mut h = Harness::with_size(300, 300, move || {
        column((
            segmented(seg, [("a", "Alpha"), ("b", "Beta")]),
            toolbar()
                .labeled(Icon::Check, "First action", || {})
                .labeled(Icon::Check, "Second action", || {})
                .labeled(Icon::Check, "Third action", || {})
                .labeled(Icon::Check, "Fourth action", || {}),
            sidebar(page)
                .item(0u8, Icon::Check, "Home")
                .item(1u8, Icon::Close, "Other"),
            status_bar((text("ready"), spacer(), text("UTF-8"))),
        ))
    });
    h.click_text("Beta");
    assert_eq!(seg.get(), "b");
    h.click_text("Other");
    assert_eq!(page.get(), 1);
    assert!(h.find_text("First action").is_some());
    assert!(
        h.find_text("Fourth action").is_none(),
        "overflowing items hide"
    );
    snapshot(&mut h, "bars");
}

#[test]
fn extras() {
    use reactive::Signal;
    let (lo, hi) = (Signal::new(20.0), Signal::new(80.0));
    let page = Signal::new(1usize);
    let open = Signal::new(Some(0usize));
    let step = Signal::new(1usize);
    let tags = Signal::new(vec!["rust".to_string(), "gpu".to_string()]);
    let mut h = Harness::with_size(480, 700, move || {
        column((
            range_slider(lo, hi, 0.0..=100.0),
            wrap((chip("One"), chip("Two").on_remove(|| {}), chip("Three"))),
            breadcrumbs(
                || vec![(0, "Home".to_string()), (1, "Docs".to_string())],
                |_| {},
            ),
            pagination(page, || 9),
            banner(BannerKind::Warning, "Careful").on_dismiss(|| {}),
            accordion(open)
                .section("First", || text("one body"))
                .section("Second", || text("two body")),
            stepper(step, ["Cart", "Pay", "Done"]),
            tag_input(tags),
        ))
        .style(|s| s.gap(8.0))
    });
    h.click_text("2");
    assert_eq!(page.get(), 2);
    h.click_text("Second");
    assert_eq!(open.get(), Some(1));
    assert!(h.find_text("two body").is_some());
    assert!(h.find_text("one body").is_none());
    snapshot(&mut h, "extras");
}

#[test]
fn visuals() {
    use reactive::Signal;
    let color = Signal::new(rgb(59, 130, 246));
    let mut h = Harness::with_size(480, 760, move || {
        column((
            color_picker(color)
                .alpha()
                .swatches([rgb(239, 68, 68), rgb(34, 197, 94)]),
            row((
                avatar("Ada Lovelace"),
                avatar_group(["Ada L", "Alan T", "Grace H", "Linus T"], 3),
                badged(button("Inbox")).count(|| 5),
                circular_progress(|| Some(0.6)).label(),
            )),
            skeleton_text(2),
            segmented_progress(|| 2, 5),
            timeline([
                TimelineItem::new("Order placed")
                    .time("09:12")
                    .kind(BannerKind::Success),
                TimelineItem::new("Shipped").detail("DHL"),
            ]),
        ))
        .style(|s| s.gap(10.0))
    });
    h.click_at((60.0, 60.0));
    snapshot(&mut h, "visuals");
}

#[test]
fn inputs_and_media() {
    use reactive::Signal;
    let n = Signal::new(3i32);
    let pick = Signal::new(1usize);
    let q = Signal::new(String::new());
    let mut h = Harness::with_size(480, 420, move || {
        column((
            number_input(n, 1..=5),
            dropdown(pick, DropdownOption::indexed(["Red", "Green", "Blue"])),
            search_field(q),
            carousel(3, |i| center(text(format!("Slide {i}")))).height(120.0),
        ))
        .style(|s| s.gap(10.0))
    });
    h.click_text("+");
    h.click_text("+");
    h.click_text("+");
    assert_eq!(n.get(), 5);
    h.click_text("−");
    assert_eq!(n.get(), 4);
    snapshot(&mut h, "inputs_media");
}

#[test]
fn forms_and_dates() {
    use reactive::Signal;
    let email = Signal::new(String::new());
    let day = Signal::new(None::<Date>);
    let at = Signal::new(Time::new(9, 30));
    let form = Form::new();
    let mut h = Harness::with_size(480, 520, move || {
        column((
            field("Email", text_input(email))
                .required()
                .help("We never share it")
                .validate(&form, move || validate::email(&email.get())),
            button("Send").on_click(move || {
                form.submit();
            }),
            date_picker(day),
            calendar(Signal::new(Date::new(2026, 10, 15))),
            time_input(at),
        ))
        .style(|s| s.gap(10.0))
    });
    h.click_text("Send");
    assert!(!form.is_valid());
    assert!(h.find_text("Enter a valid email address").is_some());
    snapshot(&mut h, "forms_dates");
}

#[test]
fn rich_text_and_markdown() {
    use std::cell::Cell;
    use std::rc::Rc;
    let clicked = Rc::new(Cell::new(false));
    let c = clicked.clone();
    let mut h = Harness::with_size(420, 360, move || {
        let c = c.clone();
        column((
            rich_text([span("Press "), span("Ctrl+S").code(), span(" to "), span("save").bold(), span(" or ").italic(), span("link").link(move || c.set(true))]),
            link("Docs", || {}),
            markdown("# Title\n\nSome **bold** text and `code`.\n\n- one\n- two\n\n> quote\n\n```\nlet x = 1;\n```"),
        ))
        .style(|s| s.gap(8.0))
    });
    snapshot(&mut h, "rich_text");
    h.click_at((190.0, 11.0));
    assert!(clicked.get());
}

#[test]
fn routing() {
    use deltaui::router::{self, Location, Route};
    #[derive(Clone, PartialEq)]
    enum Page {
        Home,
        Keys,
    }
    impl Route for Page {
        fn from_location(l: &Location) -> Self {
            if l.path() == "/keys" {
                Page::Keys
            } else {
                Page::Home
            }
        }
        fn to_url(&self) -> String {
            match self {
                Page::Home => "/".into(),
                Page::Keys => "/keys".into(),
            }
        }
    }
    let r = router::router::<Page>();
    let mut h = Harness::with_size(300, 200, move || {
        sidebar_routed(r)
            .text_item(Page::Home, "Home")
            .text_item(Page::Keys, "Keys")
    });
    h.click_text("Keys");
    assert!(r.is_active(&Page::Keys));
    router::back();
    h.pump();
    assert!(r.is_active(&Page::Home));
}

#[test]
fn builtin_file_picker() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let got = Rc::new(RefCell::new(None::<std::path::PathBuf>));
    let g = got.clone();
    let mut h = Harness::with_size(900, 600, move || {
        let g = g.clone();
        button("Open").on_click(move || {
            let g = g.clone();
            reactive::spawn_local(async move {
                *g.borrow_mut() = FileDialog::new()
                    .builtin()
                    .directory(env!("CARGO_MANIFEST_DIR"))
                    .pick_folder()
                    .await;
            });
        })
    });
    h.click_text("Open");
    h.pump();
    std::thread::sleep(std::time::Duration::from_millis(100));
    h.pump();
    snapshot(&mut h, "file_picker");
    h.click_text("Choose");
    h.pump();
    assert!(got.borrow().is_some());
}

/// VIS-10: a toolbar separator is a thin line, not a block filled across its spacing.
#[test]
fn a_toolbar_separator_is_a_thin_line() {
    let mut h = Harness::with_size(300, 60, || {
        toolbar()
            .button(Icon::Check, "First", || {})
            .separator()
            .button(Icon::Check, "Second", || {})
    });
    let buttons = h.find_role(accesskit::Role::Button);
    let (a, b) = (h.rect_of(buttons[0]), h.rect_of(buttons[1]));
    assert!(b.x0 - a.x1 >= 6.0, "space around the line: {a:?} {b:?}");
    let img = h.render();
    let y = a.center().y as u32;
    // Above the 20 px line, between the buttons.
    let background = *img.get_pixel(((a.x1 + b.x0) / 2.0) as u32, a.y0 as u32 + 2);
    let marked = (a.x1.ceil() as u32..b.x0.floor() as u32)
        .filter(|&x| *img.get_pixel(x, y) != background)
        .count();
    assert!((1..=2).contains(&marked), "{marked} px wide");
}

#[test]
fn virtual_list_preserves_row_order_when_scrolling_backwards() {
    let mut h = Harness::new(|| virtual_list(1000, |i| text(i.to_string())));
    h.mouse_move((100.0, 100.0));
    for _ in 0..6 {
        h.scroll_wheel(0.0, 120.0);
    }
    h.scroll_wheel(0.0, -120.0);
    let shown: Vec<usize> = h.all_texts().iter().map(|s| s.parse().unwrap()).collect();
    assert!(shown.windows(2).all(|rows| rows[0] < rows[1]), "{shown:?}");
}
