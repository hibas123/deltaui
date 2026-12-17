//! A measurement, not a check: what the commands of a frame of every gallery page are made of.
//! `cargo test -p gallery --features deltaui/testing --test scene_probe -- --ignored --nocapture`.

use deltaui::persist::persisted;
use deltaui::testing::{Harness, SceneStats};

const PAGES: &[&str] = &[
    "forms",
    "counter",
    "inputs",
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
    "bench",
];

#[test]
#[ignore]
fn scene_composition() {
    // SAFETY: before anything reads the environment.
    unsafe { std::env::set_var("DELTAUI_LIVE", "0") };
    println!(
        "{:14} {:>6} {:>6} {:>6} | {:>6} {:>6} {:>6} | {:>5} {:>6} | {:>5} {:>5} {:>5} | {:>4} {:>4}",
        "page",
        "f.rect",
        "f.rrect",
        "f.path",
        "s.rect",
        "s.rrect",
        "s.path",
        "runs",
        "glyphs",
        "c.rect",
        "c.rrect",
        "c.path",
        "blur",
        "grp"
    );
    let mut total = SceneStats::default();
    for page in PAGES {
        persisted("page", String::new()).set((*page).to_string());
        let mut h = Harness::with_size(900, 700, gallery::app);
        h.animate(300);
        let s = h.scene_stats();
        println!(
            "{page:14} {:>6} {:>6} {:>6} | {:>6} {:>6} {:>6} | {:>5} {:>6} | {:>5} {:>5} {:>5} | {:>4} {:>4}",
            s.fills[0],
            s.fills[1],
            s.fills[2],
            s.strokes[0],
            s.strokes[1],
            s.strokes[2],
            s.glyph_runs,
            s.glyphs,
            s.clips[0],
            s.clips[1],
            s.clips[2],
            s.blurred,
            s.groups
        );
        for i in 0..3 {
            total.fills[i] += s.fills[i];
            total.strokes[i] += s.strokes[i];
            total.clips[i] += s.clips[i];
        }
        total.glyph_runs += s.glyph_runs;
        total.glyphs += s.glyphs;
        total.blurred += s.blurred;
        total.groups += s.groups;
    }
    let s = total;
    println!(
        "{:14} {:>6} {:>6} {:>6} | {:>6} {:>6} {:>6} | {:>5} {:>6} | {:>5} {:>5} {:>5} | {:>4} {:>4}",
        "TOTAL",
        s.fills[0],
        s.fills[1],
        s.fills[2],
        s.strokes[0],
        s.strokes[1],
        s.strokes[2],
        s.glyph_runs,
        s.glyphs,
        s.clips[0],
        s.clips[1],
        s.clips[2],
        s.blurred,
        s.groups
    );
}
