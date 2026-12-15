//! Opt-in snapshots of opaque sections. Layout, input and accessibility still use the live tree.

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use deltaui_reactive::{Instant, sleep};
use imaging::Painter;
use imaging::record::{Command, Scene};
use kurbo::{Affine, Rect, Vec2};

use taffy::NodeId;

use crate::properties::Background;
use crate::tree::{Tree, WinId, after_tree, with_tree};
use crate::widgets::{ImageSource, MAX_IMAGE_SIDE};

const PIXEL_BUDGET: usize = 48 * 1024 * 1024;
const MAX_TILE_BYTES: usize = 6 * 1024 * 1024;
const MAX_ENTRIES: usize = 64;
const MAX_PENDING: usize = 16;
const MAX_AHEAD: usize = 4;
const MAX_COMMANDS: usize = 4096;
// Even if the host is briefly idle between input events, leave rasterization and texture
// uploads until scrolling (or another burst of frames) has settled.
const WARM_PAUSE: Duration = Duration::from_millis(80);

#[derive(Clone, Copy)]
pub(crate) struct TilePass<'a> {
    pub(crate) rejected: &'a Cell<bool>,
    pub(crate) live_clip: Option<Rect>,
    pub(crate) scale: f64,
}

#[derive(Clone, Copy, PartialEq)]
struct TileSize {
    width: u32,
    height: u32,
    scale: f64,
}

impl TileSize {
    fn bytes(self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

/// A cheap request collected during painting. Its full scene is recorded later, if idle.
#[derive(Clone, Copy)]
pub(crate) struct Capture {
    node: NodeId,
    win: WinId,
    frame: u64,
    origin: Vec2,
    at: (f32, f32),
    bounds: Rect,
    offset: Vec2,
    size: TileSize,
    viewport: Rect,
    kind: CaptureKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureKind {
    Visible,
    Fractional,
    Ahead,
}

impl Capture {
    pub(crate) fn new(
        tree: &Tree,
        node: NodeId,
        origin: Vec2,
        at: (f32, f32),
        bounds: Rect,
        viewport: Rect,
        xf: Affine,
    ) -> Option<Self> {
        #[cfg(feature = "debug-overlay")]
        if crate::debug::on() {
            return None;
        }
        let n = tree.node(node);
        if !n.clip || n.focus_within || n.motion.is_some() || tree.is_scroll_area(node) {
            return None;
        }
        let style = tree.resolved_style(node);
        if !matches!(style.background, Some(Background::Color(c)) if c.components[3] == 1.0)
            || style.corner_radius.is_some()
            || style.border_width.is_some()
            || style.border_sides.is_some()
            || style.has_layer()
        {
            return None;
        }
        let scale = xf.as_coeffs()[0];
        if !scale.is_finite() || scale <= 0.0 || xf != Affine::scale(scale) {
            return None;
        }
        let offset = bounds.origin().to_vec2() * scale;
        // A snapshot is local to the section. Its current screen position only matters when
        // displaying it, so even a fractional resting offset can be used to prepare a tile.
        let (width, height) = (
            bounds.width().round() * scale,
            bounds.height().round() * scale,
        );
        if width.fract() != 0.0
            || height.fract() != 0.0
            || !(1.0..=f64::from(MAX_IMAGE_SIDE)).contains(&width)
            || !(1.0..=f64::from(MAX_IMAGE_SIDE)).contains(&height)
        {
            return None;
        }
        let size = TileSize {
            width: width as u32,
            height: height as u32,
            scale,
        };
        if size.bytes() > MAX_TILE_BYTES {
            return None;
        }
        Some(Self {
            node,
            win: tree.window_of(node)?,
            frame: tree.raster_cache.frame,
            origin,
            at,
            bounds,
            offset,
            size,
            viewport,
            kind: CaptureKind::Visible,
        })
    }

    pub(crate) fn pixel_aligned(self) -> bool {
        [
            self.offset.x,
            self.offset.y,
            self.bounds.x1 * self.size.scale,
            self.bounds.y1 * self.size.scale,
        ]
        .into_iter()
        .all(|v| v.fract() == 0.0)
    }

    fn record(self, tree: &mut Tree, out: &mut Scene, warming: bool) -> bool {
        let logical_origin = self.bounds.origin().to_vec2();
        let rejected = Cell::new(false);
        tree.paint_node(
            self.node,
            (self.origin - logical_origin).round(),
            self.at,
            Rect::new(
                0.0,
                0.0,
                self.bounds.width().round(),
                self.bounds.height().round(),
            ),
            Affine::scale(self.size.scale),
            out,
            Some(TilePass {
                rejected: &rejected,
                live_clip: (!warming).then_some(self.viewport - logical_origin),
                scale: self.size.scale,
            }),
        );
        !rejected.get()
    }
}

struct ScrollHistory {
    win: WinId,
    seen: u64,
    offset: Vec2,
    direction: Vec2,
}

struct Entry {
    size: TileSize,
    source: Scene,
    // Keep an identical scene that the rasterizer rejected from being queued again.
    image: Option<ImageSource>,
    used: u64,
    wanted: u64,
}

impl Entry {
    fn bytes(&self) -> usize {
        self.image.as_ref().map_or(0, |_| self.size.bytes())
    }
}

#[cfg(all(
    feature = "bench-raster",
    any(
        all(target_arch = "wasm32", feature = "web-gpu"),
        all(test, feature = "testing")
    )
))]
pub(crate) struct FractionalQuad {
    pub(crate) commands: std::ops::Range<usize>,
    pub(crate) rect: Rect,
    pub(crate) image: (u64, u32, u32),
}

