//! Every page of the gallery fits a phone-sized window.

use deltaui::persist::persisted;
use deltaui::testing::Harness;

const PAGES: &[&str] = &[
    "counter",
    "inputs",
    "forms",
    "layout",
    "todos",
    "lists",
    "inventory",
    "async",
    "reactivity",
    "overlays",
    "menus",
    "table",
    "more",
    "visuals",
    "icons",
    "canvas",
    "charts",
    "nodes",
    "gestures",
    "motion",
    "accessibility",
    "windows",
    "theme",
    "languages",
    #[cfg(feature = "bench")]
    "bench",
];

/// Widgets of the app that reach past the window's right edge: (type, left, right, text).
/// With `leaves` only those whose children don't. What is inside a nested scroller (a tab strip,
/// a list) may be wider on purpose: it scrolls.
fn overflowing(h: &Harness, width: f64, leaves: bool) -> Vec<(String, f64, f64, String)> {
    let mut out = Vec::new();
    let mut stack = vec![(h.layer_roots()[0], 0usize)];
    let past = |id| {
        let w = h.widget(id);
        let ctx = w.ctx();
        let r = ctx.window_transform().transform_rect_bbox(ctx.border_box());
        r.width() > 0.0 && r.x1 > width + 1.0
    };
    while let Some((id, scrollers)) = stack.pop() {
        let w = h.widget(id);
        let ctx = w.ctx();
        let r = ctx.window_transform().transform_rect_bbox(ctx.border_box());
        let children = w.children();
        // The page's own scroller is the first one; any further one clips its content.
        let scrollers = scrollers + usize::from(w.short_type_name() == "Portal");
        if scrollers > 1 {
            continue;
        }
        if past(id) && (!leaves || !children.iter().any(|c| past(c.id()))) {
            out.push((
                w.short_type_name().to_string(),
                r.x0,
                r.x1,
                h.texts(id).join("|").chars().take(40).collect(),
            ));
        }
        for c in children {
            stack.push((c.id(), scrollers));
        }
    }
    out
}

fn open(page: &str, width: u32) -> Harness {
    // The page is chosen through the saved state.
    let saved = persisted("page", String::new());
    saved.set(page.to_string());
    let mut h = Harness::with_size(width, 800, gallery::app);
    h.pump();
    h.animate(100);
    h.render();
    h
}

#[test]
fn every_page_fits_phone_widths() {
    let mut failures = Vec::new();
    for width in [320u32, 360, 412] {
        for page in PAGES {
            let h = open(page, width);
            let over = overflowing(&h, f64::from(width), true);
            if !over.is_empty() {
                let shown: Vec<String> = over
                    .iter()
                    .take(4)
                    .map(|(n, a, b, t)| format!("{n} {a:.0}..{b:.0} {t:?}"))
                    .collect();
                failures.push(format!("{page} at {width}px: {}", shown.join("; ")));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "overflowing pages:\n{}",
        failures.join("\n")
    );
}

fn center_of(h: &Harness, id: deltaui::NodeId) -> (f64, f64) {
    let c = h.center_of(id);
    (c.x, c.y)
}

/// Back is Escape: after a tap that opens a dialog it must close the dialog.
#[test]
fn back_closes_a_dialog_opened_by_touch() {
    use deltaui::ui_events::keyboard::NamedKey;
    let mut h = open("overlays", 360);
    let button = h.find_text("Open dialog").expect("button");
    let at = center_of(&h, button);
    h.touch_down(0, at);
    h.touch_up(0, at);
    h.animate(300);
    assert!(
        h.find_text("This dialog is a modal layer above the app.")
            .is_some(),
        "dialog open"
    );
    h.press_key(NamedKey::Escape);
    h.animate(300);
    assert!(
        h.find_text("This dialog is a modal layer above the app.")
            .is_none(),
        "dialog still open"
    );
}

/// The drawer lists every page and the settings below them: on a short screen the pages scroll and
/// the settings stay inside the window (they were cut off by the bottom edge).
#[test]
fn the_drawer_keeps_its_settings_in_view_on_a_short_screen() {
    let saved = persisted("page", String::new());
    saved.set("counter".to_string());
    let mut h = Harness::with_size(360, 640, gallery::app);
    h.pump();
    h.animate(100);
    let menu = h.find_role(deltaui::accesskit::Role::Button)[0];
    h.click(menu);
    h.animate(400);
    let dark = h.find_text("Dark").expect("the dark mode row");
    let widget = h.widget(dark);
    let ctx = widget.ctx();
    let bottom = ctx
        .window_transform()
        .transform_rect_bbox(ctx.border_box())
        .y1;
    assert!(
        bottom <= 640.0,
        "the dark mode row ends at {bottom}, below the 640px window"
    );
}

#[test]
fn closing_the_drawer_after_switching_to_cybercore_keeps_painting() {
    let mut h = open("inventory", 360);
    h.set_motion(true);
    let menu = h.find_label("Menu").expect("menu button");
    h.click(menu);
    h.animate(400);
    h.render();

    let cybercore = h.find_label("Cybercore").expect("Cybercore switch");
    let at = center_of(&h, cybercore);
    h.touch_down(0, at);
    h.touch_up(0, at);
    assert_eq!(deltaui::theme().accent, deltaui::Theme::cybercore().accent);

    h.touch_down(0, (345.0, 300.0));
    h.touch_up(0, (345.0, 300.0));
    h.render();
    h.animate(400);
    h.render();
    assert_eq!(h.layer_roots().len(), 1);
}
