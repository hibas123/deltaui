//! The GPU renderer: `vello_gpu` from deltaui's Vello fork. Paths become strips on the CPU (the
//! fork keeps those of unchanged paths and clips between frames); the GPU fills them. Images are
//! textures of their own, bound for every frame; glyphs are cached in `vello_gpu`'s atlas.

use std::collections::HashMap;
use std::sync::Arc;

use imaging::record::{Scene, replay};
use imaging::{AppliedMaskRef, ClipRef, GeometryRef, GlyphRunRef, PaintSink};
use kurbo::{Affine, BezPath, Rect, Stroke};
use peniko::{BlendMode, Fill, ImageBrush, ImageData};
use vello_common::TextureId;
use vello_common::filter_effects::Filter as VelloFilter;
use vello_common::geometry::RectU16;
use vello_common::mask::Mask;
use vello_common::paint::{Image, ImageSource, PaintType, TextureRegion};
use vello_common::strip_generator::CoverageTable;
use vello_cpu::Glyph;
use vello_gpu::{
    ClearSettings, MemorySettings, RenderOptions, RenderSettings, RenderTarget, RenderTargetConfig,
    TargetInit,
};

use super::{Backend, Error, Sink, draw_run};

#[cfg(all(
    feature = "bench-raster",
    any(target_arch = "wasm32", all(test, feature = "testing"))
))]
mod quads;
#[cfg(all(target_arch = "wasm32", feature = "bench-raster"))]
pub(crate) use quads::{QuadFallback, QuadLayers};

/// An image uploaded as a texture.
struct Uploaded {
    #[cfg(all(
        feature = "bench-raster",
        any(target_arch = "wasm32", all(test, feature = "testing"))
    ))]
    quad_binding: Option<wgpu::BindGroup>,
    id: TextureId,
    /// Kept so the texture lives as long as the entry.
    _texture: wgpu::Texture,
    bytes: usize,
    may_have_transparency: bool,
    /// The scale from the uploaded (maybe shrunk) image to the original.
    scale: Affine,
    last_used: u64,
}

struct Layer {
    id: TextureId,
    texture: wgpu::Texture,
    size: (u32, u32),
}

/// Tile textures that are free, to be rendered into again: making a texture is the slow part of a
/// tile on a phone.
const MAX_SPARE_LAYERS: usize = 6;
/// ... and the memory they may hold together.
const MAX_SPARE_BYTES: u64 = 24 << 20;

/// The texture of a video surface: one for the life of the surface, written anew for each
/// picture (the pictures are not cached as images: there is a new one every few milliseconds).
#[cfg(feature = "video")]
struct VideoTexture {
    id: TextureId,
    _texture: wgpu::Texture,
    width: u32,
    height: u32,
    /// The picture (by the id of its data) that was written last.
    written: u64,
    last_used: u64,
}

/// The images drawn recently, as textures, by the identity of their data (clones share it).
/// Least recently used ones go when they take more than [`Images::MAX_BYTES`], but never one
/// drawn in the frame being recorded.
struct Images {
    map: HashMap<(u64, u32, u32), Uploaded>,
    /// The textures of video surfaces, by the surface's stream id.
    #[cfg(feature = "video")]
    videos: HashMap<u64, VideoTexture>,
    bindings: vello_gpu::TextureBindings,
    /// The tiles of scroll areas (`scroll_layer`), by the identity of the image they are drawn as.
    layers: HashMap<imaging::ExternalImage, Layer>,
    spare_layers: Vec<Layer>,
    bytes: usize,
    frame: u64,
    next_id: u64,
    /// The largest side a texture may have; larger images are shrunk to fit.
    max_dim: u32,
}

impl Images {
    /// 64 MiB for the images apps draw, plus the snapshots of the scroll cache, which are
    /// uploaded ahead of time and would otherwise be the first to be evicted unseen.
    const MAX_BYTES: usize = 64 * 1024 * 1024 + crate::raster_cache::PIXEL_BUDGET;