#[derive(Default)]
pub(crate) struct Cache {
    #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
    pub(crate) collect_fractional: bool,
    #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
    pub(crate) paint_fractional_images: bool,
    #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
    pub(crate) used_fractional_image: bool,
    #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
    pub(crate) fractional_quads: Vec<FractionalQuad>,
    #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
    pub(crate) quad_sources: Vec<(std::ops::Range<usize>, crate::render::QuadFallback)>,

    entries: HashMap<NodeId, Entry>,
    pending: VecDeque<Capture>,
    ahead: VecDeque<(f64, Capture)>,
    scrolling: HashMap<NodeId, ScrollHistory>,
    pub(crate) band: Option<Rect>,
    pub(crate) sections: usize,
    uploads: HashMap<WinId, NodeId>,
    scratch: Scene,
    bytes: usize,
    frame: u64,
    last_frame: Option<Instant>,
    #[cfg(feature = "bench-raster")]
    hits: u64,
    #[cfg(feature = "bench-raster")]
    misses: u64,
}

impl Cache {
    #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
    pub(crate) fn source(
        &mut self,
        commands: std::ops::Range<usize>,
        kind: crate::render::QuadFallback,
    ) {
        if self.collect_fractional && !commands.is_empty() {
            self.quad_sources.push((commands, kind));
        }
    }

    #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
    pub(crate) fn has_snapshot(&self, capture: Capture) -> bool {
        self.entries
            .get(&capture.node)
            .is_some_and(|entry| entry.size == capture.size && entry.image.is_some())
    }

    pub(crate) fn begin_frame(&mut self, win: WinId) {
        #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
        {
            self.fractional_quads.clear();
            self.quad_sources.clear();
            self.used_fractional_image = false;
        }
        self.frame += 1;
        self.pending.retain(|capture| capture.win != win);
        self.ahead.retain(|(_, capture)| capture.win != win);
        if self.last_frame.is_some() {
            self.last_frame = Some(Instant::now());
        }
    }

    pub(crate) fn finish_frame(&mut self, win: WinId) {
        self.scrolling
            .retain(|_, s| s.win != win || s.seen == self.frame);
        self.schedule();
    }

    pub(crate) fn close_window(&mut self, win: WinId) {
        self.pending.retain(|c| c.win != win);
        self.ahead.retain(|(_, c)| c.win != win);
        self.scrolling.retain(|_, s| s.win != win);
        self.uploads.remove(&win);
    }

    pub(crate) fn scroll_band(
        &mut self,
        win: WinId,
        node: NodeId,
        viewport: Rect,
        offset: Vec2,
        extent: Vec2,
    ) -> Rect {
        let history = self.scrolling.entry(node).or_insert_with(|| ScrollHistory {
            win,
            seen: self.frame,
            offset,
            direction: if extent.y > 0.0 {
                Vec2::new(0.0, 1.0)
            } else {
                Vec2::new(1.0, 0.0)
            },
        });
        let delta = offset - history.offset;
        if delta.x.abs().max(delta.y.abs()) > 1e-6 {
            history.direction = if delta.y.abs() >= delta.x.abs() {
                Vec2::new(0.0, delta.y.signum())
            } else {
                Vec2::new(delta.x.signum(), 0.0)
            };
        }
        history.win = win;
        history.seen = self.frame;
        history.offset = offset;
        let shift = Vec2::new(
            (history.direction.x * viewport.width() * 0.5)
                .clamp(-offset.x.max(0.0), (extent.x - offset.x).max(0.0)),
            (history.direction.y * viewport.height() * 0.5)
                .clamp(-offset.y.max(0.0), (extent.y - offset.y).max(0.0)),
        );
        viewport + shift
    }

