//! The web host: draws into a `<canvas>` with the CPU rasterizer and translates DOM events.
//!
//! Keyboard, IME and paste go through a hidden `<textarea>` (which also brings up virtual
//! keyboards on phones); pointer and wheel events come from the canvas. Frames are drawn with
//! `requestAnimationFrame` when the tree changed, async wake-ups run on a `setTimeout(0)` tick.

use std::cell::{Cell, RefCell};

use crate::render::CpuRenderer;
use deltaui_reactive::{Owner, run_tasks, set_wake_handler};
use imaging::record::Scene;
use ui_events::keyboard::{Key, NamedKey};
use wasm_bindgen::prelude::*;
use wasm_bindgen::{Clamped, JsCast};
use web_sys::{
    CanvasRenderingContext2d, CompositionEvent, Event, HtmlCanvasElement, HtmlElement,
    HtmlFormElement, HtmlInputElement, HtmlTextAreaElement, InputEvent,
    KeyboardEvent as WebKeyboardEvent,
};

use crate::Error;
use crate::app::App;
use crate::input::{self, Mods, PointerEvent};
use crate::tree::*;
use crate::view::View;
use crate::web_a11y::A11yMirror;
use crate::window::{self, WindowHandle};
use taffy::NodeId;

const DEFAULT_FONT: &[u8] = include_bytes!("../assets/fonts/Roboto-Regular.ttf");
/// Without a bold face the browser build has nothing to pick for `.bold()` (no system fonts).
#[cfg(feature = "web-bold-font")]
const BOLD_FONT: &[u8] = include_bytes!("../assets/fonts/Roboto-Bold.ttf");