    fn new(max_dim: u32) -> Self {
        Self {
            map: HashMap::new(),
            #[cfg(feature = "video")]
            videos: HashMap::new(),
            bindings: vello_gpu::TextureBindings::new(),
            layers: HashMap::new(),
            spare_layers: Vec::new(),
            bytes: 0,
            frame: 0,
            next_id: 1,
            max_dim,
        }
    }

    /// The texture of a scroll tile, drawn as its image handle.
    fn layer(
        &self,
        image: &imaging::ExternalImage,
        sampler: peniko::ImageSampler,
    ) -> Option<(Image, Affine)> {
        let layer = self.layers.get(image)?;
        let source = ImageSource::external_texture(layer.id, TextureRegion::Full, true);
        Some((
            Image {
                image: source,
                sampler,
            },
            Affine::IDENTITY,
        ))
    }

    fn get(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        brush: &ImageBrush,
    ) -> (Image, Affine) {
        let image = &brush.image;
        #[cfg(feature = "video")]
        if let Some(stream) = crate::video::stream_of(image.data.id())
            && image.width.max(image.height) <= self.max_dim
            && image.format == peniko::ImageFormat::Rgba8
        {
            return self.video_picture(device, queue, stream, brush);
        }
        let key = (image.data.id(), image.width, image.height);
        let frame = self.frame;
        let entry = match self.map.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(slot) => {
                let shrunk = shrink_to_fit(image, self.max_dim);
                let uploaded = shrunk.as_ref().unwrap_or(image);
                let scale = if shrunk.is_some() {
                    Affine::scale_non_uniform(
                        f64::from(image.width) / f64::from(uploaded.width),
                        f64::from(image.height) / f64::from(uploaded.height),
                    )
                } else {
                    Affine::IDENTITY
                };
                let ImageSource::Pixmap(pixmap) = ImageSource::from_peniko_image_data(uploaded)
                else {
                    unreachable!("image data becomes a pixmap");
                };
                let (w, h) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
                let size = wgpu::Extent3d {
                    width: w.max(1),
                    height: h.max(1),
                    depth_or_array_layers: 1,
                };
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("deltaui image"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                if w > 0 && h > 0 {
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        pixmap.data_as_u8_slice(),
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(4 * w),
                            rows_per_image: Some(h),
                        },
                        size,
                    );
                }
                let id = TextureId(self.next_id);
                self.next_id += 1;
                self.bindings.insert(
                    id,
                    texture.create_view(&wgpu::TextureViewDescriptor::default()),
                );
                let bytes = (w * h * 4) as usize;
                self.bytes += bytes;
                slot.insert(Uploaded {
                    #[cfg(all(
                        feature = "bench-raster",
                        any(target_arch = "wasm32", all(test, feature = "testing"))
                    ))]
                    quad_binding: None,
                    id,
                    _texture: texture,
                    bytes,
                    may_have_transparency: pixmap.may_have_transparency(),
                    scale,
                    last_used: frame,
                })
            }
        };
        entry.last_used = frame;
        let source = ImageSource::external_texture(
            entry.id,
            TextureRegion::Full,
            entry.may_have_transparency,
        );
        (
            Image {
                image: source,
                sampler: brush.sampler,
            },
            entry.scale,
        )
    }

    /// The picture of a video surface: written into the surface's texture (made again only when
    /// the size changes), and only when it is a newer picture than the one in there.
    #[cfg(feature = "video")]
    fn video_picture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        stream: u64,
        brush: &ImageBrush,
    ) -> (Image, Affine) {
        let image = &brush.image;
        let (w, h) = (image.width, image.height);
        let blob = image.data.id();
        let frame = self.frame;
        if self
            .videos
            .get(&stream)
            .is_some_and(|v| v.width != w || v.height != h)
            && let Some(old) = self.videos.remove(&stream)
        {
            self.bindings.remove(old.id);
        }
        let video = self.videos.entry(stream).or_insert_with(|| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("deltaui video"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let id = TextureId(self.next_id);
            self.next_id += 1;
            self.bindings.insert(
                id,
                texture.create_view(&wgpu::TextureViewDescriptor::default()),
            );
            VideoTexture {
                id,
                _texture: texture,
                width: w,
                height: h,
                written: 0,
                last_used: frame,
            }
        });
        if video.written != blob {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &video._texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                image.data.data(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * w),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            video.written = blob;
        }
        video.last_used = frame;
        // Pictures of a video are opaque.
        let source = ImageSource::external_texture(video.id, TextureRegion::Full, false);
        (
            Image {
                image: source,
                sampler: brush.sampler,
            },
            Affine::IDENTITY,
        )
    }

    /// After a frame: drops the least recently used images over the budget (none of this frame).
    fn evict(&mut self) {
        // A video surface not drawn for a while (its view is gone or hidden) gives its texture back.
        #[cfg(feature = "video")]
        {
            let frame = self.frame;
            let gone: Vec<u64> = self
                .videos
                .iter()
                .filter(|(_, v)| v.last_used + 120 < frame)
                .map(|(stream, _)| *stream)
                .collect();
            for stream in gone {
                if let Some(v) = self.videos.remove(&stream) {
                    self.bindings.remove(v.id);
                }
            }
        }
        if self.bytes > Self::MAX_BYTES {
            let mut old: Vec<_> = self
                .map
                .iter()
                .filter(|(_, image)| image.last_used < self.frame)
                .map(|(key, image)| (image.last_used, *key))
                .collect();
            old.sort_unstable();
            for (_, key) in old {
                if self.bytes <= Self::MAX_BYTES {
                    break;
                }
                if let Some(image) = self.map.remove(&key) {
                    self.bytes -= image.bytes;
                    self.bindings.remove(image.id);
                }
            }
        }
        self.frame += 1;
    }
}

