//! The desktop host: winit windows, input translation, and drawing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use deltaui_reactive::{Owner, run_tasks, set_wake_handler};
use imaging::record::Scene;
use kurbo::Affine;
use ui_events_winit::{WindowEventReducer, WindowEventTranslation};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{CursorIcon, Window, WindowId as WinitId};

use crate::app::{App, Error};
use crate::gpu::Backend;
use crate::input::{self, Mods, PointerEvent};
use crate::tree::*;
use crate::view::View;
use crate::window::{self, WindowHandle, WindowKey, WindowOp};

/// What wakes the event loop: async work is ready, or a screen reader asks for something.
#[derive(Debug)]
enum Wake {
    Tick,
    Access(winit::window::WindowId, crate::access::Msg),
}

impl From<(winit::window::WindowId, crate::access::Msg)> for Wake {
    fn from((w, m): (winit::window::WindowId, crate::access::Msg)) -> Self {
        Wake::Access(w, m)
    }
}

#[cfg(not(all(unix, not(any(target_os = "macos", target_os = "android")))))]
impl From<accesskit_winit::Event> for Wake {
    fn from(e: accesskit_winit::Event) -> Self {
        let (w, m) = crate::access::msg_of(e);
        Wake::Access(w, m)
    }
}

struct HostWindow {
    win: WinId,
    key: WindowKey,
    handle: Option<WindowHandle>,
    options: Option<WindowOptionsLite>,
    winit_id: Option<WinitId>,
    window: Option<Arc<Window>>,
    backend: Option<Backend>,
    reducer: WindowEventReducer,
    /// The screen reader connection (AccessKit).
    access: Option<crate::access::Access>,
    title: String,
    size: (f64, f64),
    transparent: bool,
    cursor: Cursor,
    last_frame: Instant,
    /// Frames in a row the renderer failed to draw.
    failed_frames: u32,
}

/// Failed frames in a row after which the GPU renderer is replaced by the CPU one.
const FAILED_FRAMES_FOR_CPU: u32 = 3;

/// What a window opened by `window()` needs when its OS window is created.
struct WindowOptionsLite {
    min_size: Option<(f64, f64)>,
    max_size: Option<(f64, f64)>,
    position: Option<(f64, f64)>,
    maximized: bool,
    resizable: bool,
    blur: bool,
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
    /// Why the app stopped (the main window could not be opened).
    failed: Option<Error>,
    owner: Owner,
    stats: Stats,
    bench_until: Option<Instant>,
    mods: Mods,
    wake: Arc<AtomicBool>,
    proxy: EventLoopProxy<Wake>,
    /// Files dragged in and out on Wayland, which winit doesn't do.
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    wayland: Option<crate::wayland_dnd::WaylandDnd>,
    /// Files dropped by the system (not Wayland), delivered once the event is over.
    dropped: Vec<(WindowKey, std::path::PathBuf)>,
    /// Android: the high refresh rate only while something moves (see `refresh.rs`).
    #[cfg(target_os = "android")]
    refresh: crate::refresh::RefreshGovernor,
}

