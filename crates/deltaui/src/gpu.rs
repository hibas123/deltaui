//! Drawing a scene into a window: Vello Hybrid on wgpu, or Vello CPU into a softbuffer.

use std::sync::Arc;

use imaging::record::Scene;
use wgpu::rwh::{HasDisplayHandle, HasWindowHandle};

/// What a renderer draws into: a winit window on the desktop, the activity's surface on Android.
pub(crate) trait Target: HasWindowHandle + HasDisplayHandle + Send + Sync {
    /// Asks for another frame (the surface had to be set up again).
    fn request_redraw(&self);
    /// Called right before a frame is presented (Wayland's frame pacing).
    fn pre_present_notify(&self) {}
}

/// A renderer's target, shared with the surface built on it.
pub(crate) type Window = dyn Target;

pub(crate) struct Gpu {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// What the renderer draws into before it is copied to the swap chain; none when it draws
    /// into the swap chain directly (`Rgba8Unorm`, the format the renderer is built for).
    target_view: Option<wgpu::TextureView>,
    blitter: wgpu::util::TextureBlitter,
    renderer: crate::render::GpuRenderer,
    pub(crate) adapter_name: String,
    errors: DeviceErrors,
    /// The renderer can draw into the swap chain image directly (`Rgba8Unorm`).
    direct: bool,
    /// `target_view` holds the last frame (the one `previous` is).
    target_valid: bool,
    /// Frames in a row that changed little.
    small_streak: u32,
    /// Draws only what changed since the last frame into `target_view`, which keeps it
    /// (`DELTAUI_PARTIAL=1`; see `crate::damage`).
    partial: bool,
    /// The last frame, to see what changed.
    previous: crate::damage::Previous,
    /// Draws every frame a second time, whole, and compares it with what went to the window
    /// (`DELTAUI_PARTIAL_VERIFY=1`, with `DELTAUI_PARTIAL=1`; a debugging aid, slow).
    verify: bool,
}

/// The errors wgpu reports for a device. Without a handler wgpu panics on the first one (a
/// shader the driver can't compile, a lost device); with it, the renderer gives up and the CPU
/// renderer takes over.
#[derive(Clone, Default)]
struct DeviceErrors(Arc<std::sync::Mutex<Option<String>>>);

impl DeviceErrors {
    fn watch(device: &wgpu::Device) -> Self {
        let errors = Self::default();
        let sink = errors.0.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            let mut slot = sink.lock().unwrap_or_else(|e| e.into_inner());
            if slot.is_none() {
                *slot = Some(e.to_string());
            }
        }));
        errors
    }

    fn take(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// The pixels of the top-left `w`x`h` of an `Rgba8Unorm` texture.
fn read_back(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    w: u32,
    h: u32,
) -> Option<Vec<u8>> {
    let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("verify readback"),
        size: u64::from(row * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    let mapped = slice.get_mapped_range().ok()?;
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        out.extend_from_slice(&mapped[y * row as usize..][..(w * 4) as usize]);
    }
    Some(out)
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
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: wgpu::TextureFormat::Rgba8Unorm,
        view_formats: &[],
    });
    t.create_view(&wgpu::TextureViewDescriptor::default())
}

/// The part of the GPU setup that does not need the window: instance, adapter, device and the
/// renderer with its pipelines. About 300 ms on a phone, so Android builds it on a thread from
/// `android::init` on, while the activity starts up (see [`prewarm`]).
pub(crate) struct Warm {
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: crate::render::GpuRenderer,
    errors: DeviceErrors,
}

