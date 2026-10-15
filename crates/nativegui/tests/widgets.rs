//! The extended widget set, driven headlessly.

use masonry::widgets::{ProgressBar, Slider, Switch};
use nativegui::prelude::*;
use nativegui::testing::Harness;

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

#[test]
fn inputs_are_bound_two_way() {
    let mut s = None;
    let mut h = Harness::with_size(480, 520, || {
        let volume = signal(0.25);
        let wifi = signal(false);
        let size = signal("M");
        let fruit = signal(0usize);
        let count = signal(3i32);
        let notes = signal(String::from("line 1"));
        s = Some((volume, wifi, size, fruit, count, notes));
        column((
            row((
                text("Volume"),
                slider(volume, 0.0..=1.0).step(0.05).flex(1.0),
            )),
            row((text("Wi-Fi"), switch(wifi))),
            radio_group(size, [("S", "Small"), ("M", "Medium"), ("L", "Large")]).horizontal(),
            select(fruit, ["Apple", "Banana", "Cherry"]),
            number_input(count, 0..=10).step(1),
            text_area(notes)
                .placeholder("Notes…")
                .style(|s| s.height(80.0)),
            progress(move || Some(volume.get())),
            text(move || {
                format!(
                    "{:.2} {} {} {} {}",
                    volume.get(),
                    wifi.get(),
                    size.get(),
                    fruit.get(),
                    count.get()
                )
            }),
        ))
        .style(|s| s.padding(16.0).gap(10.0))
    });
    let (volume, wifi, size, fruit, count, notes) = s.unwrap();
    snapshot(&mut h, "inputs");

    // Widget → signal.
    h.click_text("Large");
    assert_eq!(size.get_untracked(), "L");
    let switch_id = h.find_all::<Switch>()[0];
    h.click(switch_id);
    assert!(wifi.get_untracked());
    h.run_script("input:0;end;type: and 2");
    assert_eq!(notes.get_untracked(), "line 1 and 2");

    // Signal → widget.
    volume.set(0.75);
    fruit.set(2);
    count.set(7);
    h.pump();
    assert_eq!(h.find_all::<Slider>().len(), 1);
    assert_eq!(h.find_all::<ProgressBar>().len(), 1);
    assert!(h.find_text("0.75 true L 2 7").is_some());
    snapshot(&mut h, "inputs_changed");
}

#[test]
fn layout_containers() {
    let mut h = Harness::with_size(480, 400, || {
        let tab = signal(0usize);
        column((
            row((
                button("Tab A").on_click(move || tab.set(0)),
                button("Tab B").on_click(move || tab.set(1)),
            )),
            switcher(move || tab.get(), (text("Content A"), text("Content B"))),
            grid(
                [Track::Px(80.0), Track::Fr(1.0)],
                [Track::Auto, Track::Auto],
            )
            .cell(0, 0, text("Name"))
            .cell(1, 0, text("Ada"))
            .cell(0, 1, text("Role"))
            .cell(1, 1, text("Engineer")),
            divider(),
            zstack((
                container(empty())
                    .style(|s| s.size(120.0, 60.0).background(rgb(40, 60, 90)).radius(8.0)),
                badge("3").align_self(UnitPoint::TOP_RIGHT),
            )),
            collapsible("More", text("Hidden details")),
            scroll(column(
                (0..30)
                    .map(|i| text(format!("Row {i}")))
                    .collect::<Vec<_>>(),
            ))
            .flex(1.0),
        ))
        .style(|s| s.padding(16.0).gap(8.0))
    });
    snapshot(&mut h, "layout");
    // The inactive tab keeps existing but is stashed.
    let b = h.find_text("Content B").unwrap();
    assert!(h.widget(b).ctx().is_stashed());
    h.click_text("Tab B");
    assert!(!h.widget(b).ctx().is_stashed());
}

#[test]
fn virtual_list_builds_only_visible_items() {
    let built = std::rc::Rc::new(std::cell::Cell::new(0));
    let b = built.clone();
    let mut h = Harness::with_size(300, 200, move || {
        virtual_list(
            || 100_000,
            move |i| {
                b.set(b.get() + 1);
                text(format!("Item {i}"))
            },
        )
        .style(|s| s.fill_width().fill_height())
    });
    h.render();
    assert!(h.find_text("Item 0").is_some());
    assert!(h.find_text("Item 99999").is_none());
    assert!(built.get() < 100, "built {} items", built.get());
    snapshot(&mut h, "virtual_list");
}

#[test]
fn canvas_redraws_on_signal_change() {
    use masonry::kurbo::{Circle, Rect};
    let radius = std::cell::Cell::new(None);
    let mut h = Harness::with_size(200, 200, || {
        let r = signal(20.0);
        radius.set(Some(r));
        canvas(move |p, size| {
            p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), rgb(30, 30, 40));
            p.fill(
                Circle::new((size.width / 2.0, size.height / 2.0), r.get()),
                rgb(59, 130, 246),
            )
            .draw();
        })
        .style(|s| s.fill_width().fill_height())
    });
    let r = radius.get().unwrap();
    let before = h.render();
    r.set(60.0);
    let after = h.render();
    let blue = |img: &image::RgbaImage| img.pixels().filter(|p| p[2] > 200 && p[0] < 100).count();
    assert!(
        blue(&after) > blue(&before) * 4,
        "{} vs {}",
        blue(&after),
        blue(&before)
    );
    after
        .save(format!(
            "{}/snapshots/canvas.png",
            env!("CARGO_TARGET_TMPDIR")
        ))
        .ok();
}