/// The image shrunk (box filter) so that both sides are at most `max_dim`, or `None` when it
/// fits (or is not a 4-byte format). The caller draws the shrunk image with a compensating paint
/// transform.
fn shrink_to_fit(image: &ImageData, max_dim: u32) -> Option<ImageData> {
    if image.width <= max_dim && image.height <= max_dim {
        return None;
    }
    let (w, h) = (image.width as usize, image.height as usize);
    let src = image.data.data();
    if w == 0 || h == 0 || src.len() < w * h * 4 {
        return None;
    }
    let factor = f64::from(image.width.max(image.height)) / f64::from(max_dim);
    let nw = ((w as f64 / factor) as usize).clamp(1, max_dim as usize);
    let nh = ((h as f64 / factor) as usize).clamp(1, max_dim as usize);
    let mut out = vec![0_u8; nw * nh * 4];
    for ny in 0..nh {
        let y0 = ny * h / nh;
        let y1 = ((ny + 1) * h).div_ceil(nh).clamp(y0 + 1, h);
        for nx in 0..nw {
            let x0 = nx * w / nw;
            let x1 = ((nx + 1) * w).div_ceil(nw).clamp(x0 + 1, w);
            let mut sum = [0_u32; 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let px = &src[(y * w + x) * 4..][..4];
                    for (s, p) in sum.iter_mut().zip(px) {
                        *s += u32::from(*p);
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            for (c, s) in sum.iter().enumerate() {
                out[(ny * nw + nx) * 4 + c] = ((s + n / 2) / n) as u8;
            }
        }
    }
    Some(ImageData {
        data: peniko::Blob::new(Arc::new(out)),
        format: image.format,
        alpha_type: image.alpha_type,
        width: nw as u32,
        height: nh as u32,
    })
}

/// Draws recorded scenes on the GPU into a texture view.
pub(crate) struct GpuRenderer {
    #[cfg(all(
        feature = "bench-raster",
        any(target_arch = "wasm32", all(test, feature = "testing"))
    ))]
    quads: Option<quads::Quads>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: vello_gpu::Renderer,
    resources: vello_gpu::Resources,
    /// The scene of the last frame, reused (reset) for the next one of the same size: it owns
    /// the tile buffers and the strip caches.
    scene: Option<vello_gpu::Scene>,
    images: Images,
    tolerance: f64,
}

impl GpuRenderer {
    pub(crate) fn preload_image(&mut self, image: &ImageBrush) {
        self.images.get(&self.device, &self.queue, image);
    }

