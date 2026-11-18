//! Transitions (MIS-09): states and style changes move instead of snapping, nodes come in and
//! go out, and nothing moves under reduced motion.

use deltaui::prelude::*;
use deltaui::properties::Background;
use deltaui::testing::Harness;
use deltaui::{AnyView, NodeId, kurbo};
use deltaui::{Transition, set_reduced_motion};

/// Long and linear, so the real time a test takes (the test clock runs with it) hardly counts.
const SLOW: Transition = Transition::new(
    std::time::Duration::from_millis(1000),
    deltaui::reactive::Easing::Linear,
);

const OFF: Color = Color::from_rgb8(0, 0, 0);
const ON: Color = Color::from_rgb8(200, 100, 0);

fn red(h: &Harness, id: NodeId) -> f32 {
    match h.property::<Background>(id) {
        Background::Color(c) => c.components[0],
        _ => panic!("not a color"),
    }
}

fn hover_box() -> (Harness, NodeId) {
    let mut id = None;
    let h = Harness::new(|| {
        let b = container(text("hover me"))
            .style(|s| {
                s.size(120.0, 40.0)
                    .background(OFF)
                    .when_hovered(|s| s.background(ON))
                    .transition(SLOW)
            })
            .build();
        id = Some(b.id());
        column(b)
    });
    (h, id.unwrap())
}

#[test]
fn a_hover_fades_to_its_color() {
    let (mut h, b) = hover_box();
    h.set_motion(true);
    h.render();
    h.hover(b);
    assert!(red(&h, b) < 0.1, "starts where it was");
    h.animate(500);
    let mid = red(&h, b);
    assert!(mid > 0.3 && mid < 0.5, "on the way: {mid}");
    h.animate(600);
    assert!((red(&h, b) - 200.0 / 255.0).abs() < 1e-4, "arrived");
    // The frame shows it too, at the bottom right where no glyph reaches whatever the font.
    let img = h.render();
    let at = h.widget(b).window_transform() * kurbo::Point::new(116.0, 36.0);
    assert_eq!(img.get_pixel(at.x as u32, at.y as u32).0[0], 200);
}

#[test]
fn reduced_motion_snaps() {
    let (mut h, b) = hover_box();
    h.render();
    h.hover(b);
    assert!((red(&h, b) - 200.0 / 255.0).abs() < 1e-4);
    h.set_motion(true);
    set_reduced_motion(true);
    h.render();
    h.mouse_move((400.0, 380.0));
    assert_eq!(red(&h, b), 0.0);
}

#[test]
fn a_style_change_moves_with_its_transition() {
    let on = signal(false);
    let mut id = None;
    let mut h = Harness::new(|| {
        let b = container(empty())
            .style(move |s| {
                s.size(40.0, 40.0)
                    .background(if on.get() { ON } else { OFF })
                    .transition(SLOW)
            })
            .build();
        id = Some(b.id());
        column(b)
    });
    let b = id.unwrap();
    h.set_motion(true);
    h.render();
    on.set(true);
    h.pump();
    assert!(red(&h, b) < 0.1);
    h.animate(1100);
    assert!((red(&h, b) - 200.0 / 255.0).abs() < 1e-4);
}

#[test]
fn transition_none_turns_the_default_off() {
    let mut id = None;
    let mut h = Harness::new(|| {
        let b = container(empty())
            .style(|s| {
                s.size(40.0, 40.0)
                    .background(OFF)
                    .when_hovered(|s| s.background(ON))
                    .transition(Transition::NONE)
            })
            .build();
        id = Some(b.id());
        column(b)
    });
    let b = id.unwrap();
    h.set_motion(true);
    h.render();
    h.hover(b);
    assert!((red(&h, b) - 200.0 / 255.0).abs() < 1e-4);
}

#[test]
fn states_use_the_theme_default() {
    let mut id = None;
    let mut h = Harness::new(|| {
        let b = container(empty())
            .style(|s| {
                s.size(40.0, 40.0)
                    .background(OFF)
                    .when_hovered(|s| s.background(ON))
            })
            .build();
        id = Some(b.id());
        column(b)
    });
    let b = id.unwrap();
    h.set_motion(true);
    h.render();
    h.hover(b);
    assert!(red(&h, b) < 0.6, "not there at once");
    h.animate(theme().motion.state.duration.as_millis() as u64 + 20);
    assert!((red(&h, b) - 200.0 / 255.0).abs() < 1e-4);
}