impl Warm {
    /// `surface`: the window's surface, when it exists already (it picks the adapter).
    fn create(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'static>>) -> Option<Self> {
        let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(
            &instance, surface,
        ))
        .ok()?;
        // A software adapter (Windows' "Basic Render Driver" in a remote desktop session,
        // llvmpipe) runs the GPU renderer's shaders on the CPU, 50 to 100 times slower than the
        // CPU renderer. Only a choice for the GPU renderer (the app's or `DELTAUI_RENDERER=gpu`)
        // or for an adapter by name keeps it.
        let info = adapter.get_info();
        if info.device_type == wgpu::DeviceType::Cpu
            && crate::app::renderer() == crate::Renderer::Auto
            && std::env::var_os("WGPU_ADAPTER_NAME").is_none()
        {
            crate::crash::diag!(
                "deltaui: the only GPU is a software adapter ({}); drawing on the CPU",
                info.name
            );
            return None;
        }
        #[cfg(target_os = "android")]
        crate::android::mark("gpu: adapter");
        let wanted = wgpu::Features::CLEAR_TEXTURE | wgpu::Features::PIPELINE_CACHE;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features: adapter.features() & wanted,
            required_limits: wgpu::Limits::default(),
            memory_hints: memory_hints(),
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }))
        .ok()?;
        #[cfg(target_os = "android")]
        crate::android::mark("gpu: device");
        let errors = DeviceErrors::watch(&device);
        let cache = PipelineCacheFile::open(&adapter, &device);
        // The renderer compiles its pipelines here; a driver that can't (Wine's D3D compiler)
        // reports an error or panics. Either way there is no GPU renderer.
        let renderer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::render::GpuRenderer::new(
                device.clone(),
                queue.clone(),
                cache.as_ref().map(|c| &c.cache),
                atlas_size(),
            )
        }));
        let _ = device.poll(wgpu::PollType::Poll);
        let renderer = match (renderer, errors.take()) {
            (Ok(r), None) => r,
            (Ok(_), Some(e)) => {
                crate::crash::diag!(
                    "deltaui: the GPU renderer can't start ({e}); drawing on the CPU"
                );
                return None;
            }
            (Err(_), _) => {
                crate::crash::diag!("deltaui: the GPU renderer can't start; drawing on the CPU");
                return None;
            }
        };
        #[cfg(target_os = "android")]
        crate::android::mark("gpu: renderer");
        if let Some(cache) = cache {
            cache.save();
        }
        Some(Self {
            instance,
            adapter,
            device,
            queue,
            renderer,
            errors,
        })
    }
}

/// The driver's compiled pipelines, kept in a file between runs (Vulkan only): creating the
/// renderer's pipelines is the longest step of the startup on a phone.
struct PipelineCacheFile {
    cache: wgpu::PipelineCache,
    path: std::path::PathBuf,
    loaded: Option<Vec<u8>>,
}

impl PipelineCacheFile {
    fn open(adapter: &wgpu::Adapter, device: &wgpu::Device) -> Option<Self> {
        if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
            return None;
        }
        let key = wgpu::util::pipeline_cache_key(&adapter.get_info())?;
        #[cfg(target_os = "android")]
        let dir = crate::android::app()?.internal_data_path()?;
        #[cfg(not(target_os = "android"))]
        let dir = std::env::var_os("DELTAUI_CACHE_DIR").map(std::path::PathBuf::from)?;
        let path = dir.join(format!("{key}.bin"));
        let loaded = std::fs::read(&path).ok();
        // SAFETY: the data was written by `save` from `PipelineCache::get_data`, and wgpu checks
        // that it belongs to this adapter and driver; with `fallback` a bad file is ignored.
        let cache = unsafe {
            device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                label: Some("deltaui"),
                data: loaded.as_deref(),
                fallback: true,
            })
        };
        Some(Self {
            cache,
            path,
            loaded,
        })
    }

    /// Writes the cache if it grew, through a temporary file so a crash leaves no half file.
    fn save(self) {
        let Some(data) = self.cache.get_data() else {
            return;
        };
        if self.loaded.as_deref() == Some(data.as_slice()) {
            return;
        }
        let tmp = self.path.with_extension("tmp");
        if std::fs::write(&tmp, &data).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }
}

/// The backends wgpu picks without a hint (or the ones the environment asks for).
fn all_backends() -> wgpu::Backends {
    wgpu::Backends::from_env().unwrap_or_default()
}

/// Side length of a glyph atlas texture. Vello's default is 4096, a 64 MB texture. Android uses
/// 2048 (16 MB). `DELTAUI_ATLAS_SIZE` overrides it.
fn atlas_size() -> Option<u16> {
    match std::env::var("DELTAUI_ATLAS_SIZE") {
        Ok(v) => v.parse().ok(),
        Err(_) if cfg!(target_os = "android") => Some(2048),
        Err(_) => None,
    }
}

