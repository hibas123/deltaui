//! The `ui!` macro.

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn nodes_arguments_children_and_text_interpolation() {
    let mut state = None;
    let mut h = Harness::with_size(360, 200, || {
        let count = signal(1);
        state = Some(count);
        ui! {
            column(align: Align::Start) {
                style { padding: 16.0, gap: 8.0 },
                text("Count: {count}").bold(),
                row {
                    button("−", on_click: move || count.update(|c| *c -= 1)),
                    button("+", on_click: move || count.update(|c| *c += 1)),
                },
                "plain {{text}}",
            }
        }
    });
    let count = state.unwrap();
    assert!(h.find_text("Count: 1").is_some());
    assert!(h.find_text("plain {text}").is_some());
    h.click_text("+");
    h.click_text("+");
    assert_eq!(count.get_untracked(), 3);
    assert!(
        h.find_text("Count: 3").is_some(),
        "interpolation is reactive"
    );
    h.click_text("−");
    assert!(h.find_text("Count: 2").is_some());
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    List,
    Grid,
}

#[test]
fn control_flow() {
    let mut state = None;
    let mut h = Harness::with_size(360, 400, || {
        let n = signal(0i32);
        let mode = signal(Mode::List);
        let items = signal(vec![(1u32, "one"), (2, "two")]);
        state = Some((n, mode, items));
        ui! {
            column {
                if n.get() > 5 {
                    text("big")
                } else if n.get() > 0 {
                    text("small")
                } else {
                    text("zero")
                },
                if n.get() == 3 { text("three!") },
                match mode.get() {
                    Mode::List => text("as list"),
                    Mode::Grid => text("as grid"),
                },
                for (id, name) in items.get(), key = *id {
                    text("{id}: {name}")
                },
            }
        }
    });
    let (n, mode, items) = state.unwrap();
    assert!(h.find_text("zero").is_some() && h.find_text("three!").is_none());
    n.set(3);
    h.pump();
    assert!(h.find_text("small").is_some() && h.find_text("three!").is_some());
    n.set(9);
    h.pump();
    assert!(h.find_text("big").is_some() && h.find_text("small").is_none());
    mode.set(Mode::Grid);
    h.pump();
    assert!(h.find_text("as grid").is_some() && h.find_text("as list").is_none());
    assert!(h.find_text("1: one").is_some() && h.find_text("2: two").is_some());
    items.update(|v| v.push((3, "three")));
    h.pump();
    assert!(h.find_text("3: three").is_some());
}

fn card(children: Children) -> impl View {
    ui! {
        container {
            style { padding: 12.0, background: theme().surface },
            column { ..children }
        }
    }
}

#[test]
fn components_take_children_and_spread() {
    let mut h = Harness::with_size(360, 200, || {
        let extra = vec![text("x1"), text("x2")];
        ui! {
            card {
                text("inside"),
                ..extra,
                { text("from a block") },
            }
        }
    });
    for t in ["inside", "x1", "x2", "from a block"] {
        assert!(h.find_text(t).is_some(), "{t}");
    }
    h.render();
}

#[test]
fn single_child_widgets_take_a_block() {
    let h = Harness::with_size(300, 120, || {
        ui! {
            scroll {
                container { text("only child") },
            }
        }
    });
    assert!(h.find_text("only child").is_some());
}

#[test]
fn style_blocks_have_variants_and_conditions() {
    let mut state = None;
    let mut h = Harness::with_size(300, 120, || {
        let on = signal(false);
        state = Some(on);
        ui! {
            button("go",
                style: {
                    padding_xy: (20.0, 10.0),
                    when(on.get()) { background: rgb(200, 30, 30) },
                    hovered { background: rgb(30, 30, 200) },
                },
            )
        }
    });
    let on = state.unwrap();
    on.set(true);
    h.pump();
    assert!(h.find_text("go").is_some());
    h.render();
}

#[test]
#[should_panic(expected = "exactly one child")]
fn two_children_in_a_single_child_widget_panic_clearly() {
    let _h = Harness::with_size(300, 120, || {
        ui! { container { text("a"), text("b") } }
    });
}

#[test]
fn more_syntax() {
    let mut state = None;
    let mut h = Harness::with_size(360, 300, || {
        let x = signal(1.23456f64);
        let name: Option<&'static str> = Some("opt");
        let on = signal(false);
        state = Some((x, on));
        ui! {
            column {
                // Format specs, escaped braces and expressions inside the braces.
                text("{x:.2} {{literal}} {x.get() + 1.0:.1}"),
                // Named arguments in any order, interpolation inside them.
                button("btn", style: { padding: 4.0 }, tooltip: "value {x:.1}"),
                // An optional view as a block and a match on several values.
                { name.map(text) },
                match (on.get(), x.get() > 1.0) {
                    (true, true) => text("on and big"),
                    (true, false) => text("on"),
                    (false, _) => text("off"),
                },
            }
        }
    });
    let (x, on) = state.unwrap();
    assert!(h.find_text("1.23 {literal} 2.2").is_some());
    assert!(h.find_text("opt").is_some());
    assert!(h.find_text("off").is_some());
    on.set(true);
    h.pump();
    assert!(h.find_text("on and big").is_some());
    x.set(0.5);
    h.pump();
    assert!(h.find_text("on").is_some());
    assert!(h.find_text("0.50 {literal} 1.5").is_some());
}

#[test]
fn for_loop_style_and_ordering_of_late_modifiers() {
    let h = Harness::with_size(360, 300, || {
        ui! {
            column {
                for n in 1..=3, key = *n, style { gap: 2.0 } {
                    text("row {n}")
                },
                // `style` before the widget's own method still works: the wrappers go last.
                button("a",
                    style: { padding: 3.0 },
                    on_click: || {},
                    tooltip: "tip",
                ),
            }
        }
    });
    for t in ["row 1", "row 2", "row 3", "a"] {
        assert!(h.find_text(t).is_some(), "{t}");
    }
}

/// INC-14: `ui!` applies the methods that wrap a view (`ViewExt`) after the widget's own ones; it
/// knows them from a list (`LATE` in `crates/macros/src/ui.rs`). Every `ViewExt` method must be
/// on it, or writing it before a widget method changes the type and that method is not found.
#[test]
fn the_macro_knows_every_wrapping_method() {
    let view = include_str!("../src/view.rs");
    let macro_src = include_str!("../../macros/src/ui.rs");
    let trait_body = view
        .split("pub trait ViewExt")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("ViewExt in view.rs");
    let methods: Vec<&str> = trait_body
        .lines()
        .filter_map(|l| l.trim().strip_prefix("fn "))
        .filter_map(|l| l.split(['(', '<']).next())
        .collect();
    assert!(methods.len() > 10, "found {methods:?}");
    let late = macro_src
        .split("const LATE: &[&str] = &[")
        .nth(1)
        .and_then(|rest| rest.split("];").next())
        .expect("LATE in ui.rs");
    let missing: Vec<&&str> = methods
        .iter()
        .filter(|m| !late.contains(&format!("\"{m}\"")))
        .collect();
    assert!(
        missing.is_empty(),
        "add to LATE in crates/macros/src/ui.rs: {missing:?}"
    );
}

/// A wrapping method written before a widget method still finds it.
#[test]
fn wrapping_methods_can_come_before_widget_methods() {
    let h = Harness::with_size(300, 100, || {
        ui! {
            column {
                button("A").keep_focus().accessible_name("first").on_click(|| {}),
                button("B").flex_equal(1.0).on_click(|| {}),
            }
        }
    });
    assert!(h.find_text("A").is_some() && h.find_text("B").is_some());
}
