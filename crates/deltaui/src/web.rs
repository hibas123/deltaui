//! Web backend: renders into a `<canvas>` and translates DOM events.
//!
//! - Rendering: the CPU rasterizer (`vello_cpu`) draws the frame, which is copied to a 2D
//!   canvas with `putImageData`. No WebGPU/WebGL required.
//! - Input: pointer, wheel and touch events on the canvas; keyboard, IME (composition
//!   events) and paste go through a hidden `<textarea>`, which also brings up virtual
//!   keyboards on phones.
//! - Scheduling: frames are drawn with `requestAnimationFrame` only when Masonry asks for
//!   it; async wake-ups run on a `setTimeout(0)` tick.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, mpsc};

use deltaui_reactive::{Owner, run_tasks, set_wake_handler};
use imaging_vello_cpu::VelloCpuRenderer;
use masonry::app::{
    RenderRoot, RenderRootOptions, RenderRootSignal, VisualLayerKind, WindowSizePolicy,
};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    ErasedAction, Ime, PointerEvent, ScrollDelta, TextEvent, WidgetId, WindowEvent,
};
use masonry::dpi::{PhysicalPosition, PhysicalSize};
use masonry::imaging::record::{Scene, replay_transformed};
use masonry::imaging::{ImageRenderer as _, Painter};
use masonry::kurbo::{Affine, Rect};
use masonry::peniko::Blob;
use wasm_bindgen::prelude::*;
use wasm_bindgen::{Clamped, JsCast};
use web_sys::{
    CanvasRenderingContext2d, CompositionEvent, Event, HtmlCanvasElement, HtmlElement,
    HtmlTextAreaElement, InputEvent, KeyboardEvent as WebKeyboardEvent,
};

use crate::app::{App, Error};
use crate::bridge;
use crate::theme::{self, theme_with};
use crate::view::View;
use crate::web_a11y::A11yMirror;

const DEFAULT_FONT: &[u8] = include_bytes!("../assets/fonts/Roboto-Regular.ttf");
/// Without a bold face the browser build has nothing to pick for `.bold()` (no system fonts).
#[cfg(feature = "web-bold-font")]
const BOLD_FONT: &[u8] = include_bytes!("../assets/fonts/Roboto-Bold.ttf");

struct Shell {
    root: RenderRoot,
    signals: mpsc::Receiver<RenderRootSignal>,
    canvas: HtmlCanvasElement,
    context: CanvasRenderingContext2d,
    input: HtmlTextAreaElement,
    renderer: Option<VelloCpuRenderer>,
    scale: f64,
    size: PhysicalSize<u32>,
    last_frame: Option<f64>,
    /// Masonry asked for a repaint since the last rendered frame.
    needs_paint: bool,
    a11y: Option<A11yMirror>,
    a11y_enabled: bool,
    /// The GPU renderer, once it is up (`web-gpu` feature); the CPU rasterizer draws until then.
    #[cfg(feature = "web-gpu")]
    gpu: Option<crate::web_gpu::Gpu>,
    /// The canvas the GPU draws into, stacked under the 2D canvas.
    #[cfg(feature = "web-gpu")]
    gpu_canvas: Option<HtmlCanvasElement>,
    _owner: Owner,
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
    static FRAME_SCHEDULED: Cell<bool> = const { Cell::new(false) };
    static TICK_SCHEDULED: Cell<bool> = const { Cell::new(false) };
    static COMPOSING: Cell<bool> = const { Cell::new(false) };
    /// Which GPU renderer is current; a loss reported for an older one (its device being
    /// dropped, say) is ignored.
    #[cfg(feature = "web-gpu")]
    static GPU_GENERATION: Cell<u64> = const { Cell::new(0) };
    /// How many times the GPU has gone away (and been restarted) since it last ran for a while.
    #[cfg(feature = "web-gpu")]
    static GPU_LOSSES: Cell<u32> = const { Cell::new(0) };
    #[cfg(feature = "web-gpu")]
    static GPU_RESTART_PENDING: Cell<bool> = const { Cell::new(false) };
    /// `performance.now()` when the current GPU renderer came up.
    #[cfg(feature = "web-gpu")]
    static GPU_SINCE: Cell<f64> = const { Cell::new(0.0) };
    /// Logs frame times to the console when the URL contains `deltaui-timing`.
    static DEBUG_TIMING: bool = window().location().href().is_ok_and(|h| h.contains("deltaui-timing"));
    /// `deltaui-bench` in the URL: repaints every frame and logs the average cost.
    static BENCH: bool = window().location().href().is_ok_and(|h| h.contains("deltaui-bench"));
    /// (frames, summed paint call ms, summed GPU ms, GPU samples) of the current benchmark window.
    static BENCH_STATS: Cell<(u32, f64, f64, u32)> = const { Cell::new((0, 0.0, 0.0, 0)) };
    /// Summed milliseconds of the current benchmark window: building the scene, and the
    /// renderer call (CPU rasterizing, or encoding and submitting for the GPU).
    static BENCH_STAGES: Cell<(f64, f64)> = const { Cell::new((0.0, 0.0)) };
}

fn with_shell<R>(f: impl FnOnce(&mut Shell) -> R) -> Option<R> {
    SHELL.with(|s| s.borrow_mut().as_mut().map(f))
}

