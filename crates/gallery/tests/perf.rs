//! Interaction timings on the real gallery. Run with:
//! `cargo test --release -p gallery --features testing --test perf -- --nocapture`

use std::time::Instant;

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

fn center_of(h: &Harness, id: deltaui::NodeId) -> (f64, f64, f64) {
    let rect = h.rect_of(id);
    (rect.x0, rect.center().y, rect.width())
}

/// The long list of the "Big lists" page.
fn big_list(h: &Harness) -> deltaui::NodeId {
    h.scrollers()
        .into_iter()
        .find(|id| h.scroll_max(*id).1 > 100_000.0)
        .expect("the long list")
}

#[test]
fn split_drag() {
    let mut h = Harness::with_size(980, 680, gallery::app);
    h.click_text("Layout");
    h.click_text("Split");
    // The split's bar is what shows the resize cursor.
    let bar_node = h.find_cursor(deltaui::Cursor::ResizeH)[0];
    let (bx, y, _) = center_of(&h, bar_node);
    let bar = bx;
    h.mouse_move((bar, y));
    h.mouse_down();
    per_step("split drag: move (incl. layout)", 200, |i| {
        h.mouse_move((bar + (i % 100) as f64, y));
    });
    per_step("split drag: move + render", 50, |i| {
        h.mouse_move((bar + (i % 100) as f64, y));
        h.render();
    });
    h.mouse_up();
}

#[test]
fn virtual_list_scroll() {
    let mut h = Harness::with_size(980, 680, gallery::app);
    h.click_text("Big lists");
    let id = big_list(&h);
    let (x0, y, width) = center_of(&h, id);
    h.mouse_move((x0 + width / 2.0, y));
    per_step("virtual list: wheel 40px", 200, |_| {
        h.scroll_wheel(0.0, 40.0)
    });
    per_step("virtual list: wheel 40px + render", 50, |_| {
        h.scroll_wheel(0.0, 40.0);
        h.render();
    });
    let visible: Vec<String> = h
        .texts(id)
        .into_iter()
        .filter(|t| t.starts_with("Row"))
        .take(2)
        .collect();
    println!("first rows after scrolling 10000px: {visible:?}");
}

#[test]
fn idle_pump() {
    let mut h = Harness::with_size(980, 680, gallery::app);
    per_step("idle: pump + render (canvas page hidden)", 50, |_| {
        std::thread::sleep(std::time::Duration::from_millis(16));
        h.pump();
        h.render();
    });
}

#[test]
fn virtual_list_fast_scroll() {
    let mut h = Harness::with_size(980, 680, gallery::app);
    h.click_text("Big lists");
    let id = big_list(&h);
    let (x0, y, width) = center_of(&h, id);
    h.mouse_move((x0 + width / 2.0, y));
    for px in [120.0, 600.0, 2400.0] {
        per_step(&format!("fast scroll: wheel {px}px"), 30, |_| {
            h.scroll_wheel(0.0, px)
        });
        per_step(&format!("fast scroll: wheel {px}px + render"), 30, |_| {
            h.scroll_wheel(0.0, px);
            h.render();
        });
    }
}

#[test]
fn theme_change() {
    use deltaui::prelude::*;
    for page in ["Counter", "Inputs", "Theme editor"] {
        let mut h = Harness::with_size(980, 680, gallery::app);
        h.click_text(page);
        h.pump();
        println!("{page}: {} nodes", h.all_nodes().len());
        per_step(&format!("{page}: accent change (pump)"), 20, |i| {
            update_theme(|t| t.accent = rgb(40 + i as u8 * 7, 100, 200));
            h.pump();
        });
        per_step(&format!("{page}: accent change + render"), 20, |i| {
            update_theme(|t| t.accent = rgb(40 + i as u8 * 5, 120, 200));
            h.pump();
            h.render();
        });
        per_step(&format!("{page}: radius change (pump)"), 20, |i| {
            update_theme(|t| t.radius = 4.0 + i as f64);
            h.pump();
        });
    }
}

#[test]
fn theme_radius_only() {
    use deltaui::prelude::*;
    let mut h = Harness::with_size(980, 680, gallery::app);
    h.pump();
    per_step("radius change (pump)", 300, |i| {
        update_theme(|t| t.radius = 4.0 + (i % 10) as f64);
        h.pump();
    });
}

