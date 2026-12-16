//! The CPU renderer: `vello_cpu` from deltaui's Vello fork, writing RGBA8 pixels. It draws the
//! headless test frames, the browser's fallback and the desktop's software path.

use std::collections::HashMap;

use imaging::record::{Scene, replay, replay_transformed};
use imaging::{AppliedMaskRef, GlyphRunRef, MaskMode};
use kurbo::{Affine, BezPath, Rect, Stroke};
use peniko::{BlendMode, Fill, ImageBrush};
use vello_common::filter_effects::Filter as VelloFilter;
use vello_common::mask::Mask;
use vello_common::paint::{Image, ImageSource, PaintType};
use vello_common::pixmap::{Pixmap, PixmapMut, unpremultiply_rgba8};
use vello_common::strip_generator::CoverageTable;
use vello_cpu::{Glyph, RasterizerSettings, RenderContext, RenderSettings, Resources};

use super::{Backend, Error, Sink, draw_run};

/// Images converted to Vello's premultiplied pixmaps, by the identity of their data.
#[derive(Default)]
struct Images {
    map: HashMap<(u64, u32, u32), (ImageSource, u64)>,
    frame: u64,
}

impl Images {
    /// Images not drawn for this many frames are dropped.
    const KEEP_FRAMES: u64 = 120;

    fn get(&mut self, brush: &ImageBrush) -> ImageSource {
        let image = &brush.image;
        let key = (image.data.id(), image.width, image.height);
        let frame = self.frame;
        let entry = self
            .map
            .entry(key)
            .or_insert_with(|| (ImageSource::from_peniko_image_data(image), frame));
        entry.1 = frame;
        entry.0.clone()
    }

    fn next_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.map
            .retain(|_, (_, used)| *used + Self::KEEP_FRAMES >= frame);
    }
}

/// Draws recorded scenes on the CPU.
pub(crate) struct CpuRenderer {
    /// The context of the last size drawn (kept: it owns the strip caches).
    ctx: Option<RenderContext>,
    resources: Resources,
    images: Images,
    tolerance: f64,
}

impl Default for CpuRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuRenderer {
    pub(crate) fn new() -> Self {
        Self {
            ctx: None,
            resources: Resources::new(),
            images: Images::default(),
            tolerance: 0.1,
        }
    }

    /// Draws `scene` on `width` × `height` pixels into `out`: RGBA8 with straight (not
    /// premultiplied) alpha, rows packed, transparent where nothing is drawn.
    pub(crate) fn render_into(
        &mut self,
        scene: &Scene,
        width: u32,
        height: u32,
        out: &mut Vec<u8>,
    ) -> Result<(), Error> {
        scene.validate().map_err(Error::InvalidScene)?;
        let w = u16::try_from(width.max(1)).map_err(|_| Error::Internal("width too large"))?;
        let h = u16::try_from(height.max(1)).map_err(|_| Error::Internal("height too large"))?;
        let ctx = match &mut self.ctx {
            Some(ctx) if ctx.width() == w && ctx.height() == h => {
                ctx.reset();
                ctx
            }
            slot => slot.insert(RenderContext::new_with(w, h, RenderSettings::default())),
        };
        self.images.next_frame();
        let backend = CpuBackend {
            ctx,
            resources: &mut self.resources,
            images: &mut self.images,
        };
        let mut sink = Sink::new(backend, self.tolerance);
        replay(scene, &mut sink);
        sink.finish().1?;
        let ctx = self.ctx.as_mut().expect("set above");
        ctx.flush();
        // The rasterizer clears the whole destination, including untouched tiles.
        out.resize(usize::from(w) * usize::from(h) * 4, 0);
        let target = PixmapMut::new(w, h, out).ok_or(Error::Internal("target buffer"))?;
        ctx.render_with(target, &mut self.resources, RasterizerSettings::default());
        unpremultiply_rgba8(out);
        Ok(())
    }
}

struct CpuBackend<'a> {
    ctx: &'a mut RenderContext,
    resources: &'a mut Resources,
    images: &'a mut Images,
}

