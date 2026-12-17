//! The frame statistics `DELTAUI_FRAME_STATS` asks for, printed once a second by the native
//! hosts (desktop and Android).

use std::time::{Duration, Instant};

pub(crate) struct Stats {
    on: bool,
    frames: u32,
    scene: Duration,
    render: Duration,
    gap_max: Duration,
    gap_sum: Duration,
    /// The work (scene and render) of each frame of this second, in milliseconds.
    work: Vec<f32>,
    since: Instant,
}

impl Stats {
    /// Collecting only if `DELTAUI_FRAME_STATS` is set.
    pub(crate) fn from_env() -> Self {
        Self::new(std::env::var("DELTAUI_FRAME_STATS").is_ok())
    }

    fn new(on: bool) -> Self {
        Self {
            on,
            frames: 0,
            scene: Duration::ZERO,
            render: Duration::ZERO,
            gap_max: Duration::ZERO,
            gap_sum: Duration::ZERO,
            work: Vec::new(),
            since: Instant::now(),
        }
    }

    /// Counts a frame: building its scene took `scene`, drawing it `render`, and `gap` passed
    /// since the frame before. `renderer` names the renderer for the printout.
    pub(crate) fn record(
        &mut self,
        scene: Duration,
        render: Duration,
        gap: Duration,
        renderer: impl FnOnce() -> String,
    ) {
        if !self.on {
            return;
        }
        self.frames += 1;
        self.scene += scene;
        self.render += render;
        self.gap_sum += gap;
        self.work
            .push(((scene + render).as_secs_f64() * 1000.0) as f32);
        self.gap_max = self.gap_max.max(gap);
        let elapsed = self.since.elapsed();
        if elapsed < Duration::from_secs(1) {
            return;
        }
        let n = self.frames.max(1) as f64;
        let ms = |d: Duration| d.as_secs_f64() * 1000.0 / n;
        self.work.sort_by(f32::total_cmp);
        let at = |q: f64| self.work[((self.work.len() - 1) as f64 * q).round() as usize];
        let work = format!(
            " | work p50 {:.2} p95 {:.2} max {:.2} ms",
            at(0.5),
            at(0.95),
            at(1.0)
        );
        // `render` is encoding, submitting and presenting together (with the wait for the
        // surface); they aren't timed apart.
        // Scroll-cache sections drawn in these frames, by outcome; nothing for apps without any.
        let (counts, bytes) = crate::tree::with_tree(|tree| tree.raster_cache.take_counts());
        let cache = if counts.hit + counts.live + counts.unaligned + counts.rejected == 0 {
            String::new()
        } else {
            format!(
                " | cached sections/frame: hit {:.1} live {:.1} unaligned {:.1} rejected {:.1}, {:.1} MiB",
                f64::from(counts.hit) / n,
                f64::from(counts.live) / n,
                f64::from(counts.unaligned) / n,
                f64::from(counts.rejected) / n,
                bytes as f64 / (1024.0 * 1024.0)
            )
        };
        let (tiles, areas) = crate::tree::with_tree(|tree| {
            let layers = &mut tree.scroll_layers;
            let areas = if std::env::var_os("DELTAUI_SCROLL_LAYER_TRACE").is_some() {
                layers.report()
            } else {
                String::new()
            };
            (std::mem::take(&mut layers.counts), areas)
        });
        let tiles = if tiles.from_tiles + tiles.mixed + tiles.live == 0 {
            String::new()
        } else {
            format!(
                " | scroll tiles/s: drawn {} mixed {} live {} rendered {} changes {}",
                tiles.from_tiles, tiles.mixed, tiles.live, tiles.rendered, tiles.changes
            )
        };
        let line = format!(
            "deltaui {}: {} frames/s | per frame: scene {:.2} ms, render {:.2} ms | frame gap avg {:.1} max {:.1} ms{work}{cache}{tiles}{areas}",
            renderer(),
            (n / elapsed.as_secs_f64()).round() as u32,
            ms(self.scene),
            ms(self.render),
            ms(self.gap_sum),
            self.gap_max.as_secs_f64() * 1000.0
        );
        #[cfg(target_os = "android")]
        crate::android::log(&line);
        #[cfg(not(target_os = "android"))]
        eprintln!("{line}");
        *self = Self::new(true);
    }
}