    pub(crate) fn remove(&mut self, node: NodeId) {
        self.sections -= 1;
        self.evict(node);
        self.pending.retain(|capture| capture.node != node);
        self.ahead.retain(|(_, capture)| capture.node != node);
        self.uploads.retain(|_, id| *id != node);
    }

    fn evict(&mut self, node: NodeId) {
        if let Some(entry) = self.entries.remove(&node) {
            self.bytes -= entry.bytes();
        }
    }

    fn queue(&mut self, capture: Capture, _miss: bool) {
        #[cfg(feature = "bench-raster")]
        if _miss {
            self.misses += 1;
        }
        if self.pending.len() < MAX_PENDING {
            self.pending.push_back(capture);
        }
    }

    pub(crate) fn prepare(&mut self, mut capture: Capture, distance: Option<f64>) {
        if let Some(entry) = self.entries.get_mut(&capture.node)
            && entry.size == capture.size
        {
            if distance.is_some() && entry.image.is_some() {
                entry.wanted = capture.frame;
            }
            return;
        }
        let Some(distance) = distance else {
            capture.kind = CaptureKind::Fractional;
            self.queue(capture, false);
            return;
        };
        capture.kind = CaptureKind::Ahead;
        let rank = self.ahead.partition_point(|(d, _)| *d <= distance);
        if rank < MAX_AHEAD {
            self.ahead.insert(rank, (distance, capture));
            self.ahead.truncate(MAX_AHEAD);
        }
    }

    pub(crate) fn take_upload(&mut self, win: WinId) -> Option<ImageSource> {
        let node = self.uploads.remove(&win)?;
        self.entries.get(&node)?.image.clone()
    }

    fn can_evict(capture: Capture, entry: &Entry) -> bool {
        entry.used < capture.frame
            && (capture.kind != CaptureKind::Ahead || entry.wanted < capture.frame)
    }

    fn can_fit(&self, capture: Capture, bytes: usize) -> bool {
        let current = self.entries.get(&capture.node);
        let total = self.bytes - current.map_or(0, Entry::bytes) + bytes;
        let count = self.entries.len() + usize::from(current.is_none());
        if total <= PIXEL_BUDGET && count <= MAX_ENTRIES {
            return true;
        }
        let (evictable_bytes, evictable_count) = self
            .entries
            .iter()
            .filter(|(id, entry)| **id != capture.node && Self::can_evict(capture, entry))
            .fold((0, 0), |(bytes, count), (_, e)| {
                (bytes + e.bytes(), count + 1)
            });
        total - evictable_bytes <= PIXEL_BUDGET && count - evictable_count <= MAX_ENTRIES
    }

    fn make_room(&mut self, capture: Capture, bytes: usize) -> bool {
        if !self.can_fit(capture, bytes) {
            return false;
        }
        self.evict(capture.node);
        while self.bytes + bytes > PIXEL_BUDGET || self.entries.len() >= MAX_ENTRIES {
            let Some((&oldest, _)) = self
                .entries
                .iter()
                .filter(|(_, entry)| Self::can_evict(capture, entry))
                .min_by_key(|(_, entry)| (entry.wanted >= capture.frame, entry.used))
            else {
                // The sections already drawn in this frame use the whole budget.
                return false;
            };
            self.evict(oldest);
        }
        true
    }

    fn schedule(&mut self) {
        if !(self.pending.is_empty() && self.ahead.is_empty()) && self.last_frame.is_none() {
            self.last_frame = Some(Instant::now());
            after_tree(vec![Box::new(|| {
                deltaui_reactive::spawn_detached(warm());
            })]);
        }
    }

    #[cfg(feature = "bench-raster")]
    pub(crate) fn stats(&self) -> (u64, u64, usize) {
        (self.hits, self.misses, self.bytes)
    }
}

impl Tree {
    #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
    pub(crate) fn fractional_quad(
        &mut self,
        capture: Capture,
        start: usize,
    ) -> Option<FractionalQuad> {
        let image = &self.fractional_snapshot(capture)?.brush().image;
        let rect = Rect::from_origin_size(
            capture.offset.to_point(),
            (f64::from(image.width), f64::from(image.height)),
        );
        Some(FractionalQuad {
            commands: start..start,
            rect,
            image: (image.data.id(), image.width, image.height),
        })
    }

