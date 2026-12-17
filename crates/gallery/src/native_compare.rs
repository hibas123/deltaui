//! The native counterpart of benchmarks/html_compare for `scripts/perf.py run parity`.
//!
//! `DELTAUI_COMPARE=<scenario>` shows the same page as the HTML and Wasm versions and drives it
//! the same way: the scroll trajectory of `drive.js` (or 30 live updates per second), stepped
//! once per frame period. The run has three phases (`DELTAUI_COMPARE_WARMUP`, `_SECONDS`,
//! `_IDLE`, in seconds) and writes a line to the file named by `DELTAUI_COMPARE_LOG` at the start
//! and end of each measured one, so the benchmark can measure exactly those windows:
//!
//! ```text
//! begin scroll frames=<painted so far>
//! end scroll frames=<painted so far>
//! begin idle frames=…
//! end idle frames=…
//! ```
//!
//! The process exits after the idle phase.

use crate::compare_pages::{
    LIVE_TICKS_PER_SECOND, SCROLL_RANGE, form_section, inventory_row, live_cards, live_chart,
    live_heat, live_shapes, live_text, live_tick, live_tiles, maybe_cached, message_row,
    scroll_target,
};
use deltaui::low_level::with_tree;
use deltaui::prelude::*;
use std::io::Write;
use std::time::{Duration, Instant};

fn seconds(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

pub fn run_if_requested() -> bool {
    let Ok(name) = std::env::var("DELTAUI_COMPARE") else {
        return false;
    };
    let mut theme = Theme::light();
    theme.background = rgb(241, 245, 249);
    theme.text = rgb(21, 32, 52);
    theme.scrollbar.thumb = Some(Color::TRANSPARENT);
    if let Some(key) = name.strip_prefix("app:") {
        // The gallery itself, on the page `key`, with its biggest scroll area driven.
        // SAFETY: nothing else runs yet.
        unsafe { std::env::set_var("DELTAUI_PAGE", key) };
        gallery::init_i18n();
        deltaui::App::new("deltaui gallery")
            .app_id(std::env::var("DELTAUI_APP_ID").unwrap_or_else(|_| "perf-bench-native".into()))
            .size(1920.0, 1080.0)
            .run(|| {
                let app = gallery::app().build();
                drive_biggest_scroll_area(app.id());
                app
            })
            .unwrap();
        return true;
    }
    deltaui::set_theme(theme);
    deltaui::App::new("HTML comparison")
        .app_id(std::env::var("DELTAUI_APP_ID").unwrap_or_else(|_| "perf-bench-native".into()))
        .run(move || page(name.clone()))
        .unwrap();
    true
}

/// Scrolls the biggest scroll area under `root` the way the pages of the comparison are.
fn drive_biggest_scroll_area(root: deltaui::NodeId) {
    let (warmup, measured, idle) = (
        seconds("DELTAUI_COMPARE_WARMUP", 2.0),
        seconds("DELTAUI_COMPARE_SECONDS", 6.0),
        seconds("DELTAUI_COMPARE_IDLE", 4.0),
    );
    let start = Instant::now();
    let mut phase = 0;
    interval(Duration::from_micros(16_667), move || {
        let t = start.elapsed().as_secs_f64();
        let driving = t < warmup + measured;
        if phase == 0 && t >= warmup {
            phase = 1;
            log("begin scroll");
        } else if phase == 1 && !driving {
            phase = 2;
            log("end scroll");
            timeout(Duration::from_millis(500), || log("begin idle"));
        } else if phase == 2 && t >= warmup + measured + 0.5 + idle {
            log("end idle");
            std::process::exit(0);
        }
        if driving {
            with_tree(|tree| {
                let mut best: Option<(f64, deltaui::NodeId)> = None;
                let mut stack = vec![root];
                while let Some(id) = stack.pop() {
                    if tree.is_scroll_area(id) {
                        let height = tree.rect_of(id).height();
                        if best.is_none_or(|(h, _)| height > h) {
                            best = Some((height, id));
                        }
                    }
                    stack.extend_from_slice(tree.children(id));
                }
                if let Some((_, area)) = best {
                    tree.scroll_to(area, 0.0, scroll_target(t).min(SCROLL_RANGE));
                }
            });
            deltaui::request_frame();
        }
    });
}

fn log(line: &str) {
    if let Ok(path) = std::env::var("DELTAUI_COMPARE_LOG")
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(file, "{line} frames={}", deltaui::frames_painted());
    }
}

