//! `DELTAUI_FRAME_STATS=1`: prints once per second where the event loop spent its time, to find
//! out whether lag comes from our updates (`flush`), the redraws (scene building and GPU) or
//! the number of events.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Entry {
    count: u32,
    total: Duration,
    max: Duration,
}

struct Stats {
    started: Instant,
    entries: BTreeMap<&'static str, Entry>,
}

thread_local! {
    static STATS: RefCell<Option<Stats>> = const { RefCell::new(None) };
}

/// Switches the statistics on if `DELTAUI_FRAME_STATS` is set.
pub(crate) fn init() {
    // Also at build time, for Android (apps can't set environment variables).
    if std::env::var_os("DELTAUI_FRAME_STATS").is_some()
        || option_env!("DELTAUI_FRAME_STATS").is_some()
    {
        STATS.with(|s| {
            *s.borrow_mut() = Some(Stats {
                started: Instant::now(),
                entries: BTreeMap::new(),
            });
        });
    }
}

/// Measures until dropped; free when the statistics are off.
pub(crate) struct Timer(Option<(&'static str, Instant)>);

pub(crate) fn time(what: &'static str) -> Timer {
    let on = STATS.with(|s| s.borrow().is_some());
    Timer(on.then(|| (what, Instant::now())))
}

impl Drop for Timer {
    fn drop(&mut self) {
        let Some((what, start)) = self.0.take() else {
            return;
        };
        let elapsed = start.elapsed();
        STATS.with(|s| {
            let mut s = s.borrow_mut();
            let Some(stats) = s.as_mut() else { return };
            let entry = stats.entries.entry(what).or_default();
            entry.count += 1;
            entry.total += elapsed;
            entry.max = entry.max.max(elapsed);
            if stats.started.elapsed() >= Duration::from_secs(1) {
                let line: Vec<String> = stats
                    .entries
                    .iter()
                    .map(|(name, e)| {
                        format!(
                            "{name} n={} {:.1}ms (max {:.1})",
                            e.count,
                            e.total.as_secs_f64() * 1000.0,
                            e.max.as_secs_f64() * 1000.0
                        )
                    })
                    .collect();
                eprintln!("deltaui frame stats: {}", line.join(" | "));
                stats.entries.clear();
                stats.started = Instant::now();
            }
        });
    }
}
