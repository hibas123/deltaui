// Copyright 2026 the Imaging Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::Error;
use crate::{
    VelloHybridRenderer,
    glyph_cache::{self, GlyphCache, GlyphKey},
    image_registry::HybridImageUploadSession,
};
use imaging::{
    BlurredRoundedRect, ClipRef, Composite, FillRef, GeometryRef, GlyphRunRef, GroupRef, PaintSink,
    StrokeRef,
};
use kurbo::{Affine, Shape as _};
use peniko::{Brush, BrushRef, ImageBrush, Style};
use vello_common::glyph::Glyph as VelloGlyph;

/// Borrowed adapter that streams `imaging` commands into an existing [`vello_hybrid::Scene`].
pub struct VelloHybridSceneSink<'a> {
    scene: &'a mut vello_hybrid::Scene,
    image_upload: Option<HybridImageUploadSession<'a>>,
    /// PATCH (deltaui): rasterized glyphs (only with a renderer: they are images).
    glyph_cache: Option<&'a mut GlyphCache>,
    tolerance: f64,
    error: Option<Error>,
    clip_depth: u32,
    group_depth: u32,
    /// PATCH (deltaui): clips that are not pushed to the scene yet (see [`LazyClip`]).
    clips: Vec<LazyClip>,
}

/// PATCH (deltaui): a clip that is only pushed to `vello_hybrid` when something is drawn that is
/// not certain to lie inside it. Intersecting every shape and glyph with the clip's strips costs
/// as much as drawing it (a fifth of the CPU time of a text list); a label's clip or a scroll
/// area's clip contains almost everything drawn under it.
/// PATCH (deltaui): off, every clip is pushed before the first thing drawn under it (for tests
/// that compare the two).
pub(crate) static LAZY_CLIPS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

struct LazyClip {
    transform: Affine,
    path: kurbo::BezPath,
    fill_rule: peniko::Fill,
    /// A rectangle in device space that lies entirely inside the clip (`None`: no cheap test).
    inner: Option<kurbo::Rect>,
    /// A rectangle in device space that contains the whole clip: what lies outside it is not
    /// drawn at all.
    outer: kurbo::Rect,
    /// Pushed to the scene: it clips everything drawn from now on until it is popped.
    pushed: bool,
}

impl core::fmt::Debug for VelloHybridSceneSink<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("VelloHybridSceneSink")
            .field("tolerance", &self.tolerance)
            .field("error", &self.error)
            .field("clip_depth", &self.clip_depth)
            .field("group_depth", &self.group_depth)
            .finish_non_exhaustive()
    }
}

impl<'a> VelloHybridSceneSink<'a> {
    /// Wrap an existing [`vello_hybrid::Scene`].
    pub fn new(scene: &'a mut vello_hybrid::Scene) -> Self {
        Self {
            scene,
            image_upload: None,
            glyph_cache: None,
            tolerance: 0.1,
            error: None,
            clip_depth: 0,
            group_depth: 0,
            clips: Vec::new(),
        }
    }

    /// Wrap an existing [`vello_hybrid::Scene`] and use `renderer` to upload image brushes on
    /// demand.
    ///
    /// This is the native-scene path for image brushes. Uploaded images are cached on the
    /// renderer and reused across subsequent recordings and renders.
    pub fn with_renderer(
        scene: &'a mut vello_hybrid::Scene,
        renderer: &'a mut VelloHybridRenderer,
    ) -> Self {
        let (session, glyph_cache) =
            renderer.begin_image_upload_session("imaging_vello_hybrid scene upload images");
        Self {
            scene,
            image_upload: Some(session),
            glyph_cache: Some(glyph_cache),
            tolerance: 0.1,
            error: None,
            clip_depth: 0,
            group_depth: 0,
            clips: Vec::new(),
        }
    }

    /// Set the tolerance used when converting rounded rectangles to paths.
    pub fn set_tolerance(&mut self, tolerance: f64) {
        self.tolerance = tolerance;
    }