    #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
    pub(crate) fn paint_fractional_section(&mut self, capture: Capture, out: &mut Scene) -> bool {
        let Some(image) = self.fractional_snapshot(capture) else {
            return false;
        };
        Painter::new(out).draw_image(image.brush(), Affine::translate(capture.offset));
        self.raster_cache.used_fractional_image = true;
        true
    }

    #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
    fn fractional_snapshot(&mut self, mut capture: Capture) -> Option<&ImageSource> {
        let entry = self.raster_cache.entries.get(&capture.node)?;
        if entry.size != capture.size || entry.image.is_none() {
            return None;
        }
        use crate::web_frame_profile::{Phase, Span};
        let _cache_profile = Span::start(Phase::CacheCheck);
        let mut current = std::mem::take(&mut self.raster_cache.scratch);
        let eligible = capture.record(self, &mut current, false);
        let unchanged = eligible && self.raster_cache.entries.get(&capture.node)?.source == current;
        current.clear();
        self.raster_cache.scratch = current;
        if !unchanged {
            if eligible {
                capture.kind = CaptureKind::Fractional;
                self.raster_cache.queue(capture, false);
            }
            return None;
        }
        let entry = self.raster_cache.entries.get_mut(&capture.node)?;
        entry.used = capture.frame;
        entry.image.as_ref()
    }

    /// Returns true if this call emitted the entire section. A cold section has no scene
    /// recording overhead in the frame that discovers it.
    pub(crate) fn paint_cached_section(&mut self, capture: Capture, out: &mut Scene) -> bool {
        if !self
            .raster_cache
            .entries
            .get(&capture.node)
            .is_some_and(|e| e.size == capture.size)
        {
            self.raster_cache.queue(capture, true);
            return false;
        }
        #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
        let _cache_profile =
            crate::web_frame_profile::Span::start(crate::web_frame_profile::Phase::CacheCheck);
        let mut current = std::mem::take(&mut self.raster_cache.scratch);
        let eligible = capture.record(self, &mut current, false);
        if !eligible {
            current.clear();
            self.raster_cache.scratch = current;
            return false;
        }
        let entry = self.raster_cache.entries.get_mut(&capture.node).unwrap();
        let unchanged = entry.source == current;
        let transform = Affine::translate(capture.offset);
        if unchanged && let Some(image) = &entry.image {
            entry.used = capture.frame;
            Painter::new(out).draw_image(image.brush(), transform);
            #[cfg(feature = "bench-raster")]
            {
                self.raster_cache.hits += 1;
            }
        } else {
            out.append_transformed(&current, transform);
            if !unchanged {
                self.raster_cache.queue(capture, true);
            }
        }
        current.clear();
        self.raster_cache.scratch = current;
        true
    }
}

fn rasterize(source: &Scene, size: TileSize) -> Option<ImageSource> {
    if source.commands().iter().any(|command| {
        matches!(*command, Command::PushGroup(id) if !source.group(id).filters.is_empty())
    }) {
        return None;
    }
    let mut pixels = Vec::new();
    crate::render::CpuRenderer::new()
        .render_into(source, size.width, size.height, &mut pixels)
        .ok()?;
    // Only overwrite the live draw when the entire section is opaque, including its edges.
    if !pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
        return None;
    }
    Some(ImageSource::from_rgba8(size.width, size.height, pixels))
}