/// How wgpu sizes the blocks of device memory it sub-allocates from. The default asks the driver
/// for blocks of 128-256 MB; on a phone (Adreno, Vulkan) the cost of an allocation grows with its
/// size (54 ms for one such block, about 40 ms of the start in all), so Android uses small blocks
/// (8-64 MB) unless `DELTAUI_MEMORY_HINTS` says otherwise: `perf`, `usage`, or `A-B` (MiB).
fn memory_hints() -> wgpu::MemoryHints {
    let mb = 1024 * 1024;
    match std::env::var("DELTAUI_MEMORY_HINTS").as_deref() {
        Ok("perf") => wgpu::MemoryHints::Performance,
        Ok("usage") => wgpu::MemoryHints::MemoryUsage,
        Ok(v) if v.contains('-') => {
            let (a, b) = v.split_once('-').unwrap();
            wgpu::MemoryHints::Manual {
                suballocated_device_memory_block_size: a.parse::<u64>().unwrap_or(8) * mb
                    ..b.parse::<u64>().unwrap_or(64) * mb,
            }
        }
        _ if cfg!(target_os = "android") => wgpu::MemoryHints::MemoryUsage,
        _ => wgpu::MemoryHints::default(),
    }
}

fn new_instance(backends: wgpu::Backends) -> wgpu::Instance {
    let mut flags = wgpu::InstanceFlags::from_build_config();
    flags.remove(wgpu::InstanceFlags::DEBUG | wgpu::InstanceFlags::VALIDATION);
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        flags: flags.with_env(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    })
}

#[cfg(target_os = "android")]
static PREWARM: std::sync::Mutex<Option<std::thread::JoinHandle<Option<Warm>>>> =
    std::sync::Mutex::new(None);

/// Starts building the window-independent GPU state on a thread (Android; see [`Warm`]).
#[cfg(target_os = "android")]
pub(crate) fn prewarm() {
    if crate::app::renderer() == crate::Renderer::Cpu {
        return;
    }
    let handle = std::thread::Builder::new()
        .name("deltaui-gpu-warmup".into())
        .spawn(|| {
            // Only Vulkan first: setting up the GLES backend as well (EGL) costs 20-50 ms in the
            // instance and the adapter search, and nothing uses it on a phone with Vulkan.
            let vulkan = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::VULKAN);
            let instance = new_instance(vulkan);
            crate::android::mark("gpu: instance");
            Warm::create(instance, None)
                .or_else(|| Warm::create(new_instance(all_backends()), None))
        });
    if let Ok(handle) = handle {
        *PREWARM.lock().unwrap() = Some(handle);
    }
}

impl Gpu {
    pub(crate) fn new(
        window: Arc<Window>,
        size: (u32, u32),
        vsync: bool,
        transparent: bool,
    ) -> Option<Self> {
        // The prewarmed instance (Vulkan only) has to be the one that makes the surface.
        #[cfg(target_os = "android")]
        {
            let prewarmed = PREWARM.lock().unwrap().take();
            if let Some(w) = prewarmed.and_then(|h| h.join().ok().flatten()) {
                crate::android::mark("gpu: warm state ready");
                let instance = w.instance.clone();
                if let Some(gpu) =
                    Self::with_instance(window.clone(), size, vsync, transparent, instance, Some(w))
                {
                    return Some(gpu);
                }
                // Vulkan can't draw to this window: try everything wgpu has (GLES).
            }
        }
        Self::with_instance(
            window,
            size,
            vsync,
            transparent,
            new_instance(all_backends()),
            None,
        )
    }

