//! Experimental path for opaque rectangles and already resident, pixel-aligned images.

use imaging::record::{Clip, Command, Draw, Geometry, Scene};
use kurbo::{Affine, Rect};
use peniko::{Brush, Color, ImageSampler};

use super::GpuRenderer;
use crate::raster_cache::FractionalQuad;

type ImageKey = (u64, u32, u32);
const MAX_QUADS: usize = 64;
const MAX_LIVE_RUNS: usize = 4;
const MAX_LIVE_COMMANDS: usize = 2048;
const INSTANCE_SIZE: usize = 40;

struct Quad {
    rect: Rect,
    origin: [f32; 2],
    color: Color,
    image: Option<ImageKey>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum QuadFallback {
    #[cfg(target_arch = "wasm32")]
    MissingSnapshot,
    #[cfg(target_arch = "wasm32")]
    LiveSection,
    #[cfg(target_arch = "wasm32")]
    Scrollbar,
    ImageNotResident,
    RectClip,
    DrawGeometry,
    Compositing,
    UnsupportedBrush,
    DrawOperation,
    Background,
    Limits,
    NoImages,
    ClipStack,
}

#[cfg(target_arch = "wasm32")]
impl QuadFallback {
    pub(crate) const ALL: [Self; 13] = [
        Self::MissingSnapshot,
        Self::LiveSection,
        Self::Scrollbar,
        Self::ImageNotResident,
        Self::RectClip,
        Self::DrawGeometry,
        Self::Compositing,
        Self::UnsupportedBrush,
        Self::DrawOperation,
        Self::Background,
        Self::Limits,
        Self::NoImages,
        Self::ClipStack,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::MissingSnapshot => "missing_snapshot",
            Self::LiveSection => "live_section",
            Self::Scrollbar => "scrollbar",
            Self::ImageNotResident => "image_not_resident",
            Self::RectClip => "unsupported_clip",
            Self::DrawGeometry => "unsupported_geometry",
            Self::Compositing => "compositing",
            Self::UnsupportedBrush => "unsupported_brush",
            Self::DrawOperation => "unsupported_draw",
            Self::Background => "background",
            Self::Limits => "limits",
            Self::NoImages => "no_images",
            Self::ClipStack => "clip_stack",
        }
    }
}

#[derive(Debug)]
pub(crate) struct QuadRejection {
    pub(crate) reason: QuadFallback,
    pub(crate) command: usize,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct QuadLayers<'a> {
    pub(crate) fractional: &'a [FractionalQuad],
    /// Source-over draws that can be kept as a live layer above the cached rectangles.
    pub(crate) overlay: &'a [std::ops::Range<usize>],
    /// Original painting of cache-enabled sections. Allows interleaved Vello draws.
    pub(crate) live_sections: &'a [std::ops::Range<usize>],
}

struct QuadFrame {
    quads: Vec<Quad>,
    live: Vec<(usize, Scene)>,
}

/// Keeps the original clips and isolated source-over groups of a contiguous section.
/// Masks carry scene-local IDs and effects may depend on the original framebuffer.
fn append_live_section(
    source: &Scene,
    range: std::ops::Range<usize>,
    clip: Rect,
    target: &mut Scene,
) -> Option<()> {
    target.push_clip(Clip::Fill {
        transform: Affine::IDENTITY,
        shape: Geometry::Rect(clip),
        fill_rule: peniko::Fill::NonZero,
    });
    let (mut clips, mut groups) = (0usize, 0usize);
    for command in source.commands().get(range)? {
        match *command {
            Command::Draw(id) => {
                let draw = source.draw_op(id);
                let composite = match draw {
                    Draw::Fill { composite, .. } | Draw::Stroke { composite, .. } => *composite,
                    Draw::GlyphRun(run) => run.composite,
                    Draw::BlurredRoundedRect(rect) => rect.composite,
                };
                if composite.blend != peniko::BlendMode::default() {
                    return None;
                }
                target.draw(draw.clone());
            }
            Command::PushClip(id) => {
                target.push_clip(source.clip(id).clone());
                clips += 1;
            }
            Command::PopClip => {
                clips = clips.checked_sub(1)?;
                target.pop_clip();
            }
            Command::PushGroup(id) => {
                let group = source.group(id);
                if group.mask.is_some()
                    || !group.filters.is_empty()
                    || group.composite.blend != peniko::BlendMode::default()
                {
                    return None;
                }
                target.push_group(group.clone());
                groups += 1;
            }
            Command::PopGroup => {
                groups = groups.checked_sub(1)?;
                target.pop_group();
            }
            Command::PushContext(_) | Command::PopContext => {}
        }
    }
    target.pop_clip();
    (clips == 0 && groups == 0).then_some(())
}

