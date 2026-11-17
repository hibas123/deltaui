//! GPU rendering for the web backend (`web-gpu` feature, on by default).
//!
//! The scene is drawn by `vello_gpu` (the CPU flattens and bins the paths, the GPU
//! rasterizes; see `render`) through `wgpu`, which runs on WebGPU or on WebGL2. It draws into an
//! `Rgba8Unorm` texture; if the canvas prefers another format, a blit pass copies it over.
//!
//! A canvas has one kind of context for good, and the 2D canvas of the CPU rasterizer already
//! took its context, so the GPU draws into a second canvas stacked underneath.
//!
//! The browser can take the GPU away (a context or device is lost: the GPU resets, the laptop
//! switches GPUs, the tab was in the background for long). [`Gpu::render`] and the callback
//! given to [`init`] report that, and the shell then draws on the CPU and starts over on a new
//! canvas (see `web.rs`).

use imaging::record::Scene;
use wgpu::util::TextureBlitter;

use crate::render::GpuRenderer;
use web_sys::HtmlCanvasElement;

/// Which browser API to use, from the `gpu` URL parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Off,
    Auto,
    WebGpu,
    WebGl,
}

impl Choice {
    pub(crate) fn from_url(search: &str) -> Self {
        let value = search
            .trim_start_matches('?')
            .split('&')
            .find_map(|pair| pair.strip_prefix("gpu="));
        match value {
            Some("off") => Self::Off,
            Some("webgpu") => Self::WebGpu,
            Some("webgl") => Self::WebGl,
            _ => Self::Auto,
        }
    }

    fn backends(self) -> wgpu::Backends {
        match self {
            Self::WebGpu => wgpu::Backends::BROWSER_WEBGPU,
            #[cfg(feature = "web-webgl")]
            Self::WebGl => wgpu::Backends::GL,
            #[cfg(feature = "web-webgl")]
            _ => wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL,
            #[cfg(not(feature = "web-webgl"))]
            _ => wgpu::Backends::BROWSER_WEBGPU,
        }
    }
}

pub(crate) struct Gpu {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: GpuRenderer,
    /// Where the scene is drawn when the surface isn't `Rgba8Unorm`.
    offscreen: Option<(wgpu::Texture, wgpu::TextureView)>,
    blitter: Option<TextureBlitter>,
    /// Which API the browser gave us, for the console.
    pub(crate) backend: String,
}

/// Why a frame wasn't drawn.
pub(crate) enum Failure {
    /// Nothing is wrong with the GPU: try again with the next frame.
    Skip,
    /// The GPU, its device or the surface is gone.
    Lost(String),
}

/// `on_lost` runs when the browser takes the device away (WebGPU), with the reason.
pub(crate) async fn init(
    canvas: HtmlCanvasElement,
    choice: Choice,
    width: u32,
    height: u32,
    on_lost: impl Fn(String) + Send + 'static,
) -> Result<Gpu, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: choice.backends(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
        .map_err(|e| format!("no surface: {e}"))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .map_err(|e| format!("no adapter: {e}"))?;
    let info = adapter.get_info();
    let backend = format!("{:?} ({})", info.backend, info.name);
    // WebGL2 can't do what desktop limits ask for.
    let limits = if info.backend == wgpu::Backend::Gl {
        wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
    } else {
        wgpu::Limits::default().using_resolution(adapter.limits())
    };
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("deltaui web"),
            required_limits: limits,
            ..Default::default()
        })
        .await
        .map_err(|e| format!("no device: {e}"))?;
    device.set_device_lost_callback(move |reason, message| {
        on_lost(format!("device lost ({reason:?}): {message}"));
    });

    let caps = surface.get_capabilities(&adapter);
    let format = if caps.formats.contains(&wgpu::TextureFormat::Rgba8Unorm) {
        wgpu::TextureFormat::Rgba8Unorm
    } else {
        *caps
            .formats
            .first()
            .ok_or_else(|| "the surface has no formats".to_string())?
    };
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: width.max(1),
        height: height.max(1),
        present_mode: wgpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: 2,
        alpha_mode: wgpu::CompositeAlphaMode::Opaque,
        view_formats: Vec::new(),
        color_space: wgpu::SurfaceColorSpace::Auto,
    };
    surface.configure(&device, &config);

    let blitter =
        (format != wgpu::TextureFormat::Rgba8Unorm).then(|| TextureBlitter::new(&device, format));
    let renderer = GpuRenderer::new(device.clone(), queue.clone(), None, None);
    Ok(Gpu {
        surface,
        device,
        queue,
        config,
        renderer,
        offscreen: None,
        blitter,
        backend,
    })
}

impl Gpu {
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if (self.config.width, self.config.height) != (width, height) {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.offscreen = None;
        }
    }

    /// Draws `scene` and presents it. `on_done` runs when the GPU has finished the frame.
    pub(crate) fn render(
        &mut self,
        scene: &mut Scene,
        on_done: Option<Box<dyn FnOnce() + Send + 'static>>,
    ) -> Result<(), Failure> {
        let (width, height) = (self.config.width, self.config.height);
        let lost = |what: &str, e: &dyn std::fmt::Debug| Failure::Lost(format!("{what}: {e:?}"));
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            // The canvas changed size or the swap chain went stale: configure it again.
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Err(Failure::Skip);
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Err(Failure::Skip);
            }
            other => return Err(lost("no frame", &other)),
        };
        let surface_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        match &self.blitter {
            None => {
                self.renderer
                    .render(scene, &surface_view, width, height)
                    .map_err(|e| lost("render failed", &e))?;
            }
            Some(blitter) => {
                let device = &self.device;
                let (_, view) = self.offscreen.get_or_insert_with(|| {
                    let texture = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("deltaui scene"),
                        size: wgpu::Extent3d {
                            width,
                            height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    });
                    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                    (texture, view)
                });
                self.renderer
                    .render(scene, view, width, height)
                    .map_err(|e| lost("render failed", &e))?;
                let mut encoder =
                    self.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("deltaui blit"),
                        });
                blitter.copy(&self.device, &mut encoder, view, &surface_view);
                self.queue.submit([encoder.finish()]);
            }
        }
        if let Some(on_done) = on_done {
            self.queue.on_submitted_work_done(on_done);
        }
        self.queue.present(frame);
        Ok(())
    }
}
