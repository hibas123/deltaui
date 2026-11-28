//! Tabs and toasts.

use std::time::Duration;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::ui_events::keyboard::{Modifiers, NamedKey};

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

fn focused_text(h: &Harness) -> String {
    h.focused()
        .map(|id| h.texts(id).join(" "))
        .unwrap_or_default()
}

#[test]
fn tabs_switch_build_lazily_and_keep_state() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Tabs {
        General,
        Network,
        About,
    }
    let mut state = None;
    let mut h = Harness::with_size(420, 240, || {
        let tab = signal(Tabs::General);
        let built = signal(Vec::<&str>::new());
        state = Some((tab, built));
        tabs(tab)
            .tab(Tabs::General, "General", move || {
                built.update(|b| b.push("general"));
                let name = signal(String::new());
                column((text("General settings"), text_input(name)))
            })
            .tab(Tabs::Network, "Network", move || {
                built.update(|b| b.push("network"));
                text("Network settings")
            })
            .tab(Tabs::About, "About", move || {
                built.update(|b| b.push("about"));
                text("About this app")
            })
            .style(|s| s.padding(12.0))
    });
    let (tab, built) = state.unwrap();
    assert_eq!(
        built.get_untracked(),
        ["general"],
        "only the shown tab is built"
    );
    snapshot(&mut h, "tabs");

    h.run_script("input:0;type:Ada");
    h.click_text("Network");
    assert_eq!(tab.get_untracked(), Tabs::Network);
    assert!(h.find_text("Network settings").is_some());
    assert_eq!(built.get_untracked(), ["general", "network"]);

    // Back: the first tab kept its input and wasn't rebuilt.
    h.click_text("General");
    assert_eq!(built.get_untracked(), ["general", "network"]);
    let input = h.inputs()[0];
    assert_eq!(h.input_text(input), "Ada");

    // Keyboard: arrows move selection and focus, wrapping around.
    let general = h.find_text("General").unwrap();
    h.click(general);
    h.press_key(NamedKey::ArrowLeft);
    assert_eq!(tab.get_untracked(), Tabs::About);
    assert_eq!(focused_text(&h), "About");
    h.press_key(NamedKey::ArrowRight);
    assert_eq!(tab.get_untracked(), Tabs::General);
    h.press_key(NamedKey::End);
    assert_eq!(tab.get_untracked(), Tabs::About);
    assert!(h.find_text("About this app").is_some());

    // Setting the signal from outside switches too.
    tab.set(Tabs::Network);
    h.pump();
    assert!(h.find_text("Network settings").is_some());
}

#[test]
fn toasts_show_stack_and_expire() {
    let mut undone = None;
    let mut h = Harness::with_size(480, 320, || {
        let u = signal(false);
        undone = Some(u);
        column((
            button("Save").on_click(|| toast("Saved")),
            button("Delete").on_click(move || {
                toast(
                    Toast::new("3 files deleted")
                        .action("Undo", move || u.set(true))
                        .duration(Duration::from_millis(300)),
                )
            }),
            button("Fail").on_click(|| toast(Toast::error("Couldn't reach the server"))),
        ))
        .style(|s| s.padding(16.0).gap(8.0))
    });
    h.click_text("Save");
    h.click_text("Fail");
    assert!(h.find_text("Saved").is_some());
    assert!(h.find_text("Couldn't reach the server").is_some());
    snapshot(&mut h, "toasts");

    // Toasts sit at the bottom center, newest last.
    let saved = h.find_text("Saved").unwrap();
    let error = h.find_text("Couldn't reach the server").unwrap();
    let y = |h: &Harness, id| (h.widget(id).ctx().window_transform() * kurbo::Point::ORIGIN).y;
    assert!(y(&h, saved) < y(&h, error));
    assert!(y(&h, error) > 200.0);

    // The action runs and closes the toast.
    h.click_text("Delete");
    h.click_text("Undo");
    assert!(undone.unwrap().get_untracked());
    assert!(h.find_text("3 files deleted").is_none());

    // It expires on its own; hovering keeps it.
    h.click_text("Delete");
    let message = h.find_text("3 files deleted").unwrap();
    h.hover(message);
    h.animate(500);
    assert!(
        h.find_text("3 files deleted").is_some(),
        "kept while hovered"
    );
    h.mouse_move((5.0, 5.0));
    h.pump_until(Duration::from_secs(4), |h| {
        h.find_text("3 files deleted").is_none()
    });

    // The close button.
    let close_buttons = h.find_role(accesskit::Role::Button).len();
    assert!(close_buttons > 3);
}

