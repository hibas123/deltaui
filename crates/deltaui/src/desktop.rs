//! The desktop host: winit windows, input translation, and drawing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::winit_input::{Input, ScrollDelta, Translator};
use deltaui_reactive::{Owner, run_tasks, set_wake_handler};
use imaging::record::Scene;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{CursorIcon, Fullscreen, Window, WindowId as WinitId};

use crate::Error;
use crate::app::{App, QuitOn};
use crate::gpu::Backend;
use crate::input::{self, Mods, PointerEvent};
use crate::tree::*;
use crate::view::View;
use crate::window::{self, WindowHandle, WindowKey, WindowOp};

impl crate::gpu::Target for Window {
    fn request_redraw(&self) {
        Window::request_redraw(self);
    }

    fn pre_present_notify(&self) {
        Window::pre_present_notify(self);
    }
}

/// What wakes the event loop: async work is ready, or a screen reader asks for something.
#[derive(Debug)]
enum Wake {
    Tick,
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
    X11Drag(std::thread::ThreadId, crate::x11_dnd::Feedback),
    Access(winit::window::WindowId, crate::access::Msg),
}

impl From<(winit::window::WindowId, crate::access::Msg)> for Wake {
    fn from((w, m): (winit::window::WindowId, crate::access::Msg)) -> Self {
        Wake::Access(w, m)
    }
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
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
    attrs: window::Attrs,
    winit_id: Option<WinitId>,
    window: Option<Arc<Window>>,
    backend: Option<Backend>,
    input: Translator,
    /// The screen reader connection (AccessKit).
    access: Option<crate::access::Access>,
    title: String,
    cursor: CursorIcon,
    last_frame: Instant,
    /// Frames in a row the renderer failed to draw.
    failed_frames: u32,
    /// The last frame's scene: refilled every frame, so its buffers are reused.
    scene: Scene,
    perf: Option<Box<crate::perf_overlay::Overlay>>,
}

/// Failed frames in a row after which the GPU renderer is replaced by the CPU one.
const FAILED_FRAMES_FOR_CPU: u32 = 3;

struct Host {
    windows: Vec<HostWindow>,
    /// Why the app stopped (the main window could not be opened).
    failed: Option<Error>,
    owner: Owner,
    stats: crate::frame_stats::Stats,
    bench_until: Option<Instant>,
    mods: Mods,
    wake: Arc<AtomicBool>,
    proxy: EventLoopProxy<Wake>,
    /// Files dragged in and out on Wayland, which winit doesn't do.
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
    wayland: Option<crate::wayland_dnd::WaylandDnd>,
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
    x11_drags: Vec<crate::x11_dnd::Drag>,
    /// Files dropped by the system (not Wayland), delivered once the event is over.
    dropped: Vec<(WindowKey, std::path::PathBuf)>,
    quit_on: QuitOn,
    /// [`App::app_id`], for every window.
    app_id: Option<String>,
}

