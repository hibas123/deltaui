//! Desktop backend: masonry_winit (Wayland, Windows, macOS).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use deltaui_reactive::{Owner, run_tasks, set_wake_handler, untrack};
use masonry::app::RenderRoot;
use masonry::core::{ErasedAction, WidgetId};
use masonry::dpi::{LogicalPosition, LogicalSize};
use masonry::peniko::Color;
use masonry_winit::app::{
    AppDriver, DriverCtx, EventLoop, MasonryState, MasonryUserEvent, NewWindow, WindowId,
};
use masonry_winit::winit::application::ApplicationHandler;
use masonry_winit::winit::event::{
    DeviceEvent, DeviceId, StartCause, WindowEvent as WinitWindowEvent,
};
use masonry_winit::winit::event_loop::ActiveEventLoop;
use masonry_winit::winit::window::{Window, WindowId as WinitWindowId};

use crate::app::{App, Error};
use crate::bridge::{self, MultiTree, RootSet};
use crate::files::DroppedFile;
use crate::theme::{self, theme_with};
use crate::view::View;
use crate::window::{self, MAIN_WINDOW, WindowKey, WindowOp};

/// Marker action used to wake the event loop for async work.
#[derive(Debug)]
struct Wake;

pub(crate) fn run<V: View>(app: App, root: impl FnOnce() -> V) -> Result<(), Error> {
    crate::persist::set_app_id(&app.title);
    let mut builder = EventLoop::with_user_event();
    #[cfg(target_os = "android")]
    {
        use masonry_winit::winit::platform::android::EventLoopBuilderExtAndroid;
        builder.with_android_app(crate::android::app().ok_or_else(|| {
            Error::new("call deltaui::android::init(app) in android_main before App::run")
        })?);
    }
    let event_loop = builder.build().map_err(Error::new)?;
    let main_id = WindowId::next();

    // Wake-ups may come from any thread; only one is kept in flight at a time.
    let wake_pending = Arc::new(AtomicBool::new(false));
    let proxy = Mutex::new(event_loop.create_proxy());
    let pending = wake_pending.clone();
    set_wake_handler(move || {
        if !pending.swap(true, Ordering::AcqRel) {
            let _ = proxy
                .lock()
                .unwrap()
                .send_event(MasonryUserEvent::AsyncAction(main_id, Box::new(Wake)));
        }
    });

    let owner = Owner::new_root();
    let root_widget = owner.with(|| window::build_root(MAIN_WINDOW, app.size, false, root));
    let root_id = root_widget.id();
    // The status and navigation bars' icons follow the app's brightness (the app draws behind
    // the bars on Android 15 and later).
    #[cfg(target_os = "android")]
    owner.with(|| {
        deltaui_reactive::Effect::new(|| {
            crate::android::set_system_bars_light(!theme_with(|t| t.is_dark));
        });
    });

    // `DELTAUI_WINDOW_SIZE=1920x1200` overrides the size (for benchmarks and screenshots).
    let size = std::env::var("DELTAUI_WINDOW_SIZE")
        .ok()
        .and_then(|size| {
            let (w, h) = size.split_once('x')?;
            Some((w.trim().parse::<f64>().ok()?, h.trim().parse::<f64>().ok()?))
        })
        .unwrap_or(app.size);
    let attributes = Window::default_attributes()
        .with_title(app.title)
        .with_inner_size(LogicalSize::new(size.0, size.1))
        .with_transparent(app.transparent);
    let main = NewWindow::new_with_id(main_id, attributes, root_widget.erased())
        .with_base_color(theme_with(|t| t.background));

    let driver = Driver {
        windows: HashMap::from([(MAIN_WINDOW, (main_id, root_id))]),
        winit_ids: HashMap::new(),
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        wayland: None,
        fonts: app.fonts,
        owner,
        wake_pending,
        background: theme_with(|t| t.background),
        transparent: if app.transparent {
            HashSet::from([MAIN_WINDOW])
        } else {
            HashSet::new()
        },
        blur: HashMap::from([(MAIN_WINDOW, app.blur && app.transparent)]),
        blur_applied: HashMap::new(),
    };
    // Flush anything queued while building (ops, tasks) once the loop runs.
    deltaui_reactive::UiDispatcher::current().dispatch(|| {});

    let _ = masonry::app::try_init_tracing();
    crate::frame_stats::init();
    let mut host = Host {
        state: MasonryState::new(
            event_loop.create_proxy(),
            vec![main],
            theme::default_properties(),
        ),
        driver,
        modifiers: Default::default(),
        dropped: Vec::new(),
        refresh: Default::default(),
        bench: std::env::var("DELTAUI_BENCH")
            .ok()
            .and_then(|seconds| seconds.parse::<f64>().ok())
            .map(|seconds| Bench {
                until: std::time::Instant::now() + std::time::Duration::from_secs_f64(seconds),
                tick: 0,
            }),
    };
    host.state.set_cpu_rendering(prefer_cpu_rendering());
    event_loop.run_app(&mut host).map_err(Error::new)
}