pub(crate) fn run<V: View>(app: App, root: impl FnOnce() -> V) -> Result<(), Error> {
    crate::persist::set_app_id(&app.title);
    let mut builder = EventLoop::<Wake>::with_user_event();
    #[cfg(target_os = "android")]
    {
        use winit::platform::android::EventLoopBuilderExtAndroid;
        builder.with_android_app(crate::android::app().ok_or_else(|| {
            Error::new("call deltaui::android::init(app) in android_main before App::run")
        })?);
    }
    let event_loop = builder.build().map_err(Error::new)?;
    let wake = Arc::new(AtomicBool::new(false));
    let host_proxy = event_loop.create_proxy();
    let proxy = Mutex::new(event_loop.create_proxy());
    let pending = wake.clone();
    set_wake_handler(move || {
        if !pending.swap(true, Ordering::AcqRel) {
            let _ = proxy.lock().unwrap().send_event(Wake::Tick);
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
    // The status and navigation bars' icons follow the app's brightness (the app draws behind
    // the bars on Android 15 and later).
    #[cfg(target_os = "android")]
    owner.with(|| {
        deltaui_reactive::Effect::new(|| {
            let theme = crate::theme::theme();
            crate::android::set_system_bars_light(!theme.is_dark);
            // What covers the empty surface of the next cold start (unless the app chose one).
            let [r, g, b, a] = theme.background.to_rgba8().to_u8_array();
            crate::android::set_default_cover_color(u32::from_be_bytes([a, r, g, b]));
        });
    });
    let (element, handle) =
        owner.with(|| window::build_root(window::MAIN_WINDOW, size, false, root));
    let bg = crate::theme::theme_peek(|t| t.background);
    let win = with_tree(|t| t.new_window(element.id(), (size.0 as f32, size.1 as f32), 1.0, bg));
    window::register(window::MAIN_WINDOW, win);

    let main = HostWindow {
        win,
        key: window::MAIN_WINDOW,
        handle: Some(handle),
        options: None,
        winit_id: None,
        window: None,
        backend: None,
        reducer: WindowEventReducer::default(),
        access: None,
        title: app.title.clone(),
        size,
        transparent: app.transparent,
        cursor: Cursor::Default,
        last_frame: Instant::now(),
        failed_frames: 0,
    };
    let mut host = Host {
        windows: vec![main],
        failed: None,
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
        proxy: host_proxy,
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        wayland: None,
        dropped: Vec::new(),
        #[cfg(target_os = "android")]
        refresh: Default::default(),
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    event_loop.run_app(&mut host).map_err(Error::new)?;
    match host.failed.take() {
        Some(e) => Err(e),
        None => Ok(()),
    }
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

/// The platform's time of the touch being handled (Android's `MotionEvent` time), 0 if unknown.
fn touch_time() -> u64 {
    #[cfg(target_os = "android")]
    let time = winit::platform::android::last_touch_time().max(0) as u64;
    #[cfg(not(target_os = "android"))]
    let time = 0;
    time
}

/// Turns the Back key into Escape; whether it was a press of Back.
#[cfg(target_os = "android")]
fn translate_back(event: &mut WindowEvent) -> bool {
    use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
    let WindowEvent::KeyboardInput { event: key, .. } = event else {
        return false;
    };
    if key.logical_key != Key::Named(NamedKey::BrowserBack) {
        return false;
    }
    key.logical_key = Key::Named(NamedKey::Escape);
    key.physical_key = PhysicalKey::Code(KeyCode::Escape);
    key.text = None;
    key.state.is_pressed()
}

/// Tells the main window how much the system's bars cover (read from the activity).
#[cfg(target_os = "android")]
/// Reads the insets when something said they may have changed (PERF-04: reading them costs
/// about ten JNI calls, too much for every loop iteration).
fn report_android_insets(host: &Host) {
    if !crate::android::take_insets_changed() {
        return;
    }
    let Some(app) = crate::android::app() else {
        return;
    };
    let Some((left, top, right, bottom)) = crate::android::system_insets(&app) else {
        // Not attached yet: try again next time.
        crate::android::insets_changed();
        return;
    };
    let Some(w) = host.windows.iter().find(|w| w.key == window::MAIN_WINDOW) else {
        return;
    };
    let scale = w
        .window
        .as_ref()
        .map(|w| w.scale_factor())
        .unwrap_or(1.0)
        .max(0.1);
    let insets = window::Insets {
        top: top as f64 / scale,
        left: left as f64 / scale,
        right: right as f64 / scale,
        bottom: bottom as f64 / scale,
    };
    if let Some(h) = w.handle
        && h.report_safe_area(insets)
    {
        with_tree(|t| t.mark_all_dirty());
    }
}

impl Host {
    fn close_window(&mut self, index: usize) {
        let w = self.windows.remove(index);
        window::unregister(w.key);
        with_tree(|t| t.close_window(w.win));
    }

    fn apply_ops(&mut self, event_loop: &ActiveEventLoop) {
        for op in window::take_ops() {
            match op {
                WindowOp::Open {
                    key,
                    title,
                    size,
                    min_size,
                    max_size,
                    position,
                    maximized,
                    resizable,
                    transparent,
                    blur,
                    root,
                } => {
                    let bg = crate::theme::theme_peek(|t| t.background);
                    let win =
                        with_tree(|t| t.new_window(root, (size.0 as f32, size.1 as f32), 1.0, bg));
                    window::register(key, win);
                    let mut hw = HostWindow {
                        win,
                        key,
                        handle: window::handle_of(key),
                        options: Some(WindowOptionsLite {
                            min_size,
                            max_size,
                            position,
                            maximized,
                            resizable,
                            blur,
                        }),
                        winit_id: None,
                        window: None,
                        backend: None,
                        reducer: WindowEventReducer::default(),
                        access: None,
                        title,
                        size,
                        transparent,
                        cursor: Cursor::Default,
                        last_frame: Instant::now(),
                        failed_frames: 0,
                    };
                    if let Err(e) = hw.create(event_loop, &self.proxy) {
                        eprintln!("deltaui: {e}");
                    }
                    self.windows.push(hw);
                    #[cfg(all(
                        unix,
                        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
                    ))]
                    self.sync_wayland();
                }
                WindowOp::Close(key) => {
                    if let Some(i) = self.windows.iter().position(|w| w.key == key) {
                        if key == window::MAIN_WINDOW {
                            event_loop.exit();
                        } else {
                            self.close_window(i);
                        }
                    }
                }
                other => {
                    let key = match &other {
                        WindowOp::SetTitle(k, _)
                        | WindowOp::SetSize(k, _)
                        | WindowOp::SetMinSize(k, _)
                        | WindowOp::SetMaxSize(k, _)
                        | WindowOp::SetPosition(k, _)
                        | WindowOp::SetMaximized(k, _)
                        | WindowOp::Minimize(k)
                        | WindowOp::Focus(k)
                        | WindowOp::SetResizable(k, _)
                        | WindowOp::SetBlur(k, _) => *k,
                        _ => continue,
                    };
                    let Some(w) = self
                        .windows
                        .iter()
                        .find(|w| w.key == key)
                        .and_then(|w| w.window.clone())
                    else {
                        continue;
                    };
                    let logical = |s: kurbo::Size| LogicalSize::new(s.width, s.height);
                    match other {
                        WindowOp::SetTitle(_, t) => w.set_title(&t),
                        WindowOp::SetSize(_, s) => {
                            let _ = w.request_inner_size(logical(s));
                        }
                        WindowOp::SetMinSize(_, s) => w.set_min_inner_size(s.map(logical)),
                        WindowOp::SetMaxSize(_, s) => w.set_max_inner_size(s.map(logical)),
                        WindowOp::SetPosition(_, p) => {
                            w.set_outer_position(winit::dpi::LogicalPosition::new(p.x, p.y))
                        }
                        WindowOp::SetMaximized(_, m) => w.set_maximized(m),
                        WindowOp::Minimize(_) => w.set_minimized(true),
                        WindowOp::Focus(_) => w.focus_window(),
                        WindowOp::SetResizable(_, r) => w.set_resizable(r),
                        WindowOp::SetBlur(_, b) => w.set_blur(b),
                        _ => {}
                    }
                }
            }
        }
    }

    /// Tells the Wayland helper about the windows (it is created with the first one).
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    fn sync_wayland(&mut self) {
        if self.wayland.is_none()
            && let Some(w) = self.windows.iter().find_map(|w| w.window.clone())
        {
            self.wayland = crate::wayland_dnd::WaylandDnd::new(&w);
        }
        if let Some(wayland) = &mut self.wayland {
            wayland.forget_windows();
            for w in &self.windows {
                if let Some(win) = &w.window {
                    wayland.add_window(win, w.key);
                }
            }
        }
    }

    /// Starts OS drags requested by `drag_out` views (only Wayland is supported so far).
    fn start_drags(&mut self) {
        for request in crate::drag_out::take_requests() {
            #[allow(unused_mut)]
            let mut started = false;
            #[cfg(all(
                unix,
                not(any(target_os = "macos", target_os = "ios", target_os = "android"))
            ))]
            if let Some(wayland) = &mut self.wayland {
                started = wayland.start_drag(request.window, &request.data);
            }
            #[cfg(not(all(
                unix,
                not(any(target_os = "macos", target_os = "ios", target_os = "android"))
            )))]
            let _ = request;
            if !started {
                crate::drag_out::finished(false);
            }
        }
    }

    fn index_of(&self, id: WinitId) -> Option<usize> {
        self.windows.iter().position(|w| w.winit_id == Some(id))
    }

    /// Runs async tasks, then asks for a redraw if the tree changed.
    fn pump(&mut self, event_loop: &ActiveEventLoop) {
        self.wake.store(false, Ordering::Release);
        run_tasks();
        self.apply_ops(event_loop);
        self.start_drags();
        run_tasks();
        // A field committed the word the keyboard was composing: the keyboard starts over (an
        // empty buffer, then the text before the caret), or its next key would compose that
        // word again.
        #[cfg(target_os = "android")]
        if let Some(before) = crate::android::take_ime_restart() {
            for w in &self.windows {
                if let Some(window) = &w.window {
                    window.set_ime_allowed(true);
                }
            }
            crate::android::set_ime_context(&before);
        }
        let changed = with_tree(|t| t.take_dirty_windows());
        let requested = crate::frames::take_requested();
        if changed.is_some() || requested {
            // Only the windows something changed in (a requested frame: all of them).
            let changed = changed.unwrap_or_default();
            for w in &self.windows {
                if let Some(win) = &w.window
                    && (requested || changed.contains(&w.win))
                {
                    win.request_redraw();
                }
            }
        } else {
            // Nothing to draw: the next task that waits for an idle moment may go on.
            crate::frames::wake_idle();
        }
        for w in &mut self.windows {
            let c = with_tree(|t| {
                if t.window_alive(w.win) {
                    t.cursor(w.win)
                } else {
                    Cursor::Default
                }
            });
            if c != w.cursor {
                w.cursor = c;
                if let Some(win) = &w.window {
                    win.set_cursor(winit_cursor(c));
                }
            }
        }
    }

    fn redraw(&mut self, index: usize) {
        let Some(window) = self.windows[index].window.clone() else {
            return;
        };
        let phys = window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return;
        }
        let win = self.windows[index].win;
        let scale = window.scale_factor();
        let t0 = Instant::now();
        with_tree(|t| {
            t.resize(
                win,
                (
                    (phys.width as f64 / scale) as f32,
                    (phys.height as f64 / scale) as f32,
                ),
                scale,
            )
        });
        crate::tree::settle(win);
        let mut scene = with_tree(|t| {
            t.resize(
                win,
                (
                    (phys.width as f64 / scale) as f32,
                    (phys.height as f64 / scale) as f32,
                ),
                scale,
            );
            let logical = t.frame(win);
            t.clear_dirty_for(win);
            if scale == 1.0 {
                logical
            } else {
                let mut s = Scene::new();
                s.append_transformed(&logical, Affine::scale(scale));
                s
            }
        });
        let scene_time = t0.elapsed();
        #[cfg(target_os = "android")]
        if crate::android::cover_pending() {
            crate::android::mark("frame: scene built");
        }
        let t1 = Instant::now();
        let hw = &mut self.windows[index];
        if let Some(backend) = hw.backend.as_mut() {
            if let Err(e) = backend.render(&window, &mut scene, phys.width, phys.height) {
                hw.failed_frames += 1;
                if hw.failed_frames == 1 {
                    eprintln!("deltaui: render failed: {e}");
                }
                if backend.is_gpu() && hw.failed_frames >= FAILED_FRAMES_FOR_CPU {
                    eprintln!("deltaui: the GPU renderer keeps failing; drawing on the CPU");
                    if let Some(cpu) = Backend::cpu(window.clone()) {
                        hw.backend = Some(cpu);
                        hw.failed_frames = 0;
                        window.request_redraw();
                    }
                }
            } else {
                hw.failed_frames = 0;
                #[cfg(target_os = "android")]
                crate::android::frame_presented();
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
                let renderer = self.windows[index]
                    .backend
                    .as_ref()
                    .map_or_else(|| "no renderer".to_owned(), |b| b.describe());
                // `render` is encoding, submitting and presenting together (with the wait for the
                // surface); they aren't timed apart.
                eprintln!(
                    "deltaui {renderer}: {} frames/s | per frame: scene {:.2} ms, render {:.2} ms | frame gap avg {:.1} max {:.1} ms",
                    s.frames,
                    ms(s.scene),
                    ms(s.render),
                    ms(s.gap_sum),
                    s.gap_max.as_secs_f64() * 1000.0
                );
                *s = Stats {
                    on: true,
                    frames: 0,
                    scene: Duration::ZERO,
                    render: Duration::ZERO,
                    gap_max: Duration::ZERO,
                    gap_sum: Duration::ZERO,
                    since: Instant::now(),
                };
            }
        }
        let title = window.title();
        if let Some(a) = &mut self.windows[index].access {
            a.update_if_active(|| with_tree(|t| crate::a11y::tree_update(t, win, &title)));
        }
        if crate::frames::take_requested() {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler<Wake> for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(target_os = "android")]
        crate::android::mark("resumed");
        for (i, w) in self.windows.iter_mut().enumerate() {
            if let Err(e) = w.create(event_loop, &self.proxy) {
                if i == 0 {
                    // Without its main window the app can't run: `App::run` returns the error.
                    self.failed = Some(e);
                    event_loop.exit();
                    return;
                }
                eprintln!("deltaui: {e}");
            }
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        self.sync_wayland();
        #[cfg(target_os = "android")]
        {
            crate::system::report_suspended(false);
            crate::android::arm_cover();
            crate::android::restore_system_bars();
            crate::android::refresh_system_settings();
            crate::android::insets_changed();
            crate::android::register_incoming_callback();
            #[cfg(feature = "bridge")]
            crate::bridge::register_native();
            crate::android::deliver_incoming();
            crate::android::mark("resumed done");
        }
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        // Android may kill the process from here on, and takes the surface away.
        crate::persist::flush();
        #[cfg(target_os = "android")]
        crate::system::report_suspended(true);
        #[cfg(target_os = "android")]
        for w in &mut self.windows {
            w.backend = None;
            w.window = None;
            w.winit_id = None;
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        crate::persist::flush();
        // The Wayland helper has proxies on winit's connection: they must go while it is alive.
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        {
            self.wayland = None;
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        crate::clipboard::backend::shutdown();
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Wake) {
        if let Wake::Access(window_id, msg) = event
            && let Some(i) = self.index_of(window_id)
        {
            let win = self.windows[i].win;
            match msg {
                crate::access::Msg::InitialTree => {
                    settle(win);
                    let title = self.windows[i]
                        .window
                        .as_ref()
                        .map(|w| w.title())
                        .unwrap_or_default();
                    if let Some(a) = &mut self.windows[i].access {
                        a.update_if_active(|| {
                            with_tree(|t| crate::a11y::tree_update(t, win, &title))
                        });
                    }
                }
                crate::access::Msg::Action(req) => {
                    crate::a11y::do_action(win, &req);
                }
                crate::access::Msg::Deactivated => {}
            }
        }
        self.pump(event_loop);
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
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        if let Some(wayland) = &mut self.wayland {
            for event in wayland.poll() {
                match event {
                    crate::wayland_dnd::DndEvent::Hover(key, hovering) => {
                        crate::files::hover(key, hovering)
                    }
                    crate::wayland_dnd::DndEvent::DragOutEnded(dropped) => {
                        crate::drag_out::finished(dropped)
                    }
                }
            }
        }
        if !self.dropped.is_empty() {
            let mut by_window: Vec<(WindowKey, Vec<crate::files::DroppedFile>)> = Vec::new();
            for (key, path) in self.dropped.drain(..) {
                let file = crate::files::DroppedFile::from_path(path);
                match by_window.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, files)) => files.push(file),
                    None => by_window.push((key, vec![file])),
                }
            }
            for (key, files) in by_window {
                crate::files::deliver(key, files);
            }
        }
        self.pump(event_loop);
        #[cfg(target_os = "android")]
        {
            report_android_insets(self);
            // Let go of the high refresh rate when nothing was drawn for a while. The loop
            // sleeps when idle, so it must wake up for that.
            let now = Instant::now();
            if let Some(high) = self.refresh.idle(now) {
                crate::android::set_high_refresh(high);
            }
            // The loop only has to wake up by itself to let go of the high rate. Set the wait
            // from scratch every time: a deadline kept from an earlier iteration lies in the past
            // once the next frame moves the governor's deadline, and winit then polls without
            // sleeping (a 100% CPU spin, INC-01).
            match self.refresh.deadline() {
                Some(deadline) => event_loop.set_control_flow(ControlFlow::WaitUntil(deadline)),
                None => event_loop.set_control_flow(ControlFlow::Wait),
            }
        }
        let _ = &self.owner;
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WinitId,
        #[allow(unused_mut)] mut event: WindowEvent,
    ) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let win = self.windows[index].win;
        let scale = self.windows[index]
            .window
            .as_ref()
            .map(|w| w.scale_factor())
            .unwrap_or(1.0);
        {
            let hw = &mut self.windows[index];
            if let (Some(a), Some(w)) = (&mut hw.access, &hw.window) {
                a.process_event(w, &event);
            }
        }
        // Android's Back button acts as Escape (closes the drawer, dialog or popup on top);
        // if the app doesn't use it, the app goes to the background.
        #[cfg(target_os = "android")]
        let back_pressed = translate_back(&mut event);
        // A swipe from the screen's edge (a drawer opening) takes the touch from the app.
        if let WindowEvent::Touch(touch) = &event {
            use crate::edge_swipe::{Phase as EdgePhase, Verdict};
            use winit::event::TouchPhase;
            let width = with_tree(|t| t.window_size(win).0 as f64);
            let at = (touch.location.x / scale, touch.location.y / scale);
            let phase = match touch.phase {
                TouchPhase::Started => EdgePhase::Start,
                TouchPhase::Moved => EdgePhase::Move,
                TouchPhase::Ended | TouchPhase::Cancelled => EdgePhase::End,
            };
            match crate::edge_swipe::touch(touch.id, phase, at, width) {
                Verdict::Pass => {}
                Verdict::Swallow => {
                    self.pump(event_loop);
                    return;
                }
                Verdict::Fired => {
                    // The widgets under the finger see the touch end.
                    let mut cancelled = *touch;
                    cancelled.phase = TouchPhase::Cancelled;
                    event = WindowEvent::Touch(cancelled);
                    self.pump(event_loop);
                }
            }
        }
        match &event {
            WindowEvent::CloseRequested => {
                let key = self.windows[index].key;
                if window::request_close(key) {
                    self.pump(event_loop);
                } else if key == window::MAIN_WINDOW {
                    event_loop.exit();
                } else {
                    self.close_window(index);
                }
                return;
            }
            WindowEvent::Ime(ime) => {
                use winit::event::Ime;
                match ime {
                    Ime::Commit(s) => {
                        // The field ends its own composition when it takes the text. Clearing it
                        // first would hand the keyboard the old text while the new is on its way.
                        input::commit_text(win, s);
                    }
                    Ime::Preedit(s, cursor) => {
                        input::preedit(win, s, *cursor);
                    }
                    _ => {}
                }
                self.pump(event_loop);
                return;
            }
            WindowEvent::Focused(f) => {
                if let Some(h) = self.windows[index].handle {
                    h.report_focus(*f);
                }
                // Something may have been shared to the app while it was in the background.
                #[cfg(target_os = "android")]
                if *f {
                    crate::android::insets_changed();
                    crate::android::restore_system_bars();
                    crate::android::deliver_incoming();
                    self.pump(event_loop);
                }
            }
            // Android reports a changed configuration (dark mode, font size, ...) this way.
            #[cfg(target_os = "android")]
            WindowEvent::ScaleFactorChanged { .. } => {
                crate::android::refresh_system_settings();
                crate::android::insets_changed();
            }
            WindowEvent::ThemeChanged(theme) => {
                crate::system::report_dark(*theme == winit::window::Theme::Dark);
            }
            WindowEvent::Moved(p) => {
                if let Some(h) = self.windows[index].handle {
                    h.report_position(Some(kurbo::Point::new(
                        p.x as f64 / scale,
                        p.y as f64 / scale,
                    )));
                }
            }
            WindowEvent::RedrawRequested => {
                #[cfg(target_os = "android")]
                if let Some(high) = self.refresh.frame(Instant::now()) {
                    crate::android::set_high_refresh(high);
                }
                self.redraw(index);
                crate::frames::painted();
                return;
            }
            WindowEvent::Resized(size) => {
                if let Some(b) = self.windows[index].backend.as_mut() {
                    b.resize((size.width, size.height))
                }
                let logical = (size.width as f64 / scale, size.height as f64 / scale);
                with_tree(|t| t.resize(win, (logical.0 as f32, logical.1 as f32), scale));
                if let Some(h) = self.windows[index].handle {
                    h.report_resized(kurbo::Size::new(logical.0, logical.1), scale);
                    if let Some(w) = &self.windows[index].window {
                        h.report_maximized(w.is_maximized());
                    }
                }
                #[cfg(target_os = "android")]
                crate::android::insets_changed();
                if let Some(w) = &self.windows[index].window {
                    w.request_redraw();
                }
                return;
            }
            WindowEvent::HoveredFile(_) => crate::files::hover(self.windows[index].key, true),
            WindowEvent::HoveredFileCancelled => {
                crate::files::hover(self.windows[index].key, false)
            }
            WindowEvent::DroppedFile(path) => {
                let key = self.windows[index].key;
                self.dropped.push((key, path.clone()));
            }
            WindowEvent::ModifiersChanged(m) => {
                let s = m.state();
                self.mods = Mods {
                    shift: s.shift_key(),
                    ctrl: s.control_key(),
                    alt: s.alt_key(),
                    meta: s.super_key(),
                };
                input::set_mods(self.mods);
            }
            _ => {}
        }
        let translated = self.windows[index].reducer.reduce(scale, &event);
        match translated {
            Some(WindowEventTranslation::Keyboard(k)) => {
                input::key(win, &k);
            }
            Some(WindowEventTranslation::Pointer(p)) => {
                use ui_events::pointer::PointerEvent as P;
                let mods = self.mods;
                let to_ev = |phase: Phase,
                             button: u8,
                             state: &ui_events::pointer::PointerState,
                             info: &ui_events::pointer::PointerInfo| {
                    PointerEvent {
                        phase,
                        x: state.position.x / scale,
                        y: state.position.y / scale,
                        button,
                        touch: matches!(info.pointer_type, ui_events::pointer::PointerType::Touch),
                        id: info.pointer_id.map(|i| i.get_inner().get()).unwrap_or(1),
                        mods,
                        time_ns: touch_time(),
                    }
                };
                let btn = |b: Option<ui_events::pointer::PointerButton>| match b {
                    None | Some(ui_events::pointer::PointerButton::Primary) => 0u8,
                    Some(ui_events::pointer::PointerButton::Auxiliary) => 1,
                    Some(ui_events::pointer::PointerButton::Secondary) => 2,
                    Some(_) => 3,
                };
                match p {
                    P::Down(b) => {
                        input::pointer(win, to_ev(Phase::Down, btn(b.button), &b.state, &b.pointer))
                    }
                    P::Up(b) => {
                        input::pointer(win, to_ev(Phase::Up, btn(b.button), &b.state, &b.pointer))
                    }
                    P::Move(u) => {
                        input::pointer(win, to_ev(Phase::Move, 0, &u.current, &u.pointer))
                    }
                    P::Cancel(info) => {
                        let ev = PointerEvent {
                            phase: Phase::Cancel,
                            x: 0.0,
                            y: 0.0,
                            button: 0,
                            touch: matches!(
                                info.pointer_type,
                                ui_events::pointer::PointerType::Touch
                            ),
                            id: info.pointer_id.map(|i| i.get_inner().get()).unwrap_or(1),
                            mods,
                            time_ns: 0,
                        };
                        input::pointer(win, ev)
                    }
                    P::Leave(_) => input::pointer(
                        win,
                        PointerEvent {
                            phase: Phase::Move,
                            x: -1.0,
                            y: -1.0,
                            button: 0,
                            touch: false,
                            id: 1,
                            mods,
                            time_ns: 0,
                        },
                    ),
                    P::Gesture(g) => {
                        // A touchpad pinch zooms what is under the pointer.
                        if let ui_events::pointer::PointerGesture::Pinch(delta) = g.gesture {
                            let (x, y) = (g.state.position.x / scale, g.state.position.y / scale);
                            input::pinch(win, x, y, 1.0 + f64::from(delta));
                        }
                    }
                    P::Scroll(s) => {
                        use ui_events::ScrollDelta;
                        let (x, y) = (s.state.position.x / scale, s.state.position.y / scale);
                        let (line, page) = crate::theme::theme_peek(|t| t.wheel_steps());
                        let (dx, dy) = match s.delta {
                            ScrollDelta::LineDelta(x, y) => {
                                (-(x as f64) * line, -(y as f64) * line)
                            }
                            ScrollDelta::PageDelta(x, y) => {
                                (-(x as f64) * page, -(y as f64) * page)
                            }
                            ScrollDelta::PixelDelta(p) => (-p.x / scale, -p.y / scale),
                        };
                        input::wheel(win, x, y, dx, dy);
                    }
                    _ => {}
                }
            }
            None => {}
        }
        self.pump(event_loop);
        #[cfg(target_os = "android")]
        if back_pressed
            && crate::shortcuts::take_escape_unhandled()
            && let Some(app) = crate::android::app()
        {
            crate::android::move_to_background(&app);
        }
    }
}

