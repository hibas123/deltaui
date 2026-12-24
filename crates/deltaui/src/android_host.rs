//! The Android host: deltaui's own event loop on `android-activity` (no winit).
//!
//! One window: the activity's surface. The loop waits on the activity's looper; the system's
//! `Choreographer` paces the frames (a frame is drawn right after the display's vsync, and only
//! while something changed). Touches and keys come from GameActivity's input queue, text from
//! the soft keyboard through deltaui's own `InputConnection` (`DeltauiEditor` on the Java side,
//! [`Editor`] here), and TalkBack talks to
//! AccessKit's Android adapter directly.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use android_activity::input::{
    Axis, InputEvent, KeyAction, KeyEvent, Keycode, MetaState, MotionAction, MotionEvent, ToolType,
};
use android_activity::{AndroidApp, AndroidAppWaker, InputStatus, MainEvent, PollEvent};
use deltaui_reactive::{Owner, run_tasks, set_wake_handler};
use imaging::record::Scene;
use ui_events::keyboard::{Code, Key, KeyState, KeyboardEvent, Location, Modifiers, NamedKey};
use wgpu::rwh;

use crate::Error;
use crate::app::App;
use crate::gpu::Backend;
use crate::input::{self, Mods, PointerEvent};
use crate::tree::*;
use crate::view::View;
use crate::window::{self, WindowHandle, WindowOp};

/// Failed frames in a row after which the GPU renderer is replaced by the CPU one.
const FAILED_FRAMES_FOR_CPU: u32 = 3;

// --- MARK: Surface

/// The activity's surface, as the renderers draw into it.
struct Surface {
    window: android_activity::ndk::native_window::NativeWindow,
    redraw: Arc<AtomicBool>,
    waker: AndroidAppWaker,
}

impl rwh::HasWindowHandle for Surface {
    fn window_handle(&self) -> Result<rwh::WindowHandle<'_>, rwh::HandleError> {
        let raw = rwh::AndroidNdkWindowHandle::new(self.window.ptr().cast());
        // SAFETY: the native window is held (and its reference counted) as long as `self`.
        Ok(unsafe { rwh::WindowHandle::borrow_raw(raw.into()) })
    }
}

impl rwh::HasDisplayHandle for Surface {
    fn display_handle(&self) -> Result<rwh::DisplayHandle<'_>, rwh::HandleError> {
        Ok(rwh::DisplayHandle::android())
    }
}

impl crate::gpu::Target for Surface {
    fn request_redraw(&self) {
        self.redraw.store(true, Ordering::Release);
        self.waker.wake();
    }
}

impl Surface {
    fn size(&self) -> (u32, u32) {
        (
            self.window.width().max(0) as u32,
            self.window.height().max(0) as u32,
        )
    }
}

// --- MARK: Frame pacing

/// The display's `Choreographer`: a callback right after the next vsync, on the loop's thread.
mod choreographer {
    use std::ffi::{c_long, c_void};
    use std::sync::atomic::{AtomicBool, Ordering};

    #[repr(C)]
    struct AChoreographer {
        _private: [u8; 0],
    }

    type FrameCallback = extern "C" fn(frame_time_nanos: c_long, data: *mut c_void);

    #[link(name = "android")]
    unsafe extern "C" {
        fn AChoreographer_getInstance() -> *mut AChoreographer;
        // Deprecated in API 29 for the 64-bit variant, which API 26 (deltaui's minimum)
        // doesn't have; this one works everywhere.
        fn AChoreographer_postFrameCallback(
            choreographer: *mut AChoreographer,
            callback: FrameCallback,
            data: *mut c_void,
        );
    }

    /// The vsync came: the next frame may be drawn.
    static DUE: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_frame(_: c_long, _: *mut c_void) {
        DUE.store(true, Ordering::Release);
    }

    /// Asks for [`take_due`] to say yes after the next vsync. False when there is no
    /// choreographer on this thread (then frames are drawn right away).
    pub(super) fn post() -> bool {
        // SAFETY: plain NDK calls; the callback only touches a static.
        unsafe {
            let c = AChoreographer_getInstance();
            if c.is_null() {
                return false;
            }
            AChoreographer_postFrameCallback(c, on_frame, std::ptr::null_mut());
        }
        true
    }

    pub(super) fn take_due() -> bool {
        DUE.swap(false, Ordering::AcqRel)
    }
}

// --- MARK: Screen reader

/// What TalkBack asked for (from the UI thread).
enum AccessMsg {
    InitialTree,
    Action(accesskit::ActionRequest),
}

struct AccessHandler {
    tx: mpsc::Sender<AccessMsg>,
    waker: AndroidAppWaker,
}

impl AccessHandler {
    fn send(&self, m: AccessMsg) {
        let _ = self.tx.send(m);
        self.waker.wake();
    }
}

impl accesskit::ActivationHandler for AccessHandler {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        self.send(AccessMsg::InitialTree);
        None
    }
}

impl accesskit::ActionHandler for AccessHandler {
    fn do_action(&mut self, request: accesskit::ActionRequest) {
        self.send(AccessMsg::Action(request));
    }
}

/// Attaches AccessKit to GameActivity's view.
fn attach_access(
    app: &AndroidApp,
    tx: &mpsc::Sender<AccessMsg>,
) -> Option<accesskit_android::InjectingAdapter> {
    let handler = || AccessHandler {
        tx: tx.clone(),
        waker: app.create_waker(),
    };
    crate::android::with_app_activity(app, |env, activity| {
        let view = env
            .get_field(
                activity,
                "mSurfaceView",
                "Lcom/google/androidgamesdk/GameActivity$InputEnabledSurfaceView;",
            )?
            .l()?;
        Ok(accesskit_android::InjectingAdapter::new(
            env,
            &view,
            handler(),
            handler(),
        ))
    })
}

// --- MARK: Host

