//! Draws a recorded [`imaging`] scene with deltaui's Vello fork (FORK-03): on the CPU with
//! `vello_cpu` (the headless renderer and the fallback) and on the GPU with `vello_gpu`. One
//! [`Sink`] turns the recorded commands into Vello calls for both, so both draw the same thing
//! from the same strips; only images and glyph caches belong to one renderer.

mod cpu;
#[cfg(any(not(target_arch = "wasm32"), feature = "web-gpu"))]
mod gpu;

pub(crate) use cpu::CpuRenderer;
#[cfg(any(not(target_arch = "wasm32"), feature = "web-gpu"))]
pub(crate) use gpu::GpuRenderer;
#[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
pub(crate) use gpu::{QuadFallback, QuadLayers};

#[cfg(all(feature = "testing", not(target_arch = "wasm32")))]
pub(crate) use gpu::offscreen;
#[cfg(all(feature = "testing", not(target_arch = "wasm32")))]
pub(crate) use gpu::offscreen_damaged;
#[cfg(all(feature = "testing", not(target_arch = "wasm32")))]
pub(crate) use gpu::offscreen_with_tiles;

use imaging::filter::FilterEffectsRef;
use imaging::record::Glyph as RecordedGlyph;
use imaging::{
    AppliedMaskRef, BlurredRoundedRect, BrushRef, ClipRef, Composite, FillRef, Filter, GeometryRef,
    GlyphPixelSnap, GlyphRunRef, GlyphStyle, GroupRef, PaintSink, StrokeRef,
};
use kurbo::{Affine, BezPath, Rect, Shape as _, Stroke};
use peniko::{BlendMode, Brush, Compose, Fill, ImageBrush, Mix};
use std::sync::{Arc, OnceLock};
use vello_common::filter_effects::{EdgeMode, Filter as VelloFilter, FilterGraph, FilterPrimitive};
use vello_common::mask::Mask;
use vello_common::paint::{Image, PaintType};
use vello_common::strip_generator::CoverageTable;
use vello_cpu::Glyph;

/// Why a scene could not be drawn.
#[derive(Debug)]
pub(crate) enum Error {
    /// Unbalanced clip or group stacks in the recording.
    InvalidScene(imaging::record::ValidateError),
    /// A mask on the GPU (`vello_gpu` has none).
    UnsupportedMask,
    /// The translation went wrong (a stack underflow, a glyph run that failed).
    Internal(&'static str),
    /// The GPU renderer reported an error.
    Render(String),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidScene(error) => write!(f, "invalid scene: {error:?}"),
            Self::UnsupportedMask => f.write_str("masks are not drawn on the GPU"),
            Self::Internal(what) => write!(f, "internal error: {what}"),
            Self::Render(error) => write!(f, "GPU: {error}"),
        }
    }
}