async fn warm() {
    loop {
        let wait = with_tree(|tree| {
            let cache = &mut tree.raster_cache;
            if cache.pending.is_empty() && cache.ahead.is_empty() {
                cache.last_frame = None;
                return None;
            }
            cache
                .last_frame
                .map(|last| WARM_PAUSE.saturating_sub(last.elapsed()))
        });
        let Some(wait) = wait else { return };
        if !wait.is_zero() {
            sleep(wait).await;
            continue;
        }
        crate::frames::idle().await;
        let request = with_tree(|tree| {
            if tree.raster_cache.last_frame.unwrap().elapsed() < WARM_PAUSE {
                return None;
            }
            let cache = &mut tree.raster_cache;
            let capture = cache
                .pending
                .pop_front()
                .or_else(|| cache.ahead.pop_front().map(|(_, c)| c))?;
            if !cache.can_fit(capture, capture.size.bytes()) {
                return None;
            }
            if !tree.exists(capture.node)
                || tree.window_of(capture.node) != Some(capture.win)
                || tree.node(capture.node).focus_within
            {
                return None;
            }
            let mut source = Scene::new();
            (capture.record(tree, &mut source, true)
                && !source.is_empty()
                && source.commands().len() <= MAX_COMMANDS)
                .then_some((capture, source))
        });
        let Some((capture, source)) = request else {
            continue;
        };
        let (source, image) = rasterize_idle(source, capture.size).await;
        with_tree(|tree| {
            if source.is_empty()
                || !tree.exists(capture.node)
                || tree.window_of(capture.node) != Some(capture.win)
                || tree
                    .raster_cache
                    .last_frame
                    .is_some_and(|last| last.elapsed() < WARM_PAUSE)
            {
                return;
            }
            let bytes = image.as_ref().map_or(0, |_| capture.size.bytes());
            if tree.raster_cache.make_room(capture, bytes) {
                tree.raster_cache.entries.insert(
                    capture.node,
                    Entry {
                        size: capture.size,
                        source,
                        image,
                        used: if capture.kind == CaptureKind::Ahead {
                            0
                        } else {
                            capture.frame
                        },
                        wanted: capture.frame,
                    },
                );
                tree.raster_cache.bytes += bytes;
                if bytes != 0 {
                    if capture.kind != CaptureKind::Visible {
                        tree.raster_cache.uploads.insert(capture.win, capture.node);
                    }
                    tree.mark_window_dirty(capture.win);
                }
            }
        });
    }
}

#[cfg(all(test, feature = "testing", not(target_arch = "wasm32")))]
mod tests {
    use std::time::Duration;

    use imaging::record::Draw;
    use peniko::Brush;

    use super::*;
    use crate::prelude::*;
    use crate::testing::{Harness, rasterize};

    fn has_tile(scene: &Scene) -> bool {
        scene.commands().iter().any(|command| {
            matches!(*command, Command::Draw(id) if matches!(scene.draw_op(id), Draw::Fill { brush: Brush::Image(_), .. }))
        })
    }

    #[test]
    fn idle_prefetch_warms_the_near_edge_and_reverses_with_the_scroll() {
        let mut sections = Vec::new();
        let mut list = None;
        let mut harness = Harness::with_size(100, 100, || {
            let rows = (0..12)
                .map(|i| {
                    let section = cached_scroll_section(text(format!("Section {i}")))
                        .style(|s| s.height(40.0).fill_width().background(Color::WHITE))
                        .build();
                    sections.push(section.id());
                    section
                })
                .collect::<Vec<_>>();
            let element = scroll(column(rows).style(|s| s.gap(0.0))).build();
            list = Some(element.id());
            element
        });
        let list = list.unwrap();
        let win = harness.window();
        with_tree(|tree| {
            let _ = tree.frame(win);
            let cache = &tree.raster_cache;
            assert_eq!(cache.pending.front().unwrap().node, sections[0]);
            assert_eq!(cache.ahead.front().unwrap().1.node, sections[3]);
            assert!(!cache.ahead.iter().any(|(_, c)| c.node == sections[4]));
        });
        harness.pump_until(Duration::from_secs(2), |_| {
            with_tree(|tree| {
                tree.raster_cache
                    .entries
                    .get(&sections[3])
                    .is_some_and(|e| e.image.is_some())
            })
        });
        with_tree(|tree| {
            assert!(
                tree.raster_cache.take_upload(win).is_some(),
                "prepare the GPU texture before the row enters view"
            );
            assert!(
                !tree.node(sections[3]).painted,
                "prefetch must leave first-paint bookkeeping alone"
            );

            tree.scroll_to(list, 0.0, 170.0);
            let _ = tree.frame(win);
            assert_eq!(tree.raster_cache.ahead.front().unwrap().1.node, sections[7]);
            tree.scroll_to(list, 0.0, 100.0);
            let _ = tree.frame(win);
            assert!(
                tree.raster_cache
                    .ahead
                    .iter()
                    .all(|(_, c)| c.node != sections[7])
            );
            assert_eq!(
                tree.raster_cache.scrolling[&list].direction,
                Vec2::new(0.0, -1.0)
            );
        });
    }