fn window() -> web_sys::Window {
    web_sys::window().expect("no window")
}

fn style(element: &HtmlElement, css: &str) {
    element
        .set_attribute("style", css)
        .expect("failed to set style");
}

fn listen<E: JsCast + 'static>(
    target: &web_sys::EventTarget,
    event: &str,
    passive: bool,
    mut f: impl FnMut(E) + 'static,
) {
    let closure = Closure::<dyn FnMut(Event)>::new(move |e: Event| f(e.unchecked_into::<E>()));
    let options = web_sys::AddEventListenerOptions::new();
    options.set_passive(passive);
    target
        .add_event_listener_with_callback_and_add_event_listener_options(
            event,
            closure.as_ref().unchecked_ref(),
            &options,
        )
        .expect("failed to add event listener");
    // Listeners live as long as the page.
    closure.forget();
}

pub(crate) fn run<V: View>(app: App, root: impl FnOnce() -> V) -> Result<(), Error> {
    console_error_panic_hook::set_once();
    crate::persist::set_app_id(&app.title);
    let document = window()
        .document()
        .ok_or_else(|| Error::new("no document"))?;
    document.set_title(&app.title);

    // --- DOM setup
    let container: HtmlElement = match &app.mount {
        Some(id) => document
            .get_element_by_id(id)
            .ok_or_else(|| Error::new(format!("no element with id {id:?}")))?
            .unchecked_into(),
        None => {
            let html: HtmlElement = document.document_element().unwrap().unchecked_into();
            style(&html, "height:100%;margin:0;padding:0;overflow:hidden;");
            let body = document.body().ok_or_else(|| Error::new("no body"))?;
            style(&body, "height:100%;margin:0;padding:0;overflow:hidden;");
            body
        }
    };
    let canvas: HtmlCanvasElement = document
        .create_element("canvas")
        .map_err(js_err)?
        .unchecked_into();
    style(
        &canvas,
        "display:block;width:100%;height:100%;touch-action:none;outline:none;user-select:none;-webkit-user-select:none;",
    );
    if app.blur {
        // Blur the page behind the (transparent) canvas.
        let _ = canvas.style().set_property("backdrop-filter", "blur(20px)");
        let _ = canvas
            .style()
            .set_property("-webkit-backdrop-filter", "blur(20px)");
    }
    canvas.set_tab_index(-1);
    container.append_child(&canvas).map_err(js_err)?;

    // Off-screen text field for keyboard, IME and paste.
    let input: HtmlTextAreaElement = document
        .create_element("textarea")
        .map_err(js_err)?
        .unchecked_into();
    style(
        &input,
        "position:fixed;left:0;top:0;width:1px;height:1px;opacity:0;border:0;padding:0;resize:none;\
         overflow:hidden;pointer-events:none;caret-color:transparent;font-size:16px;",
    );
    input.set_attribute("autocapitalize", "off").ok();
    input.set_attribute("autocomplete", "off").ok();
    input.set_attribute("spellcheck", "false").ok();
    input.set_attribute("role", "application").ok();
    input.set_attribute("aria-label", &app.title).ok();
    container.append_child(&input).map_err(js_err)?;

    let context: CanvasRenderingContext2d = canvas
        .get_context("2d")
        .map_err(js_err)?
        .ok_or_else(|| Error::new("2d canvas not supported"))?
        .unchecked_into();

    // --- Masonry
    set_wake_handler(schedule_tick);
    // The system's dark mode, now and when it changes.
    if let Ok(Some(query)) = window().match_media("(prefers-color-scheme: dark)") {
        crate::system::report_dark(query.matches());
        listen::<web_sys::Event>(&query, "change", true, move |_| {
            if let Ok(Some(query)) = window().match_media("(prefers-color-scheme: dark)") {
                crate::system::report_dark(query.matches());
            }
        });
    }
    let owner = Owner::new_root();
    let root_widget =
        owner.with(|| crate::window::build_root(crate::window::MAIN_WINDOW, app.size, false, root));
    let root_id = root_widget.id();
    let scale = window().device_pixel_ratio();
    let size = css_size(&canvas, scale);
    let (sender, signals) = mpsc::channel();
    let mut render_root = RenderRoot::new(
        root_widget,
        move |signal| {
            let _ = sender.send(signal);
        },
        RenderRootOptions {
            default_properties: Arc::new(theme::default_properties()),
            use_system_fonts: false,
            size_policy: WindowSizePolicy::User,
            size,
            scale_factor: scale,
            test_font: Some(Blob::new(Arc::new(DEFAULT_FONT))),
        },
    );
    #[cfg(feature = "web-bold-font")]
    crate::fonts::register_font(&mut render_root, BOLD_FONT);
    for font in &app.fonts {
        crate::fonts::register_font(&mut render_root, font);
    }
    // The accessibility tree stays off until a screen reader asks for it (see `web_a11y`).
    render_root.set_focus_fallback(Some(root_id));
    canvas.set_width(size.width);
    canvas.set_height(size.height);

    SHELL.with(|s| {
        *s.borrow_mut() = Some(Shell {
            root: render_root,
            signals,
            canvas: canvas.clone(),
            context,
            input: input.clone(),
            renderer: None,
            scale,
            size,
            last_frame: None,
            needs_paint: true,
            a11y: A11yMirror::new(&document, &container),
            a11y_enabled: false,
            #[cfg(feature = "web-gpu")]
            gpu: None,
            #[cfg(feature = "web-gpu")]
            gpu_canvas: None,
            _owner: owner,
        });
    });
    #[cfg(feature = "web-gpu")]
    start_gpu();

    install_listeners(&canvas, &input);
    install_a11y_listener();
    with_shell(Shell::pump);
    request_frame();
    Ok(())
}