fn live_run(
    live: &mut Vec<(usize, Scene)>,
    at: usize,
    reject: impl Fn(QuadFallback) -> QuadRejection,
) -> Result<&mut Scene, QuadRejection> {
    if live.last().is_none_or(|(index, _)| *index != at) {
        if live.len() == MAX_LIVE_RUNS {
            return Err(reject(QuadFallback::Limits));
        }
        live.push((at, Scene::new()));
    }
    Ok(&mut live.last_mut().unwrap().1)
}

fn frame_quads(
    scene: &Scene,
    viewport: Rect,
    layers: QuadLayers<'_>,
    mut resident: impl FnMut(ImageKey) -> bool,
) -> Result<QuadFrame, QuadRejection> {
    use QuadFallback::*;
    let mut clips = vec![viewport];
    let mut quads = Vec::<Quad>::new();
    let mut live = Vec::new();
    let mixed = !layers.live_sections.is_empty();
    let mut sections = layers.live_sections.iter().peekable();
    let mut has_image = false;
    let mut index = 0;
    let mut alternatives = layers.fractional.iter().peekable();
    let mut steps = 0;
    let mut live_commands = 0;
    while let Some(command) = scene.commands().get(index) {
        let command_index = index;
        let reject = |reason| QuadRejection {
            reason,
            command: command_index,
        };
        let clip = *clips.last().ok_or_else(|| reject(ClipStack))?;
        steps += 1;
        if steps > 8 * MAX_QUADS {
            return Err(reject(Limits));
        }
        while alternatives
            .peek()
            .is_some_and(|quad| quad.commands.start < index)
        {
            alternatives.next();
        }
        if let Some(quad) = alternatives.next_if(|quad| quad.commands.start == index)
            && (!mixed || resident(quad.image))
        {
            if quads.is_empty() {
                return Err(reject(Background));
            }
            if quads.len() == MAX_QUADS {
                return Err(reject(Limits));
            }
            if !resident(quad.image) {
                return Err(reject(ImageNotResident));
            }
            index = quad.commands.end;
            let visible = quad.rect.intersect(clip);
            if !visible.is_zero_area() {
                if !mixed && !live.is_empty() {
                    return Err(reject(Compositing));
                }
                quads.push(Quad {
                    rect: visible,
                    origin: [quad.rect.x0 as f32, quad.rect.y0 as f32],
                    color: Color::WHITE,
                    image: Some(quad.image),
                });
                has_image = true;
            }
            continue;
        }
        while sections.peek().is_some_and(|range| range.start < index) {
            sections.next();
        }
        if let Some(range) = sections.next_if(|range| range.start == index)
            && !is_resident_image(scene, command, range.len(), &mut resident)
        {
            if quads.is_empty() {
                return Err(reject(Background));
            }
            if !clip.is_zero_area() {
                live_commands += range.len();
                if live_commands > MAX_LIVE_COMMANDS {
                    return Err(reject(Limits));
                }
                let target = live_run(&mut live, quads.len(), reject)?;
                append_live_section(scene, range.clone(), clip, target)
                    .ok_or_else(|| reject(Compositing))?;
            }
            index = range.end;
            continue;
        }
        index += 1;
        match *command {
            Command::PushClip(id) => {
                let Clip::Fill {
                    transform, shape, ..
                } = scene.clip(id)
                else {
                    return Err(reject(RectClip));
                };
                if clips.len() == MAX_QUADS {
                    return Err(reject(Limits));
                }
                clips.push(
                    clip.intersect(pixel_rect(*transform, shape).ok_or_else(|| reject(RectClip))?),
                );
            }
            Command::PopClip => {
                if clips.len() == 1 {
                    return Err(reject(ClipStack));
                }
                clips.pop();
            }
            Command::PushGroup(_) | Command::PopGroup => return Err(reject(Compositing)),
            Command::PushContext(_) | Command::PopContext => {}
            Command::Draw(id) => {
                let Draw::Fill {
                    transform,
                    brush,
                    brush_transform: None,
                    shape,
                    composite,
                    ..
                } = scene.draw_op(id)
                else {
                    return Err(reject(DrawOperation));
                };
                if *composite != imaging::Composite::default() {
                    return Err(reject(Compositing));
                }
                if matches!(brush, Brush::Solid(color) if color.components[3] == 0.0) {
                    continue;
                }
                if layers
                    .overlay
                    .iter()
                    .any(|range| range.contains(&command_index))
                {
                    if clip.is_zero_area() {
                        continue;
                    }
                    if quads.is_empty() {
                        return Err(reject(Background));
                    }
                    let target = live_run(&mut live, quads.len(), reject)?;
                    append_live_section(scene, command_index..command_index + 1, clip, target)
                        .ok_or_else(|| reject(Compositing))?;
                    continue;
                }
                let rect = pixel_rect(*transform, shape).ok_or_else(|| reject(DrawGeometry))?;
                let visible = rect.intersect(clip);
                if visible.is_zero_area() {
                    continue;
                }
                if !mixed && !live.is_empty() {
                    // A later visible draw would otherwise be moved under the overlay.
                    return Err(reject(Compositing));
                }
                if quads.len() == MAX_QUADS {
                    return Err(reject(Limits));
                }
                let (color, image) = match brush {
                    Brush::Solid(color) if color.components[3] == 1.0 => (*color, None),
                    Brush::Image(brush) if brush.sampler == ImageSampler::default() => {
                        let image = &brush.image;
                        let natural =
                            Rect::new(0.0, 0.0, f64::from(image.width), f64::from(image.height));
                        if *shape != Geometry::Rect(natural)
                            || *transform != Affine::translate(rect.origin().to_vec2())
                        {
                            return Err(reject(DrawGeometry));
                        }
                        let key = (image.data.id(), image.width, image.height);
                        if !resident(key) {
                            return Err(reject(ImageNotResident));
                        }
                        has_image = true;
                        (Color::WHITE, Some(key))
                    }
                    _ => return Err(reject(UnsupportedBrush)),
                };
                if quads.is_empty() && (visible != viewport || image.is_some()) {
                    return Err(reject(Background));
                }
                quads.push(Quad {
                    rect: visible,
                    origin: [rect.x0 as f32, rect.y0 as f32],
                    color,
                    image,
                });
            }
        }
    }
    if clips.len() != 1 {
        return Err(QuadRejection {
            reason: ClipStack,
            command: index,
        });
    }
    if !has_image {
        return Err(QuadRejection {
            reason: NoImages,
            command: index,
        });
    }
    Ok(QuadFrame { quads, live })
}