    /// A renderer on `device`. `pipeline_cache` (filled by an earlier run) spares compiling the
    /// shaders again; `atlas_size` is the side of a glyph atlas texture (4096 by default, a
    /// 64 MB texture; a phone wants less).
    pub(crate) fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        pipeline_cache: Option<&wgpu::PipelineCache>,
        atlas_size: Option<u16>,
    ) -> Self {
        let mut memory = MemorySettings::default();
        if let Some(size) = atlas_size {
            // The same total capacity as with the default atlases, in more (smaller) ones.
            let default = memory.glyph_atlas_config;
            let scale = usize::from((default.atlas_size.0 / size.max(1)).max(1));
            memory.glyph_atlas_config.atlas_size = (size, size);
            memory.glyph_atlas_config.max_atlases = default.max_atlases * scale * scale;
        }
        let mut settings = RenderSettings::default().with_memory_settings(memory);
        if let Some(cache) = pipeline_cache {
            settings = settings.with_pipeline_cache(cache.clone());
        }
        let (renderer, resources) = vello_gpu::Renderer::new_with(
            &device,
            &queue,
            &RenderTargetConfig {
                format: wgpu::TextureFormat::Rgba8Unorm,
                width: 1,
                height: 1,
            },
            settings,
        );
        let max_dim = device.limits().max_texture_dimension_2d;
        Self {
            #[cfg(all(
                feature = "bench-raster",
                any(target_arch = "wasm32", all(test, feature = "testing"))
            ))]
            quads: None,
            device,
            queue,
            renderer,
            resources,
            scene: None,
            images: Images::new(max_dim),
            tolerance: 0.1,
        }
    }

    /// Draws `scene` on `width` × `height` pixels into `view` (an `Rgba8Unorm` texture of that
    /// size), clearing it first.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn render(
        &mut self,
        scene: &Scene,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Result<(), Error> {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("deltaui render"),
            });
        let rendered = self.render_encode(scene, view, width, height, &mut encoder);
        self.submit(encoder);
        self.evict();
        rendered
    }

    /// Renders `scene` into a texture of its own and keeps it, to be drawn as the image of
    /// `data_id` (the previous layer goes).
    pub(crate) fn build_layer(
        &mut self,
        scene: &Scene,
        width: u32,
        height: u32,
        data_id: imaging::ExternalImage,
    ) -> Result<(), Error> {
        let texture = match self
            .images
            .spare_layers
            .iter()
            .position(|l| l.size == (width, height))
        {
            Some(i) => self.images.spare_layers.swap_remove(i).texture,
            None => self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("deltaui scroll layer"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            }),
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("deltaui scroll layer"),
            });
        // An empty scene draws nothing, not even a clear: the texture may be one that held
        // another tile.
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("deltaui scroll layer clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        }));
        self.render_encode(scene, &view, width, height, &mut encoder)?;
        self.submit(encoder);
        let id = TextureId(self.images.next_id);
        self.images.next_id += 1;
        self.images.bindings.insert(id, view);
        self.images.layers.insert(
            data_id,
            Layer {
                id,
                texture,
                size: (width, height),
            },
        );
        Ok(())
    }

    /// Gives back the texture drawn as the image `data_id` (it is kept to be rendered into again).
    pub(crate) fn retire_layer(&mut self, data_id: &imaging::ExternalImage) {
        if let Some(old) = self.images.layers.remove(data_id) {
            self.images.bindings.remove(old.id);
            self.images.spare_layers.push(old);
            let bytes = |layers: &[Layer]| -> u64 {
                layers
                    .iter()
                    .map(|l| u64::from(l.size.0) * u64::from(l.size.1) * 4)
                    .sum()
            };
            while self.images.spare_layers.len() > MAX_SPARE_LAYERS
                || (self.images.spare_layers.len() > 1
                    && bytes(&self.images.spare_layers) > MAX_SPARE_BYTES)
            {
                self.images.spare_layers.remove(0);
            }
        }
    }

    fn submit(&self, encoder: wgpu::CommandEncoder) {
        #[cfg(all(target_arch = "wasm32", feature = "bench-raster"))]
        let _submit_profile =
            crate::web_frame_profile::Span::start(crate::web_frame_profile::Phase::Submit);
        self.queue.submit([encoder.finish()]);
    }

    /// Frees the images the last frame no longer uses (after its commands were submitted).
    pub(crate) fn evict(&mut self) {
        self.images.evict();
    }

    /// Records the frame into `encoder`; the caller submits it (so it can add its own passes,
    /// like the blit to the swap chain, to the same submission) and then calls `evict`.
    pub(crate) fn render_encode(
        &mut self,
        scene: &Scene,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(), Error> {
        self.render_encode_with_options(
            scene,
            view,
            width,
            height,
            encoder,
            RenderOptions::default(),
        )
    }

    /// Draws only `rects` (device pixels, whole numbers, inside the target) of `scene` into
    /// `view`, which keeps what it held: the rest of it must be what the scene draws there
    /// (see `crate::damage`).
    pub(crate) fn render_encode_damage(
        &mut self,
        scene: &Scene,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        encoder: &mut wgpu::CommandEncoder,
        rects: &[Rect],
    ) -> Result<(), Error> {
        if rects.is_empty() {
            return Ok(());
        }
        let cleared: Vec<RectU16> = rects
            .iter()
            .map(|r| RectU16 {
                x0: r.x0.max(0.0) as u16,
                y0: r.y0.max(0.0) as u16,
                x1: r.x1.min(f64::from(width)) as u16,
                y1: r.y1.min(f64::from(height)) as u16,
            })
            .collect();
        let mut options = RenderOptions::default();
        options.target_init = TargetInit::Clear(ClearSettings::Rects {
            color: peniko::color::AlphaColor::TRANSPARENT,
            rects: &cleared,
        });
        self.render_encode_inner(scene, view, width, height, encoder, options, Some(rects))
    }

    fn render_encode_with_options(
        &mut self,
        scene: &Scene,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        encoder: &mut wgpu::CommandEncoder,
        options: RenderOptions<'_>,
    ) -> Result<(), Error> {
        self.render_encode_inner(scene, view, width, height, encoder, options, None)
    }

    #[allow(clippy::too_many_arguments)] // The two public ways in differ in these two only.
    fn render_encode_inner(
        &mut self,
        scene: &Scene,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        encoder: &mut wgpu::CommandEncoder,
        options: RenderOptions<'_>,
        damage: Option<&[Rect]>,
    ) -> Result<(), Error> {
        #[cfg(all(target_arch = "wasm32", feature = "bench-raster"))]
        use crate::web_frame_profile::{self, Phase, Span};
        #[cfg(all(target_arch = "wasm32", feature = "bench-raster"))]
        web_frame_profile::vello_pass();
        #[cfg(all(target_arch = "wasm32", feature = "bench-raster"))]
        let replay_profile = Span::start(Phase::VelloReplay);
        scene.validate().map_err(Error::InvalidScene)?;
        let w = u16::try_from(width.max(1)).map_err(|_| Error::Internal("width too large"))?;
        let h = u16::try_from(height.max(1)).map_err(|_| Error::Internal("height too large"))?;
        let native = match &mut self.scene {
            Some(native) if native.width() == w && native.height() == h => {
                native.reset();
                native
            }
            slot => slot.insert(vello_gpu::Scene::new(w, h)),
        };
        let backend = GpuBackend {
            scene: native,
            resources: &mut self.resources,
            images: &mut self.images,
            device: &self.device,
            queue: &self.queue,
        };
        let mut sink = Sink::new(backend, self.tolerance);
        match damage {
            None => replay(scene, &mut sink),
            // One pass over the scene per rectangle, clipped to it: what lies outside of every
            // rectangle is not drawn at all (the sink skips draws outside a clip's box).
            Some(rects) => {
                for rect in rects {
                    sink.cull_to(Some(*rect));
                    sink.push_clip(ClipRef::Fill {
                        transform: Affine::IDENTITY,
                        shape: GeometryRef::Rect(*rect),
                        fill_rule: Fill::NonZero,
                    });
                    replay(scene, &mut sink);
                    sink.pop_clip();
                }
            }
        }
        let result = sink.finish().1;
        #[cfg(all(target_arch = "wasm32", feature = "bench-raster"))]
        drop(replay_profile);
        if let Err(error) = result {
            native.reset();
            return Err(error);
        }
        #[cfg(all(target_arch = "wasm32", feature = "bench-raster"))]
        let _encode_profile = Span::start(Phase::VelloEncode);
        let rendered = self.renderer.render(
            native,
            &mut self.resources,
            encoder,
            RenderTarget {
                view,
                depth_view: None,
            },
            &self.images.bindings,
            options,
        );
        rendered.map_err(|e| Error::Render(format!("{e:?}")))
    }
}

