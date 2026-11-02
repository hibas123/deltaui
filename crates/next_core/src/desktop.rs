//! The desktop host: winit windows, input translation, and drawing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use deltaui_reactive::{run_tasks, set_wake_handler, Owner};
use masonry::imaging::record::Scene;
use masonry::kurbo::Affine;
use ui_events_winit::{WindowEventReducer, WindowEventTranslation};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{CursorIcon, Window, WindowId as WinitId};

use crate::app::{App, Error};
use crate::gpu::Backend;
use crate::input::{self, Mods, PointerEvent};
use crate::tree::*;
use crate::view::View;

/// Marker event used to wake the event loop for async work.
#[derive(Debug)]
struct Wake;

struct HostWindow {
    win: WinId,
    winit_id: Option<WinitId>,
    window: Option<Arc<Window>>,
    backend: Option<Backend>,
    reducer: WindowEventReducer,
    title: String,
    size: (f64, f64),
    transparent: bool,
    cursor: Cursor,
    last_frame: Instant,
}

/// What the frame-stats env vars ask for.
struct Stats {
    on: bool,
    frames: u32,
    scene: Duration,
    render: Duration,
    gap_max: Duration,
    gap_sum: Duration,
    since: Instant,
}

struct Host {
    windows: Vec<HostWindow>,
    owner: Owner,
    stats: Stats,
    bench_until: Option<Instant>,
    mods: Mods,
    wake: Arc<AtomicBool>,
}