/// What the [`Sink`] draws with: `vello_cpu`'s render context or `vello_gpu`'s scene, with the
/// resources of that renderer (images, glyph caches). The drawing calls are those of both.
pub(crate) trait Backend {
    fn set_transform(&mut self, transform: Affine);
    fn set_fill_rule(&mut self, fill_rule: Fill);
    fn set_paint_transform(&mut self, transform: Affine);
    fn set_blend_mode(&mut self, blend: BlendMode);
    fn set_paint(&mut self, paint: PaintType);
    fn set_stroke(&mut self, stroke: Stroke);
    fn fill_rect(&mut self, rect: &Rect);
    fn fill_path(&mut self, path: &BezPath);
    fn stroke_rect(&mut self, rect: &Rect);
    fn stroke_path(&mut self, path: &BezPath);
    fn push_clip_rect(&mut self, rect: &Rect);
    fn push_clip_path(&mut self, path: &BezPath);
    fn pop_clip(&mut self);
    fn push_layer(
        &mut self,
        clip: Option<&BezPath>,
        blend: BlendMode,
        opacity: f32,
        mask: Option<Mask>,
        filter: Option<VelloFilter>,
    );
    fn pop_layer(&mut self);
    fn fill_blurred_rounded_rect(&mut self, rect: &Rect, radius: f32, std_dev: f32);
    /// The paint of an image brush, and the paint transform it needs on top (an image that was
    /// shrunk to fit is drawn scaled up).
    fn image(&mut self, brush: &ImageBrush) -> Result<(Image, Affine), Error>;
    /// An image bound by the renderer (a scroll tile): only the GPU has them.
    fn external_image(
        &mut self,
        image: &imaging::ExternalImage,
        sampler: peniko::ImageSampler,
    ) -> Result<(Image, Affine), Error>;
    /// Draws a run of glyphs with the current transform and paint; `false` if it failed.
    /// Their coverage is reshaped by `coverage`, if given.
    fn glyphs(
        &mut self,
        run: &GlyphRunRef<'_>,
        glyphs: &[Glyph],
        stroke: bool,
        coverage: Option<&'static CoverageTable>,
    ) -> bool;
    /// The mask of a group, drawn from its scene.
    fn mask(&mut self, mask: &AppliedMaskRef<'_>, tolerance: f64) -> Result<Mask, Error>;
}

/// Draws a glyph run through `glifo`'s builder (the same for both renderers).
fn draw_run<'a, G: glifo::GlyphRunBackend<'a>>(
    builder: glifo::GlyphRunBuilder<'a, G>,
    run: &GlyphRunRef<'a>,
    glyphs: &[Glyph],
    stroke: bool,
    coverage: Option<&'static CoverageTable>,
) -> bool {
    let builder = builder
        .font_size(run.font_size)
        .coverage_table(coverage)
        .hint(run.pixel_snap == GlyphPixelSnap::Hinted)
        .normalized_coords(run.normalized_coords);
    let builder = match run.glyph_transform {
        Some(transform) => builder.glyph_transform(transform),
        None => builder,
    };
    let glyphs = glyphs.iter().copied();
    if stroke {
        builder.stroke_glyphs(glyphs).is_ok()
    } else {
        builder.fill_glyphs(glyphs).is_ok()
    }
}

/// Reports a draw command that failed without invalidating the frame, once per process (the
/// same text is drawn again every frame).
fn note_draw_failure(what: &str) {
    static REPORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !REPORTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        crate::crash::diag!(
            "deltaui: skipped a draw command that failed ({what}); further ones are not reported"
        );
    }
}

/// Glyphs (font bytes, collection index, glyph id) that a renderer could not draw.
fn broken_glyphs()
-> &'static std::sync::Mutex<std::collections::HashSet<((usize, usize, u32), u32)>> {
    static BROKEN: OnceLock<
        std::sync::Mutex<std::collections::HashSet<((usize, usize, u32), u32)>>,
    > = OnceLock::new();
    BROKEN.get_or_init(Default::default)
}

/// `DELTAUI_LAZY_CLIPS=off` pushes every clip right away (to compare).
fn lazy_clips() -> bool {
    static LAZY: OnceLock<bool> = OnceLock::new();
    *LAZY.get_or_init(|| !std::env::var("DELTAUI_LAZY_CLIPS").is_ok_and(|v| v == "0" || v == "off"))
}

/// A clip that is only pushed to Vello when something is drawn that is not certain to lie
/// inside it. Intersecting every shape and glyph with the clip's strips costs as much as drawing
/// it (a fifth of the CPU time of a text list on a phone); a label's clip or a scroll area's clip
/// contains almost everything drawn under it.
struct LazyClip {
    transform: Affine,
    shape: ClipShape,
    fill_rule: Fill,
    /// A rectangle in device space that lies entirely inside the clip (`None`: no cheap test).
    inner: Option<Rect>,
    /// A rectangle in device space that contains the whole clip: what lies outside it is not
    /// drawn at all.
    outer: Rect,
    /// Pushed: it clips everything drawn from now on until it is popped.
    pushed: bool,
}

enum ClipShape {
    PixelRect(Rect),
    Path(BezPath),
}

impl LazyClip {
    fn push(&self, backend: &mut impl Backend) {
        backend.set_transform(self.transform);
        backend.set_fill_rule(self.fill_rule);
        match &self.shape {
            ClipShape::PixelRect(rect) => backend.push_clip_rect(rect),
            ClipShape::Path(path) => backend.push_clip_path(path),
        }
    }
}

