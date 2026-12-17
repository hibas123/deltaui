//! Every page of the gallery, driven through a few frames: a frame drawn from the rectangles
//! that changed (into a texture that holds the frame before) is the frame drawn whole, pixel by
//! pixel. Skipped where there is no GPU adapter. `DAMAGE_OUT=<dir>` saves both pictures of a
//! difference.

use deltaui::persist::persisted;
use deltaui::testing::Harness;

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
];

fn differing(a: &[u8], b: &[u8]) -> usize {
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 2))
        .count()
}

#[test]
fn frames_drawn_from_damage_look_the_same() {
    let out = std::env::var("DAMAGE_OUT").ok();
    let (mut compared, mut partial, mut saved) = (0, 0, 0.0f64);
    let mut failures = Vec::new();
    for page in PAGES {
        persisted("page", String::new()).set((*page).to_string());
        let mut h = Harness::with_size(900, 700, gallery::app);
        h.forget_damage_history();
        h.animate(300);
        let area = h
            .scrollers()
            .into_iter()
            .filter(|s| h.scroll_max(*s).1 > 100.0)
            .max_by_key(|s| {
                let r = h.rect_of(*s);
                (r.width() * r.height()) as u64
            });
        // A few frames of the page as it is, of the pointer moving over it, of scrolling and
        // of animating on their own.
        for step in 0..24u32 {
            match step % 4 {
                1 => h.mouse_move((
                    60.0 + f64::from(step) * 31.0 % 800.0,
                    90.0 + f64::from(step) * 47.0 % 560.0,
                )),
                2 => {
                    if let Some(area) = area {
                        let max = h.scroll_max(area).1;
                        h.scroll_area_to(area, 0.0, (max * f64::from(step) / 24.0).floor());
                    }
                }
                3 => h.animate(40),
                _ => {}
            }
            let Some(frame) = h.render_gpu_damaged() else {
                eprintln!("no GPU adapter: skipped");
                return;
            };
            compared += 1;
            if let Some(n) = frame.rects {
                partial += 1;
                let _ = n;
            }
            let n = differing(&frame.partial, &frame.whole);
            if n > 0 {
                failures.push(format!(
                    "{page} step {step}: {n} pixels differ (rects {:?})",
                    frame.rects
                ));
                if let Some(dir) = &out {
                    frame
                        .partial
                        .save(format!("{dir}/{page}-{step}-partial.png"))
                        .unwrap();
                    frame
                        .whole
                        .save(format!("{dir}/{page}-{step}-whole.png"))
                        .unwrap();
                }
            }
            saved += 1.0;
        }
    }
    eprintln!("{compared} frames compared, {partial} drawn from rectangles ({saved})");
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(
        partial > compared / 4,
        "most frames are partial: {partial} of {compared}"
    );
}