impl Backend for CpuBackend<'_> {
    fn set_transform(&mut self, transform: Affine) {
        self.ctx.set_transform(transform);
    }
    fn set_fill_rule(&mut self, fill_rule: Fill) {
        self.ctx.set_fill_rule(fill_rule);
    }
    fn set_paint_transform(&mut self, transform: Affine) {
        self.ctx.set_paint_transform(transform);
    }
    fn set_blend_mode(&mut self, blend: BlendMode) {
        self.ctx.set_blend_mode(blend);
    }
    fn set_paint(&mut self, paint: PaintType) {
        self.ctx.set_paint(paint);
    }
    fn set_stroke(&mut self, stroke: Stroke) {
        self.ctx.set_stroke(stroke);
    }
    fn fill_rect(&mut self, rect: &Rect) {
        self.ctx.fill_rect(rect);
    }
    fn fill_path(&mut self, path: &BezPath) {
        self.ctx.fill_path(path);
    }
    fn stroke_rect(&mut self, rect: &Rect) {
        self.ctx.stroke_rect(rect);
    }
    fn stroke_path(&mut self, path: &BezPath) {
        self.ctx.stroke_path(path);
    }
    fn push_clip_rect(&mut self, rect: &Rect) {
        self.ctx.push_clip_rect(rect);
    }
    fn push_clip_path(&mut self, path: &BezPath) {
        self.ctx.push_clip_path(path);
    }
    fn pop_clip(&mut self) {
        self.ctx.pop_clip();
    }
    fn push_layer(
        &mut self,
        clip: Option<&BezPath>,
        blend: BlendMode,
        opacity: f32,
        mask: Option<Mask>,
        filter: Option<VelloFilter>,
    ) {
        self.ctx
            .push_layer(clip, Some(blend), Some(opacity), mask, filter);
    }
    fn pop_layer(&mut self) {
        self.ctx.pop_layer();
    }
    fn fill_blurred_rounded_rect(&mut self, rect: &Rect, radius: f32, std_dev: f32) {
        self.ctx.fill_blurred_rounded_rect(rect, radius, std_dev);
    }
    fn external_image(
        &mut self,
        _image: &imaging::ExternalImage,
        _sampler: peniko::ImageSampler,
    ) -> Result<(Image, Affine), Error> {
        Err(Error::Internal("the CPU renderer has no external images"))
    }
    fn image(&mut self, brush: &ImageBrush) -> Result<(Image, Affine), Error> {
        let image = Image {
            image: self.images.get(brush),
            sampler: brush.sampler,
        };
        Ok((image, Affine::IDENTITY))
    }
    fn glyphs(
        &mut self,
        run: &GlyphRunRef<'_>,
        glyphs: &[Glyph],
        stroke: bool,
        coverage: Option<&'static CoverageTable>,
    ) -> bool {
        let builder = self.ctx.glyph_run(self.resources, run.font);
        draw_run(builder, run, glyphs, stroke, coverage)
    }
    fn mask(&mut self, mask: &AppliedMaskRef<'_>, tolerance: f64) -> Result<Mask, Error> {
        let (w, h) = (self.ctx.width(), self.ctx.height());
        let mut ctx = RenderContext::new_with(w, h, RenderSettings::default());
        let backend = CpuBackend {
            ctx: &mut ctx,
            resources: self.resources,
            images: self.images,
        };
        let mut sink = Sink::new(backend, tolerance);
        replay_transformed(mask.mask.scene, &mut sink, mask.transform);
        sink.finish().1?;
        ctx.flush();
        let mut pixmap = Pixmap::new(w, h);
        ctx.render(&mut pixmap, self.resources);
        Ok(match mask.mask.mode {
            MaskMode::Alpha => Mask::new_alpha(&pixmap),
            MaskMode::Luminance { .. } => Mask::new_luminance(&pixmap),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_pixel_buffer_clears_untouched_tiles() {
        let (width, height) = (35, 19);
        let mut pixels = vec![255; (width * height * 4) as usize];
        CpuRenderer::new()
            .render_into(&Scene::new(), width, height, &mut pixels)
            .unwrap();
        assert!(pixels.iter().all(|&pixel| pixel == 0));
    }
}