    /// Return the first deferred translation error, if any, and ensure clip/group stacks are balanced.
    pub fn finish(&mut self) -> Result<(), Error> {
        let result = if let Some(err) = self.error.take() {
            Err(err)
        } else if self.clip_depth != 0 {
            Err(Error::Internal("unbalanced clip stack"))
        } else if self.group_depth != 0 {
            Err(Error::Internal("unbalanced group stack"))
        } else {
            Ok(())
        };

        if let Some(mut image_upload) = self.image_upload.take() {
            image_upload.finish(result.is_ok());
        }

        result
    }

    fn set_error_once(&mut self, err: Error) {
        if self.error.is_none() {
            self.error = Some(err);
        }
    }

    fn brush_to_paint(
        &mut self,
        brush: BrushRef<'_>,
        composite: Composite,
    ) -> Option<vello_common::paint::PaintType> {
        let brush = brush.to_owned().multiply_alpha(composite.alpha);
        match brush {
            Brush::Solid(c) => Some(Brush::Solid(c)),
            Brush::Gradient(g) => Some(Brush::Gradient(g)),
            Brush::Image(image) => self.resolve_image_brush(&image).map(Brush::Image),
        }
    }

    fn resolve_image_brush(&mut self, image: &ImageBrush) -> Option<vello_common::paint::Image> {
        let Some(image_upload) = self.image_upload.as_mut() else {
            self.set_error_once(Error::UnsupportedImageBrush);
            return None;
        };
        match image_upload.resolve_image_brush(image) {
            Ok(image) => Some(image),
            Err(err) => {
                self.set_error_once(err);
                None
            }
        }
    }

    fn geometry_to_path(&self, geom: GeometryRef<'_>) -> kurbo::BezPath {
        match geom {
            GeometryRef::Rect(r) => r.to_path(self.tolerance),
            GeometryRef::RoundedRect(rr) => rr.to_path(self.tolerance),
            GeometryRef::Path(p) => p.clone(),
            GeometryRef::OwnedPath(p) => p,
        }
    }