fn js_err(err: JsValue) -> Error {
    Error::new(format!("{err:?}"))
}

fn css_size(canvas: &HtmlCanvasElement, scale: f64) -> PhysicalSize<u32> {
    let rect = canvas.get_bounding_client_rect();
    PhysicalSize::new(
        ((rect.width() * scale).round() as u32).max(1),
        ((rect.height() * scale).round() as u32).max(1),
    )
}

// --- MARK: Scheduling

/// Called by the executor (possibly often); runs async work on the next tick.
fn schedule_tick() {
    if TICK_SCHEDULED.with(|t| t.replace(true)) {
        return;
    }
    let callback = Closure::once_into_js(|| {
        TICK_SCHEDULED.with(|t| t.set(false));
        with_shell(Shell::pump);
    });
    let _ =
        window().set_timeout_with_callback_and_timeout_and_arguments_0(callback.unchecked_ref(), 0);
}

fn request_frame() {
    if FRAME_SCHEDULED.with(|f| f.replace(true)) {
        return;
    }
    let callback = Closure::once_into_js(|timestamp: f64| {
        FRAME_SCHEDULED.with(|f| f.set(false));
        with_shell(|shell| shell.frame(timestamp));
    });
    let _ = window().request_animation_frame(callback.unchecked_ref());
}

/// Adds one frame's stages to the benchmark window (see `BENCH_STAGES`).
fn record_stages(start: f64, render_started: f64) {
    if !BENCH.with(|b| *b) {
        return;
    }
    let now = window().performance().map_or(0.0, |p| p.now());
    BENCH_STAGES.with(|b| {
        let (build, render) = b.get();
        b.set((
            build + (render_started - start),
            render + (now - render_started),
        ));
    });
}

// --- MARK: GPU

/// Starts the GPU renderer in the background: a second canvas goes under the 2D canvas (which
/// keeps receiving the input and draws when the GPU isn't available). Called again, on a fresh
/// canvas, after the GPU was lost.
#[cfg(feature = "web-gpu")]
fn start_gpu() {
    use crate::web_gpu::{self, Choice};
    let choice = Choice::from_url(&window().location().search().unwrap_or_default());
    if choice == Choice::Off {
        return;
    }
    let Some((canvas, size)) = with_shell(|s| (s.canvas.clone(), s.size)) else {
        return;
    };
    let Some(document) = window().document() else {
        return;
    };
    let Some(container) = canvas
        .parent_element()
        .and_then(|p| p.dyn_into::<HtmlElement>().ok())
    else {
        return;
    };
    let Ok(element) = document.create_element("canvas") else {
        return;
    };
    let gpu_canvas: HtmlCanvasElement = element.unchecked_into();
    style(
        &gpu_canvas,
        "position:absolute;left:0;top:0;display:block;width:100%;height:100%;pointer-events:none;",
    );
    gpu_canvas.set_width(size.width.max(1));
    gpu_canvas.set_height(size.height.max(1));
    // The (still empty, so transparent) 2D canvas stays on top for the input.
    let _ = canvas.style().set_property("position", "relative");
    let _ = canvas.style().set_property("z-index", "1");
    let _ = container.style().set_property("position", "relative");
    if container.insert_before(&gpu_canvas, Some(&canvas)).is_err() {
        return;
    }
    let generation = GPU_GENERATION.with(|g| {
        g.set(g.get() + 1);
        g.get()
    });
    // A WebGL context can be taken away at any time.
    let target: &web_sys::EventTarget = gpu_canvas.as_ref();
    listen::<Event>(target, "webglcontextlost", false, move |e| {
        e.prevent_default();
        gpu_lost(generation, "WebGL context lost");
    });
    wasm_bindgen_futures::spawn_local(async move {
        let on_lost = move |reason: String| gpu_lost(generation, &reason);
        match web_gpu::init(gpu_canvas.clone(), choice, size.width, size.height, on_lost).await {
            Ok(gpu) if GPU_GENERATION.with(Cell::get) == generation => {
                web_sys::console::log_1(
                    &format!("deltaui: GPU rendering on {}", gpu.backend).into(),
                );
                // Vello Hybrid can't draw a blurred rounded rectangle (box shadows) and rejects
                // the whole frame: shadows draw an approximation while the GPU renders.
                masonry::properties::set_blurred_shapes_supported(false);
                GPU_SINCE.with(|s| s.set(window().performance().map_or(0.0, |p| p.now())));
                with_shell(|shell| {
                    // After a loss the 2D canvas holds the CPU's last frame, on top of the GPU's.
                    let (w, h) = (f64::from(shell.size.width), f64::from(shell.size.height));
                    shell.context.clear_rect(0.0, 0.0, w, h);
                    shell.gpu = Some(gpu);
                    shell.gpu_canvas = Some(gpu_canvas);
                    shell.needs_paint = true;
                });
                request_frame();
            }
            // Lost again, or replaced, while it was starting.
            Ok(_) => gpu_canvas.remove(),
            Err(err) => {
                web_sys::console::warn_1(
                    &format!("deltaui: no GPU rendering ({err}), using the CPU").into(),
                );
                gpu_canvas.remove();
                // A first start that fails means there is no GPU to use; a restart may be
                // too early, so it is tried again later.
                if GPU_LOSSES.with(Cell::get) > 0 && GPU_GENERATION.with(Cell::get) == generation {
                    schedule_gpu_restart();
                }
            }
        }
    });
}

