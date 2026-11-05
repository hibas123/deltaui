//! Drawing a scene into a window: Vello Hybrid on wgpu, or Vello CPU into a softbuffer.

use std::sync::Arc;

use imaging::ImageRenderer as _;
use imaging::record::Scene;
use imaging_wgpu::{TextureRenderer as _, TextureViewTarget};
use winit::window::Window;

pub(crate) struct Gpu {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    target_view: wgpu::TextureView,
    /// The window is transparent: the target has to be cleared before every frame, or whatever
    /// is drawn with alpha stacks on the previous frame.
    transparent: bool,
    blitter: wgpu::util::TextureBlitter,
    renderer: imaging_vello_hybrid::VelloHybridRenderer,
    #[allow(dead_code)]
    pub(crate) adapter_name: String,
}

fn make_target(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: wgpu::TextureFormat::Rgba8Unorm,
        view_formats: &[],
    });
    t.create_view(&wgpu::TextureViewDescriptor::default())
}

impl Gpu {
    pub(crate) fn new(
        window: Arc<Window>,
        size: (u32, u32),
        vsync: bool,
        transparent: bool,
    ) -> Option<Self> {
        let mut flags = wgpu::InstanceFlags::from_build_config();
        flags.remove(wgpu::InstanceFlags::DEBUG | wgpu::InstanceFlags::VALIDATION);
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::from_env().unwrap_or_default(),
            flags: flags.with_env(),
            ..Default::default()
        });
        let surface = instance.create_surface(window).ok()?;
        let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(
            &instance,
            Some(&surface),
        ))
        .ok()?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features: adapter.features() & wgpu::Features::CLEAR_TEXTURE,
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::default(),
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }))
        .ok()?;
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| {
            matches!(
                f,
                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
            )
        })?;
        let alpha_mode = if transparent {
            caps.alpha_modes
                .iter()
                .copied()
                .find(|m| {
                    matches!(
                        m,
                        wgpu::CompositeAlphaMode::PreMultiplied
                            | wgpu::CompositeAlphaMode::PostMultiplied
                    )
                })
                .unwrap_or(wgpu::CompositeAlphaMode::Auto)
        } else {
            wgpu::CompositeAlphaMode::Auto
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.0.max(1),
            height: size.1.max(1),
            present_mode: if vsync {
                wgpu::PresentMode::AutoVsync
            } else {
                wgpu::PresentMode::AutoNoVsync
            },
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        };
        surface.configure(&device, &config);
        let target_view = make_target(&device, config.width, config.height);
        let blitter = wgpu::util::TextureBlitter::new(&device, format);
        let renderer =
            imaging_vello_hybrid::VelloHybridRenderer::new(device.clone(), queue.clone());
        Some(Self {
            surface,
            config,
            adapter_name: adapter.get_info().name,
            device,
            queue,
            target_view,
            transparent,
            blitter,
            renderer,
        })
    }

    pub(crate) fn resize(&mut self, size: (u32, u32)) {
        self.config.width = size.0.max(1);
        self.config.height = size.1.max(1);
        self.surface.configure(&self.device, &self.config);
        self.target_view = make_target(&self.device, self.config.width, self.config.height);
    }

    pub(crate) fn render(
        &mut self,
        window: &Window,
        scene: &mut Scene,
        w: u32,
        h: u32,
    ) -> Result<(), String> {
        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(_) => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
        };
        if self.transparent {
            let mut enc = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("clear"),
                });
            drop(enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            }));
            self.queue.submit([enc.finish()]);
        }
        self.renderer
            .render_source_into_texture(scene, TextureViewTarget::new(&self.target_view, w, h))
            .map_err(|e| format!("{e:?}"))?;
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("blit"),
            });
        self.blitter.copy(
            &self.device,
            &mut enc,
            &self.target_view,
            &frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default()),
        );
        self.queue.submit([enc.finish()]);
        window.pre_present_notify();
        frame.present();
        let _ = self.device.poll(wgpu::PollType::Poll);
        Ok(())
    }
}

pub(crate) struct Cpu {
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    renderer: Option<((u32, u32), imaging_vello_cpu::VelloCpuRenderer)>,
}

impl Cpu {
    pub(crate) fn new(window: Arc<Window>) -> Option<Self> {
        let ctx = softbuffer::Context::new(window.clone()).ok()?;
        let surface = softbuffer::Surface::new(&ctx, window).ok()?;
        Some(Self {
            surface,
            renderer: None,
        })
    }

    pub(crate) fn render(
        &mut self,
        window: &Window,
        scene: &mut Scene,
        w: u32,
        h: u32,
    ) -> Result<(), String> {
        use std::num::NonZeroU32;
        let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h)) else {
            return Ok(());
        };
        self.surface.resize(nw, nh).map_err(|e| e.to_string())?;
        if self.renderer.as_ref().map(|r| r.0) != Some((w, h)) {
            self.renderer = Some((
                (w, h),
                imaging_vello_cpu::VelloCpuRenderer::new(w as u16, h as u16),
            ));
        }
        let img = self
            .renderer
            .as_mut()
            .unwrap()
            .1
            .render_source(scene, w, h)
            .map_err(|e| format!("{e:?}"))?;
        let mut buf = self.surface.buffer_mut().map_err(|e| e.to_string())?;
        for (dst, px) in buf.iter_mut().zip(img.data.as_chunks::<4>().0.iter()) {
            *dst = u32::from_be_bytes([px[3], px[0], px[1], px[2]]);
        }
        window.pre_present_notify();
        buf.present().map_err(|e| e.to_string())
    }
}

#[allow(clippy::large_enum_variant)]
pub(crate) enum Backend {
    Gpu(Gpu),
    Cpu(Cpu),
}

impl Backend {
    pub(crate) fn new(window: Arc<Window>, size: (u32, u32), transparent: bool) -> Option<Self> {
        let vsync = std::env::var("DELTAUI_NOVSYNC").is_err();
        let cpu = match std::env::var("DELTAUI_RENDERER").as_deref() {
            Ok("cpu") => true,
            Ok("gpu") => false,
            _ => false,
        };
        if !cpu && let Some(g) = Gpu::new(window.clone(), size, vsync, transparent) {
            // Vello Hybrid can't draw a blurred rounded rectangle (box shadows) and rejects
            // the whole frame ("Unsupported(BlurredRoundedRect)"): shadows draw an
            // approximation of stacked rounded rectangles while the GPU renders.
            crate::properties::set_blurred_shapes_supported(false);
            return Some(Backend::Gpu(g));
        }
        // The CPU rasterizer blurs for real.
        crate::properties::set_blurred_shapes_supported(true);
        Cpu::new(window).map(Backend::Cpu)
    }

    pub(crate) fn resize(&mut self, size: (u32, u32)) {
        if let Backend::Gpu(g) = self {
            g.resize(size);
        }
    }

    pub(crate) fn render(
        &mut self,
        window: &Window,
        scene: &mut Scene,
        w: u32,
        h: u32,
    ) -> Result<(), String> {
        match self {
            Backend::Gpu(g) => g.render(window, scene, w, h),
            Backend::Cpu(c) => c.render(window, scene, w, h),
        }
    }
}