    fn with_instance(
        window: Arc<Window>,
        size: (u32, u32),
        vsync: bool,
        transparent: bool,
        instance: wgpu::Instance,
        mut warm: Option<Warm>,
    ) -> Option<Self> {
        let surface = instance.create_surface(window).ok()?;
        if let Some(w) = &warm
            && !w.adapter.is_surface_supported(&surface)
        {
            warm = None;
        }
        let Warm {
            adapter,
            device,
            queue,
            renderer,
            errors,
            ..
        } = match warm {
            Some(w) => w,
            None => Warm::create(instance, Some(&surface))?,
        };
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| *f == wgpu::TextureFormat::Rgba8Unorm)
            .or_else(|| {
                caps.formats
                    .iter()
                    .copied()
                    .find(|f| *f == wgpu::TextureFormat::Bgra8Unorm)
            })?;
        // A swap chain image holds a frame from before the last one: only a texture of our own
        // keeps the last frame.
        let partial = std::env::var("DELTAUI_PARTIAL").is_ok_and(|v| v == "1");
        let direct = format == wgpu::TextureFormat::Rgba8Unorm
            && std::env::var_os("DELTAUI_NO_DIRECT").is_none();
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
        // The last frame is copied to the swap chain image, not drawn again, where the formats
        // are the same (the target is `Rgba8Unorm`).
        let verify = partial
            && format == wgpu::TextureFormat::Rgba8Unorm
            && caps.usages.contains(wgpu::TextureUsages::COPY_SRC)
            && std::env::var("DELTAUI_PARTIAL_VERIFY").is_ok_and(|v| v == "1");
        let copy_out = partial
            && format == wgpu::TextureFormat::Rgba8Unorm
            && caps.usages.contains(wgpu::TextureUsages::COPY_DST);
        let config = wgpu::SurfaceConfiguration {
            usage: {
                let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
                if copy_out {
                    usage |= wgpu::TextureUsages::COPY_DST;
                }
                if verify {
                    usage |= wgpu::TextureUsages::COPY_SRC;
                }
                usage
            },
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
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);
        let target_view =
            (!direct || partial).then(|| make_target(&device, config.width, config.height));
        let blitter = wgpu::util::TextureBlitter::new(&device, format);
        if let Some(e) = errors.take() {
            crate::crash::diag!(
                "deltaui: the GPU can't draw to this window ({e}); drawing on the CPU"
            );
            return None;
        }
        #[cfg(target_os = "android")]
        crate::android::mark("gpu: surface configured");
        let info = adapter.get_info();
        crate::crash::set_info(
            "gpu",
            &format!(
                "{} ({:?}, driver {} {})",
                info.name, info.backend, info.driver, info.driver_info
            ),
        );
        Some(Self {
            surface,
            config,
            adapter_name: adapter.get_info().name,
            device,
            queue,
            target_view,
            blitter,
            renderer,
            errors,
            direct,
            target_valid: false,
            small_streak: 0,
            partial,
            previous: Default::default(),
            verify,
        })
    }

    /// Draws the frame whole into a texture of its own and compares it with the window's.
    fn verify_frame(&mut self, scene: &Scene, shown: &wgpu::Texture, w: u32, h: u32) {
        let scratch = make_target(&self.device, self.config.width, self.config.height);
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        if self
            .renderer
            .render_encode(scene, &scratch, w, h, &mut enc)
            .is_err()
        {
            return;
        }
        self.queue.submit([enc.finish()]);
        let (Some(a), Some(b)) = (
            read_back(&self.device, &self.queue, shown, w, h),
            read_back(&self.device, &self.queue, scratch.texture(), w, h),
        ) else {
            return;
        };
        let mut count = 0usize;
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (i, (p, q)) in a
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .enumerate()
        {
            if p.iter().zip(q).any(|(p, q)| p.abs_diff(*q) > 1) {
                let (x, y) = (i as u32 % w, i as u32 / w);
                count += 1;
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        crate::crash::diag!(
            "verify[{:?}]: {} (in target {}, streak {}): {count} pixels differ in [{x0},{y0}..{x1},{y1}]",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() % 100_000),
            if count == 0 { "ok" } else { "MISMATCH" },
            self.target_valid,
            self.small_streak,
        );
    }

    pub(crate) fn resize(&mut self, size: (u32, u32)) {
        self.config.width = size.0.max(1);
        self.config.height = size.1.max(1);
        self.surface.configure(&self.device, &self.config);
        self.previous.forget();
        self.target_valid = false;
        if self.target_view.is_some() {
            self.target_view = Some(make_target(
                &self.device,
                self.config.width,
                self.config.height,
            ));
        }
    }

    pub(crate) fn render(
        &mut self,
        window: &Window,
        scene: &mut Scene,
        w: u32,
        h: u32,
    ) -> Result<(), String> {
        #[cfg(target_os = "android")]
        if crate::android::cover_pending() {
            crate::android::mark("render: begin");
        }
        #[cfg(target_os = "android")]
        let t_frame = std::time::Instant::now();
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                // Outdated or lost (a resize storm): set it up again and draw the frame then,
                // or the window shows the old one until the next event.
                self.surface.configure(&self.device, &self.config);
                self.previous.forget();
                self.target_valid = false;
                window.request_redraw();
                return Ok(());
            }
        };
        #[cfg(target_os = "android")]
        if crate::android::cover_pending() {
            crate::android::mark("render: frame acquired");
        }
        // One submission for the frame: the scene and the copy to the swap chain. (vello clears
        // the target itself, to transparent, so a transparent window needs no pass of its own.)
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        let frame_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let rects = if self.partial && self.target_view.is_some() {
            self.previous.diff(scene, (w, h))
        } else {
            None
        };
        // Into the texture of our own that keeps the frame (and then copied to the window) when
        // there is no other way, or when the frames change little: only those are worth the
        // copy. A frame that changes a lot (scrolling) is drawn into the window directly, and
        // the texture no longer holds the last frame then.
        if rects.is_some() {
            self.small_streak += 1;
        } else {
            self.small_streak = 0;
        }
        let in_target = self.target_view.is_some()
            && (!self.direct || (rects.is_some() && (self.target_valid || self.small_streak >= 2)));
        let target = match &self.target_view {
            Some(target) if in_target => target,
            _ => &frame_view,
        };
        // Only a texture that holds the last frame is drawn into partly.
        let partly = rects.as_ref().filter(|_| in_target && self.target_valid);
        let drawn = match partly {
            Some(rects) => self
                .renderer
                .render_encode_damage(scene, target, w, h, &mut enc, rects),
            None => self.renderer.render_encode(scene, target, w, h, &mut enc),
        };
        if let Err(e) = drawn {
            self.previous.forget();
            self.target_valid = false;
            return Err(e.to_string());
        }
        self.target_valid = in_target;
        #[cfg(target_os = "android")]
        if crate::android::cover_pending() {
            crate::android::mark("render: vello done");
        }
        if let Some(target) = self.target_view.as_ref().filter(|_| in_target) {
            if self.config.usage.contains(wgpu::TextureUsages::COPY_DST)
                && target.texture().format() == frame.texture.format()
            {
                enc.copy_texture_to_texture(
                    target.texture().as_image_copy(),
                    frame.texture.as_image_copy(),
                    wgpu::Extent3d {
                        width: w.min(self.config.width),
                        height: h.min(self.config.height),
                        depth_or_array_layers: 1,
                    },
                );
            } else {
                self.blitter
                    .copy(&self.device, &mut enc, target, &frame_view);
            }
        }
        self.queue.submit([enc.finish()]);
        if self.verify {
            self.verify_frame(scene, &frame.texture, w, h);
        }
        self.renderer.evict();
        #[cfg(target_os = "android")]
        if crate::android::cover_pending() {
            crate::android::mark("render: blit done");
        }
        window.pre_present_notify();
        self.queue.present(frame);
        let _ = self.device.poll(wgpu::PollType::Poll);
        #[cfg(target_os = "android")]
        {
            thread_local! { static HINT: std::cell::RefCell<Option<Option<adpf::Session>>> = const { std::cell::RefCell::new(None) }; }
            HINT.with(|h| {
                let mut h = h.borrow_mut();
                let s = h.get_or_insert_with(|| adpf::Session::new(8_333_333));
                if let Some(s) = s {
                    s.report(t_frame.elapsed().as_nanos() as i64);
                }
            });
        }
        match self.errors.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

