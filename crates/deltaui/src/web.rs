//! The web host: draws into a `<canvas>` with the CPU rasterizer and translates DOM events.
//!
//! Keyboard, IME and paste go through a hidden `<textarea>` (which also brings up virtual
//! keyboards on phones); pointer and wheel events come from the canvas. Frames are drawn with
//! `requestAnimationFrame` when the tree changed, async wake-ups run on a `setTimeout(0)` tick.

use std::cell::{Cell, RefCell};

use deltaui_reactive::{Owner, run_tasks, set_wake_handler};
use imaging::ImageRenderer as _;
use imaging::record::Scene;
use imaging_vello_cpu::VelloCpuRenderer;
use kurbo::Affine;
use ui_events::keyboard::{Key, NamedKey};
use wasm_bindgen::prelude::*;
use wasm_bindgen::{Clamped, JsCast};
use web_sys::{
    CanvasRenderingContext2d, CompositionEvent, Event, HtmlCanvasElement, HtmlElement,
    HtmlTextAreaElement, InputEvent, KeyboardEvent as WebKeyboardEvent,
};

use crate::Error;
use crate::app::App;
use crate::input::{self, Mods, PointerEvent};
use crate::tree::*;
use crate::view::View;
use crate::web_a11y::A11yMirror;
use crate::window::{self, WindowHandle};

const DEFAULT_FONT: &[u8] = include_bytes!("../assets/fonts/Roboto-Regular.ttf");
/// Without a bold face the browser build has nothing to pick for `.bold()` (no system fonts).
#[cfg(feature = "web-bold-font")]
const BOLD_FONT: &[u8] = include_bytes!("../assets/fonts/Roboto-Bold.ttf");

struct Shell {
    win: WinId,
    handle: WindowHandle,
    canvas: HtmlCanvasElement,
    context: CanvasRenderingContext2d,
    input: HtmlTextAreaElement,
    renderer: Option<VelloCpuRenderer>,
    scale: f64,
    size: (u32, u32),
    cursor: Cursor,
    /// The accessibility tree for screen readers, off until one asks for it.
    a11y: Option<A11yMirror>,
    a11y_enabled: bool,
    /// Benchmark mode: how long building the last frame's scene took (ms).
    scene_ms: f64,
    /// The GPU renderer, once it is up (`web-gpu` feature); the CPU rasterizer draws until then.
    #[cfg(feature = "web-gpu")]
    gpu: Option<crate::web_gpu::Gpu>,
    /// The canvas the GPU draws into, stacked under the 2D canvas.
    #[cfg(feature = "web-gpu")]
    gpu_canvas: Option<HtmlCanvasElement>,
    needs_paint: bool,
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
}

