//! A real window for the slice: winit, wgpu and the Vello Hybrid renderer (or `NEXT_RENDERER=cpu`:
//! Vello CPU and softbuffer). `NEXT_BENCH=<seconds>` scrolls the card list on its own, redraws as
//! fast as it can and prints frame times; `NEXT_NOVSYNC=1` turns vsync off.
use std::sync::Arc;
use std::time::{Duration, Instant};

use deltaui_reactive::Owner;
use imaging_vello_hybrid::VelloHybridRenderer;
use imaging_wgpu::{TextureRenderer as _, TextureViewTarget};
use masonry::imaging::ImageRenderer as _;
use masonry::imaging::record::Scene;
use masonry_winit::winit::application::ApplicationHandler;
use masonry_winit::winit::dpi::PhysicalSize;
use masonry_winit::winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use masonry_winit::winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use masonry_winit::winit::window::{Window, WindowId};
use next_core as nc;
use taffy::prelude::*;

struct Gpu {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: wgpu::Texture,
    target_view: wgpu::TextureView,
    blitter: wgpu::util::TextureBlitter,
    renderer: VelloHybridRenderer,
    adapter_name: String,
}

fn make_target(device: &wgpu::Device, w: u32, h: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: wgpu::TextureFormat::Rgba8Unorm,
        view_formats: &[],
    });
    let v = t.create_view(&wgpu::TextureViewDescriptor::default());
    (t, v)
}

impl Gpu {
    fn new(window: Arc<Window>, size: PhysicalSize<u32>, vsync: bool) -> Self {
        let mut flags = wgpu::InstanceFlags::from_build_config();
        flags.remove(wgpu::InstanceFlags::DEBUG | wgpu::InstanceFlags::VALIDATION);
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::from_env().unwrap_or_default(),
            flags: flags.with_env(),
            ..Default::default()
        });
        let surface = instance.create_surface(window).expect("surface");
        let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(&instance, Some(&surface))).expect("adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features: adapter.features() & wgpu::Features::CLEAR_TEXTURE,
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::default(),
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }))
        .expect("device");
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm))
            .expect("surface format");
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width,
            height: size.height,
            present_mode: if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync },
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        surface.configure(&device, &config);
        let (target, target_view) = make_target(&device, size.width, size.height);
        let blitter = wgpu::util::TextureBlitter::new(&device, format);
        let renderer = VelloHybridRenderer::new(device.clone(), queue.clone());
        Self { surface, config, adapter_name: adapter.get_info().name, device, queue, target, target_view, blitter, renderer }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
        (self.target, self.target_view) = make_target(&self.device, size.width, size.height);
    }

    fn render(&mut self, window: &Window, scene: &mut Scene, w: u32, h: u32) {
        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(_) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
        };
        // The same entry point the Masonry host uses: it keeps the native scene between frames.
        self.renderer.render_source_into_texture(scene, TextureViewTarget::new(&self.target_view, w, h)).expect("render");
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("blit") });
        self.blitter.copy(&self.device, &mut enc, &self.target_view, &frame.texture.create_view(&wgpu::TextureViewDescriptor::default()));
        self.queue.submit([enc.finish()]);
        if std::env::var("NEXT_NOPRE").is_err() { window.pre_present_notify(); }
        frame.present();
        let _ = self.device.poll(wgpu::PollType::Poll);
        let _ = &self.target;
    }
}

struct Cpu {
    ctx: softbuffer::Context<Arc<Window>>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    renderer: imaging_vello_cpu::VelloCpuRenderer,
}

enum Backend {
    Gpu(Gpu),
    Cpu(Cpu),
}

struct App {
    window: Option<Arc<Window>>,
    backend: Option<Backend>,
    cursor: (f64, f64),
    bench_until: Option<Instant>,
    frame_times: Vec<(Duration, Duration)>,
    last_report: Instant,
    dir: f64,
    ticker: Option<deltaui_reactive::Signal<u32>>,
    page: Option<std::rc::Rc<nc::bench::BenchPage>>,
    scroll_auto: bool,
    _owner: Owner,
    started: Instant,
}