fn pixel_aligned_rect(transform: Affine, rect: Rect) -> Option<Rect> {
    let [a, b, c, d, _, _] = transform.as_coeffs();
    if b != 0.0 || c != 0.0 || a == 0.0 || d == 0.0 || rect.is_zero_area() {
        return None;
    }
    let rect = transform.transform_rect_bbox(rect);
    // Edges that only differ by rounding error from whole pixels are on the pixel grid.
    Some(Rect::new(
        crate::pixel_grid::whole(rect.x0)?,
        crate::pixel_grid::whole(rect.y0)?,
        crate::pixel_grid::whole(rect.x1)?,
        crate::pixel_grid::whole(rect.y1)?,
    ))
}

/// Streams recorded `imaging` commands into a [`Backend`].
pub(crate) struct Sink<B: Backend> {
    backend: B,
    tolerance: f64,
    error: Option<Error>,
    clips: Vec<LazyClip>,
    /// The layers each open group pushed (a chain of filters is one layer per filter).
    groups: Vec<u32>,
    /// Only this part of the device is drawn (see `crate::damage`): a run of glyphs that lies
    /// outside is skipped before it is shaped into the scene.
    cull: Option<Rect>,
    /// The extra paint transform of the image brush resolved last.
    image_scale: Affine,
    /// The glyphs of a run, collected (`glifo` wants to go over them more than once).
    glyphs: Vec<Glyph>,
}

impl<B: Backend> Sink<B> {
    pub(crate) fn new(backend: B, tolerance: f64) -> Self {
        Self {
            backend,
            tolerance,
            error: None,
            clips: Vec::new(),
            groups: Vec::new(),
            cull: None,
            image_scale: Affine::IDENTITY,
            glyphs: Vec::new(),
        }
    }

    /// From now on only `rect` (device pixels) is drawn, or everything (`None`).
    pub(crate) fn cull_to(&mut self, rect: Option<Rect>) {
        self.cull = rect;
    }

    /// The first error, or one for stacks left open; and the backend back.
    pub(crate) fn finish(self) -> (B, Result<(), Error>) {
        let result = match self.error {
            Some(error) => Err(error),
            None if !self.clips.is_empty() => Err(Error::Internal("unbalanced clip stack")),
            None if !self.groups.is_empty() => Err(Error::Internal("unbalanced group stack")),
            None => Ok(()),
        };
        (self.backend, result)
    }

