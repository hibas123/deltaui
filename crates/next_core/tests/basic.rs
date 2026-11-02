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