struct GpuBackend<'a> {
    scene: &'a mut vello_gpu::Scene,
    resources: &'a mut vello_gpu::Resources,
    images: &'a mut Images,
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
}

impl Backend for GpuBackend<'_> {
    fn set_transform(&mut self, transform: Affine) {
        self.scene.set_transform(transform);
    }
    fn set_fill_rule(&mut self, fill_rule: Fill) {
        self.scene.set_fill_rule(fill_rule);
    }
    fn set_paint_transform(&mut self, transform: Affine) {
        self.scene.set_paint_transform(transform);
    }
    fn set_blend_mode(&mut self, blend: BlendMode) {
        self.scene.set_blend_mode(blend);
    }
    fn set_paint(&mut self, paint: PaintType) {
        self.scene.set_paint(paint);
    }
    fn set_stroke(&mut self, stroke: Stroke) {
        self.scene.set_stroke(stroke);
    }
    fn fill_rect(&mut self, rect: &Rect) {
        self.scene.fill_rect(rect);
    }
    fn fill_path(&mut self, path: &BezPath) {
        self.scene.fill_path(path);
    }
    fn stroke_rect(&mut self, rect: &Rect) {
        self.scene.stroke_rect(rect);
    }
    fn stroke_path(&mut self, path: &BezPath) {
        self.scene.stroke_path(path);
    }
    fn push_clip_rect(&mut self, rect: &Rect) {
        self.scene.push_clip_rect(rect);
    }
    fn push_clip_path(&mut self, path: &BezPath) {
        self.scene.push_clip_path(path);
    }
    fn pop_clip(&mut self) {
        self.scene.pop_clip();
    }
    fn push_layer(
        &mut self,
        clip: Option<&BezPath>,
        blend: BlendMode,
        opacity: f32,
        _mask: Option<Mask>,
        filter: Option<VelloFilter>,
    ) {
        self.scene
            .push_layer(clip, Some(blend), Some(opacity), None, filter);
    }
    fn pop_layer(&mut self) {
        self.scene.pop_layer();
    }
    fn fill_blurred_rounded_rect(&mut self, rect: &Rect, radius: f32, std_dev: f32) {
        self.scene.fill_blurred_rounded_rect(rect, radius, std_dev);
    }
    fn image(&mut self, brush: &ImageBrush) -> Result<(Image, Affine), Error> {
        Ok(self.images.get(self.device, self.queue, brush))
    }
    fn external_image(
        &mut self,
        image: &imaging::ExternalImage,
        sampler: peniko::ImageSampler,
    ) -> Result<(Image, Affine), Error> {
        self.images
            .layer(image, sampler)
            .ok_or(Error::Internal("an external image without a texture"))
    }
    fn glyphs(
        &mut self,
        run: &GlyphRunRef<'_>,
        glyphs: &[Glyph],
        stroke: bool,
        coverage: Option<&'static CoverageTable>,
    ) -> bool {
        if !has_bitmap_glyph(run, glyphs) {
            // Upright, not too big, filled: the glyphs come from the atlas (rasterized once, then
            // one textured quad each) instead of their outlines going through the strip
            // generation again every frame, which is most of the CPU time of a text-heavy frame.
            let upright = |t: &Affine| {
                let [a, b, c, d, ..] = t.as_coeffs();
                b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0
            };
            let [a, _, _, d, ..] = run.transform.as_coeffs();
            let cacheable = !stroke
                && upright(&run.transform)
                && run.glyph_transform.is_none_or(|t| upright(&t))
                && f64::from(run.font_size) * a.max(d) <= MAX_ATLAS_GLYPH_SIZE;
            let builder = self.scene.glyph_run(self.resources, run.font);
            return draw_run(
                builder.atlas_cache(cacheable),
                run,
                glyphs,
                stroke,
                coverage,
            );
        }
        // Bitmap glyphs (color emoji) are pixmaps, which `vello_gpu` only draws from its glyph
        // atlas (it panics on them otherwise), and only up to a size and for upright
        // transforms: a bigger or a skewed or mirrored run is skipped.
        let [a, _, _, d, ..] = run.transform.as_coeffs();
        let upright = |t: &Affine| {
            let [a, b, c, d, ..] = t.as_coeffs();
            b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0
        };
        if !upright(&run.transform)
            || run.glyph_transform.is_some_and(|t| !upright(&t))
            || f64::from(run.font_size) * a.max(d) > MAX_ATLAS_GLYPH_SIZE
        {
            super::note_draw_failure("a bitmap glyph the GPU can't draw (too big or turned)");
            return true;
        }
        let builder = self
            .scene
            .glyph_run(self.resources, run.font)
            .atlas_cache(true);
        draw_run(builder, run, glyphs, stroke, coverage)
    }
    fn mask(&mut self, _mask: &AppliedMaskRef<'_>, _tolerance: f64) -> Result<Mask, Error> {
        Err(Error::UnsupportedMask)
    }
}