struct Shell {
    win: WinId,
    handle: WindowHandle,
    canvas: HtmlCanvasElement,
    context: CanvasRenderingContext2d,
    /// The browser field for keys, input methods and pastes: this text area mirrors the
    /// focused text area, or nothing; `line` the focused single-line field.
    input: HtmlTextAreaElement,
    line: HtmlInputElement,
    /// Fields with an autofill hint and passwords, each mirrored all the time, in a form a
    /// password manager can fill.
    form: HtmlFormElement,
    autofill: Vec<(NodeId, HtmlInputElement, u64)>,
    autofill_generation: u64,
    active: Option<Active>,
    renderer: Option<CpuRenderer>,
    /// The pixels of the last CPU frame (kept for their room).
    pixels: Vec<u8>,
    /// The last frame's scene: refilled every frame, so its buffers are reused.
    scene: Scene,
    perf: Option<Box<crate::perf_overlay::Overlay>>,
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

#[cfg(all(feature = "bench-raster", feature = "web-gpu"))]
pub(crate) fn quad_stats() -> (u64, u64, f64) {
    with_shell(|shell| shell.gpu.as_ref().map_or((0, 0, 0.0), |gpu| gpu.quad_stats))
        .unwrap_or_default()
}

#[cfg(all(feature = "bench-raster", feature = "web-gpu"))]
pub(crate) fn quad_fallbacks() -> Vec<(&'static str, u64)> {
    with_shell(|shell| {
        shell.gpu.as_ref().map(|gpu| {
            crate::render::QuadFallback::ALL
                .into_iter()
                .map(|reason| (reason.label(), gpu.quad_fallbacks[reason as usize]))
                .collect()
        })
    })
    .flatten()
    .unwrap_or_default()
}

fn with_shell<R>(f: impl FnOnce(&mut Shell) -> R) -> Option<R> {
    SHELL.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn window_() -> web_sys::Window {
    web_sys::window().expect("no window")
}

fn style(element: &HtmlElement, css: &str) {
    if let Err(error) = element.set_attribute("style", css) {
        tracing::warn!("failed to set style: {error:?}");
    }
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
    if let Err(error) = target.add_event_listener_with_callback_and_add_event_listener_options(
        event,
        closure.as_ref().unchecked_ref(),
        &options,
    ) {
        tracing::warn!("failed to register {event} listener: {error:?}");
        return;
    }
    // Listeners live as long as the page.
    closure.forget();
}

fn js_err(err: JsValue) -> Error {
    Error::new(format!("{err:?}"))
}

pub(crate) fn run<V: View>(app: App, root: impl FnOnce() -> V) -> Result<(), Error> {
    console_error_panic_hook::set_once();
    crate::persist::set_app_id(&app.title);
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(|| Error::new("no document"))?;
    document.set_title(&app.title);

    let container: HtmlElement = match &app.mount {
        Some(id) => document
            .get_element_by_id(id)
            .ok_or_else(|| Error::new(format!("no element with id {id:?}")))?
            .unchecked_into(),
        None => {
            let html: HtmlElement = document
                .document_element()
                .ok_or_else(|| Error::new("no document root"))?
                .unchecked_into();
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
    // The single-line twin of the text area above.
    let line: HtmlInputElement = document
        .create_element("input")
        .map_err(js_err)?
        .unchecked_into();
    style(
        &line,
        "position:fixed;left:0;top:0;width:1px;height:1px;opacity:0;border:0;padding:0;\
         pointer-events:none;caret-color:transparent;font-size:16px;",
    );
    line.set_attribute("aria-hidden", "true").ok();
    container.append_child(&line).map_err(js_err)?;
    install_text_listeners(Field::Line(line.clone()), None);
    // The autofill form: its fields lie over the text fields they mirror, invisible, so a
    // password manager sees a login form and puts its suggestions under them.
    let form: HtmlFormElement = document
        .create_element("form")
        .map_err(js_err)?
        .unchecked_into();
    style(
        &form,
        "position:fixed;left:0;top:0;width:0;height:0;margin:0;",
    );
    form.set_attribute("aria-hidden", "true").ok();
    // Submitting tells the password manager a login happened; the page stays.
    listen::<Event>(&form, "submit", false, |e| e.prevent_default());
    container.append_child(&form).map_err(js_err)?;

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

    if let Ok(Some(query)) = window_().match_media("(prefers-reduced-motion: reduce)") {
        crate::motion::report_reduced_motion(query.matches());
        listen::<Event>(&query, "change", true, move |_| {
            if let Ok(Some(query)) = window_().match_media("(prefers-reduced-motion: reduce)") {
                crate::motion::report_reduced_motion(query.matches());
            }
        });
    }

    if let Ok(Some(query)) = window_().match_media("(prefers-contrast: more)") {
        crate::system::report_high_contrast(query.matches());
        listen::<Event>(&query, "change", true, move |_| {
            if let Ok(Some(query)) = window_().match_media("(prefers-contrast: more)") {
                crate::system::report_high_contrast(query.matches());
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
        owner.with(|| window::build_root(window::MAIN_WINDOW, logical, false, None, root));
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
            line: line.clone(),
            form: form.clone(),
            autofill: Vec::new(),
            autofill_generation: u64::MAX,
            active: None,
            renderer: None,
            pixels: Vec::new(),
            scene: Scene::new(),
            perf: crate::perf_overlay::Overlay::from_env(),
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
    #[cfg(all(feature = "web-gpu", feature = "bench-raster"))]
    crate::web_frame_profile::install();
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
    let search = window_().location().search().unwrap_or_default();
    if search.contains("layers=off") {
        crate::scroll_layer::disable();
    }
    let mut choice = Choice::from_url(&search);
    // Without a choice in the URL, the app's (`App::renderer`).
    if choice == Choice::Auto && crate::app::renderer() == crate::Renderer::Cpu {
        choice = Choice::Off;
    }
    if choice == Choice::Off {
        crate::scroll_layer::disable();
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
        } else {
            crate::scroll_layer::disable();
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

/// A browser field that stands in for a text field: it holds the same text and selection, so
/// the browser's keyboard, input methods, autocorrect and autofill work on the real text.
#[derive(Clone)]
enum Field {
    Area(HtmlTextAreaElement),
    Line(HtmlInputElement),
}

impl Field {
    fn element(&self) -> &HtmlElement {
        match self {
            Field::Area(e) => e,
            Field::Line(e) => e,
        }
    }

    fn value(&self) -> String {
        match self {
            Field::Area(e) => e.value(),
            Field::Line(e) => e.value(),
        }
    }

    fn set_value(&self, v: &str) {
        match self {
            Field::Area(e) => e.set_value(v),
            Field::Line(e) => e.set_value(v),
        }
    }

    /// The selection as (anchor, focus), in UTF-16 units.
    fn selection(&self) -> (u32, u32) {
        let (start, end, dir) = match self {
            Field::Area(e) => (
                e.selection_start().ok().flatten(),
                e.selection_end().ok().flatten(),
                e.selection_direction().ok().flatten(),
            ),
            Field::Line(e) => (
                e.selection_start().ok().flatten(),
                e.selection_end().ok().flatten(),
                e.selection_direction().ok().flatten(),
            ),
        };
        let (start, end) = (start.unwrap_or(0), end.unwrap_or(0));
        if dir.as_deref() == Some("backward") {
            (end, start)
        } else {
            (start, end)
        }
    }

    fn set_selection(&self, anchor: u32, focus: u32) {
        let (start, end, dir) = if focus < anchor {
            (focus, anchor, "backward")
        } else {
            (anchor, focus, "forward")
        };
        let _ = match self {
            Field::Area(e) => e.set_selection_range_with_direction(start, end, dir),
            Field::Line(e) => e.set_selection_range_with_direction(start, end, dir),
        };
    }

    fn same(&self, other: &Field) -> bool {
        let (a, b): (&JsValue, &JsValue) = (self.element().as_ref(), other.element().as_ref());
        a == b
    }

    /// Asks the browser for the keyboard and the help a text field wants.
    fn configure(&self, keyboard: crate::ime::Keyboard, autofill: Option<crate::ime::Autofill>) {
        use crate::ime::{Capitalize, InputKind};
        let el = self.element();
        let mode = match keyboard.kind {
            InputKind::Number => "numeric",
            InputKind::Decimal => "decimal",
            InputKind::Email => "email",
            InputKind::Url => "url",
            InputKind::Phone => "tel",
            InputKind::Search => "search",
            _ => "text",
        };
        let caps = match keyboard.capitalize {
            Capitalize::None => "off",
            Capitalize::Sentences => "sentences",
            Capitalize::Words => "words",
            Capitalize::Characters => "characters",
        };
        let enter = if keyboard.multiline {
            "enter"
        } else if keyboard.kind == InputKind::Search {
            "search"
        } else {
            "done"
        };
        let on = |b: bool| if b { "on" } else { "off" };
        let _ = el.set_attribute("inputmode", mode);
        let _ = el.set_attribute("autocapitalize", caps);
        let _ = el.set_attribute("autocorrect", on(keyboard.autocorrect));
        let _ = el.set_attribute(
            "spellcheck",
            if keyboard.autocorrect {
                "true"
            } else {
                "false"
            },
        );
        let _ = el.set_attribute("enterkeyhint", enter);
        let _ = el.set_attribute("autocomplete", autofill.map_or("off", |a| a.token()));
        if let Field::Line(e) = self {
            // `type=email` and the like have no selection API: the kind goes through `inputmode`.
            e.set_type(if keyboard.password {
                "password"
            } else {
                "text"
            });
        }
    }

    /// No text field has the focus: the field takes keys for shortcuts, without a keyboard.
    fn configure_idle(&self) {
        let _ = self.element().set_attribute("inputmode", "none");
        let _ = self.element().set_attribute("autocomplete", "off");
        self.set_value("");
    }
}

/// The text field a browser field mirrors.
struct Active {
    /// The text field (`None`: no text field has the focus).
    node: Option<NodeId>,
    field: Field,
    /// The field's revision last copied into the browser's.
    revision: u64,
    /// The keyboard the browser's field asks for, and the revision it was looked up at.
    keyboard: Option<crate::ime::Keyboard>,
    keyboard_at: u64,
}

/// Keys, input methods, typing, pastes and autofill in a browser field. `node` is the text field
/// it always mirrors (the autofill form's), or `None` for the shared ones that mirror whichever
/// field has the focus.
fn install_text_listeners(field: Field, node: Option<NodeId>) {
    let target: web_sys::EventTarget = field.element().clone().unchecked_into();
    for up in [false, true] {
        listen::<WebKeyboardEvent>(
            &target,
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
                    // The browser's own keys (zoom, reload, the developer tools) are left to it; the
                    // field's text changes through the app's editor, then is copied back.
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
    listen::<CompositionEvent>(&target, "compositionstart", true, |_| {
        COMPOSING.with(|c| c.set(true))
    });
    listen::<CompositionEvent>(&target, "compositionupdate", true, |e| {
        let text = e.data().unwrap_or_default();
        let len = text.len();
        with_shell(|shell| {
            input::preedit(shell.win, &text, Some((len, len)));
            shell.pump();
        });
    });
    let composed = field.clone();
    listen::<CompositionEvent>(&target, "compositionend", true, move |_| {
        COMPOSING.with(|c| c.set(false));
        with_shell(|shell| {
            // The word is in the browser's field now: it comes over with the rest.
            input::preedit(shell.win, "", None);
            shell.take_field(&composed, node);
            shell.pump();
        });
    });
    let typed = field.clone();
    listen::<InputEvent>(&target, "input", true, move |e| {
        // Typing on an on-screen keyboard, its Backspace, autocorrect, swiped words, autofill:
        // whatever the browser changed in its field becomes an edit of the text field.
        if COMPOSING.with(Cell::get) || e.is_composing() {
            return;
        }
        with_shell(|shell| {
            shell.take_field(&typed, node);
            shell.pump();
        });
    });
    listen::<web_sys::ClipboardEvent>(&target, "paste", false, |e| {
        e.prevent_default();
        let text = e
            .clipboard_data()
            .and_then(|d| d.get_data("text").ok())
            .unwrap_or_default();
        #[cfg(feature = "markdown-editor")]
        if text.is_empty() && paste_picture(&e) {
            return;
        }
        with_shell(|shell| {
            input::commit_text(shell.win, &text);
            shell.pump();
        });
    });
}

/// Hands the picture of a paste to the field that takes pictures; `false` if there is none of
/// both.
#[cfg(feature = "markdown-editor")]
fn paste_picture(e: &web_sys::ClipboardEvent) -> bool {
    let Some(files) = e.clipboard_data().and_then(|d| d.files()) else {
        return false;
    };
    let png = (0..files.length())
        .filter_map(|i| files.get(i))
        .find(|f| f.type_() == "image/png");
    let mut take = None;
    with_shell(|shell| take = input::paste_image_taker(shell.win));
    let (Some(png), Some(take)) = (png, take) else {
        return false;
    };
    wasm_bindgen_futures::spawn_local(async move {
        let Ok(buffer) = wasm_bindgen_futures::JsFuture::from(png.array_buffer()).await else {
            return;
        };
        let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
        if let Some(image) = crate::clipboard::ClipboardImage::from_png(&bytes) {
            take(image);
            with_shell(|shell| shell.pump());
        }
    });
    true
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
        Cursor::ResizeNwse => "nwse-resize",
        Cursor::ResizeNesw => "nesw-resize",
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
        self.needs_paint = true;
    }

    /// Runs async tasks and window ops, then schedules a frame if the tree changed.
    fn pump(&mut self) {
        self.update();
        self.schedule_paint();
    }

    fn schedule_paint(&self) {
        if self.needs_paint {
            request_frame();
        } else {
            crate::frames::wake_idle();
        }
    }

    fn update(&mut self) {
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
        self.needs_paint |= with_tree(|t| t.take_dirty());
        self.needs_paint |= crate::frames::take_requested();
        let cursor = with_tree(|t| t.cursor(self.win));
        if cursor != self.cursor {
            self.cursor = cursor;
            let _ = self
                .canvas
                .style()
                .set_property("cursor", css_cursor(cursor));
        }
        self.apply_ime();
        // The browser field follows keyboard focus, so virtual keyboards come up.
        if input::focused_node(self.win).is_some() {
            self.focus_field();
        }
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
                self.activate(allowed);
            }
            if let Some(a) = req.area {
                // The shared fields lie at the caret, so the input method's candidates open there
                // (the autofill form's lie over their own fields).
                let field = self.active.as_ref().map(|a| a.field.clone());
                if let Some(field) = field.filter(|f| self.is_shared(f)) {
                    let at = self.canvas.get_bounding_client_rect();
                    let style = field.element().style();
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
        self.sync_autofill();
        self.sync_active();
    }

    fn is_shared(&self, field: &Field) -> bool {
        field.same(&Field::Area(self.input.clone())) || field.same(&Field::Line(self.line.clone()))
    }

    /// A text field gained (`true`) or lost the focus: the browser field that stands in for it
    /// takes the browser's focus, with the keyboard the field asks for.
    fn activate(&mut self, on: bool) {
        let bridge = on
            .then(|| input::focused_node(self.win))
            .flatten()
            .and_then(input::text_bridge);
        let field = match &bridge {
            Some((node, b)) => {
                let keyboard = (b.keyboard)();
                let own = self
                    .autofill
                    .iter()
                    .find(|(n, _, _)| n == node)
                    .map(|(_, e, _)| Field::Line(e.clone()));
                let field = own.unwrap_or_else(|| {
                    if keyboard.multiline {
                        Field::Area(self.input.clone())
                    } else {
                        Field::Line(self.line.clone())
                    }
                });
                field.configure(keyboard, b.autofill);
                field
            }
            None => {
                let field = Field::Area(self.input.clone());
                field.configure_idle();
                field
            }
        };
        let had_focus = window_()
            .document()
            .and_then(|d| d.active_element())
            .is_some_and(|el| {
                let el: &JsValue = el.as_ref();
                [
                    JsValue::from(self.input.clone()),
                    JsValue::from(self.line.clone()),
                ]
                .iter()
                .chain(self.autofill.iter().map(|(_, e, _)| e.as_ref()))
                .any(|f| f == el)
            });
        let changed = self.active.as_ref().is_none_or(|a| !a.field.same(&field));
        if changed && had_focus {
            let _ = field.element().focus();
        }
        self.active = Some(Active {
            node: bridge.map(|(n, _)| n),
            field,
            revision: u64::MAX,
            keyboard: None,
            keyboard_at: u64::MAX,
        });
    }

    /// Gives the browser's focus to the field that stands in for the focused text field (a
    /// press: the on-screen keyboard only comes up for a focus during a user's gesture).
    fn focus_field(&self) {
        match &self.active {
            Some(a) => {
                let _ = a.field.element().focus();
            }
            None => {
                let _ = self.input.focus();
            }
        }
    }

    /// Copies the focused text field's text and selection into the browser field, when they
    /// changed (not while the browser composes a word in it).
    fn sync_active(&mut self) {
        if COMPOSING.with(Cell::get) {
            return;
        }
        let Some(active) = &mut self.active else {
            return;
        };
        let Some((_, bridge)) = active.node.and_then(input::text_bridge) else {
            return;
        };
        let revision = bridge.revision.get();
        // The caret may have gone into code or out of it, also by what was typed in the browser's
        // field.
        if active.keyboard_at != revision {
            active.keyboard_at = revision;
            let keyboard = (bridge.keyboard)();
            if active.keyboard.replace(keyboard) != Some(keyboard) {
                active.field.configure(keyboard, bridge.autofill);
            }
        }
        if revision == active.revision {
            return;
        }
        active.revision = revision;
        let text = (bridge.text)();
        if active.field.value() != text {
            active.field.set_value(&text);
        }
        let (anchor, focus) = (bridge.selection)();
        active.field.set_selection(
            input::byte_to_utf16(&text, anchor),
            input::byte_to_utf16(&text, focus),
        );
    }

    /// What the browser changed in one of its fields: typing, an on-screen keyboard's
    /// Backspace, autocorrect, a composed word, autofill. `node` is the text field the browser
    /// field always mirrors, `None` for the shared ones.
    fn take_field(&mut self, field: &Field, node: Option<NodeId>) {
        let node = node.or_else(|| {
            self.active
                .as_ref()
                .filter(|a| a.field.same(field))
                .and_then(|a| a.node)
        });
        let value = field.value();
        let Some(node) = node else {
            // No text field has the focus: whatever arrived goes to the window as typed text.
            if !value.is_empty() {
                field.set_value("");
                input::commit_text(self.win, &value);
            }
            return;
        };
        input::mirror_input(node, &value, field.selection());
        // The field took the text as it is: no need to write it back (which would disturb the
        // browser's own state of the word, its autocorrect and composing).
        if let Some((_, bridge)) = input::text_bridge(node)
            && (bridge.text)() == value
        {
            let revision = bridge.revision.get();
            if let Some(a) = self.active.as_mut().filter(|a| a.node == Some(node)) {
                a.revision = revision;
            }
            if let Some(entry) = self.autofill.iter_mut().find(|(n, _, _)| *n == node) {
                entry.2 = revision;
            }
        }
    }

    /// Keeps a browser field for each text field with an autofill hint or a password, inside
    /// a form, over the field it mirrors, with its text: a password manager sees a login form,
    /// fills it and offers to save what was typed.
    fn sync_autofill(&mut self) {
        let generation = input::text_bridge_generation();
        if generation != self.autofill_generation {
            self.autofill_generation = generation;
            let fields = input::autofill_fields();
            // Fields that are gone.
            self.autofill.retain(|(node, el, _)| {
                let keep = fields.iter().any(|(n, _)| n == node);
                if !keep {
                    el.remove();
                }
                keep
            });
            for (node, bridge) in fields {
                if self.autofill.iter().any(|(n, _, _)| *n == node) {
                    continue;
                }
                let Some(el) = window_()
                    .document()
                    .and_then(|d| d.create_element("input").ok())
                    .map(|e| e.unchecked_into::<HtmlInputElement>())
                else {
                    continue;
                };
                style(
                    &el,
                    "position:fixed;opacity:0;border:0;padding:0;margin:0;\
                     pointer-events:none;caret-color:transparent;font-size:16px;",
                );
                let field = Field::Line(el.clone());
                field.configure((bridge.keyboard)(), bridge.autofill);
                if let Some(autofill) = bridge.autofill {
                    let _ = el.set_attribute("name", autofill.token());
                }
                let _ = self.form.append_child(&el);
                install_text_listeners(field, Some(node));
                self.autofill.push((node, el, u64::MAX));
            }
        }
        if self.autofill.is_empty() {
            return;
        }
        let at = self.canvas.get_bounding_client_rect();
        let composing = COMPOSING.with(Cell::get);
        for (node, el, seen) in &mut self.autofill {
            let Some((_, bridge)) = input::text_bridge(*node) else {
                continue;
            };
            let shown = with_tree(|t| t.exists(*node) && t.visible(*node));
            let rect = crate::view::rect_of(*node).filter(|r| shown && r.area() > 0.0);
            // Hidden fields stay out of the form, so a password manager sees only what is shown.
            let _ = el
                .style()
                .set_property("display", if rect.is_some() { "block" } else { "none" });
            if let Some(r) = rect {
                let s = el.style();
                let px = |v: f64| format!("{v:.1}px");
                let _ = s.set_property("left", &px(at.left() + r.x0));
                let _ = s.set_property("top", &px(at.top() + r.y0));
                let _ = s.set_property("width", &px(r.width().max(1.0)));
                let _ = s.set_property("height", &px(r.height().max(1.0)));
            }
            let revision = bridge.revision.get();
            let active = self.active.as_ref().is_some_and(|a| a.node == Some(*node));
            // The focused one is kept by `sync_active`, with its selection.
            if revision != *seen && !active && !composing {
                *seen = revision;
                let text = (bridge.text)();
                if el.value() != text {
                    el.set_value(&text);
                }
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
        #[cfg(all(feature = "web-gpu", feature = "bench-raster"))]
        let _frame_profile = crate::web_frame_profile::Span::frame();
        let frame_start = window_().performance().map_or(0.0, |p| p.now());
        self.resize_if_needed();
        self.update();
        if !std::mem::take(&mut self.needs_paint) && !BENCH.with(|b| *b) {
            self.schedule_paint();
            return;
        }
        let gliding = crate::tree::prepare_frame(self.win);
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
                    false,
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
        let mut scene = std::mem::take(&mut self.scene);
        let (moving, preload) = with_tree(|t| {
            #[cfg(all(feature = "bench-raster", feature = "web-gpu"))]
            {
                t.raster_cache.collect_fractional =
                    self.gpu.as_ref().is_some_and(|gpu| gpu.fractional);
                t.raster_cache.paint_fractional_images =
                    self.gpu.as_ref().is_some_and(|gpu| gpu.single_pass);
            }
            {
                #[cfg(all(feature = "web-gpu", feature = "bench-raster"))]
                let _scene_profile =
                    crate::web_frame_profile::Span::start(crate::web_frame_profile::Phase::Scene);
                t.frame_into(self.win, scale, &mut scene);
            }
            t.take_dirty();
            (t.in_motion(), t.raster_cache.take_upload(self.win))
        });
        if let Some(perf) = &mut self.perf {
            #[cfg(feature = "web-gpu")]
            let gpu = self.gpu.is_some();
            #[cfg(not(feature = "web-gpu"))]
            let gpu = false;
            perf.paint(&mut scene, scale, (0.0, 0.0), gpu);
        }
        self.scene_ms = window_().performance().map_or(0.0, |p| p.now()) - frame_start;
        #[cfg(feature = "web-gpu")]
        if let (Some(gpu), Some(image)) = (self.gpu.as_mut(), preload) {
            gpu.preload_image(&image);
        }
        #[cfg(feature = "web-gpu")]
        match self.gpu.as_mut() {
            Some(gpu) => gpu.sync_layers(self.win),
            None => with_tree(|t| t.scroll_layers.give_up(self.win)),
        }
        #[cfg(not(feature = "web-gpu"))]
        with_tree(|t| t.scroll_layers.give_up(self.win));
        #[cfg(not(feature = "web-gpu"))]
        let _ = preload;
        if self.present(&mut scene, w, h)
            && let Some(perf) = &mut self.perf
            && let Some(clock) = window_().performance()
        {
            perf.record(
                self.scene_ms,
                (clock.now() - frame_start - self.scene_ms).max(0.0),
            );
        }
        self.scene = scene;
        self.needs_paint |= moving || gliding;
        self.needs_paint |= crate::frames::take_requested();
        self.schedule_paint();
    }

    /// Draws the frame's scene on the GPU, or on the CPU into the canvas.
    fn present(&mut self, scene: &mut Scene, w: u32, h: u32) -> bool {
        #[cfg(all(feature = "web-gpu", feature = "bench-raster"))]
        let _present_profile =
            crate::web_frame_profile::Span::start(crate::web_frame_profile::Phase::Present);
        #[cfg(feature = "web-gpu")]
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.resize(w, h);
            match gpu.render(scene, None) {
                Ok(()) => {
                    #[cfg(feature = "bench-raster")]
                    crate::web_frame_profile::presented();
                    crate::frames::painted();
                    return true;
                }
                // Nothing wrong with the GPU: the next frame draws.
                Err(crate::web_gpu::Failure::Skip) => {
                    self.needs_paint = true;
                    return false;
                }
                // The CPU draws this frame; the GPU is started again in a moment.
                Err(crate::web_gpu::Failure::Lost(reason)) => {
                    self.drop_gpu(&reason);
                    schedule_gpu_restart();
                }
            }
        }
        let renderer = self.renderer.get_or_insert_with(CpuRenderer::new);
        let (w, h) = (w.max(1), h.max(1));
        let submitted = match renderer.render_into(scene, w, h, &mut self.pixels) {
            Ok(()) => match web_sys::ImageData::new_with_u8_clamped_array_and_sh(
                Clamped(&self.pixels),
                w,
                h,
            ) {
                Ok(data) => self.context.put_image_data(&data, 0.0, 0.0).is_ok(),
                Err(err) => {
                    web_sys::console::error_1(&err);
                    false
                }
            },
            Err(_) => {
                web_sys::console::error_1(&"deltaui: rendering failed".into());
                false
            }
        };
        crate::frames::painted();
        submitted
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
            shell.needs_paint = true;
            shell.pump();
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
                    with_shell(|shell| shell.focus_field());
                }
                // A tap focuses a text field on release: its browser field takes the focus
                // during the gesture, so the on-screen keyboard comes up.
                "pointerup" if e.pointer_type() != "mouse" => {
                    let _ = canvas_ref.remove_attribute("draggable");
                    crate::drag_out::disarm(None);
                    with_shell(|shell| shell.focus_field());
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
            // A wheel's notch is a line, or a whole number of pixels of 40 and more (Chrome sends
            // 100 or 120); a touchpad sends smaller or fractional steps, which stay as they are.
            let notched = e.delta_mode() != 0
                || ((dx.abs() >= 40.0 || dy.abs() >= 40.0)
                    && dx.fract() == 0.0
                    && dy.fract() == 0.0);
            let handled = if notched {
                input::wheel_notched(shell.win, x, y, dx, dy)
            } else {
                input::wheel(shell.win, x, y, dx, dy)
            };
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

    install_text_listeners(Field::Area(input.clone()), None);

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