/// The GPU renderer `generation` went away (a lost device or context): draw on the CPU and
/// start a new one shortly.
#[cfg(feature = "web-gpu")]
fn gpu_lost(generation: u64, reason: &str) {
    if GPU_GENERATION.with(Cell::get) != generation {
        return;
    }
    let reason = reason.to_owned();
    let done = SHELL.with(|s| {
        // Not while the shell is busy (a loss reported from inside a frame is handled there).
        let Ok(mut shell) = s.try_borrow_mut() else {
            return false;
        };
        if let Some(shell) = shell.as_mut() {
            shell.drop_gpu(&reason);
        }
        true
    });
    if done {
        schedule_gpu_restart();
        request_frame();
    } else {
        let again = Closure::once_into_js(move || gpu_lost(generation, &reason));
        window()
            .set_timeout_with_callback_and_timeout_and_arguments_0(again.unchecked_ref(), 0)
            .ok();
    }
}

/// Starts the GPU again after a delay that grows with every loss; after a few it gives up and
/// the CPU keeps drawing.
#[cfg(feature = "web-gpu")]
fn schedule_gpu_restart() {
    const DELAYS_MS: [i32; 5] = [250, 1000, 3000, 10_000, 30_000];
    if GPU_RESTART_PENDING.with(|p| p.replace(true)) {
        return;
    }
    // A GPU that ran for a while before it went away is a new story, not a failing one.
    let now = window().performance().map_or(0.0, |p| p.now());
    if now - GPU_SINCE.with(Cell::get) > 30_000.0 {
        GPU_LOSSES.with(|l| l.set(0));
    }
    let losses = GPU_LOSSES.with(|l| l.replace(l.get() + 1));
    let Some(&delay) = DELAYS_MS.get(losses as usize) else {
        GPU_RESTART_PENDING.with(|p| p.set(false));
        web_sys::console::warn_1(&"deltaui: the GPU keeps going away, staying on the CPU".into());
        return;
    };
    web_sys::console::log_1(&format!("deltaui: restarting the GPU in {delay} ms").into());
    let restart = Closure::once_into_js(|| {
        GPU_RESTART_PENDING.with(|p| p.set(false));
        start_gpu();
    });
    window()
        .set_timeout_with_callback_and_timeout_and_arguments_0(restart.unchecked_ref(), delay)
        .ok();
}

// --- MARK: Shell

impl Shell {
    /// Lets go of the GPU renderer and its canvas; the CPU rasterizer draws from now on.
    #[cfg(feature = "web-gpu")]
    fn drop_gpu(&mut self, reason: &str) {
        web_sys::console::warn_1(&format!("deltaui: GPU rendering lost ({reason})").into());
        // Anything the old renderer still reports is stale.
        GPU_GENERATION.with(|g| g.set(g.get() + 1));
        self.gpu = None;
        if let Some(canvas) = self.gpu_canvas.take() {
            canvas.remove();
        }
        // The CPU rasterizer blurs for real.
        masonry::properties::set_blurred_shapes_supported(true);
        self.needs_paint = true;
    }

    /// Processes signals, dispatches actions, runs tasks and applies widget ops until idle.
    fn pump(&mut self) {
        loop {
            let actions = self.process_signals();
            let had_actions = !actions.is_empty();
            for (action, id) in actions {
                bridge::dispatch_action(id, &*action, &mut self.root);
            }
            run_tasks();
            let had_ops = bridge::has_pending_ops();
            if had_ops {
                bridge::apply_ops(&mut self.root);
                request_frame();
            }
            if !had_actions && !had_ops {
                break;
            }
        }
    }