/// Draws `scene` on the GPU without a window and reads the pixels back (RGBA8, straight alpha),
/// or `None` without a GPU adapter. A device and renderer are kept per thread. For tests that
/// compare the GPU with the CPU renderer.
#[cfg(all(feature = "testing", not(target_arch = "wasm32")))]
pub(crate) fn offscreen(scene: &Scene, width: u32, height: u32) -> Option<Result<Vec<u8>, Error>> {
    with_offscreen_gpu(|gpu| {
        gpu.render_and_read(width.max(1), height.max(1), |gpu, view, w, h| {
            gpu.render(scene, view, w, h)
        })
    })
}

/// Like [`offscreen`], after rendering the scroll tiles in `builds` into textures (the `bool`s
/// say which succeeded) and freeing the ones in `retired`; the frame can draw them.
#[cfg(all(feature = "testing", not(target_arch = "wasm32")))]
pub(crate) fn offscreen_with_tiles(
    scene: &Scene,
    builds: &[crate::scroll_layer::Build],
    retired: &[imaging::ExternalImage],
    width: u32,
    height: u32,
) -> Option<(Result<Vec<u8>, Error>, Vec<bool>)> {
    with_offscreen_gpu(|gpu| {
        for id in retired {
            gpu.retire_layer(id);
        }
        let built: Vec<bool> = builds
            .iter()
            .map(|b| {
                gpu.build_layer(&b.scene, b.width, b.height, b.data_id.clone())
                    .is_ok()
            })
            .collect();
        let pixels = gpu.render_and_read(width.max(1), height.max(1), |gpu, view, w, h| {
            gpu.render(scene, view, w, h)
        });
        (pixels, built)
    })
}