pub(crate) fn run<V: View>(app: App, root: impl FnOnce() -> V) -> Result<(), Error> {
    crate::persist::set_app_id(&app.title);
    let event_loop = EventLoop::<Wake>::with_user_event().build().map_err(Error::new)?;
    let wake = Arc::new(AtomicBool::new(false));
    let proxy = Mutex::new(event_loop.create_proxy());
    let pending = wake.clone();
    set_wake_handler(move || {
        if !pending.swap(true, Ordering::AcqRel) {
            let _ = proxy.lock().unwrap().send_event(Wake);
        }
    });

    for font in &app.fonts {
        crate::text::register_font(font);
    }
    let owner = Owner::new_root();
    crate::app::init_theme_sync();
    let size = std::env::var("DELTAUI_WINDOW_SIZE")
        .ok()
        .and_then(|size| {
            let (w, h) = size.split_once('x')?;
            Some((w.trim().parse::<f64>().ok()?, h.trim().parse::<f64>().ok()?))
        })
        .unwrap_or(app.size);
    let element = owner.with(|| root().build());
    let bg = crate::theme::theme_peek(|t| t.background);
    let win = with_tree(|t| t.new_window(element.id(), (size.0 as f32, size.1 as f32), 1.0, bg));

    let main = HostWindow {
        win,
        winit_id: None,
        window: None,
        backend: None,
        reducer: WindowEventReducer::default(),
        title: app.title.clone(),
        size,
        transparent: app.transparent,
        cursor: Cursor::Default,
        last_frame: Instant::now(),
    };
    let mut host = Host {
        windows: vec![main],
        owner,
        stats: Stats {
            on: std::env::var("DELTAUI_FRAME_STATS").is_ok(),
            frames: 0,
            scene: Duration::ZERO,
            render: Duration::ZERO,
            gap_max: Duration::ZERO,
            gap_sum: Duration::ZERO,
            since: Instant::now(),
        },
        bench_until: std::env::var("DELTAUI_BENCH")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .map(|s| Instant::now() + Duration::from_secs_f64(s)),
        mods: Mods::default(),
        wake,
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    event_loop.run_app(&mut host).map_err(Error::new)
}

fn winit_cursor(c: Cursor) -> CursorIcon {
    match c {
        Cursor::Default => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::Pointer,
        Cursor::Text => CursorIcon::Text,
        Cursor::Grab => CursorIcon::Grab,
        Cursor::Grabbing => CursorIcon::Grabbing,
        Cursor::ResizeH => CursorIcon::ColResize,
        Cursor::ResizeV => CursorIcon::RowResize,
        Cursor::Move => CursorIcon::Move,
        Cursor::NotAllowed => CursorIcon::NotAllowed,
        Cursor::Crosshair => CursorIcon::Crosshair,
    }
}

fn mods_from(m: &masonry::core::Modifiers) -> Mods {
    Mods { shift: m.shift(), ctrl: m.ctrl(), alt: m.alt(), meta: m.meta() }
}

impl Host {
    fn index_of(&self, id: WinitId) -> Option<usize> {
        self.windows.iter().position(|w| w.winit_id == Some(id))
    }

    /// Runs async tasks, then asks for a redraw if the tree changed.
    fn pump(&mut self) {
        self.wake.store(false, Ordering::Release);
        run_tasks();
        let dirty = with_tree(|t| t.take_dirty()) || crate::frames::take_requested();
        if dirty {
            for w in &self.windows {
                if let Some(win) = &w.window {
                    win.request_redraw();
                }
            }
            with_tree(|t| t.dirty = false);
        }
        for w in &mut self.windows {
            let c = with_tree(|t| if t.window_alive(w.win) { t.cursor(w.win) } else { Cursor::Default });
            if c != w.cursor {
                w.cursor = c;
                if let Some(win) = &w.window {
                    win.set_cursor(winit_cursor(c));
                }
            }
        }
    }

    fn redraw(&mut self, index: usize) {
        let Some(window) = self.windows[index].window.clone() else { return };
        let phys = window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return;
        }
        let win = self.windows[index].win;
        let scale = window.scale_factor();
        let t0 = Instant::now();
        let mut scene = with_tree(|t| {
            t.resize(win, ((phys.width as f64 / scale) as f32, (phys.height as f64 / scale) as f32), scale);
            let logical = t.frame(win);
            t.dirty = false;
            if scale == 1.0 {
                logical
            } else {
                let mut s = Scene::new();
                s.append_transformed(&logical, Affine::scale(scale));
                s
            }
        });
        let scene_time = t0.elapsed();
        let t1 = Instant::now();
        if let Some(backend) = self.windows[index].backend.as_mut() {
            if let Err(e) = backend.render(&window, &mut scene, phys.width, phys.height) {
                eprintln!("deltaui: render failed: {e}");
            }
        }
        let render_time = t1.elapsed();
        let gap = self.windows[index].last_frame.elapsed();
        self.windows[index].last_frame = Instant::now();
        if self.stats.on {
            let s = &mut self.stats;
            s.frames += 1;
            s.scene += scene_time;
            s.render += render_time;
            s.gap_sum += gap;
            s.gap_max = s.gap_max.max(gap);
            if s.since.elapsed() >= Duration::from_secs(1) {
                let n = s.frames.max(1) as f64;
                let ms = |d: Duration| d.as_secs_f64() * 1000.0 / n;
                eprintln!(
                    "deltaui gpu: {} frames/s | per frame: scene {:.2} ms, acquire 0.00, encode {:.2}, present 0.00, gpu wait 0.00 | frame gap avg {:.1} max {:.1}",
                    s.frames,
                    ms(s.scene),
                    ms(s.render),
                    ms(s.gap_sum),
                    s.gap_max.as_secs_f64() * 1000.0
                );
                *s = Stats { on: true, frames: 0, scene: Duration::ZERO, render: Duration::ZERO, gap_max: Duration::ZERO, gap_sum: Duration::ZERO, since: Instant::now() };
            }
        }
        if crate::frames::take_requested() {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler<Wake> for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        for w in &mut self.windows {
            if w.window.is_some() {
                continue;
            }
            let attrs = Window::default_attributes()
                .with_title(w.title.clone())
                .with_inner_size(LogicalSize::new(w.size.0, w.size.1))
                .with_transparent(w.transparent);
            let window = Arc::new(event_loop.create_window(attrs).expect("window"));
            let phys: PhysicalSize<u32> = window.inner_size();
            w.backend = Backend::new(window.clone(), (phys.width, phys.height), w.transparent);
            w.winit_id = Some(window.id());
            with_tree(|t| t.resize(w.win, ((phys.width as f64 / window.scale_factor()) as f32, (phys.height as f64 / window.scale_factor()) as f32), window.scale_factor()));
            window.request_redraw();
            w.window = Some(window);
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: Wake) {
        self.pump();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(until) = self.bench_until {
            if Instant::now() >= until {
                event_loop.exit();
                return;
            }
            for w in &self.windows {
                if let Some(win) = &w.window {
                    win.request_redraw();
                }
            }
        }
        self.pump();
        let _ = &self.owner;
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WinitId, event: WindowEvent) {
        let Some(index) = self.index_of(id) else { return };
        let win = self.windows[index].win;
        let scale = self.windows[index].window.as_ref().map(|w| w.scale_factor()).unwrap_or(1.0);
        match &event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
                return;
            }
            WindowEvent::RedrawRequested => {
                self.redraw(index);
                return;
            }
            WindowEvent::Resized(size) => {
                self.windows[index].backend.as_mut().map(|b| b.resize((size.width, size.height)));
                with_tree(|t| t.resize(win, ((size.width as f64 / scale) as f32, (size.height as f64 / scale) as f32), scale));
                if let Some(w) = &self.windows[index].window {
                    w.request_redraw();
                }
                return;
            }
            WindowEvent::ModifiersChanged(m) => {
                let s = m.state();
                self.mods = Mods { shift: s.shift_key(), ctrl: s.control_key(), alt: s.alt_key(), meta: s.super_key() };
            }
            _ => {}
        }
        let translated = self.windows[index].reducer.reduce(scale, &event);
        match translated {
            Some(WindowEventTranslation::Keyboard(k)) => {
                input::key(win, &k);
            }
            Some(WindowEventTranslation::Pointer(p)) => {
                use masonry::core::PointerEvent as P;
                let mods = self.mods;
                let to_ev = |phase: Phase, button: u8, state: &masonry::core::PointerState, info: &masonry::core::PointerInfo| PointerEvent {
                    phase,
                    x: state.position.x / state.scale_factor,
                    y: state.position.y / state.scale_factor,
                    button,
                    touch: matches!(info.pointer_type, masonry::core::PointerType::Touch),
                    id: info.pointer_id.map(|i| i.get_inner().get()).unwrap_or(1),
                    mods,
                };
                let btn = |b: Option<masonry::core::PointerButton>| match b {
                    None | Some(masonry::core::PointerButton::Primary) => 0u8,
                    Some(masonry::core::PointerButton::Auxiliary) => 1,
                    Some(masonry::core::PointerButton::Secondary) => 2,
                    Some(_) => 3,
                };
                match p {
                    P::Down(b) => input::pointer(win, to_ev(Phase::Down, btn(b.button), &b.state, &b.pointer)),
                    P::Up(b) => input::pointer(win, to_ev(Phase::Up, btn(b.button), &b.state, &b.pointer)),
                    P::Move(u) => input::pointer(win, to_ev(Phase::Move, 0, &u.current, &u.pointer)),
                    P::Cancel(info) => {
                        let ev = PointerEvent { phase: Phase::Cancel, x: 0.0, y: 0.0, button: 0, touch: matches!(info.pointer_type, masonry::core::PointerType::Touch), id: info.pointer_id.map(|i| i.get_inner().get()).unwrap_or(1), mods };
                        input::pointer(win, ev)
                    }
                    P::Leave(_) => input::pointer(win, PointerEvent { phase: Phase::Move, x: -1.0, y: -1.0, button: 0, touch: false, id: 1, mods }),
                    P::Scroll(s) => {
                        use masonry::core::ScrollDelta;
                        let (x, y) = (s.state.position.x / s.state.scale_factor, s.state.position.y / s.state.scale_factor);
                        let (dx, dy) = match s.delta {
                            ScrollDelta::LineDelta(x, y) => (-(x as f64) * 48.0, -(y as f64) * 48.0),
                            ScrollDelta::PageDelta(x, y) => (-(x as f64) * 400.0, -(y as f64) * 400.0),
                            ScrollDelta::PixelDelta(p) => (-p.x / s.state.scale_factor, -p.y / s.state.scale_factor),
                        };
                        input::wheel(win, x, y, dx, dy);
                    }
                    _ => {}
                }
            }
            None => {}
        }
        self.pump();
    }
}