/// Android's performance hint session (ADPF, API 33): tells the system the thread's per-frame
/// deadline and how long it really took, so the CPU governor raises the clocks in time. Without
/// it a thread that needs half of each frame is judged "50% busy" and kept at a low clock, which
/// makes its frames slow enough to miss the deadline (a 120 Hz display then shows 60 fps).
#[cfg(target_os = "android")]
mod adpf {
    use std::ffi::{c_char, c_int, c_void};
    type GetManager = unsafe extern "C" fn() -> *mut c_void;
    type CreateSession = unsafe extern "C" fn(*mut c_void, *const c_int, usize, i64) -> *mut c_void;
    type Report = unsafe extern "C" fn(*mut c_void, i64) -> c_int;
    type UpdateTarget = unsafe extern "C" fn(*mut c_void, i64) -> c_int;
    pub(super) struct Session {
        raw: *mut c_void,
        report: Report,
        update: UpdateTarget,
        target: i64,
    }
    impl Session {
        pub(super) fn new(target_ns: i64) -> Option<Self> {
            unsafe {
                let lib = libc::dlopen(c"libandroid.so".as_ptr() as *const c_char, libc::RTLD_NOW);
                if lib.is_null() {
                    return None;
                }
                let sym = |name: &std::ffi::CStr| {
                    let p = libc::dlsym(lib, name.as_ptr());
                    (!p.is_null()).then_some(p)
                };
                let get: GetManager = std::mem::transmute(sym(c"APerformanceHint_getManager")?);
                let create: CreateSession =
                    std::mem::transmute(sym(c"APerformanceHint_createSession")?);
                let report: Report =
                    std::mem::transmute(sym(c"APerformanceHint_reportActualWorkDuration")?);
                let update: UpdateTarget =
                    std::mem::transmute(sym(c"APerformanceHint_updateTargetWorkDuration")?);
                let manager = get();
                if manager.is_null() {
                    return None;
                }
                let tid = libc::gettid() as c_int;
                let raw = create(manager, &tid, 1, target_ns);
                if raw.is_null() {
                    return None;
                }
                Some(Self {
                    raw,
                    report,
                    update,
                    target: target_ns,
                })
            }
        }
        pub(super) fn report(&self, actual_ns: i64) {
            unsafe {
                (self.report)(self.raw, actual_ns.max(1));
            }
        }
        #[allow(dead_code)]
        pub(super) fn set_target(&mut self, target_ns: i64) {
            if target_ns != self.target {
                self.target = target_ns;
                unsafe {
                    (self.update)(self.raw, target_ns);
                }
            }
        }
    }
}