    #[test]
    fn raster_sections_keep_rendering_and_interaction_current() {
        let mut nodes = None;
        let mut harness = Harness::with_size(120, 80, || {
            let color = signal(Color::BLACK);
            let clicks = signal(0);
            let button = button("Edit")
                .on_click(move || clicks.update(|n| *n += 1))
                .build();
            let swatch = empty()
                .style(move |s| s.size(40.0, 20.0).background(color.get()))
                .build();
            let (button_id, swatch_id) = (button.id(), swatch.id());
            let child = column((button, swatch)).style(|s| s.gap(0.0).padding(5.0));
            let section = cached_scroll_section(child)
                .style(|s| s.height(60.0).fill_width().background(Color::WHITE))
                .build();
            let id = section.id();
            let list = scroll(column((section, empty().style(|s| s.height(180.0))))).build();
            nodes = Some((id, button_id, swatch_id, color, clicks, list.id()));
            list
        });
        let (section, button, swatch, color, clicks, list) = nodes.unwrap();
        let win = harness.window();
        let frame = || with_tree(|tree| tree.frame(win));
        let mut cold = frame();
        assert!(!has_tile(&cold));
        harness.pump_until(Duration::from_secs(2), |_| {
            with_tree(|tree| {
                tree.raster_cache
                    .entries
                    .get(&section)
                    .is_some_and(|e| e.image.is_some())
            })
        });
        let mut cached = frame();
        assert!(has_tile(&cached));
        assert_eq!(
            rasterize(&mut cold, 120, 80),
            rasterize(&mut cached, 120, 80)
        );
        assert!(harness.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.role() == accesskit::Role::Button && node.label() == Some("Edit")
        }));

        with_tree(|tree| tree.scroll_to(list, 0.0, 13.0));
        assert!(
            has_tile(&frame()),
            "whole-pixel scroll reuses a partly visible section"
        );
        with_tree(|tree| tree.scroll_to(list, 0.0, 13.5));
        assert!(
            !has_tile(&frame()),
            "fractional device position uses the live draw"
        );
        with_tree(|tree| tree.scroll_to(list, 0.0, 0.0));

        let cached_image_id = || {
            with_tree(|tree| {
                tree.raster_cache
                    .entries
                    .get(&section)?
                    .image
                    .as_ref()
                    .map(|image| image.brush().image.data.id())
            })
        };
        let original_image = cached_image_id();
        color.set(Color::from_rgb8(200, 30, 50));
        // Flush the reactive update without giving the idle task a turn to refresh the image.
        deltaui_reactive::run_tasks();
        let mut changed = frame();
        assert!(!has_tile(&changed));
        let point = harness.center_of(swatch);
        assert_eq!(
            rasterize(&mut changed, 120, 80)
                .get_pixel(point.x as u32, point.y as u32)
                .0,
            [200, 30, 50, 255]
        );
        harness.pump_until(Duration::from_secs(2), |_| {
            cached_image_id().is_some_and(|id| Some(id) != original_image)
        });
        assert!(has_tile(&frame()));

        let mut scaled = Scene::new();
        with_tree(|tree| {
            tree.resize(win, (120.0, 80.0), 2.0);
            tree.frame_into(win, 2.0, &mut scaled);
        });
        assert!(!has_tile(&scaled), "the old DPR cannot supply this frame");
        with_tree(|tree| tree.resize(win, (105.0, 80.0), 1.0));
        assert!(
            !has_tile(&frame()),
            "resizing the section uses the live draw"
        );
        with_tree(|tree| tree.resize(win, (120.0, 80.0), 1.0));

        harness.focus(button);
        assert!(!has_tile(&frame()), "focused controls use the live draw");
        assert_eq!(harness.focused(), Some(button));
        harness.click(button);
        assert_eq!(clicks.get(), 1);

        with_tree(|tree| {
            tree.remove_subtree(section);
            assert_eq!(tree.raster_cache.bytes, 0);
            assert!(!tree.raster_cache.entries.contains_key(&section));
        });
    }
}

#[cfg(target_arch = "wasm32")]
async fn rasterize_idle(source: Scene, size: TileSize) -> (Scene, Option<ImageSource>) {
    let image = rasterize(&source, size);
    (source, image)
}

#[cfg(not(target_arch = "wasm32"))]
async fn rasterize_idle(source: Scene, size: TileSize) -> (Scene, Option<ImageSource>) {
    let (send, mut receive) = deltaui_reactive::ui_channel();
    let _ = std::thread::Builder::new()
        .name("deltaui-raster".into())
        .spawn(move || {
            let image = rasterize(&source, size);
            let _ = send.send((source, image));
        });
    receive.recv().await.unwrap_or_default()
}
