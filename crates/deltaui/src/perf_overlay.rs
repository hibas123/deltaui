//! Per-window frame timings. Append a cached panel to ordinary frames, outside
//! the widget tree. The panel never schedules a redraw or intercepts input.

use std::collections::VecDeque;
use std::time::Duration;

use deltaui_reactive::Instant;
use imaging::Painter;
use imaging::record::Scene;
use kurbo::{Affine, BezPath, Rect, Shape};
use peniko::{Brush, Color};

use crate::text::{TextStyle, shape};

const UPDATE: Duration = Duration::from_millis(250);
const IDLE: Duration = Duration::from_secs(1);
const BARS: usize = 64;

#[derive(Default)]
struct Sample {
    frames: u32,
    elapsed: Duration,
    peak: Duration,
    scene_ms: f64,
    render_ms: f64,
}

impl Sample {
    fn labels(&self, backend: &str) -> (String, String) {
        if self.elapsed.is_zero() {
            return (
                format!("--- FPS   {backend}   Peak --.- ms"),
                "Scene --.--   Render --.-- ms".into(),
            );
        }
        let n = f64::from(self.frames);
        let fps = n / self.elapsed.as_secs_f64();
        let peak = self.peak.as_secs_f64() * 1000.0;
        (
            format!("{fps:.0} FPS   {backend}   Peak {peak:.1} ms"),
            format!(
                "Scene {:.2}   Render {:.2} ms",
                self.scene_ms / n,
                self.render_ms / n
            ),
        )
    }
}

#[derive(Default)]
pub(crate) struct Overlay {
    last: Option<Instant>,
    pending: Sample,
    shown: Sample,
    gaps: VecDeque<Duration>,
    panel: Scene,
    backend: &'static str,
}

impl Overlay {
    pub(crate) fn from_env() -> Option<Box<Self>> {
        #[cfg(not(target_arch = "wasm32"))]
        let on = std::env::var("DELTAUI_PERF_OVERLAY").as_deref() == Ok("1");
        #[cfg(target_arch = "wasm32")]
        let on = web_sys::window()
            .and_then(|w| w.location().search().ok())
            .is_some_and(|q| {
                q.trim_start_matches('?')
                    .split('&')
                    .any(|p| matches!(p, "perf-overlay" | "perf-overlay=1"))
            });
        on.then(Box::default)
    }

    /// Only submitted frames count. Their spacing includes time outside redraw.
    pub(crate) fn record(&mut self, scene_ms: f64, render_ms: f64) {
        self.record_at(Instant::now(), scene_ms, render_ms);
    }

    fn record_at(&mut self, now: Instant, scene_ms: f64, render_ms: f64) {
        let Some(last) = self.last.replace(now) else {
            return;
        };
        let gap = now.duration_since(last);
        if gap >= IDLE {
            self.pending = Sample::default();
            self.shown = Sample::default();
            self.gaps.clear();
            self.panel.clear();
            return;
        }
        if self.gaps.len() == BARS {
            self.gaps.pop_front();
        }
        self.gaps.push_back(gap);
        let s = &mut self.pending;
        s.frames += 1;
        s.elapsed += gap;
        s.peak = s.peak.max(gap);
        s.scene_ms += scene_ms;
        s.render_ms += render_ms;
        if s.elapsed >= UPDATE || (self.shown.frames == 0 && !s.elapsed.is_zero()) {
            self.shown = std::mem::take(s);
            self.panel.clear();
        }
    }

    pub(crate) fn paint(&mut self, out: &mut Scene, scale: f64, origin: (f64, f64), gpu: bool) {
        let backend = if gpu { "GPU" } else { "CPU" };
        if self.panel.is_empty() || self.backend != backend {
            self.backend = backend;
            self.rebuild();
        }
        let at = (
            (scale * (origin.0 + 8.0)).round(),
            (scale * (origin.1 + 8.0)).round(),
        );
        out.append_transformed(&self.panel, Affine::translate(at) * Affine::scale(scale));
    }