pub(crate) struct Cpu {
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    renderer: crate::render::CpuRenderer,
    /// The pixels of the last frame (kept for their room).
    pixels: Vec<u8>,
}

impl Cpu {
    pub(crate) fn new(window: Arc<Window>) -> Option<Self> {
        let ctx = softbuffer::Context::new(window.clone()).ok()?;
        let surface = softbuffer::Surface::new(&ctx, window).ok()?;
        Some(Self {
            surface,
            renderer: crate::render::CpuRenderer::new(),
            pixels: Vec::new(),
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
        self.renderer
            .render_into(scene, w, h, &mut self.pixels)
            .map_err(|e| e.to_string())?;
        let mut buf = self.surface.buffer_mut().map_err(|e| e.to_string())?;
        for (dst, px) in buf.iter_mut().zip(self.pixels.as_chunks::<4>().0.iter()) {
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
    pub(crate) fn preload_image(&mut self, image: &crate::ImageSource) {
        if let Backend::Gpu(gpu) = self {
            gpu.renderer.preload_image(image.brush());
        }
    }

    /// Renders the scroll tiles `win` asked for into textures and frees the ones it gave up.
    pub(crate) fn sync_layers(&mut self, win: crate::tree::WinId) {
        let (builds, retired) = crate::tree::with_tree(|t| t.scroll_layers.take_work(win));
        if builds.is_empty() && retired.is_empty() {
            return;
        }
        if let Backend::Gpu(gpu) = self {
            for id in &retired {
                gpu.renderer.retire_layer(id);
            }
        }
        for build in builds {
            let ok = match self {
                Backend::Gpu(gpu) => gpu
                    .renderer
                    .build_layer(
                        &build.scene,
                        build.width,
                        build.height,
                        build.data_id.clone(),
                    )
                    .is_ok(),
                Backend::Cpu(_) => {
                    crate::scroll_layer::disable();
                    false
                }
            };
            crate::tree::with_tree(|t| t.scroll_layers.finished(&build, ok));
        }
    }

    /// The renderer and the adapter it draws with, for the frame statistics.
    pub(crate) fn describe(&self) -> String {
        match self {
            Backend::Gpu(g) => format!(
                "gpu ({}{})",
                g.adapter_name,
                if g.target_view.is_none() || g.direct {
                    ", direct"
                } else {
                    ""
                }
            ),
            Backend::Cpu(_) => "cpu".to_owned(),
        }
    }

    pub(crate) fn new(window: Arc<Window>, size: (u32, u32), transparent: bool) -> Option<Self> {
        let cpu = crate::app::renderer() == crate::Renderer::Cpu;
        Self::create(window, size, transparent, cpu)
    }

    /// The CPU renderer, for a window whose GPU renderer keeps failing.
    pub(crate) fn cpu(window: Arc<Window>) -> Option<Self> {
        Self::create(window, (0, 0), false, true)
    }

    fn create(window: Arc<Window>, size: (u32, u32), transparent: bool, cpu: bool) -> Option<Self> {
        let vsync = crate::app::vsync();
        // wgpu can panic while it looks for an adapter (Wine 10's D3D12 reports a shader model
        // its DX12 backend doesn't know): that is no GPU renderer either.
        let gpu = || {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                Gpu::new(window.clone(), size, vsync, transparent)
            }))
            .unwrap_or_else(|_| {
                crate::crash::diag!("deltaui: the GPU setup failed; drawing on the CPU");
                None
            })
        };
        if !cpu && let Some(g) = gpu() {
            return Some(Backend::Gpu(g));
        }
        Cpu::new(window).map(Backend::Cpu)
    }

    pub(crate) fn is_gpu(&self) -> bool {
        matches!(self, Backend::Gpu(_))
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