    fn set_error_once(&mut self, error: Error) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }

    fn brush_to_paint(&mut self, brush: BrushRef<'_>, composite: Composite) -> Option<PaintType> {
        if let BrushRef::Image(imaging::ImageBrushRef {
            image: imaging::ImageRef::External(external),
            sampler,
        }) = brush
        {
            self.image_scale = Affine::IDENTITY;
            let sampler = sampler.with_alpha(sampler.alpha * composite.alpha);
            return match self.backend.external_image(external, sampler) {
                Ok((image, scale)) => {
                    self.image_scale = scale;
                    Some(Brush::Image(image))
                }
                Err(error) => {
                    note_draw_failure(&format!("image: {error}"));
                    None
                }
            };
        }
        // Scene patterns need a renderer of their own; this one has none.
        let Some(brush) = brush.as_raster() else {
            note_draw_failure("a pattern brush or an external image the renderer has no use for");
            return None;
        };
        let brush = brush.to_owned().multiply_alpha(composite.alpha);
        self.image_scale = Affine::IDENTITY;
        match brush {
            Brush::Solid(color) => Some(Brush::Solid(color)),
            Brush::Gradient(gradient) => Some(Brush::Gradient(gradient)),
            Brush::Image(image) => match self.backend.image(&image) {
                Ok((image, scale)) => {
                    self.image_scale = scale;
                    Some(Brush::Image(image))
                }
                Err(error) => {
                    // One image that can't be used costs that image, not the frame.
                    note_draw_failure(&format!("image: {error}"));
                    None
                }
            },
        }
    }

    fn geometry_to_path(&self, geometry: GeometryRef<'_>) -> BezPath {
        match geometry {
            GeometryRef::Rect(rect) => rect.to_path(self.tolerance),
            GeometryRef::RoundedRect(rounded) => rounded.to_path(self.tolerance),
            GeometryRef::Path(path) => path.clone(),
            GeometryRef::OwnedPath(path) => path,
        }
    }

    fn clip_to_path(&self, clip: ClipRef<'_>) -> (Affine, BezPath, Fill) {
        match clip {
            ClipRef::Fill {
                transform,
                shape,
                fill_rule,
            } => (transform, self.geometry_to_path(shape), fill_rule),
            ClipRef::Stroke {
                transform,
                shape,
                stroke,
            } => {
                let path = self.geometry_to_path(shape);
                let outline = kurbo::stroke(
                    path.iter(),
                    stroke,
                    &kurbo::StrokeOpts::default(),
                    self.tolerance,
                );
                (transform, outline, Fill::NonZero)
            }
        }
    }

    /// One Vello filter per filter of the chain: Vello draws graphs of a single primitive, so a
    /// chain is drawn as nested layers.
    fn filters(filters: &[Filter]) -> Vec<VelloFilter> {
        let mut out = Vec::with_capacity(filters.len());
        for filter in filters {
            let mut graph = FilterGraph::new();
            let primitive = match *filter {
                Filter::Flood { color } => FilterPrimitive::Flood { color },
                Filter::Blur {
                    std_deviation_x,
                    std_deviation_y,
                    ..
                } => FilterPrimitive::GaussianBlur {
                    std_deviation_x: std_deviation_x as f32,
                    std_deviation_y: std_deviation_y as f32,
                    edge_mode: EdgeMode::None,
                },
                Filter::DropShadow {
                    dx,
                    dy,
                    std_deviation_x,
                    std_deviation_y,
                    color,
                } => FilterPrimitive::DropShadow {
                    dx: dx as f32,
                    dy: dy as f32,
                    std_deviation: std_deviation_x.max(std_deviation_y) as f32,
                    color,
                    edge_mode: EdgeMode::None,
                },
                Filter::Offset { dx, dy } => FilterPrimitive::Offset {
                    dx: dx as f32,
                    dy: dy as f32,
                },
                // A color matrix has no Vello primitive here; the layer is drawn unfiltered.
                Filter::ColorMatrix { .. } => {
                    note_draw_failure("a color matrix filter");
                    continue;
                }
            };
            let output = graph.add(primitive, None);
            graph.set_output(output);
            out.push(VelloFilter {
                graph: Arc::new(graph),
            });
        }
        out
    }

    /// Pushes every clip that is still lazy for good (before a group opens above them).
    fn flush_clips(&mut self) {
        for clip in self.clips.iter_mut().filter(|clip| !clip.pushed) {
            clip.push(&mut self.backend);
            clip.pushed = true;
        }
    }

    /// Before a draw: pushes the clips that are still lazy for the length of this one draw,
    /// unless `bounds` (the device space box of what is about to be drawn) lies inside every
    /// one of them. Returns how many were pushed: pass it to [`pop_pending`](Self::pop_pending)
    /// after the draw. `None`: the draw is entirely outside a clip and is skipped.
    fn push_pending(&mut self, bounds: Option<Rect>) -> Option<usize> {
        if let Some(bounds) = bounds
            && self.clips.iter().any(|clip| {
                bounds.x1 <= clip.outer.x0
                    || bounds.x0 >= clip.outer.x1
                    || bounds.y1 <= clip.outer.y0
                    || bounds.y0 >= clip.outer.y1
            })
        {
            return None;
        }
        // Only the clips that don't contain the draw can cut it: pushing the others would only
        // cost (every push makes strips for its whole area).
        let mut pushed = 0;
        for clip in &self.clips {
            let inside = bounds
                .zip(clip.inner)
                .is_some_and(|(bounds, inner)| inner.contains_rect(bounds));
            if !clip.pushed && !inside {
                clip.push(&mut self.backend);
                pushed += 1;
            }
        }
        Some(pushed)
    }

    fn pop_pending(&mut self, pushed: usize) {
        for _ in 0..pushed {
            self.backend.pop_clip();
        }
    }

    /// The box a shape covers in device space, `grow` more on every side.
    fn device_bounds(transform: Affine, shape: &GeometryRef<'_>, grow: f64) -> Rect {
        let bounds = match shape {
            GeometryRef::Rect(rect) => *rect,
            GeometryRef::RoundedRect(rounded) => rounded.rect(),
            GeometryRef::Path(path) => path.bounding_box(),
            GeometryRef::OwnedPath(path) => path.bounding_box(),
        };
        transform.transform_rect_bbox(bounds.inflate(grow, grow))
    }

    /// The blend mode and paint of a draw: a transparent color copied over the destination
    /// clears it.
    fn blend_and_paint(blend: BlendMode, paint: PaintType) -> (BlendMode, PaintType) {
        match (&paint, blend.compose) {
            (Brush::Solid(color), Compose::Copy) if color.components[3] == 0.0 => (
                BlendMode::new(Mix::Normal, Compose::Clear),
                Brush::Solid(peniko::Color::from_rgba8(0, 0, 0, 255)),
            ),
            _ => (blend, paint),
        }
    }
}

