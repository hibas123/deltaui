//! The extended widget set, driven headlessly.

use deltaui::prelude::*;
use deltaui::testing::Harness;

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
            dropdown(
                fruit,
                DropdownOption::indexed(["Apple", "Banana", "Cherry"]),
            ),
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
    let switch_id = h.find_role(accesskit::Role::Switch)[0];
    h.click(switch_id);
    assert!(wifi.get_untracked());
    h.run_script("input:1;end;type: and 2");
    assert_eq!(notes.get_untracked(), "line 1 and 2");

    // Signal → widget.
    volume.set(0.75);
    fruit.set(2);
    count.set(7);
    h.pump();
    assert_eq!(h.find_role(accesskit::Role::Slider).len(), 1);
    assert_eq!(h.find_role(accesskit::Role::ProgressIndicator).len(), 1);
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
    // The inactive tab isn't shown.
    assert!(h.find_text("Content B").is_none());
    h.click_text("Tab B");
    assert!(h.find_text("Content B").is_some());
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
    use kurbo::{Circle, Rect};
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

#[test]
fn a_group_checkbox_shows_the_box_state_and_sets_everything() {
    let mut items = None;
    let mut h = Harness::with_size(400, 300, || {
        let boxes = [signal(false), signal(false), signal(false)];
        items = Some(boxes);
        column((
            checkbox_group(boxes, "All"),
            checkbox(boxes[0], "One"),
            checkbox(boxes[1], "Two"),
            checkbox(boxes[2], "Three"),
        ))
    });
    let [one, two, three] = items.unwrap();
    // [all, one, two, three], in the order they are shown.
    let boxes = h.find_role(accesskit::Role::CheckBox);
    let state = |h: &Harness, i: usize| h.widget(boxes[i]).get_debug_text().unwrap();
    let states = |h: &Harness| (0..4).map(|i| state(h, i)).collect::<Vec<_>>();

    assert_eq!(states(&h), ["[ ]", "[ ]", "[ ]", "[ ]"]);

    // Some checked: the group shows the box state.
    one.set(true);
    h.pump();
    assert_eq!(states(&h), ["[-]", "[X]", "[ ]", "[ ]"]);
    two.set(true);
    h.pump();
    assert_eq!(states(&h), ["[-]", "[X]", "[X]", "[ ]"]);

    // All checked: the group is checked.
    three.set(true);
    h.pump();
    assert_eq!(states(&h), ["[X]", "[X]", "[X]", "[X]"]);

    // Unchecking one goes back to the box state.
    two.set(false);
    h.pump();
    assert_eq!(states(&h), ["[-]", "[X]", "[ ]", "[X]"]);

    // Clicking the group while it is in the box state checks everything...
    h.click(boxes[0]);
    h.pump();
    assert!(one.get_untracked() && two.get_untracked() && three.get_untracked());
    assert_eq!(states(&h), ["[X]", "[X]", "[X]", "[X]"]);

    // ...and clicking it when everything is checked unchecks everything.
    h.click(boxes[0]);
    h.pump();
    assert!(!one.get_untracked() && !two.get_untracked() && !three.get_untracked());
    assert_eq!(states(&h), ["[ ]", "[ ]", "[ ]", "[ ]"]);

    // A child can be clicked as usual.
    h.click(boxes[2]);
    h.pump();
    assert_eq!(states(&h), ["[-]", "[ ]", "[X]", "[ ]"]);
}

#[test]
fn the_box_state_can_be_driven_by_any_condition() {
    let mut mixed = None;
    let mut h = Harness::with_size(300, 200, || {
        let on = signal(true);
        mixed = Some(on);
        checkbox(signal(false), "Some").indeterminate(move || on.get())
    });
    let id = h.find_role(accesskit::Role::CheckBox)[0];
    assert_eq!(
        h.widget(id).get_debug_text().as_deref(),
        Some("[-]"),
        "it starts in the box state"
    );
    mixed.unwrap().set(false);
    h.pump();
    assert_eq!(h.widget(id).get_debug_text().as_deref(), Some("[ ]"));
}

#[test]
fn multi_select_edits_a_set_over_dynamic_options() {
    use std::collections::BTreeSet;
    let mut state = None;
    let mut h = Harness::with_size(300, 300, || {
        let selected = signal(BTreeSet::from([2]));
        let options = signal(vec![(1, "one".to_string()), (2, "two".to_string())]);
        state = Some((selected, options));
        multi_select(selected, move || options.get())
    });
    let (selected, options) = state.unwrap();
    h.pump();
    h.click_text("one");
    h.pump();
    assert_eq!(selected.get(), BTreeSet::from([1, 2]));
    h.click_text("two");
    h.pump();
    assert_eq!(selected.get(), BTreeSet::from([1]));
    // Set from outside: the boxes follow; a new option appears unchecked.
    selected.set(BTreeSet::from([3]));
    options.set(vec![(1, "one".into()), (3, "three".into())]);
    h.pump();
    h.click_text("one");
    h.pump();
    assert_eq!(selected.get(), BTreeSet::from([1, 3]));
}

#[test]
fn badge_text_changes_more_than_once_between_frames() {
    let count = std::cell::Cell::new(None);
    let mut h = Harness::with_size(200, 100, || {
        let n = signal(1u32);
        count.set(Some(n));
        badge(move || n.get().to_string())
    });
    let n = count.get().unwrap();
    // Two changes before the tree catches up used to replace the label twice and panic.
    n.set(2);
    n.set(3);
    h.pump();
    assert!(h.find_text("3").is_some());
    n.set(4);
    h.pump();
    assert!(h.find_text("4").is_some());
}

#[test]
fn pagination_spans_its_container_whichever_pages_show() {
    let mut p = None;
    let mut h = Harness::with_size(500, 200, || {
        let page = signal(1usize);
        p = Some(page);
        column((pagination(page, || 12),)).style(|s| s.width(400.0))
    });
    let page = p.unwrap();
    let buttons = |h: &Harness| {
        let mut b: Vec<_> = h
            .find_role(deltaui::accesskit::Role::Button)
            .into_iter()
            .map(|id| h.rect_of(id))
            .collect();
        b.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        b
    };
    for current in [1, 6, 12] {
        page.set(current);
        h.pump();
        let b = buttons(&h);
        assert_eq!(
            b.first().unwrap().x0,
            0.0,
            "previous at the left edge (page {current})"
        );
        assert_eq!(
            b.last().unwrap().x1,
            400.0,
            "next at the right edge (page {current})"
        );
    }
}

#[test]
fn disabling_the_focused_button_with_a_tooltip_moves_the_focus_away() {
    let mut s = None;
    let mut h = Harness::with_size(300, 120, || {
        let left = signal(1u32);
        s = Some(left);
        column((button("Use one")
            .on_click(move || left.update(|l| *l -= 1))
            .disabled(move || left.get() == 0)
            .tooltip("Uses one up"),))
    });
    let left = s.unwrap();
    // The click focuses the button and disables it: the focus leaves it (this panicked when
    // the tooltip's focus handler ran while the tree was still borrowed).
    h.click_text("Use one");
    assert_eq!(left.get_untracked(), 0);
    assert!(h.is_disabled(h.find_text("Use one").unwrap()));
    assert_eq!(h.focused(), None);
}