#[test]
fn shown_content_fades_in_and_out() {
    let open = signal(false);
    let shown = std::rc::Rc::new(std::cell::Cell::new(None));
    let s2 = shown.clone();
    let mut h = Harness::with_size(200, 100, move || {
        column(show(
            move || open.get(),
            move || {
                let c = container(text("hello"))
                    .style(|s| s.size(100.0, 50.0).background(ON).fade().transition(SLOW))
                    .build();
                s2.set(Some(c.id()));
                c
            },
        ))
    });
    h.set_motion(true);
    h.render();
    open.set(true);
    h.pump();
    let card = shown.get().unwrap();
    assert!(h.opacity(card) < 0.1, "comes in from its enter look");
    h.animate(500);
    let o = h.opacity(card);
    assert!(o > 0.4 && o < 0.7, "on the way: {o}");
    h.animate(600);
    assert_eq!(h.opacity(card), 1.0);
    h.render();

    open.set(false);
    h.pump();
    assert!(h.find_text("hello").is_none(), "gone from the tree at once");
    let img = h.render();
    assert!(
        img.get_pixel(5, 5).0[0] > 150,
        "still painted while it fades"
    );
    h.animate(1100);
    h.render();
    let img = h.render();
    assert_ne!(img.get_pixel(5, 5).0[0], 200, "gone once it faded out");
}

#[test]
fn without_motion_removal_is_immediate() {
    let open = signal(true);
    let mut h = Harness::with_size(200, 100, move || {
        column(show(
            move || open.get(),
            || container(text("hello")).style(|s| s.size(100.0, 50.0).background(ON).fade()),
        ))
    });
    h.render();
    open.set(false);
    h.pump();
    let img = h.render();
    assert_ne!(img.get_pixel(5, 5).0[0], 200);
}

#[test]
fn removed_rows_fade_out_where_they_were() {
    let items = signal(vec![1, 2, 3]);
    let mut h = Harness::with_size(200, 200, move || {
        column(for_each(
            move || items.get(),
            |i| *i,
            |i| {
                container(text(format!("row {i}"))).style(move |s| {
                    s.size(100.0, 30.0)
                        .background(if i == 2 { ON } else { OFF })
                        .fade()
                        .transition(SLOW)
                })
            },
        ))
        .style(|s| s.gap(0.0))
    });
    h.set_motion(true);
    h.animate(1100);
    h.render();
    let row2 = h.find_text("row 2").unwrap();
    let at = h.widget(row2).window_transform() * kurbo::Point::new(0.0, 0.0);
    let y = at.y as u32;
    items.set(vec![1, 3]);
    h.pump();
    assert!(h.find_text("row 2").is_none());
    // Row 3 took its place at once; the ghost of row 2 is painted over it while it fades.
    assert_eq!(
        h.widget(h.find_text("row 3").unwrap()).window_transform() * kurbo::Point::ZERO,
        at
    );
    let img = h.render();
    assert!(img.get_pixel(95, y + 2).0[0] > 150, "row 2 still there");
    h.animate(1100);
    h.render();
    let img = h.render();
    assert!(img.get_pixel(95, y + 2).0[0] < 50, "row 2 gone");
}

/// Runs `change` with motion on or off and tells whether the frame right after it differs from
/// the frame once everything settled (it moved) .
fn moves(
    motion: bool,
    build: impl FnOnce() -> AnyView + 'static,
    change: impl Fn(&mut Harness),
) -> bool {
    let mut h = Harness::with_size(320, 240, build);
    h.set_motion(motion);
    h.animate(1000);
    h.render();
    change(&mut h);
    let first = h.render();
    h.animate(1000);
    h.render();
    let last = h.render();
    first != last
}

/// The built-in widgets move by default and snap under reduced motion (the phase 5 exit
/// criterion).
#[test]
fn built_in_widgets_move_unless_motion_is_reduced() {
    type Case = (&'static str, fn() -> AnyView, fn(&mut Harness));
    let cases: [Case; 6] = [
        (
            "switch",
            || switch(signal(false)).into_any(),
            |h| h.click(h.find_role(deltaui::accesskit::Role::Switch)[0]),
        ),
        (
            "checkbox",
            || checkbox(signal(false), "Check").into_any(),
            |h| h.click(h.find_text("Check").unwrap()),
        ),
        (
            "radio",
            || radio_group(signal(0), [(0, "A"), (1, "B")]).into_any(),
            |h| h.click(h.find_text("B").unwrap()),
        ),
        (
            "button hover",
            || button("Hover").into_any(),
            |h| h.hover(h.find_text("Hover").unwrap()),
        ),
        (
            "modal",
            || {
                let open = signal(false);
                column((
                    button("Open").on_click(move || open.set(true)),
                    modal(open, || card(text("Dialog"))),
                ))
                .into_any()
            },
            |h| h.click(h.find_text("Open").unwrap()),
        ),
        (
            "collapsible",
            || collapsible("Section", text("Body")).into_any(),
            |h| h.click(h.find_text("Section").unwrap()),
        ),
    ];
    for (name, build, change) in cases {
        assert!(moves(true, build, change), "{name} moves");
        assert!(
            !moves(false, build, change),
            "{name} snaps under reduced motion"
        );
    }
}
