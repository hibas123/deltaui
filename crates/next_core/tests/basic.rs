use next_core::testing::Harness;
use next_core::*;

fn counter() -> impl View {
    let count = reactive::signal(0);
    column((
        text(move || format!("Count: {}", count.get())).font_size(32.0).bold(),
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
    h.press_key(masonry::core::keyboard::NamedKey::Backspace);
    assert_eq!(name.get(), "Ada Lovelac");
    name.set("Set from outside".into());
    h.pump();
    h.type_text("!");
    assert_eq!(name.get(), "Set from outside!");
    h.press_key(masonry::core::keyboard::NamedKey::Tab);
    h.press_key(masonry::core::keyboard::NamedKey::Tab);
    h.type_text("secret");
    h.press_key(masonry::core::keyboard::NamedKey::Backspace);
    assert_eq!(pw.get(), "secre");
    snapshot(&mut h, "fields_typed");
}