impl<B: Backend> PaintSink for Sink<B> {
    fn push_clip(&mut self, clip: ClipRef<'_>) {
        if self.error.is_some() {
            return;
        }
        let lazy = lazy_clips();
        // The rectangle that certainly lies inside a rectangular or rounded rectangular clip
        // (a rounded one, less its corner radius), in device space.
        let inner = match &clip {
            ClipRef::Fill {
                transform, shape, ..
            } => {
                let rect = match shape {
                    GeometryRef::Rect(rect) => Some(*rect),
                    GeometryRef::RoundedRect(rounded) => {
                        let radii = rounded.radii();
                        let radius = radii
                            .top_left
                            .max(radii.top_right)
                            .max(radii.bottom_left)
                            .max(radii.bottom_right);
                        let inner = rounded.rect().inset(-radius);
                        (inner.width() > 0.0 && inner.height() > 0.0).then_some(inner)
                    }
                    _ => None,
                };
                let [_, b, c, _, _, _] = transform.as_coeffs();
                rect.filter(|_| lazy && b.abs() < 1e-9 && c.abs() < 1e-9)
                    .map(|rect| transform.transform_rect_bbox(rect))
            }
            ClipRef::Stroke { .. } => None,
        };
        // A rectangle with hard device-pixel edges can use Vello's viewport clip.
        // Other transforms and fractional edges keep the original coverage path.
        let pixel_rect = match &clip {
            ClipRef::Fill {
                transform,
                shape: GeometryRef::Rect(rect),
                ..
            } => pixel_aligned_rect(*transform, *rect),
            _ => None,
        };
        let (transform, shape, fill_rule, bounds) = if let Some(rect) = pixel_rect {
            (
                Affine::IDENTITY,
                ClipShape::PixelRect(rect),
                Fill::NonZero,
                rect,
            )
        } else {
            let (transform, path, fill_rule) = self.clip_to_path(clip);
            let bounds = transform.transform_rect_bbox(path.bounding_box());
            (transform, ClipShape::Path(path), fill_rule, bounds)
        };
        let outer = if lazy {
            bounds
        } else {
            Rect::new(f64::MIN, f64::MIN, f64::MAX, f64::MAX)
        };
        let clip = LazyClip {
            transform,
            shape,
            fill_rule,
            inner,
            outer,
            pushed: !lazy,
        };
        if !lazy {
            clip.push(&mut self.backend);
        }
        self.clips.push(clip);
    }

    fn pop_clip(&mut self) {
        if self.error.is_some() {
            return;
        }
        match self.clips.pop() {
            Some(clip) if clip.pushed => self.backend.pop_clip(),
            Some(_) => {}
            None => self.set_error_once(Error::Internal("pop_clip underflow")),
        }
    }

    fn push_group(&mut self, group: GroupRef<'_>) {
        if self.error.is_some() {
            return;
        }
        // The group must sit above every clip pushed so far.
        self.flush_clips();
        let mask = match &group.mask {
            Some(mask) => match self.backend.mask(mask, self.tolerance) {
                Ok(mask) => Some(mask),
                Err(error) => {
                    self.set_error_once(error);
                    return;
                }
            },
            None => None,
        };
        let mut filters = match group.filters {
            FilterEffectsRef::Chain(chain) => Self::filters(chain),
            FilterEffectsRef::Graph(_) => {
                note_draw_failure("a filter graph");
                Vec::new()
            }
        };
        let clip = group.clip.map(|clip| {
            let (transform, path, fill_rule) = self.clip_to_path(clip);
            self.backend.set_transform(transform);
            self.backend.set_fill_rule(fill_rule);
            path
        });
        if clip.is_none() {
            self.backend.set_transform(Affine::IDENTITY);
        }
        // The outer layer clips, masks and composites the result of the last filter; the
        // filters before it are layers inside, the first innermost (it is applied first).
        let last = filters.pop();
        self.backend.push_layer(
            clip.as_ref(),
            group.composite.blend,
            group.composite.alpha,
            mask,
            last,
        );
        let layers = 1 + filters.len() as u32;
        for filter in filters.into_iter().rev() {
            self.backend
                .push_layer(None, BlendMode::default(), 1.0, None, Some(filter));
        }
        self.groups.push(layers);
    }

