//! MIS-15: the debug overlay.
#![cfg(feature = "debug-overlay")]

use deltaui::debug;
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn app(r: NodeRef, count: Signal<i32>) -> impl View {
    effect(move || {
        let _ = count.get();
    });
    column((
        title("Overlay"),
        button("Save").node_ref(&r),
        text(move || format!("Count {}", count.get())),
    ))
}

fn shot(h: &mut Harness, name: &str) -> image::RgbaImage {
    let img = h.render();
    if let Ok(dir) = std::env::var("DELTAUI_SHOT_DIR") {
        img.save(format!("{dir}/{name}.png")).unwrap();
    }
    img
}

#[test]
fn f12_shows_the_overlay_and_paints_over_the_app() {
    let r = NodeRef::new();
    let count = signal(0);
    let r2 = r.clone();
    let mut h = Harness::with_size(640, 400, move || app(r2.clone(), count));
    h.pump_settled();
    let plain = shot(&mut h, "overlay-off");
    assert!(!debug::overlay_shown());

    h.press_key(NamedKey::F12);
    assert!(debug::overlay_shown());
    let on = shot(&mut h, "overlay-on");
    assert_ne!(plain, on, "the overlay draws nothing");
    let panel = debug::panel_text();
    assert!(panel.contains("deltaui debug"), "{panel}");

    // The node under the pointer, with its style layers and ancestors: the button's padding,
    // not its label.
    let b = r.rect().unwrap();
    h.mouse_move((b.x0 + 3.0, b.y0 + 3.0));
    shot(&mut h, "overlay-hover");
    let panel = debug::panel_text();
    assert!(panel.contains("style: "), "{panel}");
    assert!(panel.contains("background"), "{panel}");
    assert!(panel.contains("Hovered:"), "{panel}");
    h.mouse_move(b.center());
    h.render();
    let panel = debug::panel_text();
    assert!(
        panel.contains("text \"Save\"") && panel.contains("in Button"),
        "{panel}"
    );

    h.press_key(NamedKey::F12);
    assert!(!debug::overlay_shown());
    h.mouse_move((600.0, 390.0));
    assert_eq!(h.render(), plain, "the overlay stays on screen when off");
}

#[test]
fn the_panel_counts_effects_and_rebuilt_scenes_per_frame() {
    let r = NodeRef::new();
    let count = signal(0);
    let r2 = r.clone();
    let mut h = Harness::with_size(640, 400, move || app(r2.clone(), count));
    debug::set_overlay(true);
    h.pump_settled();
    h.render();
    h.render();
    let idle = debug::panel_text();
    assert!(idle.contains("0 effects"), "{idle}");
    assert!(idle.contains("0 scenes built"), "{idle}");

    count.set(1);
    h.render();
    let changed = debug::panel_text();
    assert!(!changed.contains("0 effects"), "{changed}");
    assert!(!changed.contains("0 scenes built"), "{changed}");
    debug::set_overlay(false);
}