// --- MARK: Android back button

/// Turns the Back key into Escape; whether it was a press of Back.
#[cfg(target_os = "android")]
fn translate_back(event: &mut WinitWindowEvent) -> bool {
    use masonry_winit::winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
    let WinitWindowEvent::KeyboardInput { event: key, .. } = event else {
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

// --- MARK: Android insets

/// Tells the main window how much the system's bars cover (read from the activity).
#[cfg(target_os = "android")]
fn report_android_insets() {
    let Some(app) = crate::android::app() else {
        return;
    };
    let Some((left, top, right, bottom)) = crate::android::system_insets(&app) else {
        return;
    };
    let Some(handle) = window::handle_of(MAIN_WINDOW) else {
        return;
    };
    let scale = handle.scale_factor().max(0.1);
    let insets = window::Insets {
        top: top as f64 / scale,
        left: left as f64 / scale,
        right: right as f64 / scale,
        bottom: bottom as f64 / scale,
    };
    tracing::trace!(scale, left, top, right, bottom, "android insets");
    // This runs while the loop goes to sleep: the edit the new insets cause (the window's content
    // moves) is only applied when something wakes it again. Without this the app kept the room of
    // the keyboard for a second or two after it was gone.
    if handle.report_safe_area(insets) {
        wake();
    }
}

// --- MARK: Blur

/// Blurs (or stops blurring) what is behind a transparent window.
#[cfg(not(windows))]
fn set_blur(window: &masonry_winit::winit::window::Window, blur: bool) {
    // Wayland (KDE blur protocol), X11 (KDE) and macOS; ignored elsewhere.
    window.set_blur(blur);
}

/// Windows 11: the acrylic backdrop. Older versions ignore it.
#[cfg(windows)]
fn set_blur(window: &masonry_winit::winit::window::Window, blur: bool) {
    use masonry_winit::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;

    /// `DWMWA_SYSTEMBACKDROP_TYPE`.
    const SYSTEM_BACKDROP_TYPE: u32 = 38;
    /// `DWMSBT_NONE` and `DWMSBT_TRANSIENTWINDOW` (acrylic).
    const NONE: i32 = 1;
    const ACRYLIC: i32 = 3;

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let kind = if blur { ACRYLIC } else { NONE };
    // SAFETY: `hwnd` belongs to the live window we got it from, and the attribute is a 4-byte
    // integer as `DWMWA_SYSTEMBACKDROP_TYPE` expects.
    unsafe {
        DwmSetWindowAttribute(
            handle.hwnd.get() as _,
            SYSTEM_BACKDROP_TYPE,
            std::ptr::from_ref(&kind).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

// --- MARK: Event loop

/// Our winit application: forwards everything to Masonry, and additionally handles the
/// window events Masonry ignores (file drops, window moves).
struct Host {
    state: MasonryState,
    driver: Driver,
    /// Keyboard modifiers (winit reports them separately from key presses).
    modifiers: masonry_winit::winit::keyboard::ModifiersState,
    /// Files dropped since the last `about_to_wait` (winit sends one event per file).
    dropped: Vec<(WindowKey, PathBuf)>,
    /// `DELTAUI_BENCH`: scrolls and redraws as fast as it can for a while, then exits.
    bench: Option<Bench>,
    /// Android: the high refresh rate only while something moves (see `refresh.rs`).
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    refresh: crate::refresh::RefreshGovernor,
}

/// A benchmark run (see [`Host::bench_step`]).
struct Bench {
    until: std::time::Instant,
    tick: u32,
}

/// How long one flush keeps going while work keeps arriving, before the event loop gets a turn.
const FLUSH_BUDGET: std::time::Duration = std::time::Duration::from_millis(8);

/// Wakes the event loop so the driver flushes the updates caused by our own events.
fn wake() {
    deltaui_reactive::UiDispatcher::current().dispatch(|| {});
}

/// The navigation keys popups can capture (see `shortcuts::capture_keys`).
fn navigation_key(
    key: &masonry_winit::winit::keyboard::Key,
) -> Option<masonry::core::keyboard::NamedKey> {
    use masonry::core::keyboard::NamedKey as N;
    use masonry_winit::winit::keyboard::{Key, NamedKey as W};
    let Key::Named(named) = key else { return None };
    Some(match named {
        W::ArrowUp => N::ArrowUp,
        W::ArrowDown => N::ArrowDown,
        W::ArrowLeft => N::ArrowLeft,
        W::ArrowRight => N::ArrowRight,
        W::Enter => N::Enter,
        W::Escape => N::Escape,
        W::Tab => N::Tab,
        W::Home => N::Home,
        W::End => N::End,
        W::PageUp => N::PageUp,
        W::PageDown => N::PageDown,
        W::Backspace => N::Backspace,
        _ => return None,
    })
}

impl Host {
    /// One step of the benchmark mode (`DELTAUI_BENCH=<seconds>`, with `DELTAUI_FRAME_STATS=1` to
    /// see the numbers): the pointer rests over the window's middle, a scroll event goes in and a
    /// redraw is forced on every pass of the event loop, which polls instead of sleeping. The
    /// frame rate is then the machine's limit for this content (or the display's vsync); no real
    /// input is involved.
    fn bench_step(&mut self, event_loop: &ActiveEventLoop) {
        use masonry_winit::winit::dpi::PhysicalPosition;
        use masonry_winit::winit::event::{DeviceId, MouseScrollDelta, TouchPhase};
        use masonry_winit::winit::event_loop::ControlFlow;

        let Some(bench) = &mut self.bench else {
            return;
        };
        if std::time::Instant::now() >= bench.until {
            event_loop.exit();
            return;
        }
        let Some((&id, _)) = self
            .driver
            .winit_ids
            .iter()
            .find(|(_, key)| **key == MAIN_WINDOW)
        else {
            return;
        };
        let Some(handle) = window::handle_of(MAIN_WINDOW) else {
            return;
        };
        event_loop.set_control_flow(ControlFlow::Poll);
        let tick = bench.tick;
        bench.tick += 1;
        // Only names "some device" in the events we make up.
        let device_id = DeviceId::dummy();
        let scale = untrack(|| handle.scale_factor());
        let size = untrack(|| handle.size());
        if tick == 0 {
            eprintln!(
                "deltaui bench: window {:.0} x {:.0} logical, scale {scale}",
                size.width, size.height
            );
            self.state.handle_window_event(
                event_loop,
                id,
                WinitWindowEvent::CursorMoved {
                    device_id,
                    position: PhysicalPosition::new(
                        size.width * scale * 0.5,
                        size.height * scale * 0.5,
                    ),
                },
                &mut self.driver,
            );
        }
        // Down for a second, then up again: stays inside long content.
        let line = if (tick / 120) % 2 == 0 { -3.0 } else { 3.0 };
        self.state.handle_window_event(
            event_loop,
            id,
            WinitWindowEvent::MouseWheel {
                device_id,
                delta: MouseScrollDelta::LineDelta(0.0, line),
                phase: TouchPhase::Moved,
            },
            &mut self.driver,
        );
        self.state.handle_window_event(
            event_loop,
            id,
            WinitWindowEvent::RedrawRequested,
            &mut self.driver,
        );
    }

    fn masonry_modifiers(&self) -> masonry::core::Modifiers {
        use masonry::core::Modifiers as M;
        let mut m = M::empty();
        m.set(M::SHIFT, self.modifiers.shift_key());
        m.set(M::CONTROL, self.modifiers.control_key());
        m.set(M::ALT, self.modifiers.alt_key());
        m.set(M::META, self.modifiers.super_key());
        m
    }

    /// Ctrl+C or Ctrl+X (Cmd on macOS) while the Wayland clipboard needs the copy forwarded.
    fn copy_shortcut(&self, event: &masonry_winit::winit::event::KeyEvent) -> bool {
        use masonry_winit::winit::keyboard::Key;
        let action = if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        };
        crate::clipboard::backend::handles_paste()
            && action
            && event.state.is_pressed()
            && matches!(&event.logical_key, Key::Character(c)
                if c.eq_ignore_ascii_case("c") || c.eq_ignore_ascii_case("x"))
    }

    /// Ctrl+V (Cmd+V on macOS) while paste is ours to handle.
    fn paste_shortcut(&self, event: &masonry_winit::winit::event::KeyEvent) -> bool {
        use masonry_winit::winit::keyboard::Key;
        let action = if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        };
        crate::clipboard::backend::handles_paste()
            && action
            && event.state.is_pressed()
            && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("v"))
    }
}

impl ApplicationHandler<MasonryUserEvent> for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.state.handle_resumed(event_loop, &mut self.driver);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        // Android may kill the process from here on.
        crate::persist::flush();
        self.state.handle_suspended(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WinitWindowId,
        mut event: WinitWindowEvent,
    ) {
        // Android's Back button acts as Escape (closes the drawer, dialog or popup on top);
        // if the app doesn't use it, the app goes to the background.
        #[cfg(target_os = "android")]
        let back_pressed = translate_back(&mut event);
        // A swipe from the screen's edge (a drawer opening) takes the touch from the app.
        if let WinitWindowEvent::Touch(touch) = &event
            && let Some(key) = self.driver.winit_ids.get(&id).copied()
            && let Some(handle) = window::handle_of(key)
        {
            use crate::edge_swipe::{Phase, Verdict};
            use masonry_winit::winit::event::TouchPhase;
            let scale = untrack(|| handle.scale_factor()).max(0.1);
            let width = untrack(|| handle.width());
            let at = (touch.location.x / scale, touch.location.y / scale);
            let phase = match touch.phase {
                TouchPhase::Started => Phase::Start,
                TouchPhase::Moved => Phase::Move,
                TouchPhase::Ended | TouchPhase::Cancelled => Phase::End,
            };
            match crate::edge_swipe::touch(touch.id, phase, at, width) {
                Verdict::Pass => {}
                Verdict::Swallow => {
                    wake();
                    return;
                }
                Verdict::Fired => {
                    // The widgets under the finger see the touch end (they may have started to
                    // scroll or select).
                    let mut cancelled = *touch;
                    cancelled.phase = TouchPhase::Cancelled;
                    event = WinitWindowEvent::Touch(cancelled);
                    wake();
                }
            }
        }
        if let Some(key) = self.driver.winit_ids.get(&id).copied() {
            match &event {
                WinitWindowEvent::HoveredFile(_) => {
                    crate::files::hover(key, true);
                    wake();
                }
                WinitWindowEvent::HoveredFileCancelled => {
                    crate::files::hover(key, false);
                    wake();
                }
                WinitWindowEvent::DroppedFile(path) => self.dropped.push((key, path.clone())),
                WinitWindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
                WinitWindowEvent::Focused(true) => {
                    crate::clipboard::backend::forget_forwarded();
                    // Something may have been shared to the app while it was in the background.
                    #[cfg(target_os = "android")]
                    {
                        crate::android::deliver_incoming();
                        wake();
                    }
                }
                WinitWindowEvent::ThemeChanged(theme) => {
                    crate::system::report_dark(*theme == masonry_winit::winit::window::Theme::Dark);
                    wake();
                }
                // Android reports a changed configuration (dark mode, font size, ...) this way.
                #[cfg(target_os = "android")]
                WinitWindowEvent::ScaleFactorChanged { .. } => {
                    crate::android::refresh_system_settings();
                    wake();
                }
                WinitWindowEvent::KeyboardInput {
                    event: key_event, ..
                } if key_event.state.is_pressed()
                    && let Some(key) = navigation_key(&key_event.logical_key)
                    && crate::shortcuts::captured(key, self.masonry_modifiers()) =>
                {
                    // An open popup took the key (e.g. arrows in combobox suggestions).
                    wake();
                    return;
                }
                WinitWindowEvent::KeyboardInput {
                    event: key_event, ..
                } if self.paste_shortcut(key_event) => {
                    // Masonry's own clipboard is X11-only: paste from Wayland ourselves.
                    let mut pasted = false;
                    if let Some(Some(text)) = crate::clipboard::backend::read_now()
                        && let Some((_, root_widget)) = self.driver.windows.get(&key)
                        && let Some(root) = self.state.roots().find(|r| r.has_widget(*root_widget))
                    {
                        root.handle_text_event(masonry::core::TextEvent::ClipboardPaste(text));
                        pasted = true;
                    }
                    if pasted {
                        wake();
                        // Masonry only applies the edit's signals (redraw, text changed)
                        // after an event it handles itself: send it a harmless one.
                        self.state.handle_window_event(
                            event_loop,
                            id,
                            WinitWindowEvent::ModifiersChanged(self.modifiers.into()),
                            &mut self.driver,
                        );
                    }
                    return;
                }
                WinitWindowEvent::Moved(position) => {
                    if let Some(handle) = window::handle_of(key) {
                        let scale = untrack(|| handle.scale_factor());
                        let p = position.to_logical::<f64>(scale);
                        handle.report_position(Some(masonry::kurbo::Point::new(p.x, p.y)));
                        wake();
                    }
                }
                _ => {}
            }
        }
        #[cfg(target_os = "android")]
        if matches!(event, WinitWindowEvent::RedrawRequested)
            && let Some(high) = self.refresh.frame(std::time::Instant::now())
        {
            crate::android::set_high_refresh(high);
        }
        let redraw = matches!(event, WinitWindowEvent::RedrawRequested);
        let copied = matches!(&event, WinitWindowEvent::KeyboardInput { event: e, .. }
            if self.copy_shortcut(e));
        let _timer = crate::frame_stats::time(match &event {
            WinitWindowEvent::RedrawRequested => "redraw",
            WinitWindowEvent::MouseWheel { .. } => "wheel",
            WinitWindowEvent::CursorMoved { .. } => "pointer move",
            _ => "other events",
        });
        // A finger that lifted leaves nothing under it: without this the widget it touched
        // would stay "hovered" (and highlighted) until the next touch.
        let touch_ended = match &event {
            WinitWindowEvent::Touch(touch)
                if matches!(
                    touch.phase,
                    masonry_winit::winit::event::TouchPhase::Ended
                        | masonry_winit::winit::event::TouchPhase::Cancelled
                ) =>
            {
                Some(touch.device_id)
            }
            _ => None,
        };
        self.state
            .handle_window_event(event_loop, id, event, &mut self.driver);
        if let Some(device_id) = touch_ended {
            self.state.handle_window_event(
                event_loop,
                id,
                WinitWindowEvent::CursorLeft { device_id },
                &mut self.driver,
            );
        }
        drop(_timer);
        if redraw {
            crate::frames::painted();
        }
        #[cfg(target_os = "android")]
        if back_pressed
            && crate::shortcuts::take_escape_unhandled()
            && let Some(app) = crate::android::app()
        {
            crate::android::move_to_background(&app);
        }
        if copied {
            crate::clipboard::backend::forward_x11_to_wayland();
        }
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
        self.state
            .handle_device_event(event_loop, id, event, &mut self.driver);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: MasonryUserEvent) {
        self.state
            .handle_user_event(event_loop, event, &mut self.driver);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        if let Some(wayland) = &mut self.driver.wayland {
            let events = wayland.poll();
            if !events.is_empty() {
                for event in events {
                    match event {
                        crate::wayland_dnd::DndEvent::Hover(key, hovering) => {
                            crate::files::hover(key, hovering)
                        }
                        crate::wayland_dnd::DndEvent::DragOutEnded(dropped) => {
                            crate::drag_out::finished(dropped)
                        }
                    }
                }
                wake();
            }
        }
        #[cfg(target_os = "android")]
        report_android_insets();
        if !self.dropped.is_empty() {
            let mut by_window: Vec<(WindowKey, Vec<DroppedFile>)> = Vec::new();
            for (key, path) in self.dropped.drain(..) {
                let file = DroppedFile::from_path(path);
                match by_window.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, files)) => files.push(file),
                    None => by_window.push((key, vec![file])),
                }
            }
            for (key, files) in by_window {
                crate::files::deliver(key, files);
            }
            wake();
        }
        self.bench_step(event_loop);
        self.state.handle_about_to_wait(event_loop);
        // Android: let go of the high refresh rate when nothing was drawn for a while. The loop
        // sleeps when idle, so it must wake up for that.
        #[cfg(target_os = "android")]
        {
            use masonry_winit::winit::event_loop::ControlFlow;
            let now = std::time::Instant::now();
            if let Some(high) = self.refresh.idle(now) {
                crate::android::set_high_refresh(high);
            }
            if let Some(deadline) = self.refresh.deadline() {
                match event_loop.control_flow() {
                    ControlFlow::Wait => {
                        event_loop.set_control_flow(ControlFlow::WaitUntil(deadline))
                    }
                    ControlFlow::WaitUntil(until) if until > deadline => {
                        event_loop.set_control_flow(ControlFlow::WaitUntil(deadline))
                    }
                    _ => {}
                }
            } else if let ControlFlow::WaitUntil(until) = event_loop.control_flow()
                && until <= now
            {
                // The governor's deadline has passed and it is done waiting: without resetting,
                // the loop would keep re-polling the expired `WaitUntil` at full speed.
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        self.state.handle_new_events(event_loop, cause);
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        crate::persist::flush();
        // The Wayland drag-and-drop helper has proxies on winit's connection: they must go while
        // that connection is alive (dropped with the host, after the loop, destroying them
        // crashed every exit on Wayland).
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        {
            self.driver.wayland = None;
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        crate::clipboard::backend::shutdown();
        self.state.handle_exiting(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        self.state.handle_memory_warning(event_loop);
    }
}

struct Driver {
    /// Open windows: our key → (masonry window id, root widget id).
    windows: HashMap<WindowKey, (WindowId, WidgetId)>,
    /// winit's window ids, to route the raw window events Masonry doesn't handle.
    winit_ids: HashMap<WinitWindowId, WindowKey>,
    /// File drops on Wayland (winit doesn't support them there).
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    wayland: Option<crate::wayland_dnd::WaylandDnd>,
    fonts: Vec<&'static [u8]>,
    owner: Owner,
    wake_pending: Arc<AtomicBool>,
    background: Color,
    /// Windows created transparent (winit can't tell us).
    transparent: HashSet<WindowKey>,
    /// Whether each window should blur what is behind it, and what was applied so far
    /// (applied when the window exists, see `poll_window_state`).
    blur: HashMap<WindowKey, bool>,
    blur_applied: HashMap<WindowKey, bool>,
}

/// All windows' render roots, borrowed one at a time through the driver context.
struct Roots<'a, 'b> {
    ctx: &'a mut DriverCtx<'b>,
    ids: Vec<WindowId>,
}

impl RootSet for Roots<'_, '_> {
    fn len(&self) -> usize {
        self.ids.len()
    }

    fn root(&mut self, index: usize) -> &mut RenderRoot {
        self.ctx.render_root(self.ids[index])
    }
}

impl Driver {
    fn window_ids(&self) -> Vec<WindowId> {
        // The main window first: overlays without a known window go there.
        let mut ids: Vec<_> = self
            .windows
            .iter()
            .map(|(key, (id, _))| (*key, *id))
            .collect();
        ids.sort_by_key(|(key, _)| key.0);
        ids.into_iter().map(|(_, id)| id).collect()
    }

    fn key_of(&self, window_id: WindowId) -> Option<WindowKey> {
        self.windows
            .iter()
            .find(|(_, (id, _))| *id == window_id)
            .map(|(key, _)| *key)
    }

    /// Prepares a freshly created render root like the main one.
    fn setup_root(&self, root: &mut RenderRoot, root_id: WidgetId) {
        root.set_default_properties(Arc::new(theme::default_properties()));
        for font in &self.fonts {
            crate::fonts::register_font(root, font);
        }
        // Keys pressed while nothing is focused reach the shortcut handlers.
        root.set_focus_fallback(Some(root_id));
    }

    fn apply_window_ops(&mut self, ctx: &mut DriverCtx<'_>) {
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
                    let id = WindowId::next();
                    let root_id = root.id();
                    let mut attributes = Window::default_attributes()
                        .with_title(title)
                        .with_inner_size(LogicalSize::new(size.0, size.1))
                        .with_resizable(resizable)
                        .with_maximized(maximized)
                        .with_transparent(transparent);
                    if let Some((w, h)) = min_size {
                        attributes = attributes.with_min_inner_size(LogicalSize::new(w, h));
                    }
                    if let Some((w, h)) = max_size {
                        attributes = attributes.with_max_inner_size(LogicalSize::new(w, h));
                    }
                    if let Some((x, y)) = position {
                        attributes = attributes.with_position(LogicalPosition::new(x, y));
                    }
                    let background = theme_with(|t| t.background);
                    ctx.create_window(
                        NewWindow::new_with_id(id, attributes, (*root).erased())
                            .with_base_color(background),
                    );
                    self.setup_root(ctx.render_root(id), root_id);
                    self.windows.insert(key, (id, root_id));
                    if transparent {
                        self.transparent.insert(key);
                    }
                    self.blur.insert(key, blur && transparent);
                }
                WindowOp::Close(MAIN_WINDOW) => {
                    self.owner.dispose();
                    ctx.exit();
                }
                WindowOp::Close(key) => {
                    if let Some((id, _)) = self.windows.remove(&key) {
                        ctx.close_window(id);
                    }
                }
                WindowOp::SetTitle(key, title) => {
                    if let Some(w) = self.handle(ctx, key) {
                        w.set_title(&title);
                    }
                }
                WindowOp::SetSize(key, size) => {
                    let Some(&(id, _)) = self.windows.get(&key) else {
                        continue;
                    };
                    let window = ctx.window(id).handle();
                    // Where the app controls the size (e.g. floating windows on Wayland),
                    // winit applies it immediately and sends *no* `Resized` event, so we
                    // must tell Masonry ourselves (otherwise it keeps the old surface size).
                    if let Some(applied) =
                        window.request_inner_size(LogicalSize::new(size.width, size.height))
                    {
                        window.request_redraw();
                        ctx.render_root(id)
                            .handle_window_event(masonry::core::WindowEvent::Resize(applied));
                    }
                }
                WindowOp::SetMinSize(key, size) => {
                    if let Some(w) = self.handle(ctx, key) {
                        w.set_min_inner_size(size.map(|s| LogicalSize::new(s.width, s.height)));
                    }
                }
                WindowOp::SetMaxSize(key, size) => {
                    if let Some(w) = self.handle(ctx, key) {
                        w.set_max_inner_size(size.map(|s| LogicalSize::new(s.width, s.height)));
                    }
                }
                WindowOp::SetPosition(key, pos) => {
                    if let Some(w) = self.handle(ctx, key) {
                        w.set_outer_position(LogicalPosition::new(pos.x, pos.y));
                    }
                }
                WindowOp::SetMaximized(key, maximized) => {
                    if let Some(w) = self.handle(ctx, key) {
                        w.set_maximized(maximized);
                    }
                }
                WindowOp::Minimize(key) => {
                    if let Some(w) = self.handle(ctx, key) {
                        w.set_minimized(true);
                    }
                }
                WindowOp::Focus(key) => {
                    if let Some(w) = self.handle(ctx, key) {
                        w.focus_window();
                    }
                }
                WindowOp::SetBlur(key, blur) => {
                    // Only transparent windows can show it.
                    if self.transparent.contains(&key) {
                        self.blur.insert(key, blur);
                    }
                }
                WindowOp::SetResizable(key, resizable) => {
                    if let Some(w) = self.handle(ctx, key) {
                        w.set_resizable(resizable);
                    }
                }
            }
        }
    }

    /// The winit window for `key`, if it is open.
    fn handle<'c>(
        &self,
        ctx: &'c mut DriverCtx<'_>,
        key: WindowKey,
    ) -> Option<&'c masonry_winit::winit::window::Window> {
        let (id, _) = self.windows.get(&key)?;
        Some(ctx.window(*id).handle())
    }

    /// Reports window state that winit only offers by polling (position, maximized).
    fn poll_window_state(&mut self, ctx: &mut DriverCtx<'_>) {
        if let Some(theme) = self.handle(ctx, MAIN_WINDOW).and_then(|w| w.theme()) {
            crate::system::report_dark(theme == masonry_winit::winit::window::Theme::Dark);
        }
        for (key, blur) in &self.blur {
            if self.blur_applied.get(key) != Some(blur)
                && let Some((id, _)) = self.windows.get(key)
            {
                set_blur(ctx.window(*id).handle(), *blur);
                self.blur_applied.insert(*key, *blur);
            }
        }
        for (key, (id, _)) in &self.windows {
            let Some(handle) = window::handle_of(*key) else {
                continue;
            };
            let w = ctx.window(*id).handle();
            let scale = w.scale_factor();
            // Wayland doesn't expose window positions: reported as `None`.
            let position = w
                .outer_position()
                .ok()
                .map(|p| p.to_logical::<f64>(scale))
                .map(|p| masonry::kurbo::Point::new(p.x, p.y));
            handle.report_position(position);
            handle.report_maximized(w.is_maximized());
        }
    }

    fn sync_winit_ids(&mut self, ctx: &mut DriverCtx<'_>) {
        if self.winit_ids.len() == self.windows.len() {
            return;
        }
        self.winit_ids.clear();
        for (key, (id, _)) in &self.windows {
            self.winit_ids.insert(ctx.window(*id).handle().id(), *key);
        }
        if let Some((id, _)) = self.windows.get(&MAIN_WINDOW) {
            crate::clipboard::backend::init(ctx.window(*id).handle());
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        {
            if self.wayland.is_none()
                && let Some((id, _)) = self.windows.get(&MAIN_WINDOW)
            {
                self.wayland = crate::wayland_dnd::WaylandDnd::new(ctx.window(*id).handle());
            }
            if let Some(wayland) = &mut self.wayland {
                wayland.forget_windows();
                for (key, (id, _)) in &self.windows {
                    wayland.add_window(ctx.window(*id).handle(), *key);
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
            if !started {
                let _ = request;
                crate::drag_out::finished(false);
            }
        }
    }

    fn flush(&mut self, ctx: &mut DriverCtx<'_>) {
        let _timer = crate::frame_stats::time("  of which app flush");
        let started = std::time::Instant::now();
        loop {
            run_tasks();
            self.apply_window_ops(ctx);
            self.sync_winit_ids(ctx);
            self.poll_window_state(ctx);
            self.start_drags();
            let ids = self.window_ids();
            bridge::apply_ops(&mut MultiTree(Roots { ctx, ids }));
            if !window::has_pending_ops()
                && !crate::drag_out::has_requests()
                && !bridge::has_pending_ops()
                && !deltaui_reactive::has_pending_work()
            {
                break;
            }
            // A timer that fires faster than its work takes is due again every time this loop
            // looks, so it would never end and no frame would be drawn (a heavy page with a
            // 16 ms interval). Past the budget the rest waits for the next turn of the event
            // loop, which draws first.
            if started.elapsed() > FLUSH_BUDGET {
                wake();
                break;
            }
        }
        let background = untrack(|| theme_with(|t| t.background));
        if background != self.background {
            self.background = background;
            for id in self.window_ids() {
                *ctx.window(id).base_color() = background;
                ctx.window(id).handle().request_redraw();
            }
        }
    }
}

impl AppDriver for Driver {
    fn on_action(
        &mut self,
        _window_id: WindowId,
        ctx: &mut DriverCtx<'_>,
        widget_id: WidgetId,
        action: ErasedAction,
    ) {
        let ids = self.window_ids();
        bridge::dispatch_action(widget_id, &*action, &mut MultiTree(Roots { ctx, ids }));
        self.flush(ctx);
    }

    fn on_async_action(&mut self, _: WindowId, ctx: &mut DriverCtx<'_>, _: ErasedAction) {
        self.wake_pending.store(false, Ordering::Release);
        self.flush(ctx);
    }

    fn on_start(&mut self, state: &mut MasonryState) {
        // A wake-up sent before the window existed was dropped by Masonry (Android delivers
        // user events before `Resumed`), and nothing else would clear the flag: all later
        // wake-ups would be swallowed and async work would only advance on the next input.
        // Everything queued so far is run right here.
        self.wake_pending.store(false, Ordering::Release);
        crate::haptics::install_hooks();
        #[cfg(target_os = "android")]
        {
            crate::android::refresh_system_settings();
            crate::android::register_incoming_callback();
            crate::android::deliver_incoming();
        }
        // Apply everything queued while building (e.g. property stacks) before the first frame.
        run_tasks();
        let main_root = self.windows[&MAIN_WINDOW].1;
        for root in state.roots() {
            for font in &self.fonts {
                crate::fonts::register_font(root, font);
            }
            bridge::apply_ops(root);
            root.set_focus_fallback(Some(main_root));
        }
    }

    fn on_close_requested(&mut self, window_id: WindowId, ctx: &mut DriverCtx<'_>) {
        match self.key_of(window_id) {
            Some(MAIN_WINDOW) | None => {
                self.owner.dispose();
                ctx.exit();
            }
            Some(key) => {
                // Usually sets the window's `open` signal to false, which closes it.
                if !window::request_close(key) {
                    self.windows.remove(&key);
                    ctx.close_window(window_id);
                }
                self.flush(ctx);
            }
        }
    }
}

// --- MARK: Renderer choice

/// Whether to draw on the CPU: `DELTAUI_RENDERER=cpu` or `gpu` decides; otherwise the CPU is
/// used when the machine has no GPU a driver could use (a VM, remote desktop), where wgpu's
/// DX12 backend can crash inside the software rasterizer.
pub(crate) fn prefer_cpu_rendering() -> bool {
    match std::env::var("DELTAUI_RENDERER").as_deref() {
        Ok(v) if v.eq_ignore_ascii_case("cpu") => return true,
        Ok(v) if v.eq_ignore_ascii_case("gpu") => return false,
        _ => {}
    }
    #[cfg(windows)]
    {
        return !has_hardware_gpu();
    }
    #[allow(unreachable_code)]
    false
}

/// Whether DXGI lists an adapter with video memory that is not a software rasterizer
/// (`Microsoft Basic Render Driver`, WARP) or a display-only virtual adapter.
#[cfg(windows)]
fn has_hardware_gpu() -> bool {
    use std::ffi::c_void;
    use windows_sys::core::GUID;

    /// `DXGI_ADAPTER_DESC1`.
    #[repr(C)]
    struct AdapterDesc1 {
        description: [u16; 128],
        vendor_id: u32,
        device_id: u32,
        sub_sys_id: u32,
        revision: u32,
        dedicated_video_memory: usize,
        dedicated_system_memory: usize,
        shared_system_memory: usize,
        luid: [u32; 2],
        flags: u32,
    }
    /// `DXGI_ADAPTER_FLAG_SOFTWARE`.
    const FLAG_SOFTWARE: u32 = 2;

    #[link(name = "dxgi")]
    unsafe extern "system" {
        fn CreateDXGIFactory1(riid: *const GUID, factory: *mut *mut c_void) -> i32;
    }

    // IID_IDXGIFactory1
    const FACTORY1: GUID = GUID::from_u128(0x770aae78_f26f_4dba_a829_253c83d1b387);
    type Fun = unsafe extern "system" fn();
    // Reads vtable slot `i` of the COM object `p`.
    unsafe fn slot(p: *mut c_void, i: usize) -> Fun {
        unsafe { *(*(p as *const *const Fun)).add(i) }
    }

    let mut found = false;
    // SAFETY: plain COM calls on interfaces we got from DXGI: vtable slots 12 (`EnumAdapters1`)
    // and 2 (`Release`) of `IDXGIFactory1`, 10 (`GetDesc1`) and 2 of `IDXGIAdapter1`.
    unsafe {
        let mut factory: *mut c_void = std::ptr::null_mut();
        if CreateDXGIFactory1(&FACTORY1, &mut factory) < 0 || factory.is_null() {
            return true; // can't tell: leave it to wgpu
        }
        let enum_adapters: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(slot(factory, 12));
        let mut index = 0;
        loop {
            let mut adapter: *mut c_void = std::ptr::null_mut();
            if enum_adapters(factory, index, &mut adapter) < 0 || adapter.is_null() {
                break;
            }
            let get_desc: unsafe extern "system" fn(*mut c_void, *mut AdapterDesc1) -> i32 =
                std::mem::transmute(slot(adapter, 10));
            let mut desc: AdapterDesc1 = std::mem::zeroed();
            if get_desc(adapter, &mut desc) >= 0 {
                let software = desc.flags & FLAG_SOFTWARE != 0;
                let memory = desc.dedicated_video_memory + desc.shared_system_memory;
                tracing::debug!(vendor = desc.vendor_id, software, memory, "DXGI adapter");
                // 0x1414 is Microsoft (WARP / Basic Render Driver).
                found |= !software && desc.vendor_id != 0x1414 && memory > 0;
            }
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(slot(adapter, 2));
            release(adapter);
            index += 1;
        }
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(slot(factory, 2));
        release(factory);
    }
    found
}