fn page(name: String) -> impl View {
    let cached = std::env::var("DELTAUI_COMPARE_CACHE").is_ok_and(|v| v == "1");
    let (title, body, tiles) = match name.as_str() {
        "inventory" => (
            "Inventory",
            virtual_list(|| 250, move |i| maybe_cached(inventory_row(i), cached)).build(),
            None,
        ),
        "messages" => (
            "Messages",
            virtual_list(|| 1000, move |i| maybe_cached(message_row(i), cached)).build(),
            None,
        ),
        "forms" => (
            "Account settings",
            scroll(
                column(
                    (0..40)
                        .map(|i| maybe_cached(form_section(i), cached))
                        .collect::<Vec<_>>(),
                )
                .style(|s| s.gap(0.0)),
            )
            .build(),
            None,
        ),
        "live-tiles" => {
            let tiles = (0..96).map(|i| signal((i * 13) % 100)).collect::<Vec<_>>();
            ("Live metrics", live_tiles(&tiles).build(), Some(tiles))
        }
        // The ideal case of partial redraws: a page that does not move, with one small label that
        // ticks (30 times a second). Native only.
        "ticker" => {
            let ticks = vec![signal(0usize)];
            let t = ticks[0];
            let body = column(
                std::iter::once(
                    text(move || format!("Ticks: {:02}", t.get()))
                        .font_size(15.0)
                        .bold()
                        .into_any(),
                )
                .chain((0..5).map(|i| form_section(i).into_any()))
                .collect::<Vec<_>>(),
            )
            .style(|s| s.gap(8.0).padding(8.0).fill_width())
            .build();
            ("Ticker", body, Some(ticks))
        }
        // The two costliest widgets of the benchmark dashboard on their own, to see what each
        // costs per tick. Native only.
        "chart" => {
            let ticks = vec![signal(0usize)];
            ("Chart", live_chart(&ticks).build(), Some(ticks))
        }
        "heatmap" => {
            let cells = (0..800).map(|i| signal(i % 100)).collect::<Vec<_>>();
            ("Heat map", live_heat(&cells).build(), Some(cells))
        }
        "anim" | "anim-cached" => {
            let ticks = vec![signal(0usize)];
            (
                "Cards",
                live_cards(&ticks, name == "anim-cached").build(),
                Some(ticks),
            )
        }
        "text" => {
            let ticks = vec![signal(0usize)];
            ("Text", live_text(&ticks).build(), Some(ticks))
        }
        other if other.starts_with("shapes-") => {
            let ticks = vec![signal(0usize)];
            (
                "Shapes",
                live_shapes(&other["shapes-".len()..], &ticks).build(),
                Some(ticks),
            )
        }
        other => panic!("DELTAUI_COMPARE: unknown scenario {other:?}"),
    };
    let viewport = body.id();
    let (warmup, measured, idle) = (
        seconds("DELTAUI_COMPARE_WARMUP", 2.0),
        seconds("DELTAUI_COMPARE_SECONDS", 6.0),
        seconds("DELTAUI_COMPARE_IDLE", 4.0),
    );
    let start = Instant::now();
    let mut phase = 0;
    let mut ticks = 0usize;
    // One step per frame period of the benchmark display (it presents at 60 Hz).
    interval(Duration::from_micros(16_667), move || {
        let t = start.elapsed().as_secs_f64();
        let driving = t < warmup + measured;
        if phase == 0 && t >= warmup {
            phase = 1;
            log("begin scroll");
        } else if phase == 1 && !driving {
            phase = 2;
            log("end scroll");
            // Back to the top, then nothing moves: the idle window.
            with_tree(|tree| tree.scroll_to(viewport, 0.0, 0.0));
            deltaui::request_frame();
            timeout(Duration::from_millis(500), || log("begin idle"));
        } else if phase == 2 && t >= warmup + measured + 0.5 + idle {
            log("end idle");
            std::process::exit(0);
        }
        if !driving {
            return;
        }
        match &tiles {
            // A tick changes signals, and those ask for the frame that shows it: a period
            // without a tick draws nothing (the data changes 30 times a second, the display
            // runs at 60 Hz, and HTML paints only what changed).
            Some(tiles) => {
                let tick = (t * LIVE_TICKS_PER_SECOND) as usize;
                while ticks < tick {
                    ticks += 1;
                    live_tick(tiles, ticks);
                }
            }
            None => {
                with_tree(|tree| tree.scroll_to(viewport, 0.0, scroll_target(t).min(SCROLL_RANGE)));
                deltaui::request_frame();
            }
        }
    });
    column((
        place(UnitPoint::LEFT, text(title).font_size(18.0).bold()).style(|s| {
            s.height(48.0)
                .padding_xy(12.0, 0.0)
                .fill_width()
                .background(Color::WHITE)
        }),
        body.flex(1.0).style(|s| s.fill_width()),
    ))
    .style(|s| s.gap(0.0).fill_width().fill_height())
}
