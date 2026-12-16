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
    #[cfg(feature = "bench-raster")]
    quad_bench: Option<bool>,
    #[cfg(feature = "bench-raster")]
    pub(crate) fractional: bool,
    #[cfg(feature = "bench-raster")]
    pub(crate) single_pass: bool,
    #[cfg(feature = "bench-raster")]
    layers: bool,
    #[cfg(feature = "bench-raster")]
    mixed: bool,
    #[cfg(feature = "bench-raster")]
    pub(crate) quad_stats: (u64, u64, f64),
    #[cfg(feature = "bench-raster")]
    pub(crate) quad_fallbacks: [u64; crate::render::QuadFallback::ALL.len()],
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
    #[cfg(feature = "bench-raster")]
    let quad_mode = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .and_then(|search| {
            search
                .trim_start_matches('?')
                .split('&')
                .find_map(|pair| match pair {
                    "quad=off" => Some(0),
                    "quad=on" | "quad=subpixel" | "quad=layers" | "quad=mixed" | "quad=single"
                        if info.backend == wgpu::Backend::BrowserWebGpu
                            && matches!(
                                format,
                                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
                            ) =>
                    {
                        Some(match pair {
                            "quad=single" => 5,
                            "quad=mixed" => 4,
                            "quad=layers" => 3,
                            "quad=subpixel" => 2,
                            _ => 1,
                        })
                    }
                    _ => None,
                })
        });
    Ok(Gpu {
        #[cfg(feature = "bench-raster")]
        quad_bench: quad_mode.map(|mode| matches!(mode, 1..=4)),
        #[cfg(feature = "bench-raster")]
        fractional: matches!(quad_mode, Some(2..=4)),
        #[cfg(feature = "bench-raster")]
        single_pass: quad_mode == Some(5),
        #[cfg(feature = "bench-raster")]
        layers: matches!(quad_mode, Some(3 | 4)),
        #[cfg(feature = "bench-raster")]
        mixed: quad_mode == Some(4),
        #[cfg(feature = "bench-raster")]
        quad_stats: (0, 0, 0.0),
        #[cfg(feature = "bench-raster")]
        quad_fallbacks: [0; crate::render::QuadFallback::ALL.len()],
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

    pub(crate) fn preload_image(&mut self, image: &crate::ImageSource) {
        self.renderer.preload_image(image.brush());
    }

    /// Renders the scroll tiles `win` asked for into textures and frees the ones it gave up.
    pub(crate) fn sync_layers(&mut self, win: crate::tree::WinId) {
        let (builds, retired) = crate::tree::with_tree(|t| t.scroll_layers.take_work(win));
        for id in &retired {
            self.renderer.retire_layer(id);
        }
        for build in builds {
            let ok = self
                .renderer
                .build_layer(
                    &build.scene,
                    build.width,
                    build.height,
                    build.data_id.clone(),
                )
                .is_ok();
            crate::tree::with_tree(|t| t.scroll_layers.finished(&build, ok));
        }
    }

    /// Draws `scene` and presents it. `on_done` runs when the GPU has finished the frame.
    pub(crate) fn render(
        &mut self,
        scene: &mut Scene,
        on_done: Option<Box<dyn FnOnce() + Send + 'static>>,
    ) -> Result<(), Failure> {
        let (width, height) = (self.config.width, self.config.height);
        #[cfg(feature = "bench-raster")]
        let clock = self
            .quad_bench
            .and_then(|_| web_sys::window()?.performance());
        #[cfg(feature = "bench-raster")]
        let start = clock.as_ref().map(|p| p.now());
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
        #[cfg(feature = "bench-raster")]
        let attempt = (self.quad_bench == Some(true)).then(|| {
            let (mut quads, sources) = if self.fractional {
                crate::tree::with_tree(|tree| {
                    (
                        std::mem::take(&mut tree.raster_cache.fractional_quads),
                        std::mem::take(&mut tree.raster_cache.quad_sources),
                    )
                })
            } else {
                (Vec::new(), Vec::new())
            };
            quads.sort_unstable_by_key(|quad| quad.commands.start);
            let overlay = if self.layers {
                sources
                    .iter()
                    .filter(|(_, kind)| *kind == crate::render::QuadFallback::Scrollbar)
                    .map(|(range, _)| range.clone())
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            let mut live_sections = if self.mixed {
                sources
                    .iter()
                    .filter(|(_, kind)| {
                        matches!(
                            kind,
                            crate::render::QuadFallback::LiveSection
                                | crate::render::QuadFallback::MissingSnapshot
                        )
                    })
                    .map(|(range, _)| range.clone())
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            live_sections.sort_unstable_by_key(|range| (range.start, std::cmp::Reverse(range.end)));
            // Vello can composite over the quad output on the same RGBA target.
            let offscreen = ((!overlay.is_empty() || !live_sections.is_empty())
                && self.blitter.is_some())
            .then(|| self.scene_target(width, height));
            let view = offscreen.as_ref().unwrap_or(&surface_view);
            let format = if offscreen.is_some() {
                wgpu::TextureFormat::Rgba8Unorm
            } else {
                self.config.format
            };
            let result = self.renderer.render_quads(
                scene,
                view,
                format,
                width,
                height,
                crate::render::QuadLayers {
                    fractional: &quads,
                    overlay: &overlay,
                    live_sections: &live_sections,
                },
            );
            if result.is_ok()
                && let Some(view) = offscreen
            {
                self.blit(&view, &surface_view);
            }
            result.map_err(|error| {
                use crate::render::QuadFallback::*;
                match error.reason {
                    // A specific failure from the renderer is more useful than its drawing scope.
                    ImageNotResident | Limits | Background | NoImages | ClipStack => error.reason,
                    _ => sources
                        .iter()
                        .find(|(range, _)| range.contains(&error.command))
                        .map_or(error.reason, |(_, kind)| *kind),
                }
            })
        });
        #[cfg(feature = "bench-raster")]
        let direct = matches!(attempt, Some(Ok(())));
        #[cfg(not(feature = "bench-raster"))]
        let direct = false;
        if !direct {
            self.render_scene(scene, &surface_view, width, height)?;
        }
        if let Some(on_done) = on_done {
            self.queue.on_submitted_work_done(on_done);
        }
        self.queue.present(frame);
        #[cfg(feature = "bench-raster")]
        if let (Some(clock), Some(start)) = (clock, start) {
            self.quad_stats.0 += 1;
            let reused_snapshot = self.single_pass
                && crate::tree::with_tree(|tree| tree.raster_cache.used_fractional_image);
            self.quad_stats.1 += u64::from(direct || reused_snapshot);
            self.quad_stats.2 += clock.now() - start;
            if let Some(Err(reason)) = attempt {
                self.quad_fallbacks[reason as usize] += 1;
            }
            if self.single_pass && !reused_snapshot {
                self.quad_fallbacks[crate::render::QuadFallback::NoImages as usize] += 1;
            }
        }
        Ok(())
    }

    fn render_scene(
        &mut self,
        scene: &Scene,
        surface_view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Result<(), Failure> {
        let target = self
            .blitter
            .is_some()
            .then(|| self.scene_target(width, height));
        self.renderer
            .render(
                scene,
                target.as_ref().unwrap_or(surface_view),
                width,
                height,
            )
            .map_err(|e| Failure::Lost(format!("render failed: {e:?}")))?;
        if let Some(view) = target {
            self.blit(&view, surface_view);
        }
        Ok(())
    }

    fn scene_target(&mut self, width: u32, height: u32) -> wgpu::TextureView {
        self.offscreen
            .get_or_insert_with(|| {
                let texture = self.device.create_texture(&wgpu::TextureDescriptor {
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
            })
            .1
            .clone()
    }

    fn blit(&self, source: &wgpu::TextureView, surface: &wgpu::TextureView) {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("deltaui blit"),
            });
        self.blitter
            .as_ref()
            .unwrap()
            .copy(&self.device, &mut encoder, source, surface);
        #[cfg(feature = "bench-raster")]
        let _submit_profile =
            crate::web_frame_profile::Span::start(crate::web_frame_profile::Phase::Submit);
        self.queue.submit([encoder.finish()]);
    }
}