struct Host {
    app: AndroidApp,
    owner: Owner,
    win: WinId,
    handle: WindowHandle,
    title: String,
    transparent: bool,
    surface: Option<Arc<Surface>>,
    backend: Option<Backend>,
    /// Logical pixels per physical pixel.
    scale: f64,
    /// Something changed: a frame is wanted.
    dirty: bool,
    /// A frame callback is posted and hasn't come yet.
    frame_posted: bool,
    /// Set by the renderer (from any thread) when it wants another frame.
    redraw: Arc<AtomicBool>,
    wake: Arc<AtomicBool>,
    failed_frames: u32,
    last_frame: Instant,
    scene: Scene,
    perf: Option<Box<crate::perf_overlay::Overlay>>,
    stats: crate::frame_stats::Stats,
    bench_until: Option<Instant>,
    refresh: crate::refresh::RefreshGovernor,
    mods: Mods,
    /// A dead key (an accent) waiting for the letter it goes on.
    combining_accent: Option<char>,
    editor: Editor,
    /// The fingers that are down and have not moved far: id and where they came down.
    taps: Vec<(u64, f64, f64)>,
    access: Option<accesskit_android::InjectingAdapter>,
    access_tx: mpsc::Sender<AccessMsg>,
    access_rx: mpsc::Receiver<AccessMsg>,
    quit: bool,
}

/// Runs the app until its activity ends. A panic does not abort the process: Android would
/// restart the activity of a process that died with it, with the same saved state, and the app
/// would crash again and again (until it is killed in the system settings). The crash report is
/// written by the panic hook; here the task is closed, so nothing starts the app again.
pub(crate) fn run<V: View>(app: App, root: impl FnOnce() -> V) -> Result<(), Error> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_inner(app, root))) {
        Ok(Err(error)) => {
            // The caller most likely unwraps this: close the task before that aborts.
            crate::crash::diag!("deltaui: the app failed to start: {error}");
            crate::android::abandon_task();
            Err(error)
        }
        Ok(ok) => ok,
        Err(_) => {
            crate::crash::diag!("deltaui: the app panicked; closing it");
            crate::android::abandon_task();
            // The activity waits for this thread, and the state of the app is not to be trusted.
            // SAFETY: ends the process without running anything.
            unsafe { libc::_exit(1) }
        }
    }
}

fn run_inner<V: View>(app: App, root: impl FnOnce() -> V) -> Result<(), Error> {
    crate::persist::set_app_id(&app.title);
    crate::persist::begin_run();
    let activity = crate::android::app().ok_or_else(|| {
        Error::new("call deltaui::android::init(app) in android_main before App::run")
    })?;
    let wake = Arc::new(AtomicBool::new(false));
    {
        let pending = wake.clone();
        let waker = activity.create_waker();
        set_wake_handler(move || {
            if !pending.swap(true, Ordering::AcqRel) {
                waker.wake();
            }
        });
    }
    for font in &app.fonts {
        crate::text::register_font(font.clone());
    }
    let owner = Owner::new_root();
    crate::app::init_theme_sync();
    // The status and navigation bars' icons follow the app's brightness (the app draws behind
    // the bars on Android 15 and later).
    owner.with(|| {
        deltaui_reactive::Effect::new(|| {
            let theme = crate::theme::theme();
            crate::android::set_system_bars_light(!theme.is_dark);
            // What covers the empty surface of the next cold start (unless the app chose one).
            let [r, g, b, a] = theme.background.to_rgba8().to_u8_array();
            crate::android::set_default_cover_color(u32::from_be_bytes([a, r, g, b]));
        });
    });
    let size = app.size;
    let (element, handle) =
        owner.with(|| window::build_root(window::MAIN_WINDOW, size, false, None, root));
    let bg = crate::theme::theme_peek(|t| t.background);
    let win = with_tree(|t| t.new_window(element.id(), (size.0 as f32, size.1 as f32), 1.0, bg));
    window::register(window::MAIN_WINDOW, win);
    let (access_tx, access_rx) = mpsc::channel();
    let mut host = Host {
        scale: scale_of(&activity),
        app: activity,
        owner,
        win,
        handle,
        title: app.title.clone(),
        transparent: app.transparent,
        surface: None,
        backend: None,
        dirty: true,
        frame_posted: false,
        redraw: Arc::new(AtomicBool::new(false)),
        wake,
        failed_frames: 0,
        last_frame: Instant::now(),
        scene: Scene::new(),
        perf: crate::perf_overlay::Overlay::from_env(),
        stats: crate::frame_stats::Stats::from_env(),
        bench_until: std::env::var("DELTAUI_BENCH")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .and_then(|s| Duration::try_from_secs_f64(s).ok())
            .and_then(|duration| Instant::now().checked_add(duration)),
        refresh: Default::default(),
        mods: Mods::default(),
        combining_accent: None,
        editor: Editor::default(),
        taps: Vec::new(),
        access: None,
        access_tx,
        access_rx,
        quit: false,
    };
    host.run();
    crate::persist::flush();
    // The adapter holds the activity's view: it goes before the activity does.
    host.access = None;
    Ok(())
}

/// Physical pixels per logical pixel: the density of the window over Android's 160 dpi.
///
/// The activity's own configuration is asked first: it follows the display the window is on
/// (an external one in desktop mode has another density than the phone), where the native
/// configuration may still hold the one of the phone's display.
fn scale_of(app: &AndroidApp) -> f64 {
    let native = app.config().density();
    let java = crate::android::with_activity(|env, activity| {
        let res = env
            .call_method(
                activity,
                "getResources",
                "()Landroid/content/res/Resources;",
                &[],
            )?
            .l()?;
        let config = env
            .call_method(
                &res,
                "getConfiguration",
                "()Landroid/content/res/Configuration;",
                &[],
            )?
            .l()?;
        env.get_field(&config, "densityDpi", "I")?.i()
    })
    .and_then(|d| u32::try_from(d).ok())
    .filter(|d| *d > 0);
    if java.is_some() && java != native {
        eprintln!("deltaui: density {java:?} dpi (activity) vs {native:?} (native config)");
    }
    java.or(native)
        .map(|dpi| dpi as f64 / 160.0)
        .unwrap_or(1.0)
        .max(0.1)
}