    fn rebuild(&mut self) {
        self.panel.clear();
        let mut p = Painter::new(&mut self.panel);
        let mint = Color::from_rgb8(109, 245, 200);
        let white = Color::from_rgb8(231, 236, 248);
        let (header, detail) = self.shown.labels(self.backend);
        let layout = |label: &str| {
            let style = TextStyle {
                size: 12.0,
                mono: true,
                line_height: Some(1.3),
                ..Default::default()
            };
            let mut l = shape(label, &style, 1.0);
            l.break_all_lines(None);
            l
        };
        let rows = [layout(&header), layout(&detail)];
        let width = f64::from(rows[0].full_width().max(rows[1].full_width()))
            .ceil()
            .max(224.0);
        let bottom = 76.0;
        p.fill(
            Rect::new(0.0, 0.0, width + 20.0, bottom + 9.0).to_rounded_rect(7.0),
            Color::from_rgba8(13, 19, 32, 238),
        )
        .draw();
        for (row, y, color) in [(&rows[0], 6.0, mint), (&rows[1], 23.0, white)] {
            crate::paint_util::render_text(
                &mut p,
                Affine::translate((10.0, y)),
                row,
                &[Brush::Solid(color)],
                true,
            );
        }
        // 8 px per 120 Hz interval. Keep the actual peak in the text even for clipped bars.
        for y in [bottom - 8.0, bottom - 16.0] {
            p.fill_rect(
                Rect::new(10.0, y, width + 10.0, y + 1.0),
                Color::from_rgb8(78, 89, 113),
            );
        }
        let step = width / BARS as f64;
        // One draw per colour keeps command count and damage tracking cheap.
        let mut bars = BezPath::new();
        let mut clipped = BezPath::new();
        for (i, gap) in self.gaps.iter().rev().enumerate() {
            let x = width + 10.0 - i as f64 * step;
            let h = gap.as_secs_f64() * 960.0;
            let path = if h > 32.0 { &mut clipped } else { &mut bars };
            path.extend(
                Rect::new(x - step + 1.0, bottom - h.clamp(1.0, 32.0), x, bottom)
                    .path_elements(0.1),
            );
        }
        for (path, color) in [(&bars, mint), (&clipped, Color::from_rgb8(255, 156, 100))] {
            if !path.is_empty() {
                p.fill(path, color).draw();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_use_frame_spacing_and_times_use_the_same_interval() {
        let mut overlay = Overlay::default();
        let start = Instant::now();
        overlay.record_at(start, 99.0, 99.0);
        assert!(overlay.shown.labels("GPU").0.starts_with("--- FPS"));
        let step = Duration::from_secs_f64(1.0 / 120.0);
        overlay.record_at(start + step, 0.1, 0.2);
        assert!(overlay.shown.labels("GPU").0.starts_with("120 FPS"));
        for i in 1..=25 {
            overlay.record_at(start + step + Duration::from_millis(i * 10), i as f64, 2.5);
        }
        let (header, detail) = overlay.shown.labels("CPU");
        assert_eq!(header, "100 FPS   CPU   Peak 10.0 ms");
        assert_eq!(detail, "Scene 13.00   Render 2.50 ms");
    }

    #[test]
    fn history_is_bounded_and_idle_restarts_sampling() {
        let mut overlay = Overlay::default();
        let start = Instant::now();
        for i in 0..=100 {
            overlay.record_at(start + Duration::from_millis(i * 10), 1.0, 2.0);
        }
        assert_eq!(overlay.gaps.len(), BARS);
        overlay.record_at(start + Duration::from_secs(2), 1.0, 2.0);
        assert!(overlay.gaps.is_empty());
        assert_eq!(overlay.shown.frames, 0);
        overlay.record_at(start + Duration::from_millis(2020), 1.0, 2.0);
        assert!(overlay.shown.labels("GPU").0.starts_with("50 FPS"));
    }

    #[test]
    fn scaled_panel_respects_insets_and_never_requests_frames() {
        let mut overlay = Overlay::default();
        let start = Instant::now();
        overlay.record_at(start, 1.0, 1.0);
        overlay.record_at(start + Duration::from_millis(50), 2.0, 2.0);
        overlay.record_at(start + Duration::from_millis(58), 1.0, 1.0);
        let mut scene = Scene::new();
        crate::frames::take_requested();
        overlay.paint(&mut scene, 1.5, (4.0, 12.0), true);
        let mut pixels = Vec::new();
        crate::render::CpuRenderer::new()
            .render_into(&scene, 480, 200, &mut pixels)
            .unwrap();
        let alpha = |x: usize, y: usize| pixels[4 * (480 * y + x) + 3];
        assert_eq!(alpha(100, 29), 0);
        assert_eq!(alpha(17, 60), 0);
        assert!(alpha(100, 31) > 0);
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] > 240 && p[1] < 180 && p[2] < 120)
        );
        assert!(!crate::frames::take_requested());
    }
}