    fn process_signals(&mut self) -> Vec<(ErasedAction, WidgetId)> {
        let mut actions = Vec::new();
        while let Ok(signal) = self.signals.try_recv() {
            match signal {
                RenderRootSignal::Action(action, id) => actions.push((action, id)),
                RenderRootSignal::RequestRedraw => {
                    self.needs_paint = true;
                    request_frame();
                }
                // Animation ticks don't imply a visual change (e.g. a blinking caret
                // only repaints twice per second).
                RenderRootSignal::RequestAnimFrame => request_frame(),
                RenderRootSignal::SetCursor(cursor) => {
                    let _ = self.canvas.style().set_property("cursor", cursor.name());
                }
                RenderRootSignal::SetTitle(title) => {
                    if let Some(doc) = window().document() {
                        doc.set_title(&title);
                    }
                }
                RenderRootSignal::ClipboardStore(text) => {
                    let _ = window().navigator().clipboard().write_text(&text);
                }
                RenderRootSignal::StartIme => {
                    let _ = self.input.focus();
                }
                RenderRootSignal::EndIme => {}
                RenderRootSignal::ImeMoved(pos, size) => {
                    // Keep the hidden field under the caret so IME popups appear there.
                    let rect = self.canvas.get_bounding_client_rect();
                    let style = self.input.style();
                    let _ = style.set_property("left", &format!("{}px", rect.left() + pos.x));
                    let _ = style
                        .set_property("top", &format!("{}px", rect.top() + pos.y + size.height));
                }
                RenderRootSignal::TakeFocus => {
                    let _ = self.input.focus();
                }
                RenderRootSignal::NewLayer(_, root, pos) => self.root.add_layer(root, pos),
                RenderRootSignal::RemoveLayer(id) => self.root.remove_layer(id),
                RenderRootSignal::RepositionLayer(id, pos) => self.root.reposition_layer(id, pos),
                _ => {}
            }
        }
        actions
    }

    fn frame(&mut self, timestamp: f64) {
        self.resize_if_needed();
        if self.root.needs_anim() {
            let elapsed = self
                .last_frame
                .map_or(0.0, |last| (timestamp - last).max(0.0));
            self.root.handle_window_event(WindowEvent::AnimFrame(
                masonry::util::Duration::from_micros((elapsed * 1000.0) as u64),
            ));
        }
        self.last_frame = Some(timestamp);
        self.pump();
        // Rendering (CPU rasterization) only when something actually changed.
        if std::mem::take(&mut self.needs_paint) || self.root.needs_accessibility() {
            self.paint();
        }
        if BENCH.with(|b| *b) {
            // Draw every frame, whether or not anything changed.
            self.needs_paint = true;
            request_frame();
        } else if self.root.needs_anim() {
            request_frame();
        } else {
            self.last_frame = None;
        }
    }

    fn resize_if_needed(&mut self) {
        let scale = window().device_pixel_ratio();
        if scale != self.scale {
            self.scale = scale;
            self.root.handle_window_event(WindowEvent::Rescale(scale));
            self.needs_paint = true;
        }
        let size = css_size(&self.canvas, scale);
        if size != self.size {
            self.size = size;
            self.canvas.set_width(size.width);
            self.canvas.set_height(size.height);
            self.root.handle_window_event(WindowEvent::Resize(size));
            self.needs_paint = true;
        }
    }

    fn paint(&mut self) {
        let start = window().performance().map(|p| p.now());
        self.paint_inner();
        crate::frames::painted();
        if let (Some(start), Some(perf)) = (start, window().performance()) {
            let elapsed = perf.now() - start;
            if DEBUG_TIMING.with(|d| *d) {
                web_sys::console::log_1(&format!("deltaui frame: {elapsed:.1} ms").into());
            }
            if BENCH.with(|b| *b) {
                BENCH_STATS.with(|b| {
                    let (frames, paint, gpu, samples) = b.get();
                    let (frames, paint) = (frames + 1, paint + elapsed);
                    if frames == 120 {
                        let gpu_avg = if samples > 0 {
                            format!("{:.2} ms", gpu / f64::from(samples))
                        } else {
                            "-".to_string()
                        };
                        let (build, render) = BENCH_STAGES.with(|st| st.replace((0.0, 0.0)));
                        web_sys::console::log_1(
                            &format!(
                                "deltaui bench: {frames} frames, paint call avg {:.2} ms (scene {:.2} + render call {:.2}), gpu frame avg {gpu_avg}",
                                paint / f64::from(frames),
                                build / f64::from(frames),
                                render / f64::from(frames)
                            )
                            .into(),
                        );
                        b.set((0, 0.0, 0.0, 0));
                    } else {
                        b.set((frames, paint, gpu, samples));
                    }
                });
            }
        }
    }