// A cache hit at an integral position can already be a single image draw in the scene.
fn is_resident_image(
    scene: &Scene,
    command: &Command,
    length: usize,
    resident: &mut impl FnMut(ImageKey) -> bool,
) -> bool {
    if length == 1
        && let Command::Draw(id) = *command
        && let Draw::Fill {
            brush: Brush::Image(brush),
            ..
        } = scene.draw_op(id)
    {
        let image = &brush.image;
        return resident((image.data.id(), image.width, image.height));
    }
    false
}

fn pixel_rect(transform: Affine, shape: &Geometry) -> Option<Rect> {
    let rect = match shape {
        Geometry::Rect(rect) => *rect,
        Geometry::RoundedRect(rect) if rect.radii() == kurbo::RoundedRectRadii::default() => {
            rect.rect()
        }
        _ => return None,
    };
    let [x, b, c, y, tx, ty] = transform.as_coeffs();
    if b != 0.0 || c != 0.0 || x <= 0.0 || y <= 0.0 || rect.width() < 0.0 || rect.height() < 0.0 {
        return None;
    }
    let coords = [
        rect.x0 * x + tx,
        rect.y0 * y + ty,
        rect.x1 * x + tx,
        rect.y1 * y + ty,
    ];
    coords
        .into_iter()
        .all(|v| v.fract() == 0.0 && v.abs() < (1 << 23) as f64)
        .then(|| Rect::new(coords[0], coords[1], coords[2], coords[3]))
}