    fn pop_group(&mut self) {
        if self.error.is_some() {
            return;
        }
        let Some(layers) = self.groups.pop() else {
            self.set_error_once(Error::Internal("pop_group underflow"));
            return;
        };
        for _ in 0..layers {
            self.backend.pop_layer();
        }
    }

    fn fill(&mut self, draw: FillRef<'_>) {
        if self.error.is_some() {
            return;
        }
        let bounds = Self::device_bounds(draw.transform, &draw.shape, 0.0);
        let Some(pushed) = self.push_pending(Some(bounds)) else {
            return;
        };
        let Some(paint) = self.brush_to_paint(draw.brush, draw.composite) else {
            self.pop_pending(pushed);
            return;
        };
        let (blend, paint) = Self::blend_and_paint(draw.composite.blend, paint);
        self.backend.set_transform(draw.transform);
        self.backend.set_fill_rule(draw.fill_rule);
        self.backend.set_paint_transform(
            draw.brush_transform.unwrap_or(Affine::IDENTITY) * self.image_scale,
        );
        self.backend.set_blend_mode(blend);
        self.backend.set_paint(paint);
        match draw.shape {
            GeometryRef::Rect(rect) => self.backend.fill_rect(&rect),
            GeometryRef::RoundedRect(rounded) => {
                let path = rounded.to_path(self.tolerance);
                self.backend.fill_path(&path);
            }
            GeometryRef::Path(path) => self.backend.fill_path(path),
            GeometryRef::OwnedPath(path) => self.backend.fill_path(&path),
        }
        self.pop_pending(pushed);
    }

    fn stroke(&mut self, draw: StrokeRef<'_>) {
        if self.error.is_some() {
            return;
        }
        let reach = draw.stroke.width * draw.stroke.miter_limit.max(1.0);
        let bounds = Self::device_bounds(draw.transform, &draw.shape, reach);
        let Some(pushed) = self.push_pending(Some(bounds)) else {
            return;
        };
        let Some(paint) = self.brush_to_paint(draw.brush, draw.composite) else {
            self.pop_pending(pushed);
            return;
        };
        let (blend, paint) = Self::blend_and_paint(draw.composite.blend, paint);
        self.backend.set_transform(draw.transform);
        self.backend.set_stroke(draw.stroke.clone());
        self.backend.set_paint_transform(
            draw.brush_transform.unwrap_or(Affine::IDENTITY) * self.image_scale,
        );
        self.backend.set_blend_mode(blend);
        self.backend.set_paint(paint);
        match draw.shape {
            GeometryRef::Rect(rect) => self.backend.stroke_rect(&rect),
            GeometryRef::RoundedRect(rounded) => {
                let path = rounded.to_path(self.tolerance);
                self.backend.stroke_path(&path);
            }
            GeometryRef::Path(path) => self.backend.stroke_path(path),
            GeometryRef::OwnedPath(path) => self.backend.stroke_path(&path),
        }
        self.pop_pending(pushed);
    }