    fn paint_inner(&mut self) {
        let stage_start = window().performance().map_or(0.0, |p| p.now());
        let (layers, access) = self.root.redraw();
        if let (Some(update), Some(a11y)) = (access, self.a11y.as_mut()) {
            let focused = a11y.update(update);
            if self.input.get_attribute("aria-activedescendant").as_deref()
                != Some(focused.as_str())
            {
                let _ = self.input.set_attribute("aria-activedescendant", &focused);
            }
        }
        let (width, height) = (self.size.width, self.size.height);
        let mut scene = Scene::new();
        {
            let mut painter = Painter::new(&mut scene);
            let background = theme_with(|t| t.background);
            painter.fill_rect(
                Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                background,
            );
            for layer in &layers.layers {
                if let VisualLayerKind::Scene(layer_scene) = &layer.kind {
                    // Masonry lays out and paints in logical pixels; the canvas is in device pixels.
                    replay_transformed(
                        layer_scene,
                        &mut scene,
                        Affine::scale(self.scale) * layer.transform,
                    );
                }
            }
        }
        let built = window().performance().map_or(0.0, |p| p.now());
        let render_started = built;
        #[cfg(feature = "web-gpu")]
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.resize(width, height);
            let measure = DEBUG_TIMING.with(|d| *d) || BENCH.with(|b| *b);
            let started = window().performance().map(|p| p.now());
            let on_done = (measure && started.is_some()).then(|| {
                Box::new(move || {
                    let done = window().performance().map_or(0.0, |p| p.now());
                    let took = done - started.unwrap_or(done);
                    if DEBUG_TIMING.with(|d| *d) {
                        web_sys::console::log_1(&format!("deltaui gpu frame: {took:.1} ms").into());
                    }
                    BENCH_STATS.with(|b| {
                        let (frames, paint, gpu, samples) = b.get();
                        b.set((frames, paint, gpu + took, samples + 1));
                    });
                }) as Box<dyn FnOnce() + Send>
            });
            match gpu.render(&mut scene, on_done) {
                Ok(()) => {
                    record_stages(stage_start, render_started);
                    return;
                }
                // Nothing wrong with the GPU: the next frame draws.
                Err(crate::web_gpu::Failure::Skip) => {
                    self.needs_paint = true;
                    request_frame();
                    return;
                }
                // The CPU draws this frame; the GPU is started again in a moment.
                Err(crate::web_gpu::Failure::Lost(reason)) => {
                    self.drop_gpu(&reason);
                    schedule_gpu_restart();
                }
            }
        }
        let renderer = self
            .renderer
            .get_or_insert_with(|| VelloCpuRenderer::new(1, 1));
        let Ok(image) = renderer.render_source(&mut scene, width, height) else {
            web_sys::console::error_1(&"deltaui: rendering failed".into());
            return;
        };
        match web_sys::ImageData::new_with_u8_clamped_array_and_sh(
            Clamped(&image.data),
            image.width,
            image.height,
        ) {
            Ok(data) => {
                let _ = self.context.put_image_data(&data, 0.0, 0.0);
            }
            Err(err) => web_sys::console::error_1(&err),
        }
        record_stages(stage_start, render_started);
    }

    /// Whether a widget handled the event.
    fn pointer(&mut self, mut event: PointerEvent) -> bool {
        // DOM coordinates are relative to the viewport; Masonry wants canvas-relative ones.
        let rect = self.canvas.get_bounding_client_rect();
        let (dx, dy) = (rect.left() * self.scale, rect.top() * self.scale);
        offset_pointer(&mut event, dx, dy);
        let handled = self.root.handle_pointer_event(event).is_handled();
        self.pump();
        handled
    }

    fn text(&mut self, event: TextEvent) {
        self.root.handle_text_event(event);
        self.pump();
    }
}

fn offset_pointer(event: &mut PointerEvent, dx: f64, dy: f64) {
    let shift = |p: &mut PhysicalPosition<f64>| {
        p.x -= dx;
        p.y -= dy;
    };
    match event {
        PointerEvent::Down(e) | PointerEvent::Up(e) => shift(&mut e.state.position),
        PointerEvent::Move(e) => {
            shift(&mut e.current.position);
            e.coalesced.iter_mut().for_each(|s| shift(&mut s.position));
            e.predicted.iter_mut().for_each(|s| shift(&mut s.position));
        }
        PointerEvent::Scroll(e) => {
            shift(&mut e.state.position);
            // DOM wheel deltas point the other way than winit's, which Masonry expects
            // (DOM: positive y = scroll down; winit: positive y = content moves down).
            e.delta = match e.delta {
                ScrollDelta::PixelDelta(p) => {
                    ScrollDelta::PixelDelta(PhysicalPosition::new(-p.x, -p.y))
                }
                ScrollDelta::LineDelta(x, y) => ScrollDelta::LineDelta(-x, -y),
                ScrollDelta::PageDelta(x, y) => ScrollDelta::PageDelta(-x, -y),
            };
        }
        _ => {}
    }
}

// --- MARK: Listeners

/// Native drags out of the page for `drag_out` views (text; in-memory files become
/// downloads in Chromium via `DownloadURL`).
fn install_drag_out(canvas: &HtmlCanvasElement) {
    let target: &web_sys::EventTarget = canvas.as_ref();
    listen::<web_sys::DragEvent>(target, "dragstart", false, |e| {
        let (Some(data), Some(dt)) = (crate::drag_out::armed(), e.data_transfer()) else {
            // The canvas itself isn't draggable content.
            e.prevent_default();
            return;
        };
        dt.set_effect_allowed("copy");
        let mut label = data.text.clone().unwrap_or_default();
        if let Some(text) = &data.text {
            let _ = dt.set_data("text/plain", text);
        }
        if let Some((name, mime, bytes)) = data.contents.first() {
            let array = js_sys::Uint8Array::from(bytes.as_slice());
            let parts = js_sys::Array::of1(&array);
            let options = web_sys::BlobPropertyBag::new();
            options.set_type(mime);
            if let Ok(blob) =
                web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
                && let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob)
            {
                let _ = dt.set_data("DownloadURL", &format!("{mime}:{name}:{url}"));
                let _ = dt.set_data("text/uri-list", &url);
            }
            label = name.clone();
        }
        // Show a small label instead of a picture of the whole canvas.
        if let Some(image) = drag_image(&label) {
            dt.set_drag_image(&image, 0, 0);
        }
    });
    let canvas_end = canvas.clone();
    listen::<web_sys::DragEvent>(target, "dragend", true, move |e| {
        let _ = canvas_end.remove_attribute("draggable");
        let dropped = e
            .data_transfer()
            .is_some_and(|dt| dt.drop_effect() != "none");
        crate::drag_out::disarm(Some(dropped));
        with_shell(Shell::pump);
    });
}