impl App {
    fn redraw(&mut self) {
        let trace = std::env::var("NEXT_TRACE").is_ok();
        if trace { eprintln!("redraw"); }
        let (Some(window), Some(backend)) = (self.window.clone(), self.backend.as_mut()) else { return };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let root = nc::with_tree(|t| t.root_id());
        nc::with_tree(|t| t.style_mut(root, |s| s.size = Size { width: length(size.width as f32), height: length(size.height as f32) }));
        nc::sync_virtual();
        if self.scroll_auto {
            // scroll the card list, bounce at the ends; tick the label every frame
            let moved = nc::with_tree(|t| t.wheel(size.width as f64 / 2.0, size.height as f64 - 50.0, self.dir * 9.0));
            if !moved {
                self.dir = -self.dir;
            }
            if let Some(t) = self.ticker {
                t.set(t.get_untracked() + 1);
            }
            nc::sync_virtual();
        }
        if trace { eprintln!("frame {}x{}", size.width, size.height); }
        let t0 = Instant::now();
        let mut scene = nc::with_tree(|t| t.frame(size.width, size.height));
        if trace { eprintln!("scene done"); }
        let scene_time = t0.elapsed();
        let t1 = Instant::now();
        match backend {
            Backend::Gpu(g) => g.render(&window, &mut scene, size.width, size.height),
            Backend::Cpu(c) => {
                use std::num::NonZeroU32;
                let (w, h) = (NonZeroU32::new(size.width).unwrap(), NonZeroU32::new(size.height).unwrap());
                c.surface.resize(w, h).unwrap();
                let img = c.renderer.render_source(&mut scene, size.width, size.height).unwrap();
                let mut buf = c.surface.buffer_mut().unwrap();
                for (dst, px) in buf.iter_mut().zip(img.data.chunks_exact(4)) {
                    *dst = u32::from_be_bytes([0, px[0], px[1], px[2]]);
                }
                if std::env::var("NEXT_NOPRE").is_err() { window.pre_present_notify(); }
                buf.present().unwrap();
                let _ = &c.ctx;
            }
        }
        if trace { eprintln!("presented"); }
        self.frame_times.push((scene_time, t1.elapsed()));
        if self.last_report.elapsed() >= Duration::from_secs(1) && (self.bench_until.is_some() || std::env::var("NEXT_STATS").is_ok()) {
            report(&mut self.frame_times, self.last_report.elapsed());
            self.last_report = Instant::now();
        }
    }
}