pub(super) struct Quads {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    solid: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    instances: wgpu::Buffer,
    data: Vec<u8>,
}

impl Quads {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("DeltaUI cached rectangles"),
            source: wgpu::ShaderSource::Wgsl(include_str!("quads.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("DeltaUI cached rectangles"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: INSTANCE_SIZE as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Float32x4],
                })],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let layout = pipeline.get_bind_group_layout(0);
        let white = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("DeltaUI solid rectangles"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255; 4],
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let solid = bind_texture(device, &layout, &white, &sampler);
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("DeltaUI rectangle instances"),
            size: (MAX_QUADS * INSTANCE_SIZE) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            solid,
            sampler,
            instances,
            data: Vec::with_capacity(MAX_QUADS * INSTANCE_SIZE),
        }
    }
}

fn bind_texture(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    texture: &wgpu::Texture,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(
                    &texture.create_view(&Default::default()),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

impl GpuRenderer {
    pub(crate) fn render_quads(
        &mut self,
        scene: &Scene,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        w: u32,
        h: u32,
        layers: QuadLayers<'_>,
    ) -> Result<(), QuadRejection> {
        let viewport = Rect::new(0.0, 0.0, f64::from(w), f64::from(h));
        #[cfg(target_arch = "wasm32")]
        let plan_profile =
            crate::web_frame_profile::Span::start(crate::web_frame_profile::Phase::QuadPlan);
        let QuadFrame { quads, live } = frame_quads(scene, viewport, layers, |key| {
            self.images.map.get(&key).is_some_and(|entry| {
                !entry.may_have_transparency && entry.scale == Affine::IDENTITY
            })
        })?;
        #[cfg(target_arch = "wasm32")]
        drop(plan_profile);
        let reject = || QuadRejection {
            reason: QuadFallback::Compositing,
            command: scene.commands().len(),
        };
        if !live.is_empty() && format != wgpu::TextureFormat::Rgba8Unorm {
            return Err(reject());
        }
        let mut previous = 0;
        for (next, section) in live {
            let mut encoder = self.device.create_command_encoder(&Default::default());
            self.encode_quads(
                &quads[previous..next],
                view,
                format,
                (w, h),
                previous == 0,
                &mut encoder,
            );
            let mut options = vello_gpu::RenderOptions::default();
            options.target_init = vello_gpu::TargetInit::SrcOver;
            self.render_encode_with_options(&section, view, w, h, &mut encoder, options)
                .map_err(|_| reject())?;
            // Vello and the quad pass reuse their upload buffers. Submit before
            // preparing the next run so those uploads cannot overwrite this run.
            self.submit(encoder);
            previous = next;
        }
        if previous < quads.len() {
            let mut encoder = self.device.create_command_encoder(&Default::default());
            self.encode_quads(
                &quads[previous..],
                view,
                format,
                (w, h),
                previous == 0,
                &mut encoder,
            );
            self.submit(encoder);
        }
        self.evict();
        Ok(())
    }

    fn encode_quads(
        &mut self,
        quads: &[Quad],
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        (w, h): (u32, u32),
        clear: bool,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let draw = self
            .quads
            .get_or_insert_with(|| Quads::new(&self.device, &self.queue, format));
        draw.data.clear();
        let (sx, sy) = (2.0 / w as f64, 2.0 / h as f64);
        for quad in quads {
            let r = quad.rect;
            let position = [
                (r.x0 * sx - 1.0) as f32,
                (1.0 - r.y0 * sy) as f32,
                (r.x1 * sx - 1.0) as f32,
                (1.0 - r.y1 * sy) as f32,
            ];
            for value in position
                .into_iter()
                .chain(quad.origin)
                .chain(quad.color.components)
            {
                draw.data.extend_from_slice(&value.to_le_bytes());
            }
            if let Some(key) = quad.image {
                let entry = self.images.map.get_mut(&key).unwrap();
                entry.last_used = self.images.frame;
                entry.quad_binding.get_or_insert_with(|| {
                    bind_texture(&self.device, &draw.layout, &entry._texture, &draw.sampler)
                });
            }
        }
        self.queue.write_buffer(&draw.instances, 0, &draw.data);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if clear {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&draw.pipeline);
            pass.set_vertex_buffer(0, draw.instances.slice(..));
            for (i, quad) in quads.iter().enumerate() {
                let binding = quad
                    .image
                    .and_then(|key| self.images.map[&key].quad_binding.as_ref())
                    .unwrap_or(&draw.solid);
                pass.set_bind_group(0, binding, &[]);
                pass.draw(0..4, i as u32..i as u32 + 1);
            }
        }
    }
}

use wgpu::util::DeviceExt;

#[cfg(all(test, feature = "testing", not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::ImageSource;
    use imaging::{Painter, record::Scene};

    #[test]
    fn rounded_live_overlay_keeps_clipping_and_paint_order() {
        let image = ImageSource::from_rgba8(16, 16, [40, 100, 160, 255].repeat(16 * 16));
        let mut scene = Scene::new();
        let mut p = Painter::new(&mut scene);
        let viewport = Rect::new(0.0, 0.0, 16.0, 16.0);
        p.fill_rect(viewport, Color::WHITE);
        p.draw_image(image.brush(), Affine::IDENTITY);
        p.push_fill_clip(Rect::new(8.0, 3.0, 14.0, 12.0));
        p.fill(
            kurbo::RoundedRect::new(11.25, 1.5, 15.0, 14.0, 1.75),
            Color::from_rgba8(80, 120, 55, 115),
        )
        .draw();
        p.pop_clip();
        let overlay = [3..4];
        let layers = QuadLayers {
            overlay: &overlay,
            ..Default::default()
        };
        assert!(frame_quads(&scene, viewport, layers, |_| true).is_ok());

        let _ = super::super::with_offscreen_gpu(|gpu| {
            let vello = gpu
                .render_and_read(16, 16, |gpu, view, w, h| gpu.render(&scene, view, w, h))
                .unwrap();
            let composed = gpu
                .render_and_read(16, 16, |gpu, view, w, h| {
                    gpu.render_quads(&scene, view, wgpu::TextureFormat::Rgba8Unorm, w, h, layers)
                        .unwrap();
                    Ok(())
                })
                .unwrap();
            assert_eq!(vello, composed);
        });

        Painter::new(&mut scene).fill_rect(Rect::new(12.0, 6.0, 14.0, 8.0), Color::BLACK);
        let rejection = frame_quads(&scene, viewport, layers, |_| true)
            .err()
            .unwrap();
        assert_eq!(
            (rejection.reason, rejection.command),
            (QuadFallback::Compositing, 5)
        );
    }

    #[test]
    fn interleaved_sections_keep_fractional_clips_and_paint_order() {
        let blue = ImageSource::from_rgba8(16, 16, [40, 100, 160, 255].repeat(16 * 16));
        let green = ImageSource::from_rgba8(8, 8, [60, 130, 110, 255].repeat(8 * 8));
        let viewport = Rect::new(0.0, 0.0, 16.0, 16.0);
        let mut scene = Scene::new();
        let mut p = Painter::new(&mut scene);
        p.fill_rect(viewport, Color::WHITE);
        p.draw_image(blue.brush(), Affine::IDENTITY);
        p.push_fill_clip(Rect::new(1.25, 2.5, 14.5, 13.75));
        p.fill(
            kurbo::RoundedRect::new(0.0, 1.0, 15.0, 13.0, 2.0),
            Color::from_rgba8(220, 100, 20, 128),
        )
        .draw();
        p.pop_clip();
        p.draw_image(green.brush(), Affine::translate((6.0, 6.0)));
        p.fill_rect(
            Rect::new(8.0, 8.0, 16.0, 16.0),
            Color::from_rgba8(120, 80, 200, 128),
        );
        let live_sections = [2..5, 5..6];
        let overlay = [6..7];
        let layers = QuadLayers {
            live_sections: &live_sections,
            overlay: &overlay,
            ..Default::default()
        };
        let frame = frame_quads(&scene, viewport, layers, |_| true).unwrap();
        assert_eq!(frame.quads.len(), 3);
        assert_eq!(
            frame
                .live
                .iter()
                .map(|(index, _)| *index)
                .collect::<Vec<_>>(),
            [2, 3]
        );
        let _ = super::super::with_offscreen_gpu(|gpu| {
            let baseline = gpu
                .render_and_read(16, 16, |gpu, view, w, h| gpu.render(&scene, view, w, h))
                .unwrap();
            let composed = gpu
                .render_and_read(16, 16, |gpu, view, w, h| {
                    gpu.render_quads(&scene, view, wgpu::TextureFormat::Rgba8Unorm, w, h, layers)
                        .unwrap();
                    Ok(())
                })
                .unwrap();
            assert_eq!(baseline, composed);
        });
    }

    #[test]
    fn resident_rectangles_match_vello_and_fractional_geometry_falls_back() {
        let image =
            ImageSource::from_rgba8(8, 8, (0..64).flat_map(|i| [i * 3, i, 200, 255]).collect());
        let build = |offset| {
            let mut scene = Scene::new();
            let mut painter = Painter::new(&mut scene);
            painter.fill_rect(
                Rect::new(0.0, 0.0, 16.0, 16.0),
                Color::from_rgb8(37, 45, 80),
            );
            painter.push_fill_clip(Rect::new(2.0, 3.0, 13.0, 15.0));
            painter.draw_image(image.brush(), Affine::translate((offset, 1.0)));
            painter.fill_rect(
                Rect::new(4.0, 7.0, 13.0, 15.0),
                Color::from_rgb8(150, 100, 50),
            );
            painter.pop_clip();
            scene
        };
        let scene = build(-2.0);
        let viewport = Rect::new(0.0, 0.0, 16.0, 16.0);
        let missing = frame_quads(&scene, viewport, QuadLayers::default(), |_| false)
            .err()
            .unwrap();
        assert_eq!(
            (missing.reason, missing.command),
            (QuadFallback::ImageNotResident, 2)
        );
        let fractional = frame_quads(&build(-2.5), viewport, QuadLayers::default(), |_| true)
            .err()
            .unwrap();
        assert_eq!(
            (fractional.reason, fractional.command),
            (QuadFallback::DrawGeometry, 2)
        );
        assert!(frame_quads(&scene, viewport, QuadLayers::default(), |_| true).is_ok());
        let _ = super::super::with_offscreen_gpu(|gpu| {
            let baseline = gpu
                .render_and_read(16, 16, |gpu, view, w, h| gpu.render(&scene, view, w, h))
                .unwrap();
            let direct = gpu
                .render_and_read(16, 16, |gpu, view, w, h| {
                    assert!(
                        gpu.render_quads(
                            &scene,
                            view,
                            wgpu::TextureFormat::Rgba8Unorm,
                            w,
                            h,
                            QuadLayers::default()
                        )
                        .is_ok()
                    );
                    Ok(())
                })
                .unwrap();
            assert_eq!(direct, baseline);
            let live = build(-2.5);
            let fallback = gpu
                .render_and_read(16, 16, |gpu, view, w, h| {
                    assert!(
                        gpu.render_quads(
                            &live,
                            view,
                            wgpu::TextureFormat::Rgba8Unorm,
                            w,
                            h,
                            QuadLayers::default()
                        )
                        .is_err()
                    );
                    gpu.render(&live, view, w, h)
                })
                .unwrap();
            assert_ne!(fallback, baseline);
            let image_data = &image.brush().image;
            let alternatives = [FractionalQuad {
                commands: 2..3,
                rect: Rect::new(-2.5, 1.0, 5.5, 9.0),
                image: (image_data.data.id(), image_data.width, image_data.height),
            }];
            let filtered = gpu
                .render_and_read(16, 16, |gpu, view, w, h| {
                    assert!(
                        gpu.render_quads(
                            &live,
                            view,
                            wgpu::TextureFormat::Rgba8Unorm,
                            w,
                            h,
                            QuadLayers {
                                fractional: &alternatives,
                                ..Default::default()
                            }
                        )
                        .is_ok()
                    );
                    Ok(())
                })
                .unwrap();
            let pixel = &filtered[(3 * 16 + 2) * 4..][..4];
            assert!(
                (61..=62).contains(&pixel[0]) && (20..=21).contains(&pixel[1]),
                "{pixel:?}"
            );
            assert_eq!(pixel[2..], [200, 255]);
        });
    }
}