/// An off-screen element used as the drag image.
fn drag_image(label: &str) -> Option<web_sys::Element> {
    let document = window().document()?;
    let element = match document.get_element_by_id("ng-drag-image") {
        Some(element) => element,
        None => {
            let element = document.create_element("div").ok()?;
            element.set_id("ng-drag-image");
            element
                .set_attribute(
                    "style",
                    "position:fixed;top:-1000px;left:0;padding:6px 10px;border-radius:6px;\
                     background:#3b82f6;color:white;font:14px sans-serif;white-space:nowrap;",
                )
                .ok()?;
            document.body()?.append_child(&element).ok()?;
            element
        }
    };
    element.set_text_content(Some(if label.is_empty() { "…" } else { label }));
    Some(element)
}

/// Switches the accessibility tree on and drops the placeholder button.
fn enable_a11y() {
    with_shell(|shell| {
        if shell.a11y_enabled {
            return;
        }
        shell.a11y_enabled = true;
        shell.root.handle_window_event(WindowEvent::EnableAccessTree);
        if let Some(a11y) = &shell.a11y {
            a11y.remove_enable_button();
        }
        shell.needs_paint = true;
        request_frame();
    });
}

/// Screen readers activate mirrored elements with a click; forward it to Masonry.
fn install_a11y_listener() {
    let Some(container) = with_shell(|s| s.a11y.as_ref().map(|a| a.container().clone())).flatten()
    else {
        return;
    };
    let target: &web_sys::EventTarget = container.as_ref();
    // Focus (keyboard, screen reader cursor) and click on the placeholder button turn it on.
    for event in ["focusin", "click"] {
        listen::<Event>(target, event, false, |e| {
            let is_button = e
                .target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                .is_some_and(|el| A11yMirror::is_enable_button(&el.id()));
            if is_button {
                e.prevent_default();
                enable_a11y();
            }
        });
    }
    listen::<Event>(target, "click", false, |e| {
        let Some(element) = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let Some(node) = crate::web_a11y::node_id_of(&element.id()) else {
            return;
        };
        e.prevent_default();
        with_shell(|shell| {
            shell
                .root
                .handle_access_event(masonry::accesskit::ActionRequest {
                    action: masonry::accesskit::Action::Click,
                    target_tree: masonry::accesskit::TreeId::ROOT,
                    target_node: node,
                    data: None,
                });
            shell.pump();
            request_frame();
        });
    });
}

/// Keys that belong to the browser: page zoom (Ctrl +, -, 0), reload (F5, Ctrl+R) and the
/// developer tools (F12, Ctrl+Shift+I/J/C). The app still gets them, but the browser's reaction
/// isn't suppressed.
fn is_browser_key(event: &masonry::core::keyboard::KeyboardEvent) -> bool {
    let action = event.modifiers.ctrl() || event.modifiers.meta();
    match &event.key {
        Key::Named(NamedKey::F5 | NamedKey::F12) => true,
        Key::Character(c) if action => {
            let c = c.to_lowercase();
            matches!(c.as_str(), "+" | "=" | "-" | "_" | "0")
                || (c == "r" && !event.modifiers.shift())
                || (event.modifiers.shift() && matches!(c.as_str(), "i" | "j" | "c"))
        }
        _ => false,
    }
}

