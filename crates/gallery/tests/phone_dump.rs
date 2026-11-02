//! Renders every gallery page at phone width into PNG files, to look for layouts that don't fit:
//! `PHONE_DIR=/tmp/phone cargo test -p gallery --features testing --test phone_dump -- --ignored`
//! (set the width below to try another phone).

use deltaui::testing::Harness;

#[test]
#[ignore]
fn dump() {
    let dir = std::env::var("PHONE_DIR").expect("PHONE_DIR: where the PNGs go");
    deltaui::set_theme(deltaui::Theme::light());
    let mut h = Harness::with_size(320, 2200, gallery::app);
    for _ in 0..5 {
        h.pump();
    }
    for (i, page) in [
        "Counter",
        "Inputs",
        "Forms",
        "Layout",
        "To-dos",
        "Big lists",
        "Async",
        "Overlays",
        "Menus & tabs",
        "Table & tree",
        "More widgets",
        "Visuals & media",
        "Canvas",
        "Gestures & drop",
        "Windows",
        "Theme editor",
        "Languages",
    ]
    .iter()
    .enumerate()
    {
        let bar = h.find_role(deltaui::masonry::accesskit::Role::Button);
        h.click(bar[0]);
        for _ in 0..8 {
            h.pump();
        }
        h.click_text(page);
        for _ in 0..8 {
            h.pump();
        }
        let img = h.render();
        img.save(format!("{dir}/{i:02}.png")).unwrap();
    }
}