#[cfg(all(feature = "testing", not(target_arch = "wasm32")))]
fn with_offscreen_gpu<T>(draw: impl FnOnce(&mut GpuRenderer) -> T) -> Option<T> {
    use std::cell::RefCell;
    thread_local! {
        // Leaked: wgpu objects dropped in a thread-local destructor use thread locals of wgpu's
        // own that are gone by then.
        static GPU: &'static RefCell<Option<Option<GpuRenderer>>> =
            Box::leak(Box::new(RefCell::new(None)));
    }
    GPU.with(|gpu| {
        let slot = &mut *gpu.borrow_mut();
        let gpu = slot
            .get_or_insert_with(|| {
                let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                    backends: wgpu::Backends::from_env().unwrap_or_default(),
                    ..wgpu::InstanceDescriptor::new_without_display_handle()
                });
                let adapter = pollster::block_on(
                    instance.request_adapter(&wgpu::RequestAdapterOptions::default()),
                )
                .ok()?;
                let (device, queue) =
                    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                        .ok()?;
                Some(GpuRenderer::new(device, queue, None, None))
            })
            .as_mut()?;
        Some(draw(gpu))
    })
}

#[cfg(all(feature = "testing", not(target_arch = "wasm32")))]
impl GpuRenderer {
    fn render_and_read(
        &mut self,
        w: u32,
        h: u32,
        render: impl FnOnce(&mut Self, &wgpu::TextureView, u32, u32) -> Result<(), Error>,
    ) -> Result<Vec<u8>, Error> {
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("deltaui offscreen"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        render(self, &view, w, h)?;
        self.read_texture(&texture, w, h)
    }

    /// The pixels of an `Rgba8Unorm` texture (straight alpha).
    fn read_texture(&mut self, texture: &wgpu::Texture, w: u32, h: u32) -> Result<Vec<u8>, Error> {
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("deltaui readback"),
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| Error::Render(format!("{e:?}")))?;
        let mapped = slice
            .get_mapped_range()
            .map_err(|e| Error::Render(format!("{e:?}")))?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            out.extend_from_slice(&mapped[y * row as usize..][..(w * 4) as usize]);
        }
        drop(mapped);
        buffer.unmap();
        vello_common::pixmap::unpremultiply_rgba8(&mut out);
        Ok(out)
    }
}