    fn glyph_run(&mut self, run: GlyphRunRef<'_>, glyphs: &mut dyn Iterator<Item = RecordedGlyph>) {
        if self.error.is_some() {
            return;
        }
        self.glyphs.clear();
        self.glyphs.extend(glyphs.map(|glyph| Glyph {
            id: glyph.id,
            x: glyph.x,
            y: glyph.y,
        }));
        if let Some(cull) = self.cull {
            let Some(first) = self.glyphs.first() else {
                return;
            };
            let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
            for g in &self.glyphs {
                (x0, y0, x1, y1) = (x0.min(g.x), y0.min(g.y), x1.max(g.x), y1.max(g.y));
            }
            let em = f64::from(run.font_size);
            let extra = if run.glyph_transform.is_some() {
                em
            } else {
                0.0
            } + run.font_embolden.x.max(run.font_embolden.y) * em
                + match run.style {
                    GlyphStyle::Fill => 0.0,
                    GlyphStyle::Stroke(s) => s.width * s.miter_limit.max(2.0),
                };
            let origins = Rect::new(x0.into(), y0.into(), x1.into(), y1.into());
            let bounds = crate::damage::glyphs_bounds(&run.transform, origins, em, extra);
            if bounds.x1 <= cull.x0
                || bounds.x0 >= cull.x1
                || bounds.y1 <= cull.y0
                || bounds.y0 >= cull.y1
            {
                return;
            }
        }
        let Some(paint) = self.brush_to_paint(run.brush, run.composite) else {
            return;
        };
        // Text to be blended as in linear light carries its background in the brush
        // transform, which a solid brush doesn't use.
        let behind = crate::text_blend::background_of(run.brush_transform);
        let coverage = behind.and_then(|b| crate::text_blend::table(run.brush, b));
        let brush_transform = run.brush_transform.filter(|_| behind.is_none());
        // The bounds of a run are not known here: the clips that are still lazy are pushed.
        let pushed = self.push_pending(None).unwrap_or(0);
        self.backend.set_transform(run.transform);
        self.backend
            .set_paint_transform(brush_transform.unwrap_or(Affine::IDENTITY) * self.image_scale);
        self.backend.set_blend_mode(run.composite.blend);
        self.backend.set_paint(paint);
        let stroke = match run.style {
            GlyphStyle::Fill => {
                self.backend.set_fill_rule(Fill::NonZero);
                false
            }
            GlyphStyle::Stroke(stroke) => {
                self.backend.set_stroke(stroke.clone());
                true
            }
        };
        let font = (
            run.font.data.data().as_ptr() as usize,
            run.font.data.len(),
            run.font.index,
        );
        // Glyphs that failed before are drawn as the font's `.notdef` (the empty box).
        let known = broken_glyphs()
            .lock()
            .map(|set| !set.is_empty())
            .unwrap_or(false);
        if known && let Ok(set) = broken_glyphs().lock() {
            for glyph in &mut self.glyphs {
                if set.contains(&(font, glyph.id)) {
                    glyph.id = 0;
                }
            }
        }
        if !self.backend.glyphs(&run, &self.glyphs, stroke, coverage) {
            // `glifo` still drew every glyph that worked. Find the ones that did not (once),
            // and draw the `.notdef` box for them, now and in later frames.
            note_draw_failure("a glyph could not be rendered");
            let all = std::mem::take(&mut self.glyphs);
            let mut notdef = Vec::new();
            for glyph in &all {
                if glyph.id != 0
                    && !self
                        .backend
                        .glyphs(&run, std::slice::from_ref(glyph), stroke, coverage)
                {
                    if let Ok(mut set) = broken_glyphs().lock() {
                        set.insert((font, glyph.id));
                    }
                    notdef.push(Glyph { id: 0, ..*glyph });
                }
            }
            if !notdef.is_empty() {
                self.backend.glyphs(&run, &notdef, stroke, coverage);
            }
            self.glyphs = all;
        }
        self.pop_pending(pushed);
    }

    fn blurred_rounded_rect(&mut self, draw: BlurredRoundedRect) {
        if self.error.is_some() {
            return;
        }
        // A blur reaches about three standard deviations beyond the rectangle.
        let reach = 3.0 * draw.std_dev.abs();
        let bounds = draw
            .transform
            .transform_rect_bbox(draw.rect.inflate(reach, reach));
        let Some(pushed) = self.push_pending(Some(bounds)) else {
            return;
        };
        #[expect(clippy::cast_possible_truncation, reason = "Vello takes f32")]
        let (radius, std_dev) = (draw.radius as f32, draw.std_dev as f32);
        self.backend.set_transform(draw.transform);
        self.backend.set_paint_transform(Affine::IDENTITY);
        self.backend.set_blend_mode(draw.composite.blend);
        self.backend.set_paint(Brush::Solid(
            draw.color.multiply_alpha(draw.composite.alpha),
        ));
        self.backend
            .fill_blurred_rounded_rect(&draw.rect, radius, std_dev);
        self.pop_pending(pushed);
    }
}
