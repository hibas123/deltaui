//! Every page of the gallery, scrolled to a few offsets: the window drawn from scroll tiles is
//! the window drawn from its content (pixel by pixel, a little off for pages that animate).
//! Skipped where there is no GPU adapter. `TILES_OUT=<dir>` saves both pictures of a difference.

use deltaui::persist::persisted;
use deltaui::testing::Harness;

const PAGES: &[&str] = &[
    "forms",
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
];

const SIZES: [(u32, u32, f64); 3] = [(400, 800, 2.0), (1000, 800, 1.0), (1000, 800, 1.5)];
const FRACTIONS: [f64; 4] = [0.0, 0.35, 0.8, 1.0];

/// The pixels that differ by more than 2 in a channel.
fn differing(a: &[u8], b: &[u8]) -> usize {
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 2))
        .count()
}

#[test]
fn pages_drawn_from_tiles_look_the_same() {
    let out = std::env::var("TILES_OUT").ok();
    let mut compared = 0;
    let mut tiled = 0;
    let mut failures = Vec::new();
    for page in PAGES {
        for (width, height, scale) in SIZES {
            persisted("page", String::new()).set((*page).to_string());
            let mut h = Harness::with_size(width, height, gallery::app);
            // The reactivity demo replaces its skeleton after 1.2 s, changing
            // the layout. Finish that load before comparing two different frames.
            h.animate(if *page == "reactivity" { 1500 } else { 300 });
            h.force_scroll_tiles(Some(true));
            let area = h
                .scrollers()
                .into_iter()
                .filter(|s| h.scroll_max(*s).1 > 100.0)
                .max_by_key(|s| {
                    let r = h.rect_of(*s);
                    (r.width() * r.height()) as u64
                });
            let Some(area) = area else {
                h.force_scroll_tiles(None);
                continue;
            };
            let max = h.scroll_max(area).1;
            for fraction in FRACTIONS {
                // A whole number of device pixels at every scale: tiles sit on pixels, a live frame
                // puts text on half ones.
                h.scroll_area_to(area, 0.0, ((max * fraction) / 2.0).floor() * 2.0);
                let mut drawn = false;
                for _ in 0..16 {
                    let Some((_, d)) = h.render_gpu_tiled(scale) else {
                        eprintln!("no GPU adapter: skipped");
                        h.force_scroll_tiles(None);
                        return;
                    };
                    drawn = d;
                    h.animate(16);
                }
                let (a, drawn_now) = h.render_gpu_tiled(scale).unwrap();
                drawn = drawn || drawn_now;
                // A virtual list realizes other rows without tiles: let it settle.
                h.force_scroll_tiles(Some(false));
                for _ in 0..4 {
                    h.render_gpu_tiled(scale).unwrap();
                }
                let (b, _) = h.render_gpu_tiled(scale).unwrap();
                h.force_scroll_tiles(Some(true));
                // Back to the page as the tiles had it.
                compared += 1;
                tiled += usize::from(drawn_now);
                eprintln!(
                    "{page:>14} {width}x{height}@{scale} at {fraction}: from tiles {drawn_now}"
                );
                let n = differing(&a, &b);
                let share = n as f64 / (a.len() / 4) as f64;
                // Pages that move on their own differ between two frames.
                let allowed =
                    if matches!(*page, "motion" | "async" | "canvas" | "visuals" | "layout") {
                        0.02
                    } else {
                        // A glyph on a rounding tie may land a device pixel off between a
                        // tile and a live frame (a few dozen pixels of 1.2 million); a wrong
                        // tile offset differs by thousands.
                        0.0001
                    };
                if share > allowed {
                    failures.push(format!(
                        "{page} {width}x{height}@{scale} at {fraction}: {n} pixels ({:.3}%) differ, drawn from tiles: {drawn}",
                        share * 100.0
                    ));
                    if let Some(dir) = &out {
                        a.save(format!("{dir}/{page}-{width}-{fraction}-tiles.png"))
                            .unwrap();
                        b.save(format!("{dir}/{page}-{width}-{fraction}-live.png"))
                            .unwrap();
                    }
                }
            }
            h.force_scroll_tiles(None);
        }
    }
    eprintln!("{compared} frames compared, {tiled} drawn from tiles");
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