pub(crate) fn run<V: View>(app: App, root: impl FnOnce() -> V) -> Result<(), Error> {
    crate::persist::set_app_id(&app.title);
    let event_loop = EventLoop::<Wake>::with_user_event()
        .build()
        .map_err(Error::new)?;
    let wake = Arc::new(AtomicBool::new(false));
    let host_proxy = event_loop.create_proxy();
    let proxy = Mutex::new(event_loop.create_proxy());
    let pending = wake.clone();
    set_wake_handler(move || {
        if !pending.swap(true, Ordering::AcqRel) {
            let _ = proxy
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .send_event(Wake::Tick);
        }
    });

    for font in &app.fonts {
        crate::text::register_font(font.clone());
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
    let custom = app.custom_decorations && window::CUSTOM_DECORATIONS;
    let frame = custom.then(|| {
        let title = app.title.clone();
        crate::decorations::Frame {
            title: std::rc::Rc::new(move || title.clone()),
            icon: app.icon.clone(),
            resizable: true,
        }
    });
    let (element, handle) =
        owner.with(|| window::build_root(window::MAIN_WINDOW, size, false, frame, root));
    let bg = crate::theme::theme_peek(|t| t.background);
    let win = with_tree(|t| t.new_window(element.id(), (size.0 as f32, size.1 as f32), 1.0, bg));
    window::register(window::MAIN_WINDOW, win);

    let main = HostWindow {
        win,
        key: window::MAIN_WINDOW,
        handle: Some(handle),
        attrs: window::Attrs {
            transparent: app.transparent,
            blur: app.blur,
            decorations: app.decorations && !custom,
            custom_decorations: custom,
            fullscreen: app.fullscreen,
            icon: app.icon.clone(),
            ..window::Attrs::new(size)
        },
        winit_id: None,
        window: None,
        backend: None,
        input: Translator::default(),
        access: None,
        title: app.title.clone(),
        cursor: CursorIcon::Default,
        last_frame: Instant::now(),
        failed_frames: 0,
        scene: Scene::new(),
        perf: crate::perf_overlay::Overlay::from_env(),
    };
    let mut host = Host {
        windows: vec![main],
        failed: None,
        owner,
        stats: crate::frame_stats::Stats::from_env(),
        bench_until: std::env::var("DELTAUI_BENCH")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .and_then(|s| Duration::try_from_secs_f64(s).ok())
            .and_then(|duration| Instant::now().checked_add(duration)),
        mods: Mods::default(),
        wake,
        proxy: host_proxy,
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        wayland: None,
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        x11_drags: Vec::new(),
        dropped: Vec::new(),
        quit_on: app.quit_on,
        app_id: app.app_id.clone(),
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
        Cursor::ResizeNwse => CursorIcon::NwseResize,
        Cursor::ResizeNesw => CursorIcon::NeswResize,
        Cursor::Move => CursorIcon::Move,
        Cursor::NotAllowed => CursorIcon::NotAllowed,
        Cursor::Crosshair => CursorIcon::Crosshair,
    }
}

impl Host {
    fn close_window(&mut self, index: usize) {
        let w = self.windows.remove(index);
        #[cfg(windows)]
        if let Some(h) = w.handle {
            h.report_hwnd(None);
        }
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        crate::wayland_parent::remove(w.key);
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        if let Some(drag) = self.x11_drags.last_mut()
            && Some(drag.id) == w.winit_id
        {
            drag.input(&WindowEvent::Destroyed);
        }
        window::unregister(w.key);
        with_tree(|t| t.close_window(w.win));
    }

    fn apply_ops(&mut self, event_loop: &ActiveEventLoop) {
        for op in window::take_ops() {
            match op {
                WindowOp::Open {
                    key,
                    title,
                    attrs,
                    root,
                } => {
                    let bg = crate::theme::theme_peek(|t| t.background);
                    let size = (attrs.size.0 as f32, attrs.size.1 as f32);
                    let win = with_tree(|t| t.new_window(root, size, 1.0, bg));
                    window::register(key, win);
                    let parent = attrs.parent.and_then(|p| self.window_of(p));
                    let mut hw = HostWindow {
                        win,
                        key,
                        handle: window::handle_of(key),
                        attrs,
                        winit_id: None,
                        window: None,
                        backend: None,
                        input: Translator::default(),
                        access: None,
                        title,
                        cursor: CursorIcon::Default,
                        last_frame: Instant::now(),
                        failed_frames: 0,
                        scene: Scene::new(),
                        perf: crate::perf_overlay::Overlay::from_env(),
                    };
                    if let Err(e) = hw.create(
                        event_loop,
                        &self.proxy,
                        parent.as_deref(),
                        self.app_id.as_deref(),
                    ) {
                        crate::crash::diag!("deltaui: {e}");
                    }
                    self.windows.push(hw);
                    self.report_monitors();
                    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
                    self.sync_wayland();
                }
                WindowOp::Close(key) => {
                    if let Some(i) = self.windows.iter().position(|w| w.key == key) {
                        self.close_or_quit(i, event_loop);
                    }
                }
                other => {
                    let key = other.key();
                    let Some(w) = self.window_of(key) else {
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
                        WindowOp::Focus(_) => {
                            // Windows doesn't give the focus to a minimized window.
                            #[cfg(windows)]
                            if w.is_minimized() == Some(true) {
                                w.set_minimized(false);
                            }
                            w.focus_window();
                        }
                        WindowOp::SetResizable(_, r) => w.set_resizable(r),
                        WindowOp::SetBlur(_, b) => w.set_blur(b),
                        WindowOp::SetFullscreen(_, f) => {
                            w.set_fullscreen(f.then_some(Fullscreen::Borderless(None)));
                            if let Some(h) = self.handle_of(key) {
                                h.report_fullscreen(w.fullscreen().is_some());
                            }
                        }
                        WindowOp::SetDecorations(_, d) => w.set_decorations(d),
                        WindowOp::SetLevel(_, l) => w.set_window_level(winit_level(l)),
                        WindowOp::SetIcon(_, icon) => w.set_window_icon(icon.and_then(winit_icon)),
                        WindowOp::StartDrag(_) => {
                            let _ = w.drag_window();
                        }
                        WindowOp::StartResize(_, edge) => {
                            let _ = w.drag_resize_window(winit_resize(edge));
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// The OS window of `key`, if it is open.
    fn window_of(&self, key: WindowKey) -> Option<Arc<Window>> {
        self.windows
            .iter()
            .find(|w| w.key == key)
            .and_then(|w| w.window.clone())
    }

    fn handle_of(&self, key: WindowKey) -> Option<WindowHandle> {
        self.windows.iter().find(|w| w.key == key)?.handle
    }

    /// Closes the window at `index`, or ends the app if that is what closing it means.
    fn close_or_quit(&mut self, index: usize, event_loop: &ActiveEventLoop) {
        let main = self.windows[index].key == window::MAIN_WINDOW;
        if main && self.quit_on == QuitOn::MainWindowClosed {
            event_loop.exit();
            return;
        }
        self.close_window(index);
        if self.windows.is_empty() {
            event_loop.exit();
        }
    }

    /// The modal window open over the window at `index`, if any.
    fn modal_over(&self, index: usize) -> Option<Arc<Window>> {
        let key = self.windows[index].key;
        self.windows
            .iter()
            .find(|w| w.attrs.modal && w.attrs.parent == Some(key))
            .and_then(|w| w.window.clone())
    }

    /// Looks at the monitors again and tells each window which one it is on.
    fn report_monitors(&self) {
        let Some(any) = self.windows.iter().find_map(|w| w.window.clone()) else {
            return;
        };
        let primary = any.primary_monitor();
        // Wayland can list an output twice (winit 0.30): one entry per name, place and size.
        let mut handles: Vec<winit::monitor::MonitorHandle> = Vec::new();
        for m in any.available_monitors() {
            let same = |o: &winit::monitor::MonitorHandle| {
                o.name() == m.name() && o.position() == m.position() && o.size() == m.size()
            };
            if !handles.iter().any(same) {
                handles.push(m);
            }
        }
        let monitors = handles
            .iter()
            .map(|m| window::Monitor {
                name: m.name(),
                position: (m.position().x, m.position().y),
                size: (m.size().width, m.size().height),
                scale_factor: m.scale_factor(),
                refresh_rate: m.refresh_rate_millihertz().map(|r| f64::from(r) / 1000.0),
                primary: primary.as_ref() == Some(m),
            })
            .collect();
        window::report_monitors(monitors);
        for w in &self.windows {
            if let (Some(h), Some(win)) = (w.handle, &w.window) {
                let current = win.current_monitor();
                h.report_monitor(current.and_then(|c| {
                    handles
                        .iter()
                        .position(|m| m.name() == c.name() && m.position() == c.position())
                }));
            }
        }
    }

    /// Tells the Wayland helper about the windows (it is created with the first one).
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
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

    /// Starts OS drags requested by `drag_out` views.
    fn start_drags(&mut self) {
        for request in crate::drag_out::take_requests() {
            #[allow(unused_mut)]
            let mut started = false;
            #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
            if let Some(wayland) = &mut self.wayland {
                started = wayland.start_drag(request.window, &request.data);
            } else if !self.x11_drags.iter().any(|d| d.cursor.is_some())
                && let Some(w) = self.windows.iter().find(|w| w.key == request.window)
                && let Some(window) = &w.window
            {
                let proxy = self.proxy.clone();
                if let Some(drag) = crate::x11_dnd::Drag::start(
                    window,
                    request.position,
                    request.data,
                    move |event| {
                        let _ = proxy.send_event(Wake::X11Drag(std::thread::current().id(), event));
                    },
                ) {
                    self.x11_drags.push(drag);
                    started = true;
                }
            }
            #[cfg(not(all(unix, not(any(target_os = "macos", target_os = "ios")))))]
            let _ = request;
            if !started {
                crate::drag_out::finished(false);
            }
        }
    }

    fn index_of(&self, id: WinitId) -> Option<usize> {
        self.windows.iter().position(|w| w.winit_id == Some(id))
    }

    /// Tells each window's input method what the focused field asked for: on only while a text
    /// field has the focus, the candidates under its caret, no composing in a password.
    fn apply_ime(&mut self) {
        let requests = crate::ime::take_requests();
        for (win, req) in requests {
            let Some(w) = self.windows.iter().find(|w| w.win == win) else {
                continue; // closed
            };
            let Some(window) = w.window.as_ref() else {
                crate::ime::put_back(win, req); // not open yet
                continue;
            };
            if let Some(allowed) = req.allowed {
                window.set_ime_allowed(allowed);
            }
            if let Some(password) = req.keyboard.map(|k| k.password) {
                window.set_ime_purpose(if password {
                    winit::window::ImePurpose::Password
                } else {
                    winit::window::ImePurpose::Normal
                });
            }
            if let Some(a) = req.area {
                window.set_ime_cursor_area(
                    winit::dpi::LogicalPosition::new(a.x0, a.y0),
                    winit::dpi::LogicalSize::new(a.width().max(1.0), a.height().max(1.0)),
                );
            }
        }
    }

    fn pump(&mut self, event_loop: &ActiveEventLoop) {
        self.wake.store(false, Ordering::Release);
        run_tasks();
        self.apply_ops(event_loop);
        self.start_drags();
        run_tasks();
        self.apply_ime();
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
            let c = winit_cursor(c);
            #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
            let c = self
                .x11_drags
                .last()
                .filter(|drag| Some(drag.id) == w.winit_id)
                .and_then(|drag| drag.cursor)
                .unwrap_or(c);
            if c != w.cursor {
                w.cursor = c;
                if let Some(win) = &w.window {
                    win.set_cursor(c);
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
        let gliding = crate::tree::prepare_frame(win);
        let mut scene = std::mem::take(&mut self.windows[index].scene);
        let preload = with_tree(|t| {
            t.resize(
                win,
                (
                    (phys.width as f64 / scale) as f32,
                    (phys.height as f64 / scale) as f32,
                ),
                scale,
            );
            t.frame_into(win, scale, &mut scene);
            t.clear_dirty_for(win);
            t.raster_cache.take_upload(win)
        });
        let hw = &mut self.windows[index];
        if let Some(perf) = &mut hw.perf {
            perf.paint(
                &mut scene,
                scale,
                (0.0, 0.0),
                hw.backend.as_ref().is_some_and(Backend::is_gpu),
            );
        }
        let scene_time = t0.elapsed();
        let t1 = Instant::now();
        let mut submitted = false;
        if let Some(backend) = hw.backend.as_mut() {
            if let Some(image) = preload {
                backend.preload_image(&image);
            }
            backend.sync_layers(win);
            let result = backend.render(&*window, &mut scene, phys.width, phys.height);
            submitted = matches!(result, Ok(true));
            if let Err(e) = result {
                hw.failed_frames += 1;
                if hw.failed_frames == 1 {
                    crate::crash::diag!("deltaui: render failed: {e}");
                }
                if backend.is_gpu() && hw.failed_frames >= FAILED_FRAMES_FOR_CPU {
                    crate::crash::diag!(
                        "deltaui: the GPU renderer keeps failing; drawing on the CPU"
                    );
                    if let Some(cpu) = Backend::cpu(window.clone()) {
                        hw.backend = Some(cpu);
                        hw.failed_frames = 0;
                        window.request_redraw();
                    }
                }
            } else {
                hw.failed_frames = 0;
            }
        }
        let render_time = t1.elapsed();
        if submitted && let Some(perf) = &mut hw.perf {
            perf.record(
                scene_time.as_secs_f64() * 1000.0,
                render_time.as_secs_f64() * 1000.0,
            );
        }
        self.windows[index].scene = scene;
        let gap = self.windows[index].last_frame.elapsed();
        self.windows[index].last_frame = Instant::now();
        let backend = &self.windows[index].backend;
        self.stats.record(scene_time, render_time, gap, || {
            backend
                .as_ref()
                .map_or_else(|| "no renderer".to_owned(), |b| b.describe())
        });
        let title = window.title();
        if let Some(a) = &mut self.windows[index].access {
            a.update_if_active(|| with_tree(|t| crate::a11y::tree_update(t, win, &title, false)));
        }
        if crate::frames::take_requested() || gliding {
            window.request_redraw();
        }
    }
}

impl Host {
    /// Runs a callback of the event loop. A panic in it ends the loop without
    /// [`exiting`](ApplicationHandler::exiting), and winit then closes its connection while it
    /// unwinds. What else is on that connection has to leave before: otherwise the process
    /// ends in a segmentation fault that hides the panic. The panic goes on unchanged.
    fn guarded(&mut self, callback: impl FnOnce(&mut Self)) {
        let run = std::panic::AssertUnwindSafe(|| callback(self));
        if let Err(panic) = std::panic::catch_unwind(run) {
            self.leave_connection();
            std::panic::resume_unwind(panic);
        }
    }

    /// Takes the Wayland helper and the clipboard off winit's connection, while it is open.
    fn leave_connection(&mut self) {
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        {
            crate::wayland_parent::shutdown();
            self.wayland = None;
        }
        crate::clipboard::backend::shutdown();
    }

    fn on_resumed(&mut self, event_loop: &ActiveEventLoop) {
        for (i, w) in self.windows.iter_mut().enumerate() {
            if let Err(e) = w.create(event_loop, &self.proxy, None, self.app_id.as_deref()) {
                if i == 0 {
                    // Without its main window the app can't run: `App::run` returns the error.
                    self.failed = Some(e);
                    event_loop.exit();
                    return;
                }
                crate::crash::diag!("deltaui: {e}");
            }
        }
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        {
            self.sync_wayland();
            crate::portal::start();
        }
    }

    fn on_user_event(&mut self, event_loop: &ActiveEventLoop, event: Wake) {
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        if let Wake::X11Drag(worker, feedback) = event {
            // A second drag can start before the first target acknowledges
            // XdndFinished. Only complete the matching callback.
            if let Some(i) = self.x11_drags.iter().position(|d| d.worker == worker) {
                use crate::x11_dnd::Feedback;
                match feedback {
                    Feedback::Accept(accepted) => self.x11_drags[i].set_accepted(accepted),
                    Feedback::Finished(success) => self.x11_drags.remove(i).finish(success),
                }
            }
            self.pump(event_loop);
            return;
        }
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
                            with_tree(|t| crate::a11y::tree_update(t, win, &title, true))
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

    fn on_about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        crate::wayland_parent::poll();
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
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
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
        let _ = &self.owner;
    }

    fn on_window_event(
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
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        if let Some(drag) = self.x11_drags.last_mut()
            && drag.id == id
            && drag.input(&event)
        {
            self.pump(event_loop);
            return;
        }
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
        // A modal window is open over this one: input goes to it instead.
        if let Some(modal) = self.modal_over(index) {
            match &event {
                WindowEvent::MouseInput {
                    state: winit::event::ElementState::Pressed,
                    ..
                }
                | WindowEvent::KeyboardInput { .. }
                | WindowEvent::Touch(_)
                | WindowEvent::CloseRequested => {
                    modal.focus_window();
                    return;
                }
                WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::Ime(_)
                | WindowEvent::DroppedFile(_) => return,
                _ => {}
            }
        }
        match &event {
            #[cfg(windows)]
            WindowEvent::Destroyed => {
                if let Some(h) = self.windows[index].handle {
                    h.report_hwnd(None);
                }
            }
            WindowEvent::CloseRequested => {
                let key = self.windows[index].key;
                if window::request_close(key) {
                    self.pump(event_loop);
                } else {
                    self.close_or_quit(index, event_loop);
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
                self.report_monitors();
            }
            WindowEvent::RedrawRequested => {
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
                    deltaui_reactive::batch(|| {
                        h.report_resized(kurbo::Size::new(logical.0, logical.1), scale);
                        if let Some(w) = &self.windows[index].window {
                            h.report_maximized(w.is_maximized());
                            h.report_fullscreen(w.fullscreen().is_some());
                        }
                    });
                }
                // A new scale or fullscreen: the window may be on another monitor.
                self.report_monitors();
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
        let mods = self.mods;
        match self.windows[index].input.translate(scale, &event) {
            Some(Input::Key(k)) => {
                input::key(win, &k);
            }
            Some(Input::Pointer {
                phase,
                x,
                y,
                button,
                touch,
                id,
            }) => {
                let (x, y) = if phase == Phase::Cancel {
                    (0.0, 0.0)
                } else {
                    (x, y)
                };
                let time_ns = 0;
                input::pointer(
                    win,
                    PointerEvent {
                        phase,
                        x,
                        y,
                        button,
                        touch,
                        id,
                        mods,
                        time_ns,
                    },
                );
            }
            Some(Input::Leave) => input::pointer(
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
            // A touchpad pinch zooms what is under the pointer.
            Some(Input::Pinch { x, y, delta }) => {
                input::pinch(win, x, y, 1.0 + delta);
            }
            Some(Input::Scroll { x, y, delta }) => {
                let (line, _) = crate::theme::theme_peek(|t| t.wheel_steps());
                // A mouse wheel moves in notches and glides; a touchpad sends small steps.
                match delta {
                    ScrollDelta::Lines(dx, dy) => {
                        input::wheel_notched(win, x, y, -dx * line, -dy * line)
                    }
                    ScrollDelta::Pixels(dx, dy) => input::wheel(win, x, y, -dx, -dy),
                };
            }
            None => {}
        }
        self.pump(event_loop);
    }
}

impl ApplicationHandler<Wake> for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.guarded(|host| host.on_resumed(event_loop));
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        // Android may kill the process from here on, and takes the surface away.
        crate::persist::flush();
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        #[cfg(windows)]
        for h in self.windows.iter().filter_map(|w| w.handle) {
            h.report_hwnd(None);
        }
        crate::persist::flush();
        // The Wayland helper has proxies on winit's connection: they must go while it is alive.
        self.leave_connection();
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Wake) {
        self.guarded(|host| host.on_user_event(event_loop, event));
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.guarded(|host| host.on_about_to_wait(event_loop));
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WinitId,
        #[allow(unused_mut)] mut event: WindowEvent,
    ) {
        self.guarded(|host| host.on_window_event(event_loop, id, event));
    }
}

impl HostWindow {
    /// Creates the OS window and its drawing backend.
    /// `parent`: the window a modal window belongs to.
    fn create(
        &mut self,
        event_loop: &ActiveEventLoop,
        proxy: &EventLoopProxy<Wake>,
        parent: Option<&Window>,
        app_id: Option<&str>,
    ) -> Result<(), Error> {
        if self.window.is_some() {
            return Ok(());
        }
        let a = &self.attrs;
        let mut attrs = Window::default_attributes()
            .with_title(self.title.clone())
            .with_inner_size(LogicalSize::new(a.size.0, a.size.1))
            .with_transparent(a.transparent)
            .with_resizable(a.resizable)
            .with_maximized(a.maximized)
            .with_blur(a.blur)
            .with_decorations(a.decorations)
            .with_window_level(winit_level(a.level))
            .with_window_icon(a.icon.clone().and_then(winit_icon))
            .with_fullscreen(a.fullscreen.then_some(Fullscreen::Borderless(None)))
            // Shown once the screen reader adapter is attached.
            .with_visible(false);
        if let Some((w, h)) = a.min_size {
            attrs = attrs.with_min_inner_size(LogicalSize::new(w, h));
        }
        if let Some((w, h)) = a.max_size {
            attrs = attrs.with_max_inner_size(LogicalSize::new(w, h));
        }
        if let Some((x, y)) = a.position {
            attrs = attrs.with_position(winit::dpi::LogicalPosition::new(x, y));
        }
        // Windows draws a shadow around a window without a title bar only when asked, which our
        // own title bar and borders need to look like a window.
        #[cfg(windows)]
        if a.custom_decorations {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs = attrs.with_undecorated_shadow(true);
        }
        attrs = with_parent(attrs, parent);
        attrs = with_app_id(attrs, app_id);
        let window =
            Arc::new(event_loop.create_window(attrs).map_err(|e| {
                Error::new(format!("can't open the window \"{}\": {e}", self.title))
            })?);
        // The old adapter (from before a suspend on Android) has to go first: two of them on one
        // view panic with "host already has an accessibility delegate".
        self.access = None;
        self.access = Some(crate::access::Access::new(
            event_loop,
            &window,
            proxy.clone(),
        ));
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        crate::wayland_parent::register(self.key, &window, event_loop);
        window.set_visible(true);
        crate::clipboard::backend::init(&window);
        // The input method is on while a text field has the focus (`apply_ime`).
        window.set_ime_allowed(false);
        let phys: PhysicalSize<u32> = window.inner_size();
        let scale = window.scale_factor();
        self.backend = Backend::new(
            window.clone(),
            (phys.width, phys.height),
            self.attrs.transparent,
        );
        self.winit_id = Some(window.id());
        let logical = (phys.width as f64 / scale, phys.height as f64 / scale);
        with_tree(|t| t.resize(self.win, (logical.0 as f32, logical.1 as f32), scale));
        if let Some(h) = self.handle {
            #[cfg(windows)]
            h.report_hwnd(hwnd(&window));
            h.report_resized(kurbo::Size::new(logical.0, logical.1), scale);
            h.report_fullscreen(window.fullscreen().is_some());
        }
        if self.backend.is_none() {
            crate::crash::diag!(
                "deltaui: no renderer can draw to the window \"{}\"",
                self.title
            );
        }
        window.request_redraw();
        self.window = Some(window);
        Ok(())
    }
}

#[cfg(windows)]
fn hwnd(window: &Window) -> Option<std::num::NonZeroIsize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd),
        _ => None,
    }
}

/// Names a window for the desktop ([`App::app_id`]).
#[allow(unused_variables, unused_mut)]
fn with_app_id(
    mut attrs: winit::window::WindowAttributes,
    app_id: Option<&str>,
) -> winit::window::WindowAttributes {
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
    if let Some(id) = app_id {
        // winit keeps one name for both: this is the X11 window class too.
        use winit::platform::wayland::WindowAttributesExtWayland;
        attrs = attrs.with_name(id, id);
    }
    attrs
}

fn winit_level(level: window::WindowLevel) -> winit::window::WindowLevel {
    use winit::window::WindowLevel as W;
    match level {
        window::WindowLevel::Normal => W::Normal,
        window::WindowLevel::AlwaysOnTop => W::AlwaysOnTop,
        window::WindowLevel::AlwaysOnBottom => W::AlwaysOnBottom,
    }
}

fn winit_icon(icon: window::WindowIcon) -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(icon.rgba.to_vec(), icon.width, icon.height).ok()
}

fn winit_resize(edge: window::ResizeEdge) -> winit::window::ResizeDirection {
    use window::ResizeEdge as E;
    use winit::window::ResizeDirection as D;
    match edge {
        E::Top => D::North,
        E::Bottom => D::South,
        E::Left => D::West,
        E::Right => D::East,
        E::TopLeft => D::NorthWest,
        E::TopRight => D::NorthEast,
        E::BottomLeft => D::SouthWest,
        E::BottomRight => D::SouthEast,
    }
}

/// Keeps a modal window with the window it belongs to: Windows makes it an owned window (above
/// its owner, minimized with it), macOS a child window; X11 gets a dialog. Wayland has nothing in
/// winit 0.30 (the input of the parent is blocked either way, see `modal_over`).
#[allow(unused_variables, unused_mut)]
fn with_parent(
    mut attrs: winit::window::WindowAttributes,
    parent: Option<&Window>,
) -> winit::window::WindowAttributes {
    let Some(parent) = parent else {
        return attrs;
    };
    #[cfg(target_os = "windows")]
    {
        use winit::platform::windows::WindowAttributesExtWindows;
        if let Some(h) = hwnd(parent) {
            attrs = attrs.with_owner_window(h.get());
        }
    }
    #[cfg(target_os = "macos")]
    {
        use winit::raw_window_handle::HasWindowHandle;
        if let Ok(h) = parent.window_handle() {
            // SAFETY: the parent window outlives the modal one: closing it closes the app or
            // its component, and with it this window.
            attrs = unsafe { attrs.with_parent_window(Some(h.as_raw())) };
        }
    }
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
    {
        use winit::platform::x11::{WindowAttributesExtX11, WindowType};
        attrs = attrs.with_x11_window_type(vec![WindowType::Dialog]);
    }
    attrs
}