fn install_listeners(canvas: &HtmlCanvasElement, input: &HtmlTextAreaElement) {
    let canvas_target: &web_sys::EventTarget = canvas.as_ref();
    for name in [
        "pointerdown",
        "pointermove",
        "pointerup",
        "pointercancel",
        "pointerleave",
        "wheel",
    ] {
        let passive = name != "wheel" && name != "pointerdown";
        let canvas_ref = canvas.clone();
        let input_ref = input.clone();
        listen::<Event>(canvas_target, name, passive, move |e| {
            let scale = window().device_pixel_ratio();
            let opts = ui_events_web::pointer::Options::default().with_scale(scale);
            let Some(event) = ui_events_web::pointer::pointer_event_from_dom_event(&e, &opts)
            else {
                return;
            };
            let kind = e.type_();
            let handled = with_shell(|shell| shell.pointer(event)).unwrap_or(false);
            if kind == "wheel" {
                // The page doesn't scroll under the canvas. Ctrl + wheel (and the trackpad's
                // pinch, which browsers send as one) is the browser's page zoom, unless a
                // widget used it itself (a zoomable image).
                let zoom = e
                    .dyn_ref::<web_sys::WheelEvent>()
                    .is_some_and(|w| w.ctrl_key() || w.meta_key());
                if !zoom || handled {
                    e.prevent_default();
                }
            }
            match kind.as_str() {
                // A press on a `drag_out` view: let the browser start a native drag. That
                // needs the default action of the press, and no pointer capture.
                "pointerdown" if crate::drag_out::is_armed() => {
                    let _ = canvas_ref.set_attribute("draggable", "true");
                    let _ = input_ref.focus();
                }
                "pointerdown" => {
                    if let Some(pe) = e.dyn_ref::<web_sys::PointerEvent>() {
                        let _ = canvas_ref.set_pointer_capture(pe.pointer_id());
                    }
                    // Keep keyboard focus on the hidden field (and avoid focusing the canvas).
                    e.prevent_default();
                    let _ = input_ref.focus();
                }
                "pointerup" => {
                    let _ = canvas_ref.remove_attribute("draggable");
                    crate::drag_out::disarm(None);
                }
                _ => {}
            }
        });
    }
    install_drag_out(canvas);
    listen::<Event>(canvas_target, "contextmenu", false, |e| e.prevent_default());

    // Files dragged in from the OS.
    use crate::window::MAIN_WINDOW;
    listen::<web_sys::DragEvent>(canvas_target, "dragover", false, |e| {
        // Required to allow dropping.
        e.prevent_default();
        if let Some(dt) = e.data_transfer() {
            dt.set_drop_effect("copy");
        }
        crate::files::hover(MAIN_WINDOW, true);
        with_shell(Shell::pump);
    });
    listen::<web_sys::DragEvent>(canvas_target, "dragleave", true, |_| {
        crate::files::hover(MAIN_WINDOW, false);
        with_shell(Shell::pump);
    });
    listen::<web_sys::DragEvent>(canvas_target, "drop", false, |e| {
        e.prevent_default();
        let mut files = Vec::new();
        if let Some(list) = e.data_transfer().and_then(|dt| dt.files()) {
            for i in 0..list.length() {
                if let Some(file) = list.get(i) {
                    files.push(crate::files::DroppedFile::from_web(file));
                }
            }
        }
        crate::files::deliver(MAIN_WINDOW, files);
        with_shell(Shell::pump);
    });

    let input_target: &web_sys::EventTarget = input.as_ref();
    listen::<WebKeyboardEvent>(input_target, "keydown", false, |e| {
        if e.is_composing() || e.key() == "Process" || e.key_code() == 229 {
            return; // Delivered through composition/input events.
        }
        let event = ui_events_web::keyboard::from_web_keydown_event(&e);
        let action_mod = event.modifiers.ctrl() || event.modifiers.meta();
        if let Key::Character(c) = &event.key
            && action_mod
            && c.eq_ignore_ascii_case("v")
        {
            return; // Let the browser fire a `paste` event.
        }
        // The browser's own keys (zoom, reload, the developer tools) are left to it.
        if !is_browser_key(&event) {
            e.prevent_default();
        }
        if let Key::Named(key) = &event.key
            && crate::shortcuts::captured(*key, event.modifiers)
        {
            with_shell(|_| ());
            return;
        }
        with_shell(|shell| shell.text(TextEvent::Keyboard(event)));
    });
    listen::<WebKeyboardEvent>(input_target, "keyup", false, |e| {
        if e.is_composing() {
            return;
        }
        let event = ui_events_web::keyboard::from_web_keyup_event(&e);
        debug_assert_eq!(event.state, KeyState::Up);
        with_shell(|shell| shell.text(TextEvent::Keyboard(event)));
    });
    listen::<CompositionEvent>(input_target, "compositionstart", true, |_| {
        COMPOSING.with(|c| c.set(true));
        with_shell(|shell| shell.text(TextEvent::Ime(Ime::Enabled)));
    });
    listen::<CompositionEvent>(input_target, "compositionupdate", true, |e| {
        let text = e.data().unwrap_or_default();
        let len = text.len();
        with_shell(|shell| shell.text(TextEvent::Ime(Ime::Preedit(text, Some((len, len))))));
    });
    let input_clear = input.clone();
    listen::<CompositionEvent>(input_target, "compositionend", true, move |e| {
        COMPOSING.with(|c| c.set(false));
        let text = e.data().unwrap_or_default();
        input_clear.set_value("");
        with_shell(|shell| {
            shell.text(TextEvent::Ime(Ime::Preedit(String::new(), None)));
            if !text.is_empty() {
                shell.text(TextEvent::Ime(Ime::Commit(text)));
            }
        });
    });
    let input_clear = input.clone();
    listen::<InputEvent>(input_target, "input", true, move |e| {
        // Virtual keyboards often skip keydown and only send `input`.
        if COMPOSING.with(Cell::get) || e.is_composing() {
            return;
        }
        let text = e.data().unwrap_or_default();
        input_clear.set_value("");
        if e.input_type() == "insertText" && !text.is_empty() {
            with_shell(|shell| shell.text(TextEvent::Ime(Ime::Commit(text))));
        }
    });
    listen::<web_sys::ClipboardEvent>(input_target, "paste", false, |e| {
        e.prevent_default();
        let text = e
            .clipboard_data()
            .and_then(|d| d.get_data("text").ok())
            .unwrap_or_default();
        with_shell(|shell| shell.text(TextEvent::ClipboardPaste(text)));
    });

    let win: web_sys::EventTarget = window().unchecked_into();
    listen::<Event>(&win, "resize", true, |_| request_frame());
    listen::<Event>(&win, "focus", true, |_| {
        with_shell(|s| s.text(TextEvent::WindowFocusChange(true)));
    });
    listen::<Event>(&win, "blur", true, |_| {
        with_shell(|s| s.text(TextEvent::WindowFocusChange(false)));
    });
}