fn report(times: &mut Vec<(Duration, Duration)>, span: Duration) {
    if times.is_empty() {
        return;
    }
    let n = times.len();
    let pct = |v: &mut Vec<Duration>, p: f64| { v.sort(); v[((v.len() - 1) as f64 * p) as usize] };
    let mut scene: Vec<_> = times.iter().map(|t| t.0).collect();
    let mut render: Vec<_> = times.iter().map(|t| t.1).collect();
    let mut total: Vec<_> = times.iter().map(|t| t.0 + t.1).collect();
    println!(
        "{:>4} frames in {:.2}s ({:.0} fps) | scene p50 {:>8.1?} p95 {:>8.1?} | encode+render+present p50 {:>8.1?} p95 {:>8.1?} | cpu total p95 {:>8.1?}",
        n, span.as_secs_f64(), n as f64 / span.as_secs_f64(),
        pct(&mut scene, 0.5), pct(&mut scene, 0.95), pct(&mut render, 0.5), pct(&mut render, 0.95), pct(&mut total, 0.95)
    );
    times.clear();
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("next_core slice").with_inner_size(PhysicalSize::new(1000u32, 760u32));
        let window = Arc::new(el.create_window(attrs).expect("window"));
        let size = window.inner_size();
        if window.scale_factor() != 1.0 {
            println!("note: scale factor {} (the slice draws at 1.0)", window.scale_factor());
        }
        let cpu = std::env::var("NEXT_RENDERER").is_ok_and(|v| v == "cpu");
        let vsync = std::env::var("NEXT_NOVSYNC").is_err();
        let backend = if cpu {
            let ctx = softbuffer::Context::new(window.clone()).unwrap();
            let surface = softbuffer::Surface::new(&ctx, window.clone()).unwrap();
            println!("renderer: cpu (vello_cpu + softbuffer)");
            Backend::Cpu(Cpu { ctx, surface, renderer: imaging_vello_cpu::VelloCpuRenderer::new(1, 1) })
        } else {
            let g = Gpu::new(window.clone(), size, vsync);
            println!("renderer: vello hybrid on {} (vsync {vsync})", g.adapter_name);
            Backend::Gpu(g)
        };
        self.backend = Some(backend);
        window.request_redraw();
        self.window = Some(window);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(page) = self.page.clone() else { return };
        let (ran, next) = page.tick(Instant::now());
        if ran {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        el.set_control_flow(match next {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.clone() else { return };
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let Some(Backend::Gpu(g)) = &mut self.backend {
                    if size.width > 0 && size.height > 0 {
                        g.resize(size);
                    }
                }
                window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                nc::with_tree(|t| t.pointer_move(position.x, position.y));
                window.request_redraw();
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let (x, y) = self.cursor;
                match state {
                    ElementState::Pressed => nc::with_tree(|t| t.pointer_down(x, y)),
                    ElementState::Released => {
                        if let Some(f) = nc::with_tree(|t| t.pointer_up(x, y)) {
                            f();
                        }
                    }
                }
                window.request_redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -(y as f64) * 40.0,
                    MouseScrollDelta::PixelDelta(p) => -p.y,
                };
                nc::with_tree(|t| t.wheel(self.cursor.0, self.cursor.1, dy));
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if std::env::var("NEXT_TRACE").is_ok() { eprintln!("RedrawRequested"); }
                self.redraw();
                if let Some(until) = self.bench_until {
                    if Instant::now() > until {
                        el.exit();
                    } else if self.scroll_auto {
                        window.request_redraw();
                    }
                }
            }
            _ => {}
        }
    }
}

fn main() {
    nc::install(nc::Tree::new(Some(masonry::testing::ROBOTO), Some("Roboto")));
    let owner = Owner::new_root();
    let bench = std::env::var("NEXT_BENCH").ok().and_then(|s| s.parse::<f64>().ok()).map(Duration::from_secs_f64);
    let which = std::env::var("NEXT_PAGE").unwrap_or_else(|_| "bench".into());
    let (root, ticker, page) = owner.with(|| {
        if which == "demo" {
            let (root, ticker) = nc::demo::demo(100);
            (root, Some(ticker), None)
        } else {
            let live = std::env::var("NEXT_LIVE").map(|v| v != "0").unwrap_or(bench.is_some());
            let page = std::rc::Rc::new(nc::bench::BenchPage::new(live));
            (page.root, None, Some(page))
        }
    });
    nc::with_tree(|t| t.set_root(root.0));
    println!("{} nodes", nc::with_tree(|t| t.node_count()));
    let mut app = App {
        window: None,
        backend: None,
        cursor: (0.0, 0.0),
        bench_until: bench.map(|d| Instant::now() + d + Duration::from_secs(1)),
        frame_times: Vec::new(),
        last_report: Instant::now(),
        dir: 1.0,
        ticker,
        page,
        scroll_auto: which == "demo" && bench.is_some() || std::env::var("NEXT_SCROLL").is_ok(),
        _owner: owner,
        started: Instant::now(),
    };
    let _ = app.started;
    let el = EventLoop::new().unwrap();
    el.set_control_flow(ControlFlow::Wait);
    el.run_app(&mut app).unwrap();
}