impl Host {
    fn run(&mut self) {
        let app = self.app.clone();
        while !self.quit {
            let timeout = self.timeout();
            app.poll_events(timeout, |event| {
                if let PollEvent::Main(event) = event {
                    self.main_event(event);
                }
            });
            if self.quit {
                break;
            }
            self.read_input();
            self.answer_access();
            self.pump();
            self.report_insets();
            if let Some(high) = self.refresh.idle(Instant::now()) {
                crate::android::set_high_refresh(high);
            }
            if let Some(until) = self.bench_until {
                if Instant::now() >= until {
                    break;
                }
                self.dirty = true;
            }
            self.dirty |= self.redraw.swap(false, Ordering::AcqRel);
            if choreographer::take_due() {
                self.frame_posted = false;
                if self.dirty {
                    // Register before drawing so a busy frame cannot make a drag miss the next
                    // callback. The callback still draws only if there is work by then.
                    if self.backend.is_some()
                        && with_tree(|t| t.touch_scroll.as_ref().is_some_and(|scroll| scroll.moved))
                    {
                        self.frame_posted = choreographer::post();
                    }
                    self.redraw();
                }
            }
            // Redraw clears dirty. A benchmark still needs a callback for the next frame,
            // even with a static scene and no other work to wake the loop.
            if (self.dirty || self.bench_until.is_some())
                && self.backend.is_some()
                && !self.frame_posted
            {
                if choreographer::post() {
                    self.frame_posted = true;
                } else {
                    self.redraw();
                }
            }
        }
    }

    /// How long the loop may sleep: until the next event, unless the high refresh rate has to
    /// be let go of before then. The frame callback wakes the loop by itself.
    fn timeout(&self) -> Option<Duration> {
        let now = Instant::now();
        if self.wake.load(Ordering::Acquire) {
            return Some(Duration::ZERO);
        }
        self.refresh
            .deadline()
            .map(|d| d.saturating_duration_since(now))
    }

    fn main_event(&mut self, event: MainEvent<'_>) {
        match event {
            MainEvent::InitWindow { .. } => self.open_surface(),
            MainEvent::TerminateWindow { .. } => {
                // Android may kill the process from here on, and takes the surface away (it
                // must be let go of before this returns).
                crate::persist::flush();
                crate::system::report_suspended(true);
                self.backend = None;
                self.surface = None;
                self.frame_posted = false;
            }
            MainEvent::WindowResized { .. } | MainEvent::ContentRectChanged { .. } => {
                self.resized();
            }
            MainEvent::RedrawNeeded { .. } => self.dirty = true,
            MainEvent::ConfigChanged { .. } => {
                // Dark mode, font size, density, orientation, ...
                crate::android::refresh_system_settings();
                crate::android::insets_changed();
                self.scale = scale_of(&self.app);
                self.resized();
            }
            MainEvent::InsetsChanged { .. } => crate::android::insets_changed(),
            MainEvent::GainedFocus => {
                self.handle.report_focus(true);
                // Something may have been shared to the app while it was in the background.
                crate::android::insets_changed();
                crate::android::restore_system_bars();
                crate::android::deliver_incoming();
            }
            MainEvent::LostFocus => self.handle.report_focus(false),
            MainEvent::SaveState { .. } | MainEvent::Pause => crate::persist::flush(),
            // The activity is gone: `android_main` has to return (GameActivity's `onDestroy`
            // waits for it, and a new activity starts a new `android_main`).
            MainEvent::Destroy => self.quit = true,
            _ => {}
        }
    }