/// The largest size (px per em, after the transform) `glifo` keeps in the glyph atlas.
const MAX_ATLAS_GLYPH_SIZE: f64 = 128.0;

/// Whether a glyph of the run is a bitmap (a color emoji of a CBDT or sbix font, no outline):
/// `glifo` hands those to the renderer as pixmaps.
fn has_bitmap_glyph(run: &GlyphRunRef<'_>, glyphs: &[Glyph]) -> bool {
    use skrifa::{FontRef, GlyphId, MetadataProvider, instance::Size};
    let Ok(font) = FontRef::from_index(run.font.data.data(), run.font.index) else {
        return false;
    };
    let strikes = font.bitmap_strikes();
    if strikes.iter().next().is_none() {
        return false;
    }
    let outlines = font.outline_glyphs();
    let size = Size::new(run.font_size);
    glyphs.iter().any(|glyph| {
        let id = GlyphId::new(glyph.id);
        strikes.glyph_for_size(size, id).is_some() && outlines.get(id).is_none()
    })
}

/// Draws `scene` into a texture that keeps the frames drawn before it (`reset` starts again),
/// from the rectangles that differ from the frame before (`crate::damage`) where there are some,
/// and reads the texture back; also how many rectangles were drawn (`None`: the whole frame).
/// `None` without a GPU adapter. Drawn like this or whole, a frame must be the same pixels.
#[cfg(all(feature = "testing", not(target_arch = "wasm32")))]
pub(crate) fn offscreen_damaged(
    scene: &Scene,
    width: u32,
    height: u32,
    reset: bool,
) -> Option<Result<(Vec<u8>, Option<usize>), Error>> {
    use std::cell::RefCell;
    struct Kept {
        texture: wgpu::Texture,
        previous: crate::damage::Previous,
        size: (u32, u32),
    }
    thread_local! {
        static KEPT: &'static RefCell<Option<Kept>> = Box::leak(Box::new(RefCell::new(None)));
    }
    with_offscreen_gpu(|gpu| {
        let (w, h) = (width.max(1), height.max(1));
        KEPT.with(|kept| {
            let mut kept = kept.borrow_mut();
            if reset || kept.as_ref().is_none_or(|k| k.size != (w, h)) {
                let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("deltaui damaged"),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                *kept = Some(Kept {
                    texture,
                    previous: Default::default(),
                    size: (w, h),
                });
            }
            let kept = kept.as_mut().unwrap();
            let view = kept
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let rects = kept.previous.diff(scene, (w, h));
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            match &rects {
                Some(rects) => gpu.render_encode_damage(scene, &view, w, h, &mut encoder, rects)?,
                None => gpu.render_encode(scene, &view, w, h, &mut encoder)?,
            }
            gpu.submit(encoder);
            gpu.evict();
            Ok((
                gpu.read_texture(&kept.texture, w, h)?,
                rects.map(|r| r.len()),
            ))
        })
    })
}