    fn clip_to_path(&mut self, clip: ClipRef<'_>) -> (Affine, kurbo::BezPath, peniko::Fill) {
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
                (transform, outline, peniko::Fill::NonZero)
            }
        }
    }

    /// Pushes every clip that is still lazy for good (before a group opens above them).
    fn flush_clips(&mut self) {
        for clip in self.clips.iter_mut().filter(|clip| !clip.pushed) {
            self.scene.set_transform(clip.transform);
            self.scene.set_fill_rule(clip.fill_rule);
            self.scene.push_clip_path(&clip.path);
            clip.pushed = true;
        }
    }

    /// Before a draw: pushes the clips that are still lazy for the length of this one draw,
    /// unless `bounds` (the device space box of what is about to be drawn) lies inside every
    /// one of them. Returns how many were pushed: call [`pop_pending`](Self::pop_pending) with
    /// it after the draw, or `None` if the draw is entirely outside a clip and can be skipped.
    /// Clips stay lazy: a draw that crosses an edge pays for the clip, the
    /// thousand drawn inside it do not (`None`: bounds unknown, push them).
    fn push_pending(&mut self, bounds: Option<kurbo::Rect>) -> Option<usize> {
        Self::push_pending_in(self.scene, &mut self.clips, bounds)
    }

    /// [`push_pending`](Self::push_pending) on just the fields it needs, for callers that hold
    /// other fields.
    fn push_pending_in(
        scene: &mut vello_hybrid::Scene,
        clips: &mut [LazyClip],
        bounds: Option<kurbo::Rect>,
    ) -> Option<usize> {
        if let Some(bounds) = bounds
            && clips.iter().any(|clip| {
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
        let cuts = |clip: &LazyClip| {
            !clip.pushed
                && !bounds
                    .zip(clip.inner)
                    .is_some_and(|(bounds, inner)| inner.contains_rect(bounds))
        };
        let mut pushed = 0;
        for clip in clips.iter().filter(|clip| cuts(clip)) {
            scene.set_transform(clip.transform);
            scene.set_fill_rule(clip.fill_rule);
            scene.push_clip_path(&clip.path);
            pushed += 1;
        }
        Some(pushed)
    }

    fn pop_pending(scene: &mut vello_hybrid::Scene, pushed: usize) {
        for _ in 0..pushed {
            scene.pop_clip_path();
        }
    }

    /// The box a shape covers in device space (`None` if the transform isn't a scale and move).
    fn device_bounds(transform: Affine, shape: &GeometryRef<'_>, grow: f64) -> Option<kurbo::Rect> {
        let bounds = match shape {
            GeometryRef::Rect(rect) => *rect,
            GeometryRef::RoundedRect(rounded) => rounded.rect(),
            GeometryRef::Path(path) => path.bounding_box(),
            GeometryRef::OwnedPath(path) => path.bounding_box(),
        };
        Some(transform.transform_rect_bbox(bounds.inflate(grow, grow)))
    }

    fn draw_glyph_run(
        &mut self,
        glyph_run: GlyphRunRef<'_>,
        glyphs: &mut dyn Iterator<Item = imaging::record::Glyph>,
    ) {
        if self.draw_glyph_run_cached(&glyph_run, glyphs) {
            return;
        }
        let Some(paint) = self.brush_to_paint(glyph_run.brush, glyph_run.composite) else {
            return;
        };
        let pushed = self.push_pending(None).unwrap_or(0);
        self.scene.set_transform(glyph_run.transform);
        self.scene
            .set_paint_transform(glyph_run.brush_transform.unwrap_or(Affine::IDENTITY));
        self.scene.set_blend_mode(glyph_run.composite.blend);
        self.scene.set_paint(paint);

        match glyph_run.style {
            Style::Fill(fill_rule) => {
                self.scene.set_fill_rule(*fill_rule);
                let builder = self
                    .scene
                    .glyph_run(glyph_run.font)
                    .font_size(glyph_run.font_size)
                    .hint(glyph_run.hint)
                    .normalized_coords(glyph_run.normalized_coords);
                let builder = if let Some(transform) = glyph_run.glyph_transform {
                    builder.glyph_transform(transform)
                } else {
                    builder
                };
                let glyphs = glyphs.map(|glyph| VelloGlyph {
                    id: glyph.id,
                    x: glyph.x,
                    y: glyph.y,
                });
                builder.fill_glyphs(glyphs);
            }
            Style::Stroke(stroke) => {
                self.scene.set_stroke(stroke.clone());
                let builder = self
                    .scene
                    .glyph_run(glyph_run.font)
                    .font_size(glyph_run.font_size)
                    .hint(glyph_run.hint)
                    .normalized_coords(glyph_run.normalized_coords);
                let builder = if let Some(transform) = glyph_run.glyph_transform {
                    builder.glyph_transform(transform)
                } else {
                    builder
                };
                let glyphs = glyphs.map(|glyph| VelloGlyph {
                    id: glyph.id,
                    x: glyph.x,
                    y: glyph.y,
                });
                builder.stroke_glyphs(glyphs);
            }
        }
        Self::pop_pending(self.scene, pushed);
    }

    /// PATCH (deltaui): draws a run of filled glyphs from the glyph cache, as tinted images on
    /// whole device pixels. Returns `false`, having consumed nothing, if the run needs the general
    /// path (strokes, gradients, rotation, huge glyphs, ...).
    fn draw_glyph_run_cached(
        &mut self,
        run: &GlyphRunRef<'_>,
        glyphs: &mut dyn Iterator<Item = imaging::record::Glyph>,
    ) -> bool {
        use vello_common::paint::{PaintType, Tint, TintMode};

        let (Some(cache), Some(upload)) =
            (self.glyph_cache.as_deref_mut(), self.image_upload.as_mut())
        else {
            return false;
        };
        if cache.disabled
            || !matches!(run.style, Style::Fill(_))
            || run.glyph_transform.is_some()
            || run.brush_transform.is_some()
        {
            return false;
        }
        // A plain color, and a transform that only scales (the same in x and y) and moves.
        let BrushRef::Solid(color) = run.brush else {
            return false;
        };
        let [sx, b, c, sy, tx, ty] = run.transform.as_coeffs();
        let uniform = (sx - sy).abs() <= 1e-4 * sx.abs().max(1.0);
        if b.abs() > 1e-6 || c.abs() > 1e-6 || sx <= 0.0 || !uniform {
            return false;
        }
        let pixel_size = run.font_size * sx as f32;
        if !(1.0..=glyph_cache::MAX_PIXEL_SIZE).contains(&pixel_size) {
            return false;
        }

        let color = color.multiply_alpha(run.composite.alpha);
        self.scene.set_blend_mode(run.composite.blend);
        self.scene.set_paint_transform(Affine::IDENTITY);
        self.scene.set_tint(Some(Tint {
            color,
            mode: TintMode::AlphaMask,
        }));
        let subpixels = glyph_cache::SUBPIXELS as f64;
        for glyph in glyphs {
            let x = sx * f64::from(glyph.x) + tx;
            let y = sy * f64::from(glyph.y) + ty;
            // Whole pixels vertically, quarters horizontally.
            let quarters = (x * subpixels).round();
            let whole = (quarters / subpixels).floor();
            let subpixel = (quarters - whole * subpixels) as u8;
            let baseline = y.round();
            let key = GlyphKey::new(
                run.font,
                glyph.id,
                pixel_size,
                subpixel,
                run.hint,
                run.normalized_coords,
            );
            let cached = cache.get(&key, run.font, pixel_size, run.normalized_coords);
            let Some(brush) = &cached.image else {
                continue;
            };
            let image = match upload.resolve_image_brush(brush) {
                Ok(image) => image,
                Err(error) => {
                    if self.error.is_none() {
                        self.error = Some(error);
                    }
                    break;
                }
            };
            let (left, top) = (
                whole + f64::from(cached.left),
                baseline + f64::from(cached.top),
            );
            let Some(pushed) = Self::push_pending_in(
                self.scene,
                &mut self.clips,
                Some(kurbo::Rect::new(
                    left,
                    top,
                    left + f64::from(cached.width),
                    top + f64::from(cached.height),
                )),
            ) else {
                continue;
            };
            self.scene.set_paint(PaintType::Image(image));
            self.scene.set_transform(Affine::translate((left, top)));
            self.scene.fill_rect(&kurbo::Rect::new(
                0.0,
                0.0,
                f64::from(cached.width),
                f64::from(cached.height),
            ));
            Self::pop_pending(self.scene, pushed);
        }
        self.scene.reset_tint();
        true
    }

    fn draw_blurred_rounded_rect(&mut self, _draw: BlurredRoundedRect) {
        self.set_error_once(Error::UnsupportedBlurredRoundedRect);
    }
}

impl PaintSink for VelloHybridSceneSink<'_> {
    fn push_clip(&mut self, clip: ClipRef<'_>) {
        if self.error.is_some() {
            return;
        }
        // The rectangle that certainly lies inside a rectangular or rounded rectangular clip
        // (a rounded one, less its corner radius), in device space.
        let lazy = LAZY_CLIPS.load(std::sync::atomic::Ordering::Relaxed);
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
        let (transform, path, fill_rule) = self.clip_to_path(clip);
        let outer = transform.transform_rect_bbox(path.bounding_box());
        if !lazy {
            // As before: the clip is on the scene right away and nothing is skipped.
            self.scene.set_transform(transform);
            self.scene.set_fill_rule(fill_rule);
            self.scene.push_clip_path(&path);
        }
        self.clips.push(LazyClip {
            transform,
            path,
            fill_rule,
            inner,
            outer: if lazy {
                outer
            } else {
                kurbo::Rect::new(f64::MIN, f64::MIN, f64::MAX, f64::MAX)
            },
            pushed: !lazy,
        });
        self.clip_depth += 1;
    }

    fn pop_clip(&mut self) {
        if self.error.is_some() {
            return;
        }
        let Some(clip) = self.clips.pop() else {
            self.set_error_once(Error::Internal("pop_clip underflow"));
            return;
        };
        if clip.pushed {
            self.scene.pop_clip_path();
        }
        self.clip_depth -= 1;
    }

    fn push_group(&mut self, group: GroupRef<'_>) {
        if self.error.is_some() {
            return;
        }
        if group.mask.is_some() {
            self.set_error_once(Error::UnsupportedMask);
            return;
        }
        if !group.filters.is_empty() {
            self.set_error_once(Error::UnsupportedFilter);
            return;
        }
        // The group must sit above every clip pushed so far.
        self.flush_clips();
        let clip_path = group.clip.map(|clip| {
            let (xf, path, fill_rule) = self.clip_to_path(clip);
            self.scene.set_transform(xf);
            self.scene.set_fill_rule(fill_rule);
            path
        });

        let blend = Some(group.composite.blend);
        let opacity = Some(group.composite.alpha);
        self.scene
            .push_layer(clip_path.as_ref(), blend, opacity, None, None);
        self.group_depth += 1;
    }

    fn pop_group(&mut self) {
        if self.error.is_some() {
            return;
        }
        if self.group_depth == 0 {
            self.set_error_once(Error::Internal("pop_group underflow"));
            return;
        }
        self.scene.pop_layer();
        self.group_depth -= 1;
    }

    fn fill(&mut self, draw: FillRef<'_>) {
        if self.error.is_some() {
            return;
        }

        let bounds = Self::device_bounds(draw.transform, &draw.shape, 0.0);
        let Some(pushed) = self.push_pending(bounds) else {
            return;
        };
        let Some(paint) = self.brush_to_paint(draw.brush, draw.composite) else {
            Self::pop_pending(self.scene, pushed);
            return;
        };
        self.scene.set_transform(draw.transform);
        self.scene.set_fill_rule(draw.fill_rule);
        self.scene
            .set_paint_transform(draw.brush_transform.unwrap_or(Affine::IDENTITY));

        let (blend, paint) = match (&paint, draw.composite.blend.compose) {
            (Brush::Solid(c), peniko::Compose::Copy) if c.components[3] == 0.0 => (
                peniko::BlendMode::new(peniko::Mix::Normal, peniko::Compose::Clear),
                Brush::Solid(peniko::Color::from_rgba8(0, 0, 0, 255)),
            ),
            _ => (draw.composite.blend, paint),
        };

        self.scene.set_blend_mode(blend);
        self.scene.set_paint(paint);

        match draw.shape {
            GeometryRef::Rect(r) => self.scene.fill_rect(&r),
            GeometryRef::RoundedRect(rr) => {
                let path = rr.to_path(self.tolerance);
                self.scene.fill_path(&path);
            }
            GeometryRef::Path(p) => self.scene.fill_path(p),
            GeometryRef::OwnedPath(p) => self.scene.fill_path(&p),
        }
        Self::pop_pending(self.scene, pushed);
    }

    fn stroke(&mut self, draw: StrokeRef<'_>) {
        if self.error.is_some() {
            return;
        }

        let reach = draw.stroke.width * draw.stroke.miter_limit.max(1.0);
        let bounds = Self::device_bounds(draw.transform, &draw.shape, reach);
        let Some(pushed) = self.push_pending(bounds) else {
            return;
        };
        let Some(paint) = self.brush_to_paint(draw.brush, draw.composite) else {
            Self::pop_pending(self.scene, pushed);
            return;
        };
        self.scene.set_transform(draw.transform);
        self.scene.set_stroke(draw.stroke.clone());
        self.scene
            .set_paint_transform(draw.brush_transform.unwrap_or(Affine::IDENTITY));

        let (blend, paint) = match (&paint, draw.composite.blend.compose) {
            (Brush::Solid(c), peniko::Compose::Copy) if c.components[3] == 0.0 => (
                peniko::BlendMode::new(peniko::Mix::Normal, peniko::Compose::Clear),
                Brush::Solid(peniko::Color::from_rgba8(0, 0, 0, 255)),
            ),
            _ => (draw.composite.blend, paint),
        };

        self.scene.set_blend_mode(blend);
        self.scene.set_paint(paint);

        match draw.shape {
            GeometryRef::Rect(r) => self.scene.stroke_rect(&r),
            GeometryRef::RoundedRect(rr) => {
                let path = rr.to_path(self.tolerance);
                self.scene.stroke_path(&path);
            }
            GeometryRef::Path(p) => self.scene.stroke_path(p),
            GeometryRef::OwnedPath(p) => self.scene.stroke_path(&p),
        }
        Self::pop_pending(self.scene, pushed);
    }

    fn glyph_run(
        &mut self,
        draw: GlyphRunRef<'_>,
        glyphs: &mut dyn Iterator<Item = imaging::record::Glyph>,
    ) {
        if self.error.is_some() {
            return;
        }
        self.draw_glyph_run(draw, glyphs);
    }

    fn blurred_rounded_rect(&mut self, draw: BlurredRoundedRect) {
        if self.error.is_some() {
            return;
        }
        self.draw_blurred_rounded_rect(draw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use imaging::{Filter, MaskMode, MaskRef, record};
    use peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};
    use std::sync::Arc;

    #[test]
    fn hybrid_scene_sink_reports_clip_underflow() {
        let mut scene = vello_hybrid::Scene::new(32, 32);
        scene.reset();
        let mut sink = VelloHybridSceneSink::new(&mut scene);
        sink.pop_clip();
        assert!(matches!(
            sink.finish(),
            Err(Error::Internal("pop_clip underflow"))
        ));
    }

    #[test]
    fn hybrid_scene_sink_rejects_filters() {
        let mut scene = vello_hybrid::Scene::new(32, 32);
        scene.reset();
        let mut sink = VelloHybridSceneSink::new(&mut scene);
        sink.push_group(GroupRef::new().with_filters(&[Filter::blur(2.0)]));
        assert!(matches!(sink.finish(), Err(Error::UnsupportedFilter)));
    }

    #[test]
    fn hybrid_scene_sink_rejects_image_brushes_without_resolver() {
        let mut scene = vello_hybrid::Scene::new(32, 32);
        scene.reset();
        let mut sink = VelloHybridSceneSink::new(&mut scene);
        let image = Brush::Image(ImageBrush::new(ImageData {
            data: Blob::new(Arc::new([255_u8; 16])),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: 2,
            height: 2,
        }));
        sink.fill(FillRef::new(kurbo::Rect::new(0.0, 0.0, 8.0, 8.0), &image));
        assert!(matches!(sink.finish(), Err(Error::UnsupportedImageBrush)));
    }

    #[test]
    fn hybrid_scene_sink_rejects_masks() {
        let mut mask = record::Scene::new();
        mask.fill(FillRef::new(
            kurbo::Rect::new(0.0, 0.0, 8.0, 8.0),
            peniko::Color::WHITE,
        ));
        let mut content = record::Scene::new();
        content.fill(FillRef::new(
            kurbo::Rect::new(1.0, 1.0, 7.0, 7.0),
            peniko::Color::BLACK,
        ));

        let mut scene = vello_hybrid::Scene::new(32, 32);
        scene.reset();
        let mut sink = VelloHybridSceneSink::new(&mut scene);
        sink.push_group(GroupRef::new().with_mask(MaskRef::new(MaskMode::Luminance, &mask)));
        sink.fill(FillRef::new(
            kurbo::Rect::new(1.0, 1.0, 7.0, 7.0),
            peniko::Color::BLACK,
        ));
        sink.pop_group();
        assert!(matches!(sink.finish(), Err(Error::UnsupportedMask)));
    }
}
