//! A measurement, not a check: how much of the live benchmark dashboard is drawn from scroll
//! tiles while its data ticks and it scrolls slowly. `cargo test -p gallery --features bench
//! --test tile_probe -- --ignored --nocapture`. Needs a GPU adapter.

use deltaui::persist::persisted;
use deltaui::testing::Harness;

#[test]
#[ignore]
fn live_dashboard_tiles() {
    // SAFETY: before anything reads the environment.
    unsafe { std::env::set_var("DELTAUI_LIVE", "1") };
    persisted("page", String::new()).set("bench".to_string());
    let mut h = Harness::with_size(412, 900, gallery::app);
    h.animate(500);
    h.force_scroll_tiles(Some(true));
    let area = h
        .scrollers()
        .into_iter()
        .filter(|s| h.scroll_max(*s).1 > 100.0)
        .max_by_key(|s| {
            let r = h.rect_of(*s);
            (r.width() * r.height()) as u64
        })
        .expect("a scroll area");
    let max = h.scroll_max(area).1;
    println!("area {area:?} scroll max {max}");
    for phase in ["still", "scrolling"] {
        h.take_tile_counts();
        for i in 0..300u32 {
            if phase == "scrolling" {
                h.scroll_area_to(area, 0.0, (f64::from(i) * 4.0).min(max));
            }
            h.animate(16);
            if h.render_gpu_tiled(2.0).is_none() {
                println!("no GPU");
                return;
            }
        }
        println!("{phase}: {:?}", h.take_tile_counts());
        // The data stops: the next frame must look like the live content (no tile is out of
        // date), with what changed last drawn live above them.
        toggle_live(&mut h, area);
        let (tiled, _) = h.render_gpu_tiled(2.0).unwrap();
        h.force_scroll_tiles(Some(false));
        let (live, _) = h.render_gpu_tiled(2.0).unwrap();
        h.force_scroll_tiles(Some(true));
        let differ = tiled
            .as_raw()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(live.as_raw().as_chunks::<4>().0)
            .filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 2))
            .count();
        println!("{phase}, stopped: {differ} pixels differ from the live content");
        h.force_scroll_tiles(Some(false));
        let (again, _) = h.render_gpu_tiled(2.0).unwrap();
        h.force_scroll_tiles(Some(true));
        let moving = live
            .as_raw()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(again.as_raw().as_chunks::<4>().0)
            .filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 2))
            .count();
        println!("{phase}, stopped: {moving} pixels differ between two live frames");
        if let Ok(dir) = std::env::var("PROBE_OUT") {
            tiled.save(format!("{dir}/{phase}-tiled.png")).unwrap();
            live.save(format!("{dir}/{phase}-live.png")).unwrap();
        }
        toggle_live(&mut h, area);
    }
}

/// Clicks the switch left of "Live updates", and scrolls back to where the page was.
fn toggle_live(h: &mut Harness, area: deltaui::NodeId) {
    let before = h.scroll_offset(area);
    h.scroll_area_to(area, 0.0, 0.0);
    h.pump();
    let label = h.find_text("Live updates").expect("the switch's label");
    let r = h.rect_of(label);
    h.click_at((r.x0 - 30.0, r.center().y));
    h.scroll_area_to(area, before.0, before.1);
}