fn with_shell<R>(f: impl FnOnce(&mut Shell) -> R) -> Option<R> {
    SHELL.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn window_() -> web_sys::Window {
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

fn js_err(err: JsValue) -> Error {
    Error::new(format!("{err:?}"))
}

pub(crate) fn run<V: View>(app: App, root: impl FnOnce() -> V) -> Result<(), Error> {
    console_error_panic_hook::set_once();
    crate::persist::set_app_id(&app.title);
    let document = window_()
        .document()
        .ok_or_else(|| Error::new("no document"))?;
    document.set_title(&app.title);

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
    // No keyboard until a text field has the focus (`Shell::apply_ime`).
    input.set_attribute("inputmode", "none").ok();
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

    set_wake_handler(schedule_tick);
    if let Ok(Some(query)) = window_().match_media("(prefers-color-scheme: dark)") {
        crate::system::report_dark(query.matches());
        listen::<Event>(&query, "change", true, move |_| {
            if let Ok(Some(query)) = window_().match_media("(prefers-color-scheme: dark)") {
                crate::system::report_dark(query.matches());
            }
        });
    }

    // The browser has no system fonts: the bundled ones, then the app's.
    crate::text::register_font(DEFAULT_FONT);
    crate::text::register_symbol_fonts();
    #[cfg(feature = "web-bold-font")]
    crate::text::register_font(BOLD_FONT);
    for font in &app.fonts {
        crate::text::register_font(font.clone());
    }

    let owner = Owner::new_root();
    crate::app::init_theme_sync();
    let scale = window_().device_pixel_ratio();
    let size = css_size(&canvas, scale);
    let logical = (f64::from(size.0) / scale, f64::from(size.1) / scale);
    let (element, handle) =
        owner.with(|| window::build_root(window::MAIN_WINDOW, logical, false, root));
    let bg = crate::theme::theme_peek(|t| t.background);
    let win = with_tree(|t| {
        t.new_window(
            element.id(),
            (logical.0 as f32, logical.1 as f32),
            scale,
            bg,
        )
    });
    window::register(window::MAIN_WINDOW, win);
    handle.report_resized(kurbo::Size::new(logical.0, logical.1), scale);
    canvas.set_width(size.0);
    canvas.set_height(size.1);

    SHELL.with(|s| {
        *s.borrow_mut() = Some(Shell {
            win,
            handle,
            canvas: canvas.clone(),
            context,
            input: input.clone(),
            renderer: None,
            scale,
            size,
            cursor: Cursor::Default,
            a11y: A11yMirror::new(&document, &container),
            a11y_enabled: false,
            scene_ms: 0.0,
            #[cfg(feature = "web-gpu")]
            gpu: None,
            #[cfg(feature = "web-gpu")]
            gpu_canvas: None,
            needs_paint: true,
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

fn css_size(canvas: &HtmlCanvasElement, scale: f64) -> (u32, u32) {
    let rect = canvas.get_bounding_client_rect();
    (
        ((rect.width() * scale).round() as u32).max(1),
        ((rect.height() * scale).round() as u32).max(1),
    )
}

// --- Scheduling

/// Called by the executor (possibly often); runs async work on the next tick.
fn schedule_tick() {
    if TICK_SCHEDULED.with(|t| t.replace(true)) {
        return;
    }
    let callback = Closure::once_into_js(|| {
        TICK_SCHEDULED.with(|t| t.set(false));
        with_shell(Shell::pump);
    });
    let _ = window_()
        .set_timeout_with_callback_and_timeout_and_arguments_0(callback.unchecked_ref(), 0);
}

thread_local! {
    /// `deltaui-bench` in the URL: repaints every frame and logs the average cost (see
    /// `scripts/perf.py`).
    static BENCH: bool = window_().location().href().is_ok_and(|h| h.contains("deltaui-bench"));
    /// (frames, summed paint ms, summed scene ms) of the current benchmark window.
    static BENCH_STATS: std::cell::Cell<(u32, f64, f64)> = const { std::cell::Cell::new((0, 0.0, 0.0)) };
}

fn request_frame() {
    if FRAME_SCHEDULED.with(|f| f.replace(true)) {
        return;
    }
    let callback = Closure::once_into_js(|_: f64| {
        FRAME_SCHEDULED.with(|f| f.set(false));
        with_shell(Shell::frame);
    });
    let _ = window_().request_animation_frame(callback.unchecked_ref());
}

// --- GPU

/// Starts the GPU renderer in the background: a second canvas goes under the 2D canvas (which
/// keeps receiving the input and draws when the GPU isn't available). Called again, on a fresh
/// canvas, after the GPU was lost.
#[cfg(feature = "web-gpu")]
fn start_gpu() {
    use crate::web_gpu::{self, Choice};
    let mut choice = Choice::from_url(&window_().location().search().unwrap_or_default());
    // Without a choice in the URL, the app's (`App::renderer`).
    if choice == Choice::Auto && crate::app::renderer() == crate::Renderer::Cpu {
        choice = Choice::Off;
    }
    if choice == Choice::Off {
        return;
    }
    let Some(size) = with_shell(|s| s.size) else {
        return;
    };
    let generation = GPU_GENERATION.with(|g| {
        g.set(g.get() + 1);
        g.get()
    });
    // A canvas keeps the kind of context it first got for good, and a browser that has WebGPU
    // but no adapter would hand it to WebGPU before WebGL gets a try: so with no choice made,
    // every API gets a canvas of its own, one after the other.
    let order: Vec<Choice> = if choice == Choice::Auto {
        vec![Choice::WebGpu, Choice::WebGl]
    } else {
        vec![choice]
    };
    wasm_bindgen_futures::spawn_local(async move {
        let mut last_error = String::new();
        for api in order {
            if GPU_GENERATION.with(Cell::get) != generation {
                return;
            }
            let Some(gpu_canvas) = new_gpu_canvas(generation, size) else {
                return;
            };
            let on_lost = move |reason: String| gpu_lost(generation, &reason);
            match web_gpu::init(gpu_canvas.clone(), api, size.0, size.1, on_lost).await {
                Ok(gpu) if GPU_GENERATION.with(Cell::get) == generation => {
                    web_sys::console::log_1(
                        &format!("deltaui: GPU rendering on {}", gpu.backend).into(),
                    );
                    // Vello Hybrid can't draw a blurred rounded rectangle (box shadows) and
                    // rejects the whole frame: shadows draw an approximation while the GPU renders.
                    crate::properties::set_blurred_shapes_supported(false);
                    GPU_SINCE.with(|s| s.set(window_().performance().map_or(0.0, |p| p.now())));
                    with_shell(|shell| {
                        // After a loss the 2D canvas holds the CPU's last frame, on top of the GPU's.
                        let (w, h) = (f64::from(shell.size.0), f64::from(shell.size.1));
                        shell.context.clear_rect(0.0, 0.0, w, h);
                        shell.gpu = Some(gpu);
                        shell.gpu_canvas = Some(gpu_canvas);
                        shell.needs_paint = true;
                    });
                    request_frame();
                    return;
                }
                // Lost again, or replaced, while it was starting.
                Ok(_) => {
                    gpu_canvas.remove();
                    return;
                }
                Err(err) => {
                    gpu_canvas.remove();
                    last_error = format!("{api:?}: {err}");
                    web_sys::console::warn_1(
                        &format!("deltaui: no GPU rendering on {api:?} ({err})").into(),
                    );
                }
            }
        }
        web_sys::console::warn_1(
            &format!("deltaui: no GPU rendering ({last_error}), using the CPU").into(),
        );
        // A first start that fails means there is no GPU to use; a restart may be too early,
        // so it is tried again later.
        if GPU_LOSSES.with(Cell::get) > 0 && GPU_GENERATION.with(Cell::get) == generation {
            schedule_gpu_restart();
        }
    });
}

/// A canvas for the GPU, stacked under the (transparent) 2D canvas that takes the input.
#[cfg(feature = "web-gpu")]
fn new_gpu_canvas(generation: u64, size: (u32, u32)) -> Option<HtmlCanvasElement> {
    let canvas = with_shell(|s| s.canvas.clone())?;
    let document = window_().document()?;
    let container = canvas
        .parent_element()
        .and_then(|p| p.dyn_into::<HtmlElement>().ok())?;
    let element = document.create_element("canvas").ok()?;
    let gpu_canvas: HtmlCanvasElement = element.unchecked_into();
    style(
        &gpu_canvas,
        "position:absolute;left:0;top:0;display:block;width:100%;height:100%;pointer-events:none;",
    );
    gpu_canvas.set_width(size.0.max(1));
    gpu_canvas.set_height(size.1.max(1));
    // The (still empty, so transparent) 2D canvas stays on top for the input.
    let _ = canvas.style().set_property("position", "relative");
    let _ = canvas.style().set_property("z-index", "1");
    let _ = container.style().set_property("position", "relative");
    container.insert_before(&gpu_canvas, Some(&canvas)).ok()?;
    // A WebGL context can be taken away at any time.
    let target: &web_sys::EventTarget = gpu_canvas.as_ref();
    listen::<Event>(target, "webglcontextlost", false, move |e| {
        e.prevent_default();
        gpu_lost(generation, "WebGL context lost");
    });
    Some(gpu_canvas)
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
        window_()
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
    let now = window_().performance().map_or(0.0, |p| p.now());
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
    window_()
        .set_timeout_with_callback_and_timeout_and_arguments_0(restart.unchecked_ref(), delay)
        .ok();
}

fn css_cursor(c: Cursor) -> &'static str {
    match c {
        Cursor::Default => "default",
        Cursor::Pointer => "pointer",
        Cursor::Text => "text",
        Cursor::Grab => "grab",
        Cursor::Grabbing => "grabbing",
        Cursor::ResizeH => "col-resize",
        Cursor::ResizeV => "row-resize",
        Cursor::Move => "move",
        Cursor::NotAllowed => "not-allowed",
        Cursor::Crosshair => "crosshair",
    }
}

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
        crate::properties::set_blurred_shapes_supported(true);
        self.needs_paint = true;
    }

    /// Runs async tasks and window ops, then schedules a frame if the tree changed.
    fn pump(&mut self) {
        run_tasks();
        for op in window::take_ops() {
            match op {
                window::WindowOp::SetTitle(k, t) if k == window::MAIN_WINDOW => {
                    if let Some(doc) = window_().document() {
                        doc.set_title(&t);
                    }
                }
                _ => {}
            }
        }
        run_tasks();
        if with_tree(|t| t.take_dirty()) || crate::frames::take_requested() {
            with_tree(|t| t.take_dirty());
            request_frame();
        } else {
            crate::frames::wake_idle();
        }
        let cursor = with_tree(|t| t.cursor(self.win));
        if cursor != self.cursor {
            self.cursor = cursor;
            let _ = self
                .canvas
                .style()
                .set_property("cursor", css_cursor(cursor));
        }
        // The hidden field follows keyboard focus, so virtual keyboards come up.
        if input::focused_node(self.win).is_some() {
            let _ = self.input.focus();
        }
        self.apply_ime();
    }

    /// What the focused field asked of the input method: the keyboard only for text fields
    /// (`inputmode`), and the hidden field at the caret, so the browser opens the candidates of
    /// a Chinese or Japanese input method there.
    fn apply_ime(&mut self) {
        for (win, req) in crate::ime::take_requests() {
            if win != self.win {
                continue;
            }
            if let Some(allowed) = req.allowed {
                let mode = if allowed { "text" } else { "none" };
                let _ = self.input.set_attribute("inputmode", mode);
            }
            if let Some(a) = req.area {
                let at = self.canvas.get_bounding_client_rect();
                let style = self.input.style();
                let px = |v: f64| format!("{v:.1}px");
                let _ = style.set_property("left", &px(at.left() + a.x0));
                let _ = style.set_property("top", &px(at.top() + a.y0));
                let _ = style.set_property("height", &px(a.height().max(1.0)));
                let _ = style.set_property("line-height", &px(a.height().max(1.0)));
                // Below 16 px iOS zooms the page into the field.
                let size = req.font_size.unwrap_or(16.0).max(16.0);
                let _ = style.set_property("font-size", &px(size as f64));
            }
        }
    }

    fn resize_if_needed(&mut self) {
        let scale = window_().device_pixel_ratio();
        let size = css_size(&self.canvas, scale);
        if size != self.size || scale != self.scale {
            self.size = size;
            self.scale = scale;
            self.canvas.set_width(size.0);
            self.canvas.set_height(size.1);
            self.needs_paint = true;
            let logical = (f64::from(size.0) / scale, f64::from(size.1) / scale);
            with_tree(|t| t.resize(self.win, (logical.0 as f32, logical.1 as f32), scale));
            self.handle
                .report_resized(kurbo::Size::new(logical.0, logical.1), scale);
        }
    }

    fn frame(&mut self) {
        let start = window_().performance().map_or(0.0, |p| p.now());
        self.frame_inner();
        if BENCH.with(|b| *b) {
            let total = window_().performance().map_or(0.0, |p| p.now()) - start;
            let scene = self.scene_ms.min(total);
            BENCH_STATS.with(|b| {
                let (frames, paint, build) = b.get();
                let (frames, paint, build) = (frames + 1, paint + total, build + scene);
                if frames == 120 {
                    let n = f64::from(frames);
                    web_sys::console::log_1(
                        &format!(
                            "deltaui bench: {frames} frames, paint call avg {:.2} ms (scene {:.2} + render call {:.2}), gpu frame avg -",
                            paint / n,
                            build / n,
                            (paint - build) / n
                        )
                        .into(),
                    );
                    b.set((0, 0.0, 0.0));
                } else {
                    b.set((frames, paint, build));
                }
            });
            // Repaint every frame while benchmarking.
            request_frame();
        }
    }

    fn frame_inner(&mut self) {
        let frame_start = window_().performance().map_or(0.0, |p| p.now());
        self.resize_if_needed();
        self.pump();
        crate::tree::settle(self.win);
        if self.a11y_enabled
            && let Some(a11y) = self.a11y.as_mut()
        {
            let update = with_tree(|t| {
                crate::a11y::tree_update(
                    t,
                    self.win,
                    &self
                        .canvas
                        .owner_document()
                        .map(|d| d.title())
                        .unwrap_or_default(),
                )
            });
            let focused = a11y.update(update);
            if self.input.get_attribute("aria-activedescendant").as_deref()
                != Some(focused.as_str())
            {
                let _ = self.input.set_attribute("aria-activedescendant", &focused);
            }
        }
        let (w, h) = self.size;
        let scale = self.scale;
        let mut scene = with_tree(|t| {
            let logical = t.frame(self.win);
            t.take_dirty();
            if scale == 1.0 {
                logical
            } else {
                let mut s = Scene::new();
                s.append_transformed(&logical, Affine::scale(scale));
                s
            }
        });
        self.scene_ms = window_().performance().map_or(0.0, |p| p.now()) - frame_start;
        #[cfg(feature = "web-gpu")]
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.resize(w, h);
            match gpu.render(&mut scene, None) {
                Ok(()) => {
                    crate::frames::painted();
                    return;
                }
                // Nothing wrong with the GPU: the next frame draws.
                Err(crate::web_gpu::Failure::Skip) => {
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
        match renderer.render_source(&mut scene, w, h) {
            Ok(image) => match web_sys::ImageData::new_with_u8_clamped_array_and_sh(
                Clamped(&image.data),
                image.width,
                image.height,
            ) {
                Ok(data) => {
                    let _ = self.context.put_image_data(&data, 0.0, 0.0);
                }
                Err(err) => web_sys::console::error_1(&err),
            },
            Err(_) => web_sys::console::error_1(&"deltaui: rendering failed".into()),
        }
        crate::frames::painted();
        if crate::frames::take_requested() {
            request_frame();
        }
    }
}

// --- Accessibility

/// Switches the accessibility tree on and drops the placeholder button.
fn enable_a11y() {
    with_shell(|shell| {
        if shell.a11y_enabled {
            return;
        }
        shell.a11y_enabled = true;
        if let Some(a11y) = &shell.a11y {
            a11y.remove_enable_button();
        }
        shell.needs_paint = true;
        request_frame();
    });
}

/// Screen readers activate mirrored elements with a click; forward it to the node.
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
            crate::a11y::do_action(
                shell.win,
                &accesskit::ActionRequest {
                    action: accesskit::Action::Click,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: node,
                    data: None,
                },
            );
            shell.pump();
            request_frame();
        });
    });
}

// --- Listeners

fn mods_of(e: &web_sys::MouseEvent) -> Mods {
    Mods {
        shift: e.shift_key(),
        ctrl: e.ctrl_key(),
        alt: e.alt_key(),
        meta: e.meta_key(),
    }
}

/// Keys that belong to the browser: page zoom, reload and the developer tools.
fn is_browser_key(event: &ui_events::keyboard::KeyboardEvent) -> bool {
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

fn install_drag_out(canvas: &HtmlCanvasElement) {
    let target: &web_sys::EventTarget = canvas.as_ref();
    listen::<web_sys::DragEvent>(target, "dragstart", false, |e| {
        let (Some(data), Some(dt)) = (crate::drag_out::armed(), e.data_transfer()) else {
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
    let document = window_().document()?;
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

fn install_listeners(canvas: &HtmlCanvasElement, input: &HtmlTextAreaElement) {
    let canvas_target: &web_sys::EventTarget = canvas.as_ref();
    for name in [
        "pointerdown",
        "pointermove",
        "pointerup",
        "pointercancel",
        "pointerleave",
    ] {
        let canvas_ref = canvas.clone();
        let input_ref = input.clone();
        listen::<web_sys::PointerEvent>(canvas_target, name, name != "pointerdown", move |e| {
            let rect = canvas_ref.get_bounding_client_rect();
            let (x, y) = (
                f64::from(e.client_x()) - rect.left(),
                f64::from(e.client_y()) - rect.top(),
            );
            let kind = e.type_();
            let phase = match kind.as_str() {
                "pointerdown" => Phase::Down,
                "pointerup" => Phase::Up,
                "pointercancel" => Phase::Cancel,
                _ => Phase::Move,
            };
            let leave = kind == "pointerleave";
            let button = match e.button() {
                0 | -1 => 0u8,
                1 => 1,
                2 => 2,
                _ => 3,
            };
            let ev = PointerEvent {
                phase,
                x: if leave { -1.0 } else { x },
                y: if leave { -1.0 } else { y },
                button: if matches!(phase, Phase::Down | Phase::Up) {
                    button
                } else {
                    0
                },
                touch: e.pointer_type() == "touch",
                id: e.pointer_id().max(1) as u64,
                mods: mods_of(&e),
                time_ns: (e.time_stamp() * 1e6) as u64,
            };
            with_shell(|shell| {
                input::pointer(shell.win, ev);
                shell.pump();
            });
            match kind.as_str() {
                // A press on a `drag_out` view: let the browser start a native drag. That
                // needs the default action of the press, and no pointer capture.
                "pointerdown" if crate::drag_out::is_armed() => {
                    let _ = canvas_ref.set_attribute("draggable", "true");
                    let _ = input_ref.focus();
                }
                "pointerdown" => {
                    let _ = canvas_ref.set_pointer_capture(e.pointer_id());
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
    let canvas_ref = canvas.clone();
    listen::<web_sys::WheelEvent>(canvas_target, "wheel", false, move |e| {
        let rect = canvas_ref.get_bounding_client_rect();
        let (x, y) = (
            f64::from(e.client_x()) - rect.left(),
            f64::from(e.client_y()) - rect.top(),
        );
        let (line, page) = crate::theme::theme_peek(|t| t.wheel_steps());
        let unit = match e.delta_mode() {
            1 => line,
            2 => page,
            _ => 1.0,
        };
        let (dx, dy) = (e.delta_x() * unit, e.delta_y() * unit);
        let mods = mods_of(&e);
        let handled = with_shell(|shell| {
            input::set_mods(mods);
            let handled = input::wheel(shell.win, x, y, dx, dy);
            shell.pump();
            handled
        })
        .unwrap_or(false);
        // The page doesn't scroll under the canvas. Ctrl + wheel (and the trackpad's pinch,
        // which browsers send as one) is the browser's page zoom, unless a widget used it.
        if !(e.ctrl_key() || e.meta_key()) || handled {
            e.prevent_default();
        }
    });
    install_drag_out(canvas);
    listen::<Event>(canvas_target, "contextmenu", false, |e| e.prevent_default());

    // Files dragged in from the OS.
    use crate::window::MAIN_WINDOW;
    listen::<web_sys::DragEvent>(canvas_target, "dragover", false, |e| {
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
    for up in [false, true] {
        listen::<WebKeyboardEvent>(
            input_target,
            if up { "keyup" } else { "keydown" },
            false,
            move |e| {
                if e.is_composing() || e.key() == "Process" || e.key_code() == 229 {
                    return; // Delivered through composition/input events.
                }
                let event = if up {
                    ui_events_web::keyboard::from_web_keyup_event(&e)
                } else {
                    ui_events_web::keyboard::from_web_keydown_event(&e)
                };
                if !up {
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
                }
                with_shell(|shell| {
                    input::key(shell.win, &event);
                    shell.pump();
                });
            },
        );
    }
    listen::<CompositionEvent>(input_target, "compositionstart", true, |_| {
        COMPOSING.with(|c| c.set(true))
    });
    listen::<CompositionEvent>(input_target, "compositionupdate", true, |e| {
        let text = e.data().unwrap_or_default();
        let len = text.len();
        with_shell(|shell| {
            input::preedit(shell.win, &text, Some((len, len)));
            shell.pump();
        });
    });
    let input_clear = input.clone();
    listen::<CompositionEvent>(input_target, "compositionend", true, move |e| {
        COMPOSING.with(|c| c.set(false));
        let text = e.data().unwrap_or_default();
        input_clear.set_value("");
        with_shell(|shell| {
            input::preedit(shell.win, "", None);
            if !text.is_empty() {
                input::commit_text(shell.win, &text);
            }
            shell.pump();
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
            with_shell(|shell| {
                input::commit_text(shell.win, &text);
                shell.pump();
            });
        }
    });
    listen::<web_sys::ClipboardEvent>(input_target, "paste", false, |e| {
        e.prevent_default();
        let text = e
            .clipboard_data()
            .and_then(|d| d.get_data("text").ok())
            .unwrap_or_default();
        with_shell(|shell| {
            input::commit_text(shell.win, &text);
            shell.pump();
        });
    });

    let win: web_sys::EventTarget = window_().unchecked_into();
    listen::<Event>(&win, "resize", true, |_| request_frame());
    // The canvas fills its container, which can change size without the window doing so
    // (a sidebar opening, a flex layout around a mounted app): draw a frame when it does.
    let observer = Closure::<dyn FnMut(js_sys::Array)>::new(|_| request_frame());
    if let Ok(ro) = web_sys::ResizeObserver::new(observer.as_ref().unchecked_ref()) {
        ro.observe(canvas);
        // Lives as long as the page, like the listeners.
        std::mem::forget(ro);
    }
    observer.forget();
    listen::<Event>(&win, "focus", true, |_| {
        with_shell(|s| s.handle.report_focus(true));
    });
    listen::<Event>(&win, "blur", true, |_| {
        with_shell(|s| s.handle.report_focus(false));
    });
}
