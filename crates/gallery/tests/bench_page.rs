//! Timings on the "Benchmark" page, with its live data on. Run with:
//! `cargo test --release -p gallery --features testing,bench --test bench_page -- --nocapture`
#![cfg(feature = "bench")]

use std::time::{Duration, Instant};

use deltaui::masonry::widgets::Switch;
use deltaui::persist::persisted;
use deltaui::raw::VirtualScroll;
use deltaui::testing::Harness;

fn per_step(label: &str, steps: usize, mut f: impl FnMut(usize)) -> f64 {
    let start = Instant::now();
    for i in 0..steps {
        f(i);
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / steps as f64;
    println!("{label:<45} {ms:>8.3} ms/step");
    deltaui::testing::record_metric(label, ms, "ms");
    ms
}

fn rect_of(h: &Harness, id: deltaui::masonry::core::WidgetId) -> deltaui::masonry::kurbo::Rect {
    let w = h.widget(id);
    w.ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box())
}

/// The number in the page's "tick N" label.
fn tick(h: &Harness) -> u64 {
    h.layer_roots()
        .into_iter()
        .flat_map(|root| h.texts(root))
        .find_map(|t| t.strip_prefix("tick ")?.parse().ok())
        .expect("the tick label")
}

#[test]
fn bench_page_with_live_data() {
    // Start on the page through the saved state (its sidebar entry may be scrolled away).
    persisted("page", String::new()).set("bench".to_string());
    let start = Instant::now();
    let mut h = Harness::with_size(1280, 1600, gallery::app);
    h.pump();
    println!("build gallery on the benchmark page: {:?}", start.elapsed());
    per_step("render the page", 5, |_| {
        h.render();
    });

    // The live switch is the one beside "Live updates" (the sidebar's are elsewhere).
    let label = rect_of(&h, h.find_text("Live updates").unwrap());
    let live = h
        .find_all::<Switch>()
        .into_iter()
        .filter(|id| !h.widget(*id).ctx().is_stashed())
        .min_by_key(|id| {
            let r = rect_of(&h, *id);
            ((r.center().y - label.center().y).abs() + (r.x1 - label.x0).abs()) as i64
        })
        .unwrap();
    h.click(live);
    let started = Instant::now();
    h.pump_until(Duration::from_secs(10), |h| tick(h) >= 20);
    println!(
        "20 ticks (16 ms each): {:?}, {:.1} ms per tick",
        started.elapsed(),
        started.elapsed().as_secs_f64() * 1000.0 / 20.0
    );
    deltaui::testing::record_metric(
        "live data: ms per tick",
        started.elapsed().as_secs_f64() * 1000.0 / 20.0,
        "ms",
    );
    if let Ok(dir) = std::env::var("SNAPSHOT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        h.render().save(format!("{dir}/bench.png")).unwrap();
    }
    per_step("live tick + render", 20, |_| {
        let before = tick(&h);
        h.pump_until(Duration::from_secs(5), |h| tick(h) > before);
        h.render();
    });

    // Turn the data off: the page must go idle.
    h.click(live);
    let after = tick(&h);
    let off = Instant::now();
    h.pump_until(Duration::from_secs(2), |_| {
        off.elapsed() > Duration::from_millis(300)
    });
    assert!(tick(&h) <= after + 1, "ticks stop with the switch off");
    h.click(live);

    // Scroll the people list while the data changes (the window is tall enough to show it).
    // The first one shown is the people list (the table and the tree come after it).
    let list = h
        .find_all::<VirtualScroll>()
        .into_iter()
        .find(|id| !h.widget(*id).ctx().is_stashed())
        .unwrap();
    let r = rect_of(&h, list);
    assert!(r.y0 + 40.0 < 1600.0, "the list is in view: {r:?}");
    h.mouse_move((r.center().x, r.y0 + 40.0));
    per_step("wheel 40px over the list (live)", 200, |_| {
        h.scroll_wheel(0.0, -40.0);
    });
    per_step("wheel 40px + render (live)", 30, |_| {
        h.scroll_wheel(0.0, -40.0);
        h.render();
    });
    assert_eq!(
        rect_of(&h, list).y0,
        r.y0,
        "the list scrolled, not the page"
    );
}