#[test]
fn theme_editor_picker_drag() {
    let mut h = Harness::with_size(980, 1300, gallery::app);
    h.click_text("Theme editor");
    h.click_text("border");
    h.pump();
    let area = h.canvases()[0];
    let (x0, y, width) = center_of(&h, area);
    h.mouse_move((x0 + 10.0, y));
    h.mouse_down();
    per_step("picker drag: move", 100, |i| {
        h.mouse_move((x0 + 10.0 + (i % 100) as f64 * (width - 20.0) / 100.0, y));
    });
    per_step("picker drag: move + render", 50, |i| {
        h.mouse_move((x0 + 10.0 + (i % 50) as f64 * (width - 20.0) / 50.0, y));
        h.render();
    });
    // Let the debounced theme change land.
    let start = Instant::now();
    h.pump_until(std::time::Duration::from_secs(2), |_| false_after(&start));
    h.mouse_up();
}

fn false_after(start: &Instant) -> bool {
    start.elapsed() > std::time::Duration::from_millis(300)
}

#[test]
fn theme_editor_picker_move_only() {
    let mut h = Harness::with_size(980, 1300, gallery::app);
    h.click_text("Theme editor");
    h.click_text("border");
    h.pump();
    let area = h.canvases()[0];
    let (x0, y, width) = center_of(&h, area);
    h.mouse_move((x0 + 10.0, y));
    h.mouse_down();
    per_step("picker drag: move", 1500, |i| {
        h.mouse_move((x0 + 10.0 + (i % 100) as f64 * (width - 20.0) / 100.0, y));
    });
}

#[test]
fn virtual_list_long_scroll() {
    let mut h = Harness::with_size(980, 680, gallery::app);
    h.click_text("Big lists");
    let id = big_list(&h);
    let (x0, y, width) = center_of(&h, id);
    h.mouse_move((x0 + width / 2.0, y));
    for round in 0..8 {
        per_step(
            &format!("long scroll, round {round}: wheel 40px"),
            1000,
            |_| {
                h.scroll_wheel(0.0, 40.0);
            },
        );
    }
}

#[test]
fn pointer_move_over_big_list() {
    let mut h = Harness::with_size(980, 680, gallery::app);
    h.click_text("Big lists");
    let id = big_list(&h);
    let (x0, y, width) = center_of(&h, id);
    h.mouse_move((x0 + 10.0, y));
    per_step("pointer move inside the list", 600, |i| {
        h.mouse_move((x0 + 10.0 + (i % 200) as f64, y + (i % 7) as f64));
    });
    let mut last = h.cursor();
    let mut changes = 0;
    for i in 0..600 {
        h.mouse_move((x0 + 10.0 + (i % 200) as f64, y + (i % 7) as f64));
        if h.cursor() != last {
            changes += 1;
            last = h.cursor();
        }
    }
    println!("cursor changes over 600 moves: {changes}");
    per_step("pointer move outside the list", 600, |i| {
        h.mouse_move((600.0 + (i % 200) as f64, 20.0 + (i % 7) as f64));
    });
    let _ = width;
}

#[test]
fn big_list_scrollbar_drag() {
    let mut h = Harness::with_size(980, 680, gallery::app);
    h.click_text("Big lists");
    let id = big_list(&h);
    let rect = h.rect_of(id);
    // The thumb sits at the right edge of the list, at the top while the list is at offset 0.
    let x = rect.x1 - 3.0;
    h.mouse_move((x, rect.y0 + 8.0));
    h.mouse_down();
    // About three pointer moves per frame, like a 185 Hz mouse on a 60 Hz display.
    per_step("scrollbar drag: move (3 per frame)", 150, |i| {
        h.mouse_move((x, rect.y0 + 8.0 + i as f64 * 1.5));
        if i % 3 == 2 {
            h.pump();
        }
    });
    per_step("scrollbar drag: move + render (3 per frame)", 60, |i| {
        h.mouse_move((x, rect.y0 + 8.0 + 150.0 * 1.5 + i as f64));
        if i % 3 == 2 {
            h.pump();
            h.render();
        }
    });
    h.mouse_up();
    h.animate(16);
    let rows = h
        .texts(id)
        .into_iter()
        .filter(|t| t.starts_with("Row number"))
        .take(2)
        .collect::<Vec<_>>();
    println!("rows after the drag: {rows:?}");
}

#[test]
fn gallery_startup() {
    let mut best = std::time::Duration::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        let _h = Harness::with_size(980, 680, gallery::app);
        best = best.min(start.elapsed());
    }
    println!("build gallery: {best:?}");
    deltaui::testing::record_metric("build gallery", best.as_secs_f64() * 1000.0, "ms");

    // Pages built lazily or switched create and release stacks too.
    let mut h = Harness::with_size(980, 680, gallery::app);
    let start = Instant::now();
    for page in [
        "Inputs",
        "Layout",
        "Forms",
        "Overlays",
        "More widgets",
        "Counter",
    ] {
        h.click_text(page);
    }
    println!("six page switches: {:?}", start.elapsed());
    deltaui::testing::record_metric(
        "six page switches",
        start.elapsed().as_secs_f64() * 1000.0,
        "ms",
    );
}