#[test]
fn at_most_four_toasts() {
    let mut h = Harness::new(|| {
        let n = signal(0);
        // At the top: the toasts stack up from the bottom.
        column((
            button("More").on_click(move || {
                n.update(|n| *n += 1);
                toast(format!("Toast {}", n.get_untracked()))
            }),
            spacer(),
        ))
        .style(|s| s.fill_height())
    });
    for _ in 0..6 {
        h.click_text("More");
    }
    assert!(h.find_text("Toast 1").is_none());
    assert!(h.find_text("Toast 2").is_none());
    assert!(h.find_text("Toast 3").is_some());
    assert!(h.find_text("Toast 6").is_some());
}

#[test]
fn dynamic_tabs_open_close_reorder_and_keep_state() {
    let mut state = None;
    let mut h = Harness::with_size(520, 260, || {
        let docs = signal(vec![(1u32, "one.txt"), (2, "two.txt"), (3, "three.txt")]);
        let current = signal(Some(1u32));
        let next = StoredValue::new(4u32);
        state = Some((docs, current));
        dynamic_tabs(
            move || docs.get(),
            |d: &(u32, &'static str)| d.0,
            |d: &(u32, &'static str)| d.1.to_string(),
            |d: (u32, &'static str)| {
                let note = signal(String::new());
                column((text(format!("Editing {}", d.1)), text_input(note)))
            },
            current,
        )
        .on_close(move |id| docs.update(|v| v.retain(|d| d.0 != id)))
        .on_add(move || {
            let id = next.update_value(|n| {
                *n += 1;
                *n - 1
            });
            docs.update(|v| v.push((id, "new.txt")));
            current.set(Some(id));
        })
        .on_reorder(move |from, to| {
            docs.update(|v| {
                let d = v.remove(from);
                v.insert(to, d);
            })
        })
        .style(|s| s.padding(12.0))
    });
    let (docs, current) = state.unwrap();
    assert!(h.find_text("Editing one.txt").is_some());
    snapshot(&mut h, "dynamic_tabs");

    // State survives switching.
    h.run_script("input:0;type:draft");
    h.click_text("two.txt");
    assert_eq!(current.get_untracked(), Some(2));
    assert!(h.find_text("Editing two.txt").is_some());
    h.click_text("one.txt");
    let inputs = h.inputs();
    let visible: Vec<String> = inputs
        .iter()
        .filter(|id| !h.widget(**id).ctx().is_stashed())
        .map(|id| h.input_text(*id))
        .collect();
    assert_eq!(visible, ["draft"], "the first tab kept its input");

    // Closing the selected tab selects its neighbor.
    let close = h.icons()[0];
    h.click(close);
    assert_eq!(docs.get_untracked().len(), 2);
    assert_eq!(current.get_untracked(), Some(2));
    assert!(h.find_text("Editing two.txt").is_some());

    // Adding.
    h.click_text("+");
    assert_eq!(current.get_untracked(), Some(4));
    assert!(h.find_text("Editing new.txt").is_some());

    // Dragging "new.txt" onto "two.txt" moves it to the front.
    let center = |h: &Harness, label: &str| {
        let id = h.find_text(label).unwrap();
        let w = h.widget(id);
        w.ctx().window_transform() * w.ctx().border_box().center()
    };
    let (from, to) = (center(&h, "new.txt"), center(&h, "two.txt"));
    h.drag(from, to, 8);
    let order: Vec<u32> = docs.get_untracked().iter().map(|d| d.0).collect();
    assert_eq!(order, [4, 2, 3]);
}

#[test]
fn an_action_toasts_its_result() {
    let mut h = Harness::with_size(480, 320, || {
        let save = action(|fail: bool| async move {
            if fail {
                Err("Disk full".to_string())
            } else {
                Ok(1)
            }
        })
        .toast("Saved");
        column((
            button("Save").on_click(move || save.dispatch(false)),
            button("Fail").on_click(move || save.dispatch(true)),
        ))
    });
    h.click_text("Save");
    h.pump();
    assert!(h.find_text("Saved").is_some());
    h.click_text("Fail");
    h.pump();
    assert!(h.find_text("Disk full").is_some());
}

#[test]
fn a_dynamic_tabs_title_follows_its_signals() {
    let title = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = title.clone();
    let mut h = deltaui::testing::Harness::with_size(400, 300, move || {
        let name = deltaui::prelude::signal(String::from("shell"));
        out.set(Some(name));
        deltaui::dynamic_tabs(
            || vec![1u32],
            |id: &u32| *id,
            move |_: &u32| name.get(),
            |_: u32| deltaui::prelude::text("content"),
            deltaui::prelude::signal(Some(1)),
        )
    });
    assert!(h.find_text("shell").is_some());
    title.get().unwrap().set("editor".to_owned());
    h.pump();
    assert!(h.find_text("editor").is_some());
}

#[test]
fn a_dynamic_tabs_icon_stands_before_the_title_and_follows_its_signals() {
    use deltaui::Icon;

    let mut state = None;
    let mut h = Harness::with_size(400, 200, || {
        let found = signal(false);
        state = Some(found);
        deltaui::dynamic_tabs(
            || vec![1u32],
            |id: &u32| *id,
            |_: &u32| "shell".to_string(),
            |_: u32| text("content"),
            signal(Some(1)),
        )
        .icon(move |_| if found.get() { Icon::Search } else { Icon::Eye })
    });
    let found = state.unwrap();
    let icons = h.icons();
    assert_eq!(icons.len(), 1);
    let title = h.find_text("shell").unwrap();
    let (icon, title) = (h.rect_of(icons[0]), h.rect_of(title));
    assert!(icon.x1 <= title.x0, "{icon:?} {title:?}");
    assert!(
        (icon.center().y - title.center().y).abs() <= 1.0,
        "{icon:?} {title:?}"
    );
    let before = h.render();
    snapshot(&mut h, "dynamic_tabs_icon");

    found.set(true);
    h.pump();
    assert_eq!(h.icons(), icons, "the same node is drawn anew");
    assert_ne!(h.render(), before);
}

#[test]
fn the_selected_tab_is_scrolled_to() {
    let mut s = None;
    let mut h = Harness::with_size(300, 200, || {
        let items = signal((0..3).collect::<Vec<u32>>());
        let selected = signal(Some(0));
        s = Some((items, selected));
        dynamic_tabs(
            move || items.get(),
            |i: &u32| *i,
            |i: &u32| format!("Document {i}"),
            |i: u32| text(format!("content {i}")),
            selected,
        )
    });
    let (items, selected) = s.unwrap();
    let inside = |h: &mut Harness, title: &str| {
        h.render();
        let tab = h.find_text(title).unwrap();
        let rect = h.rect_of(tab);
        rect.x0 >= 0.0 && rect.x1 <= 300.0
    };
    // New tabs beyond the end, each shown as it is added.
    for i in 3..12 {
        items.update(|all| all.push(i));
        selected.set(Some(i));
        h.pump();
        assert!(inside(&mut h, &format!("Document {i}")), "tab {i}");
    }
    assert!(!inside(&mut h, "Document 0"));
    // And back to one at the start, selected by the app.
    selected.set(Some(1));
    h.pump();
    assert!(inside(&mut h, "Document 1"));
    snapshot(&mut h, "tabs_scrolled");
}

#[test]
fn compact_tabs_are_lower() {
    let content_top = |compact: bool| {
        let mut h = Harness::with_size(400, 200, move || {
            let tabs = dynamic_tabs(
                || vec![1u32],
                |i: &u32| *i,
                |i: &u32| format!("Document {i}"),
                |_| text("content"),
                signal(Some(1)),
            )
            .on_close(|_| {});
            if compact { tabs.compact() } else { tabs }.style(|s| s.gap(0.0))
        });
        h.render();
        let content = h.find_text("content").unwrap();
        snapshot(&mut h, &format!("tabs_compact_{compact}"));
        h.rect_of(content).y0
    };
    let (usual, compact) = (content_top(false), content_top(true));
    eprintln!("content starts at {usual} and {compact}");
    assert!(compact <= usual - 14.0, "{usual} {compact}");
}

#[test]
fn shift_enter_can_differ_from_enter_in_a_single_line_field() {
    let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (a, b) = (said.clone(), said.clone());
    let mut h = Harness::new(move || {
        text_input(signal(String::new()))
            .autofocus()
            .on_submit(move |_| a.borrow_mut().push("enter"))
            .on_shift_enter(move || b.borrow_mut().push("shift"))
    });
    h.pump();
    h.press_key(NamedKey::Enter);
    h.press_key_with(NamedKey::Enter, Modifiers::SHIFT);
    assert_eq!(*said.borrow(), ["enter", "shift"]);
}

#[test]
fn a_dragged_tab_can_be_dropped_elsewhere_also_on_zones_shown_only_then() {
    let dropped = signal(None::<u32>);
    let moved = std::rc::Rc::new(std::cell::Cell::new(0));
    let moves = moved.clone();
    let mut h = Harness::with_size(520, 300, move || {
        let docs = signal(vec![(1u32, "one.txt"), (2, "two.txt")]);
        column((
            dynamic_tabs(
                move || docs.get(),
                |d: &(u32, &'static str)| d.0,
                |d: &(u32, &'static str)| d.1.to_string(),
                |d: (u32, &'static str)| text(format!("Editing {}", d.1)),
                signal(Some(1u32)),
            )
            .on_reorder(move |_, _| moves.set(moves.get() + 1)),
            // Only there while a tab is on its way.
            show(
                move || dragged::<DraggedTab<u32>>().is_some(),
                move || {
                    text("drop here")
                        .style(|s| s.height(80.0).width(300.0))
                        .drop_target(move |tab: DraggedTab<u32>| dropped.set(Some(tab.key)))
                },
            ),
        ))
    });
    h.render();
    assert!(h.find_text("drop here").is_none());
    let two = h.find_text("two.txt").unwrap();
    let from = h.rect_of(two).center();
    h.mouse_move(from);
    h.mouse_down();
    h.mouse_move((from.x, from.y + 40.0));
    h.mouse_move((from.x, from.y + 60.0));
    h.render();
    // Its title follows the pointer, so it is there twice.
    let titles = h.all_texts().iter().filter(|t| *t == "two.txt").count();
    assert_eq!(titles, 2);
    let zone = h.find_text("drop here").unwrap();
    let to = h.rect_of(zone).center();
    h.mouse_move(to);
    h.mouse_up();
    h.pump();
    h.render();
    assert_eq!(untrack(|| dropped.get()), Some(2));
    assert_eq!(moved.get(), 0);
    assert!(h.find_text("drop here").is_none());
}

#[test]
fn tabs_of_a_fixed_width_are_all_that_wide() {
    let mut names = None;
    let mut h = Harness::with_size(520, 200, || {
        let docs = signal(vec![
            (1u32, "a".to_string()),
            (
                2,
                "a name far too long for the room there is in a tab".to_string(),
            ),
            (3, "three.txt".to_string()),
            (4, "four.txt".to_string()),
        ]);
        names = Some(docs);
        dynamic_tabs(
            move || docs.get(),
            |d: &(u32, String)| d.0,
            |d: &(u32, String)| d.1.clone(),
            |_| text("content"),
            signal(Some(1u32)),
        )
        .tab_width(160.0)
        .on_close(|_| {})
    });
    h.render();
    let tabs = |h: &mut Harness| -> Vec<deltaui::kurbo::Rect> {
        h.render();
        let all = h.find_role(accesskit::Role::Tab);
        all.into_iter().map(|id| h.rect_of(id)).collect()
    };
    let check = |h: &mut Harness| {
        let rects = tabs(h);
        assert_eq!(rects.len(), 4);
        for (at, rect) in rects.iter().enumerate() {
            assert!((rect.width() - 160.0).abs() < 0.5, "{at}: {rect:?}");
        }
        // Each close button is inside its tab, at its end.
        let closes = h.find_role(accesskit::Role::Button);
        assert_eq!(closes.len(), 4);
        for (tab, close) in rects.iter().zip(closes) {
            let close = h.rect_of(close);
            assert!(
                close.x1 <= tab.x1 && close.x1 > tab.x1 - 16.0,
                "{close:?} in {tab:?}"
            );
        }
    };
    check(&mut h);
    snapshot(&mut h, "tabs-fixed-width");
    // A title that changes changes no width.
    names
        .unwrap()
        .update(|d| d[0].1 = "now this one is long as well".into());
    h.pump();
    check(&mut h);
}

#[test]
fn the_tab_strip_takes_other_drags_and_shows_the_tab_they_are_held_over() {
    #[derive(Clone)]
    struct Part;
    let got = signal(Vec::<usize>::new());
    let mut state = None;
    let mut h = Harness::with_size(520, 300, || {
        let docs = signal(vec![(1u32, "one.txt"), (2, "two.txt")]);
        let shown = signal(Some(1u32));
        let drops = signal(0);
        state = Some((shown, drops));
        dynamic_tabs(
            move || docs.get(),
            |d: &(u32, &'static str)| d.0,
            |d: &(u32, &'static str)| d.1.to_string(),
            // What is dragged is part of the first tab's content.
            move |d: (u32, &'static str)| {
                if d.0 == 1 {
                    column((text("a part").draggable(|| Part),)).into_any()
                } else {
                    column((text("take it here")
                        .style(|s| s.height(60.0).width(300.0))
                        .drop_target(move |_: Part| drops.update(|n| *n += 1)),))
                    .into_any()
                }
            },
            shown,
        )
        .on_drop_into_strip(move |_: Part, at| got.update(|g| g.push(at)))
    });
    let (shown, drops) = state.unwrap();
    h.render();
    let pick_up = |h: &mut Harness| {
        let part = h.find_text("a part").unwrap();
        let from = h.rect_of(part).center();
        h.mouse_move(from);
        h.mouse_down();
        h.mouse_move((from.x, from.y + 30.0));
    };
    let middle = |h: &mut Harness, title: &str| {
        let node = h.find_text(title).unwrap();
        h.rect_of(node).center()
    };

    // Onto a tab: before it. Beside the tabs: after them.
    pick_up(&mut h);
    let two = middle(&mut h, "two.txt");
    h.mouse_move(two);
    h.mouse_up();
    h.pump();
    h.render();
    pick_up(&mut h);
    h.mouse_move((500.0, two.y));
    h.mouse_up();
    h.pump();
    h.render();
    assert_eq!(untrack(|| got.get()), [1, 2]);
    assert_eq!(untrack(|| shown.get()), Some(1), "let go at once");

    // Passing over a tab does nothing, holding it there shows it.
    pick_up(&mut h);
    h.mouse_move(two);
    h.pump();
    deltaui::reactive::advance_clock(Duration::from_millis(300));
    h.pump();
    h.mouse_move((500.0, 200.0));
    deltaui::reactive::advance_clock(Duration::from_millis(900));
    h.pump();
    assert_eq!(untrack(|| shown.get()), Some(1));
    h.mouse_move(two);
    h.pump();
    deltaui::reactive::advance_clock(Duration::from_millis(900));
    h.pump();
    h.render();
    assert_eq!(untrack(|| shown.get()), Some(2));
    // The drag goes on, though where it started is hidden now.
    let there = middle(&mut h, "take it here");
    h.mouse_move(there);
    h.mouse_up();
    h.pump();
    h.render();
    assert_eq!(untrack(|| drops.get()), 1);
    assert!(!untrack(is_dragging));
    assert_eq!(untrack(|| got.get()), [1, 2]);
}

#[test]
fn a_drag_ends_when_its_source_goes_away() {
    let mut state = None;
    let mut h = Harness::with_size(300, 200, || {
        let there = signal(true);
        state = Some(there);
        column((show(
            move || there.get(),
            || {
                text("going")
                    .draggable(|| 7u32)
                    .drag_preview(|| text("on its way"))
            },
        ),))
    });
    let there = state.unwrap();
    h.render();
    let node = h.find_text("going").unwrap();
    let from = h.rect_of(node).center();
    h.mouse_move(from);
    h.mouse_down();
    h.mouse_move((from.x + 40.0, from.y + 40.0));
    h.render();
    assert!(h.find_text("on its way").is_some());
    there.set(false);
    h.pump();
    h.render();
    assert!(!untrack(is_dragging));
    assert!(h.find_text("on its way").is_none());
    h.mouse_up();
    h.pump();
}