impl HostWindow {
    /// Creates the OS window and its drawing backend.
    fn create(
        &mut self,
        event_loop: &ActiveEventLoop,
        proxy: &EventLoopProxy<Wake>,
    ) -> Result<(), Error> {
        if self.window.is_some() {
            return Ok(());
        }
        let mut attrs = Window::default_attributes()
            .with_title(self.title.clone())
            .with_inner_size(LogicalSize::new(self.size.0, self.size.1))
            .with_transparent(self.transparent)
            // Shown once the screen reader adapter is attached.
            .with_visible(false);
        if let Some(o) = &self.options {
            attrs = attrs
                .with_resizable(o.resizable)
                .with_maximized(o.maximized)
                .with_blur(o.blur);
            if let Some((w, h)) = o.min_size {
                attrs = attrs.with_min_inner_size(LogicalSize::new(w, h));
            }
            if let Some((w, h)) = o.max_size {
                attrs = attrs.with_max_inner_size(LogicalSize::new(w, h));
            }
            if let Some((x, y)) = o.position {
                attrs = attrs.with_position(winit::dpi::LogicalPosition::new(x, y));
            }
        }
        #[cfg(target_os = "android")]
        if self.transparent {
            crate::android::set_window_transparent(true);
        }
        #[cfg(target_os = "android")]
        crate::android::mark("window: create begin");
        let window =
            Arc::new(event_loop.create_window(attrs).map_err(|e| {
                Error::new(format!("can't open the window \"{}\": {e}", self.title))
            })?);
        #[cfg(target_os = "android")]
        crate::android::mark("window: created");
        // The old adapter (from before a suspend on Android) has to go first: two of them on one
        // view panic with "host already has an accessibility delegate".
        self.access = None;
        self.access = Some(crate::access::Access::new(
            event_loop,
            &window,
            proxy.clone(),
        ));
        #[cfg(target_os = "android")]
        crate::android::mark("window: a11y attached");
        window.set_visible(true);
        crate::clipboard::backend::init(&window);
        window.set_ime_allowed(true);
        let phys: PhysicalSize<u32> = window.inner_size();
        let scale = window.scale_factor();
        self.backend = Backend::new(window.clone(), (phys.width, phys.height), self.transparent);
        #[cfg(target_os = "android")]
        crate::android::mark("window: backend ready");
        self.winit_id = Some(window.id());
        let logical = (phys.width as f64 / scale, phys.height as f64 / scale);
        with_tree(|t| t.resize(self.win, (logical.0 as f32, logical.1 as f32), scale));
        if let Some(h) = self.handle {
            h.report_resized(kurbo::Size::new(logical.0, logical.1), scale);
        }
        if self.backend.is_none() {
            eprintln!(
                "deltaui: no renderer can draw to the window \"{}\"",
                self.title
            );
        }
        window.request_redraw();
        self.window = Some(window);
        Ok(())
    }
}