    /// The activity has a surface (again): a renderer for it, and the screen reader.
    fn open_surface(&mut self) {
        crate::android::mark("resumed");
        let Some(window) = self.app.native_window() else {
            return;
        };
        if self.transparent {
            crate::android::set_window_transparent(true);
        }
        let surface = Arc::new(Surface {
            window,
            redraw: self.redraw.clone(),
            waker: self.app.create_waker(),
        });
        let size = surface.size();
        self.backend = Backend::new(surface.clone(), size, self.transparent);
        if self.backend.is_none() {
            eprintln!(
                "deltaui: no renderer can draw to the window \"{}\"",
                self.title
            );
        }
        self.surface = Some(surface);
        self.failed_frames = 0;
        crate::android::mark("window: backend ready");
        if self.access.is_none() {
            self.access = attach_access(&self.app, &self.access_tx);
            crate::android::mark("window: a11y attached");
        }
        self.resized();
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

    /// The surface's size or the density may have changed.
    fn resized(&mut self) {
        let Some(surface) = &self.surface else {
            return;
        };
        let (w, h) = surface.size();
        if let Some(b) = self.backend.as_mut() {
            b.resize((w, h));
        }
        let logical = (w as f64 / self.scale, h as f64 / self.scale);
        with_tree(|t| t.resize(self.win, (logical.0 as f32, logical.1 as f32), self.scale));
        self.handle
            .report_resized(kurbo::Size::new(logical.0, logical.1), self.scale);
        self.handle.report_fullscreen(false);
        crate::android::insets_changed();
        self.dirty = true;
    }

    /// Runs async tasks, applies what they asked for, and notes whether a frame is wanted.
    fn pump(&mut self) {
        self.wake.store(false, Ordering::Release);
        run_tasks();
        self.apply_ops();
        // Dragging data out of the app isn't supported on Android.
        for _ in crate::drag_out::take_requests() {
            crate::drag_out::finished(false);
        }
        run_tasks();
        if self.sync_editor() {
            run_tasks();
        }
        let changed = with_tree(|t| t.take_dirty_windows());
        if changed.is_some_and(|c| c.contains(&self.win)) || crate::frames::take_requested() {
            self.dirty = true;
        } else if !self.dirty {
            // Nothing to draw: the next task that waits for an idle moment may go on.
            crate::frames::wake_idle();
        }
        let _ = &self.owner;
    }

    /// Android shows one window: the activity. Others are built (their views live) but not
    /// shown.
    fn apply_ops(&mut self) {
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
                    eprintln!("deltaui: Android shows one window; \"{title}\" isn't shown");
                }
                WindowOp::Close(key) if key != window::MAIN_WINDOW => {
                    if let Some(win) = window::win_of_key(key) {
                        window::unregister(key);
                        with_tree(|t| t.close_window(win));
                    }
                }
                _ => {}
            }
        }
    }

    /// Tells the window how much the system's bars, the cutout and the keyboard cover, when
    /// something said it may have changed (reading it costs about ten JNI calls, PERF-04).
    fn report_insets(&mut self) {
        if !crate::android::take_insets_changed() {
            return;
        }
        let Some((left, top, right, bottom)) = crate::android::system_insets(&self.app) else {
            // Not attached yet: try again next time.
            crate::android::insets_changed();
            return;
        };
        let s = self.scale;
        let insets = window::Insets {
            top: top as f64 / s,
            left: left as f64 / s,
            right: right as f64 / s,
            bottom: bottom as f64 / s,
        };
        if self.handle.report_safe_area(insets) {
            with_tree(|t| t.mark_all_dirty());
            self.dirty = true;
        }
    }

    fn redraw(&mut self) {
        let (Some(surface), Some(_)) = (self.surface.clone(), self.backend.as_ref()) else {
            return;
        };
        let (w, h) = surface.size();
        if w == 0 || h == 0 {
            return;
        }
        self.dirty = false;
        if let Some(high) = self.refresh.frame(Instant::now()) {
            crate::android::set_high_refresh(high);
        }
        let (win, scale) = (self.win, self.scale);
        let logical = ((w as f64 / scale) as f32, (h as f64 / scale) as f32);
        let t0 = Instant::now();
        with_tree(|t| t.resize(win, logical, scale));
        let gliding = crate::tree::prepare_frame(win);
        let mut scene = std::mem::take(&mut self.scene);
        let preload = with_tree(|t| {
            t.resize(win, logical, scale);
            t.frame_into(win, scale, &mut scene);
            t.clear_dirty_for(win);
            t.raster_cache.take_upload(win)
        });
        if let Some(perf) = &mut self.perf {
            let bars = self.handle.safe_area();
            perf.paint(
                &mut scene,
                scale,
                (bars.left, bars.top),
                self.backend.as_ref().is_some_and(Backend::is_gpu),
            );
        }
        let scene_time = t0.elapsed();
        if crate::android::cover_pending() {
            crate::android::mark("frame: scene built");
        }
        let t1 = Instant::now();
        let mut submitted = false;
        if let Some(backend) = self.backend.as_mut() {
            if let Some(image) = preload {
                backend.preload_image(&image);
            }
            backend.sync_layers(win);
            let result = backend.render(&*surface, &mut scene, w, h);
            submitted = matches!(result, Ok(true));
            if let Err(e) = result {
                self.failed_frames += 1;
                if self.failed_frames == 1 {
                    eprintln!("deltaui: render failed: {e}");
                }
                if backend.is_gpu() && self.failed_frames >= FAILED_FRAMES_FOR_CPU {
                    eprintln!("deltaui: the GPU renderer keeps failing; drawing on the CPU");
                    if let Some(cpu) = Backend::cpu(surface.clone()) {
                        self.backend = Some(cpu);
                        self.failed_frames = 0;
                        self.dirty = true;
                    }
                }
            } else {
                self.failed_frames = 0;
                crate::android::frame_presented();
            }
        }
        let render_time = t1.elapsed();
        if submitted && let Some(perf) = &mut self.perf {
            perf.record(
                scene_time.as_secs_f64() * 1000.0,
                render_time.as_secs_f64() * 1000.0,
            );
        }
        self.scene = scene;
        let gap = self.last_frame.elapsed();
        self.last_frame = Instant::now();
        let backend = &self.backend;
        self.stats.record(scene_time, render_time, gap, || {
            backend
                .as_ref()
                .map_or_else(|| "no renderer".to_owned(), |b| b.describe())
        });
        if let Some(a) = &mut self.access {
            let title = &self.title;
            a.update_if_active(|| with_tree(|t| crate::a11y::tree_update(t, win, title, false)));
        }
        crate::frames::painted();
        // Transitions in progress: the next frame continues them. (`clear_dirty_for` marked the
        // moving nodes dirty, but the loop reads that after its next sleep, which only the next
        // event ends: the animation would advance at whatever pace other events arrive.)
        if crate::frames::take_requested() || gliding || with_tree(|t| t.in_motion()) {
            self.dirty = true;
        }
    }

    fn answer_access(&mut self) {
        while let Ok(msg) = self.access_rx.try_recv() {
            match msg {
                AccessMsg::InitialTree => {
                    settle(self.win);
                    let (win, title) = (self.win, &self.title);
                    if let Some(a) = &mut self.access {
                        a.update_if_active(|| {
                            with_tree(|t| crate::a11y::tree_update(t, win, title, true))
                        });
                    }
                }
                AccessMsg::Action(req) => crate::a11y::do_action(self.win, &req),
            }
        }
    }

    // --- MARK: Soft keyboard

    /// Keeps the keyboard's session in step with the focused text field: what the keyboard did
    /// goes into the field, what the field did on its own goes to the keyboard, a field taking
    /// or losing the focus starts or ends the session. Whether the field changed.
    fn sync_editor(&mut self) -> bool {
        use crate::android::ImeEvent;
        let mut changed = false;
        for event in crate::android::take_ime_events() {
            changed = true;
            match event {
                ImeEvent::Changed {
                    number,
                    text,
                    selection,
                    composing,
                } => {
                    // Left over from the field edited before a custom view took the focus.
                    if self.editor.raw {
                        continue;
                    }
                    let Some((node, bridge)) = self.editor.node.and_then(input::text_bridge) else {
                        continue;
                    };
                    let selection = (selection.0.max(0) as u32, selection.1.max(0) as u32);
                    // Hardware keys may have changed the field since: they are kept.
                    let current = (bridge.text)();
                    let caret = (bridge.selection)();
                    let texts = &mut self.editor.texts;
                    let latest = texts.is_latest(number);
                    if let Some((value, selection)) =
                        texts.reported(number, &text, selection, &current, caret)
                    {
                        input::mirror_input(node, &value, selection);
                    }
                    if !latest {
                        // It gets a newer text, which is on its way.
                        continue;
                    }
                    self.editor.composing = composing.0 >= 0 && composing.1 > composing.0;
                    // The field took the text as it is: nothing to send back (it would disturb
                    // the keyboard's own state of the word).
                    if (bridge.text)() == text {
                        self.editor.synced = bridge.revision.get();
                    }
                    self.editor.keyboard_text = text;
                }
                // Done, Go, Search: an Enter key press, so `on_submit` works.
                ImeEvent::Action => self.soft_key(NamedKey::Enter, Code::Enter),
                ImeEvent::Commit(text) => {
                    if !self.editor.raw || self.editor.node.is_none() {
                        continue;
                    }
                    input::preedit(self.win, "", None);
                    // Enter, as many keyboards type it.
                    if text == "\n" {
                        self.soft_key(NamedKey::Enter, Code::Enter);
                    } else if !text.is_empty() {
                        input::commit_text(self.win, &text);
                    }
                }
                ImeEvent::Compose(text) => {
                    if self.editor.raw && self.editor.node.is_some() {
                        input::preedit(self.win, &text, None);
                    }
                }
                ImeEvent::Delete { before, after } => {
                    if !self.editor.raw || self.editor.node.is_none() {
                        continue;
                    }
                    // Bounded: a keyboard asking to delete "everything" asks for a huge count.
                    for _ in 0..before.clamp(0, 256) {
                        self.soft_key(NamedKey::Backspace, Code::Backspace);
                    }
                    for _ in 0..after.clamp(0, 256) {
                        self.soft_key(NamedKey::Delete, Code::Delete);
                    }
                }
                ImeEvent::Menu(id) => {
                    const CUT: i32 = 0x0102_0020;
                    const COPY: i32 = 0x0102_0021;
                    const PASTE: i32 = 0x0102_0022;
                    let (letter, code) = match id {
                        CUT => ("x", Code::KeyX),
                        COPY => ("c", Code::KeyC),
                        PASTE => ("v", Code::KeyV),
                        _ => continue,
                    };
                    self.shortcut(letter, code);
                }
            }
        }
        if let Some(wanted) = crate::android::take_ime_wanted() {
            self.editor.wanted = Some(wanted);
        }
        match self.editor.wanted {
            // A custom view has no field to wait for: it is the node with the focus.
            Some(Some(keyboard)) if keyboard.custom => {
                let win = self.win;
                let focused = with_tree(|t| {
                    t.window_alive(win)
                        .then(|| t.win(win).focused)
                        .flatten()
                        .filter(|f| t.node(*f).h().text.is_some())
                });
                if let Some(node) = focused {
                    self.editor.wanted = None;
                    crate::android::editor_start_raw(keyboard);
                    crate::android::take_ime_restart();
                    self.editor.node = Some(node);
                    self.editor.raw = true;
                    self.editor.composing = false;
                }
            }
            Some(Some(_)) => {
                // The field that has the focus (it may register its bridge a moment later).
                let win = self.win;
                let focused = with_tree(|t| {
                    if t.window_alive(win) {
                        t.win(win).focused
                    } else {
                        None
                    }
                });
                if let Some((node, bridge)) = focused.and_then(input::text_bridge) {
                    self.editor.wanted = None;
                    let text = (bridge.text)();
                    let selection = utf16_selection(&text, (bridge.selection)());
                    self.editor.texts.clear();
                    let number = self.editor.texts.sent(&text);
                    // The tap that gave it the focus may have moved the caret since.
                    let keyboard = (bridge.keyboard)();
                    self.editor.keyboard = Some(keyboard);
                    self.editor.keyboard_at = bridge.revision.get();
                    crate::android::editor_start(number, &text, selection, keyboard);
                    crate::android::take_ime_restart();
                    self.editor.node = Some(node);
                    self.editor.raw = false;
                    self.editor.synced = bridge.revision.get();
                    self.editor.replaced = bridge.replaced.get();
                    self.editor.composing = false;
                    self.editor.keyboard_text = text;
                }
            }
            Some(None) => {
                self.editor.wanted = None;
                if self.editor.node.take().is_some() {
                    crate::android::editor_stop();
                }
            }
            None => {}
        }
        if let Some(node) = self.editor.node
            && self.editor.raw
        {
            // The view is gone.
            if !with_tree(|t| t.exists(node)) {
                self.editor.node = None;
                crate::android::editor_stop();
            }
        } else if let Some(node) = self.editor.node {
            match input::text_bridge(node) {
                // The field is gone.
                None => {
                    self.editor.node = None;
                    crate::android::editor_stop();
                }
                Some((_, bridge)) => {
                    let restart = crate::android::take_ime_restart();
                    let revision = bridge.revision.get();
                    // The caret may have gone into code or out of it, by the keyboard too.
                    let retype = self.editor.keyboard_at != revision && {
                        self.editor.keyboard_at = revision;
                        let keyboard = Some((bridge.keyboard)());
                        std::mem::replace(&mut self.editor.keyboard, keyboard) != keyboard
                    };
                    if retype && let Some(keyboard) = self.editor.keyboard {
                        crate::android::editor_type(keyboard);
                    }
                    let restart = restart || retype;
                    if revision != self.editor.synced || restart {
                        self.editor.synced = revision;
                        let text = (bridge.text)();
                        let selection = utf16_selection(&text, (bridge.selection)());
                        // A new text under a word being composed, or one the app put in
                        // (cleared after sending, say): the keyboard has to forget the word it
                        // knows, as with `setText` in Android's own fields.
                        let replaced = bridge.replaced.get();
                        let restart = restart
                            || replaced != self.editor.replaced
                                && text != self.editor.keyboard_text
                            || (self.editor.composing && text != self.editor.keyboard_text);
                        self.editor.replaced = replaced;
                        if restart {
                            self.editor.composing = false;
                        }
                        let number = self.editor.texts.sent(&text);
                        crate::android::editor_update(number, &text, selection, restart);
                        self.editor.keyboard_text = text;
                    }
                }
            }
        }
        // Where the caret is, for floating keyboards and handwriting.
        for (win, request) in crate::ime::take_requests() {
            if win == self.win
                && let Some(area) = request.area
                && self.editor.node.is_some()
            {
                let s = self.scale;
                crate::android::editor_caret(
                    (area.x0 * s) as f32,
                    (area.y0 * s) as f32,
                    (area.y1 * s) as f32,
                );
            }
        }
        changed
    }

    /// A key the on-screen keyboard pressed and let go.
    fn soft_key(&mut self, key: NamedKey, code: Code) {
        for state in [KeyState::Down, KeyState::Up] {
            input::key_from_soft_keyboard(self.win, &named(key, code, state));
        }
    }

    /// Ctrl and a letter (cut, copy, paste from the keyboard's menu).
    fn shortcut(&mut self, letter: &str, code: Code) {
        let held = self.mods;
        input::set_mods(Mods {
            ctrl: true,
            ..Mods::default()
        });
        for state in [KeyState::Down, KeyState::Up] {
            input::key(
                self.win,
                &KeyboardEvent {
                    state,
                    key: Key::Character(letter.into()),
                    code,
                    location: Location::Standard,
                    modifiers: Modifiers::CONTROL,
                    repeat: false,
                    is_composing: false,
                },
            );
        }
        input::set_mods(held);
    }

    // --- MARK: Input

    fn read_input(&mut self) {
        let app = self.app.clone();
        let Ok(mut events) = app.input_events_iter() else {
            return;
        };
        while events.next(|event| self.input_event(event)) {}
    }

    fn input_event(&mut self, event: &InputEvent<'_>) -> InputStatus {
        match event {
            InputEvent::MotionEvent(motion) => {
                self.motion(motion);
                InputStatus::Handled
            }
            InputEvent::KeyEvent(key) => self.key(key),
            _ => InputStatus::Unhandled,
        }
    }

    fn motion(&mut self, motion: &MotionEvent<'_>) {
        let action = motion.action();
        let scale = self.scale;
        let time_ns = motion.event_time().max(0) as u64;
        let index = motion.pointer_index();
        let first = motion.pointer_at_index(index);
        let mouse = matches!(first.tool_type(), ToolType::Mouse);
        let at =
            |p: &android_activity::input::Pointer<'_>| (p.x() as f64 / scale, p.y() as f64 / scale);
        if mouse {
            let (x, y) = at(&first);
            let buttons = motion.button_state();
            let button = if buttons.secondary() {
                2
            } else if buttons.teriary() {
                1
            } else {
                0
            };
            match action {
                MotionAction::Scroll => {
                    // A wheel notch is 1.0; positive is up and left.
                    let (line, _) = crate::theme::theme_peek(|t| t.wheel_steps());
                    let dx = -(first.axis_value(Axis::Hscroll) as f64) * line;
                    let dy = -(first.axis_value(Axis::Vscroll) as f64) * line;
                    input::wheel_notched(self.win, x, y, dx, dy);
                }
                MotionAction::HoverMove | MotionAction::Move | MotionAction::HoverEnter => {
                    self.pointer(Phase::Move, x, y, 0, false, 1, time_ns);
                }
                MotionAction::HoverExit => {
                    self.pointer(Phase::Move, -1.0, -1.0, 0, false, 1, 0);
                }
                MotionAction::Down | MotionAction::ButtonPress => {
                    self.pointer(Phase::Down, x, y, button, false, 1, time_ns);
                }
                MotionAction::Up | MotionAction::ButtonRelease => {
                    self.pointer(Phase::Up, x, y, 0, false, 1, time_ns);
                }
                MotionAction::Cancel => self.pointer(Phase::Cancel, 0.0, 0.0, 0, false, 1, 0),
                _ => {}
            }
            self.pump();
            return;
        }
        let (phase, pointers): (Phase, Vec<_>) = match action {
            MotionAction::Down | MotionAction::PointerDown => (Phase::Down, vec![first]),
            MotionAction::Up | MotionAction::PointerUp => (Phase::Up, vec![first]),
            MotionAction::Move => (Phase::Move, motion.pointers().collect()),
            MotionAction::Cancel => (Phase::Cancel, motion.pointers().collect()),
            _ => return,
        };
        for p in pointers {
            let id = (p.pointer_id().max(0) as u64).saturating_add(1);
            let (x, y) = at(&p);
            self.touch(phase, id, x, y, time_ns);
        }
        self.pump();
    }

    /// A finger's touch; a swipe from the screen's edge (a drawer opening) takes it from the
    /// widgets.
    fn touch(&mut self, phase: Phase, id: u64, x: f64, y: f64, time_ns: u64) {
        use crate::edge_swipe::{Phase as EdgePhase, Verdict};
        let width = with_tree(|t| t.window_size(self.win).0 as f64);
        let edge = match phase {
            Phase::Down => EdgePhase::Start,
            Phase::Move => EdgePhase::Move,
            Phase::Up | Phase::Cancel => EdgePhase::End,
        };
        let phase = match crate::edge_swipe::touch(id - 1, edge, (x, y), width) {
            Verdict::Pass => phase,
            Verdict::Swallow => return,
            // The widgets under the finger see the touch end.
            Verdict::Fired => Phase::Cancel,
        };
        // How far a finger may wander and still have tapped (logical pixels).
        const TAP_SLOP: f64 = 12.0;
        let tapped = match phase {
            Phase::Down => {
                self.taps.retain(|(i, ..)| *i != id);
                self.taps.push((id, x, y));
                false
            }
            Phase::Move => {
                self.taps
                    .retain(|(i, sx, sy)| *i != id || (x - sx).hypot(y - sy) <= TAP_SLOP);
                false
            }
            Phase::Up | Phase::Cancel => {
                let at = self.taps.iter().position(|(i, ..)| *i == id);
                at.map(|at| self.taps.swap_remove(at)).is_some() && phase == Phase::Up
            }
        };
        if phase == Phase::Cancel {
            self.pointer(phase, 0.0, 0.0, 0, true, id, 0);
        } else {
            self.pointer(phase, x, y, 0, true, id, time_ns);
            // A tap on the field the keyboard edits brings the keyboard back (after Done or Back
            // hid it), as in Android's own fields. A swipe over it (scrolling) doesn't.
            if tapped
                && let Some(node) = self.editor.node
                && with_tree(|t| t.exists(node) && t.rect_of(node).contains((x, y)))
            {
                crate::android::editor_show();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pointer(
        &mut self,
        phase: Phase,
        x: f64,
        y: f64,
        button: u8,
        touch: bool,
        id: u64,
        time_ns: u64,
    ) {
        input::pointer(
            self.win,
            PointerEvent {
                phase,
                x,
                y,
                button,
                touch,
                id,
                mods: self.mods,
                time_ns,
            },
        );
    }

    fn key(&mut self, key: &KeyEvent<'_>) -> InputStatus {
        let code = key.key_code();
        // The system's keys: the volume, media and camera keys do what they do elsewhere.
        if matches!(
            code,
            Keycode::VolumeUp
                | Keycode::VolumeDown
                | Keycode::VolumeMute
                | Keycode::Mute
                | Keycode::Camera
                | Keycode::Power
                | Keycode::MediaPlayPause
                | Keycode::MediaPlay
                | Keycode::MediaPause
                | Keycode::MediaNext
                | Keycode::MediaPrevious
                | Keycode::MediaStop
                | Keycode::Headsethook
        ) {
            return InputStatus::Unhandled;
        }
        let state = match key.action() {
            KeyAction::Down => KeyState::Down,
            _ => KeyState::Up,
        };
        let meta = key.meta_state();
        self.set_mods(meta);
        let (named_key, physical, location) = keys::of(code);
        let logical = match named_key {
            Some(k) => Key::Named(k),
            None => match self.character(key) {
                Some(c) => Key::Character(c.to_string()),
                None => Key::Named(NamedKey::Unidentified),
            },
        };
        let event = KeyboardEvent {
            state,
            key: logical,
            code: physical,
            location,
            modifiers: modifiers_of(meta),
            repeat: key.repeat_count() > 0,
            is_composing: false,
        };
        // The soft keyboard's keys (its Enter, Backspace) come as key events too, flagged or
        // from the virtual keyboard device.
        if key.flags().soft_keyboard() || key.device_id() == VIRTUAL_KEYBOARD {
            input::key_from_soft_keyboard(self.win, &event);
        } else {
            input::key(self.win, &event);
        }
        self.pump();
        // Back acts as Escape (closes the drawer, dialog or popup on top); if the app doesn't
        // use it, the app goes to the background.
        if code == Keycode::Back
            && state == KeyState::Down
            && crate::shortcuts::take_escape_unhandled()
        {
            crate::android::move_to_background(&self.app);
        }
        InputStatus::Handled
    }

    /// The character a key types, with a dead key before it (an accent) put on it.
    fn character(&mut self, key: &KeyEvent<'_>) -> Option<char> {
        use android_activity::input::KeyMapChar;
        let map = self.app.device_key_character_map(key.device_id()).ok()?;
        let down = key.action() == KeyAction::Down;
        // The character without Ctrl and Meta: with them held the map has none (Ctrl+A is the
        // key `a` with Ctrl, for the shortcuts).
        const CTRL_AND_META: u32 = 0x7000 | 0x7_0000;
        let meta = MetaState(key.meta_state().0 & !CTRL_AND_META);
        match map.get(key.key_code(), meta).ok()? {
            KeyMapChar::Unicode(c) if down => match self.combining_accent.take() {
                Some(accent) => map.get_dead_char(accent, c).ok().flatten(),
                None => Some(c),
            },
            KeyMapChar::Unicode(c) => Some(c),
            KeyMapChar::CombiningAccent(accent) => {
                if down {
                    self.combining_accent = Some(accent);
                }
                None
            }
            KeyMapChar::None => None,
        }
    }

    fn set_mods(&mut self, meta: MetaState) {
        let mods = Mods {
            shift: meta.shift_on(),
            ctrl: meta.ctrl_on(),
            alt: meta.alt_on(),
            meta: meta.meta_on(),
        };
        self.mods = mods;
        input::set_mods(mods);
    }
}

fn modifiers_of(meta: MetaState) -> Modifiers {
    let mut m = Modifiers::empty();
    m.set(Modifiers::SHIFT, meta.shift_on());
    m.set(Modifiers::CONTROL, meta.ctrl_on());
    m.set(Modifiers::ALT, meta.alt_on());
    m.set(Modifiers::META, meta.meta_on());
    m.set(Modifiers::CAPS_LOCK, meta.caps_lock_on());
    m
}

/// The device id of key events the soft keyboard sends (`KeyCharacterMap.VIRTUAL_KEYBOARD`).
const VIRTUAL_KEYBOARD: i32 = -1;

/// A key press or release of a named key without modifiers (what the soft keyboard sends).
fn named(key: NamedKey, code: Code, state: KeyState) -> KeyboardEvent {
    KeyboardEvent {
        state,
        key: Key::Named(key),
        code,
        location: Location::Standard,
        modifiers: Modifiers::empty(),
        repeat: false,
        is_composing: false,
    }
}

/// A selection in byte offsets as UTF-16 offsets (Java's).
fn utf16_selection(text: &str, (anchor, focus): (usize, usize)) -> (i32, i32) {
    (
        input::byte_to_utf16(text, anchor) as i32,
        input::byte_to_utf16(text, focus) as i32,
    )
}

/// The keyboard's session, as the host keeps it.
#[derive(Default)]
struct Editor {
    /// The text field the keyboard edits, or the custom view it types into.
    node: Option<taffy::NodeId>,
    /// `node` is a custom view: there is no text to keep in step.
    raw: bool,
    /// The field's revision the keyboard has seen.
    synced: u64,
    /// The texts sent to the keyboard that it may still answer to.
    texts: crate::ime_sync::KeyboardTexts,
    /// The keyboard's text as it last said or was told.
    keyboard_text: String,
    /// The keyboard is composing a word.
    composing: bool,
    /// The field's count of texts the app put in, as last seen (see `TextBridge::replaced`).
    replaced: u64,
    /// The keyboard the field asked for last, and at which revision it was asked.
    keyboard: Option<crate::ime::Keyboard>,
    keyboard_at: u64,
    /// A field took the focus (with its kind) or lost it; waits for the field's bridge.
    wanted: Option<Option<crate::ime::Keyboard>>,
}

// --- MARK: Keys

/// Android's key codes as deltaui's keys.
mod keys {
    use android_activity::input::Keycode as K;
    use ui_events::keyboard::{Code, Location, NamedKey as N};

    /// The named key a key code stands for (`None`: it types a character), its physical key and
    /// where it is.
    pub(super) fn of(code: K) -> (Option<N>, Code, Location) {
        let n = u32::from(code);
        let parsed = |name: String| name.parse::<Code>().unwrap_or(Code::Unidentified);
        // Letters, digits, function keys and the number pad come in runs.
        match n {
            29..=54 => {
                let letter = char::from(b'A' + (n - 29) as u8);
                return (None, parsed(format!("Key{letter}")), Location::Standard);
            }
            7..=16 => return (None, parsed(format!("Digit{}", n - 7)), Location::Standard),
            131..=142 => {
                let f = n - 130;
                return (
                    Some(function_key(f)),
                    parsed(format!("F{f}")),
                    Location::Standard,
                );
            }
            144..=153 => return (None, parsed(format!("Numpad{}", n - 144)), Location::Numpad),
            _ => {}
        }
        use Location::{Left, Numpad, Right, Standard};
        let (key, code, location) = match code {
            K::Enter | K::DpadCenter => (Some(N::Enter), Code::Enter, Standard),
            K::NumpadEnter => (Some(N::Enter), Code::NumpadEnter, Numpad),
            K::Tab => (Some(N::Tab), Code::Tab, Standard),
            K::Space => (None, Code::Space, Standard),
            K::Del => (Some(N::Backspace), Code::Backspace, Standard),
            K::ForwardDel => (Some(N::Delete), Code::Delete, Standard),
            K::Escape | K::Back => (Some(N::Escape), Code::Escape, Standard),
            K::DpadUp => (Some(N::ArrowUp), Code::ArrowUp, Standard),
            K::DpadDown => (Some(N::ArrowDown), Code::ArrowDown, Standard),
            K::DpadLeft => (Some(N::ArrowLeft), Code::ArrowLeft, Standard),
            K::DpadRight => (Some(N::ArrowRight), Code::ArrowRight, Standard),
            K::MoveHome => (Some(N::Home), Code::Home, Standard),
            K::MoveEnd => (Some(N::End), Code::End, Standard),
            K::PageUp => (Some(N::PageUp), Code::PageUp, Standard),
            K::PageDown => (Some(N::PageDown), Code::PageDown, Standard),
            K::Insert => (Some(N::Insert), Code::Insert, Standard),
            K::ShiftLeft => (Some(N::Shift), Code::ShiftLeft, Left),
            K::ShiftRight => (Some(N::Shift), Code::ShiftRight, Right),
            K::CtrlLeft => (Some(N::Control), Code::ControlLeft, Left),
            K::CtrlRight => (Some(N::Control), Code::ControlRight, Right),
            K::AltLeft => (Some(N::Alt), Code::AltLeft, Left),
            K::AltRight => (Some(N::AltGraph), Code::AltRight, Right),
            K::MetaLeft => (Some(N::Meta), Code::MetaLeft, Left),
            K::MetaRight => (Some(N::Meta), Code::MetaRight, Right),
            K::CapsLock => (Some(N::CapsLock), Code::CapsLock, Standard),
            K::NumLock => (Some(N::NumLock), Code::NumLock, Numpad),
            K::ScrollLock => (Some(N::ScrollLock), Code::ScrollLock, Standard),
            K::Sysrq => (Some(N::PrintScreen), Code::PrintScreen, Standard),
            K::Break => (Some(N::Pause), Code::Pause, Standard),
            K::Menu => (Some(N::ContextMenu), Code::ContextMenu, Standard),
            K::Function => (Some(N::Fn), Code::Fn, Standard),
            K::Minus => (None, Code::Minus, Standard),
            K::Equals => (None, Code::Equal, Standard),
            K::LeftBracket => (None, Code::BracketLeft, Standard),
            K::RightBracket => (None, Code::BracketRight, Standard),
            K::Backslash => (None, Code::Backslash, Standard),
            K::Semicolon => (None, Code::Semicolon, Standard),
            K::Apostrophe => (None, Code::Quote, Standard),
            K::Grave => (None, Code::Backquote, Standard),
            K::Comma => (None, Code::Comma, Standard),
            K::Period => (None, Code::Period, Standard),
            K::Slash => (None, Code::Slash, Standard),
            K::NumpadDivide => (None, Code::NumpadDivide, Numpad),
            K::NumpadMultiply => (None, Code::NumpadMultiply, Numpad),
            K::NumpadSubtract => (None, Code::NumpadSubtract, Numpad),
            K::NumpadAdd => (None, Code::NumpadAdd, Numpad),
            K::NumpadDot => (None, Code::NumpadDecimal, Numpad),
            K::NumpadComma => (None, Code::NumpadComma, Numpad),
            K::NumpadEquals => (None, Code::NumpadEqual, Numpad),
            K::NumpadLeftParen => (None, Code::NumpadParenLeft, Numpad),
            K::NumpadRightParen => (None, Code::NumpadParenRight, Numpad),
            K::Cut => (Some(N::Cut), Code::Cut, Standard),
            K::Copy => (Some(N::Copy), Code::Copy, Standard),
            K::Paste => (Some(N::Paste), Code::Paste, Standard),
            _ => (None, Code::Unidentified, Standard),
        };
        (key, code, location)
    }

    fn function_key(f: u32) -> N {
        [
            N::F1,
            N::F2,
            N::F3,
            N::F4,
            N::F5,
            N::F6,
            N::F7,
            N::F8,
            N::F9,
            N::F10,
            N::F11,
            N::F12,
        ][(f as usize - 1).min(11)]
    }
}
