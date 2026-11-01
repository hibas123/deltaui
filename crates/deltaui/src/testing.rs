//! Headless testing: build a view, simulate input, inspect widgets and render to PNG.
//!
//! ```ignore
//! let mut h = Harness::new(|| counter());
//! h.click(plus_button_id);
//! assert_eq!(h.text_of(label_id), "Count: 1");
//! h.render().save("counter.png").unwrap();
//! ```

use std::collections::VecDeque;
use std::sync::{Arc, mpsc};

use deltaui_reactive::{Owner, has_blocking_work, has_pending_work, run_tasks};
use image::RgbaImage;
use imaging_vello_cpu::VelloCpuRenderer;
use masonry::accesskit::{Action, ActionRequest};
use masonry::app::{
    RenderRoot, RenderRootOptions, RenderRootSignal, VisualLayerKind, WindowSizePolicy,
};
use masonry::core::keyboard::{Code, Key, KeyState, NamedKey};
use masonry::core::{
    ErasedAction, Ime, KeyboardEvent, Modifiers, NewWidget, PointerButtonEvent, PointerEvent,
    PointerId, PointerInfo, PointerState, PointerType, PointerUpdate, TextEvent, Widget, WidgetId,
    WidgetRef, WindowEvent,
};
use masonry::dpi::{PhysicalPosition, PhysicalSize};
use masonry::imaging::record::{Scene, replay_transformed};
use masonry::imaging::{ImageRenderer as _, Painter};
use masonry::kurbo::{Point, Rect};
use masonry::peniko::Blob;
use masonry::widgets::{Label, TextInput};

use crate::bridge::{self, MultiTree, RootSet};
use crate::shortcuts::AppRoot;
use crate::theme;
use crate::view::View;
use crate::window::{self, MAIN_WINDOW, WindowKey, WindowOp};

/// Records a measurement for `scripts/perf.py`: when `DELTAUI_PERF_JSON` names a file, one JSON
/// line `{"name", "value", "unit"}` is appended to it (otherwise this does nothing). The name is
/// prefixed with the running test's name, so equal labels in different tests stay apart.
pub fn record_metric(name: &str, value: f64, unit: &str) {
    use std::io::Write as _;
    let Some(path) = std::env::var_os("DELTAUI_PERF_JSON") else {
        return;
    };
    let escape = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let thread = std::thread::current();
    let test = thread.name().filter(|n| *n != "main").unwrap_or_default();
    let name = if test.is_empty() {
        escape(name)
    } else {
        format!("{}/{}", escape(test), escape(name))
    };
    let line = format!(
        "{{\"name\":\"{name}\",\"value\":{value},\"unit\":\"{}\"}}\n",
        escape(unit)
    );
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        // One write per line: parallel tests append to the same file.
        let _ = file.write_all(line.as_bytes());
    }
}

const MOUSE: PointerInfo = PointerInfo {
    pointer_id: Some(PointerId::PRIMARY),
    persistent_device_id: None,
    pointer_type: PointerType::Mouse,
};

/// A window without a window: drives a view like the real app does.
///
/// Additional windows opened with [`window`](crate::window()) are simulated too; input and
/// inspection always target the *active* window (see [`Harness::switch_to_window`]).
pub struct Harness {
    /// The active window.
    root: RenderRoot,
    signals: mpsc::Receiver<RenderRootSignal>,
    key: WindowKey,
    title: String,
    size: PhysicalSize<u32>,
    /// All other open windows.
    others: Vec<HarnessWindow>,
    exited: bool,
    actions: VecDeque<(ErasedAction, WidgetId)>,
    owner: Owner,
    mouse: PointerState,
    renderer: Option<VelloCpuRenderer>,
}

struct HarnessWindow {
    key: WindowKey,
    title: String,
    size: PhysicalSize<u32>,
    root: RenderRoot,
    signals: mpsc::Receiver<RenderRootSignal>,
}

/// All windows of a harness as one [`WidgetTree`](bridge::WidgetTree).
struct HarnessRoots<'a> {
    active: &'a mut RenderRoot,
    others: &'a mut [HarnessWindow],
}

impl RootSet for HarnessRoots<'_> {
    fn len(&self) -> usize {
        1 + self.others.len()
    }

    fn root(&mut self, index: usize) -> &mut RenderRoot {
        match index {
            0 => self.active,
            i => &mut self.others[i - 1].root,
        }
    }
}

fn new_render_root(
    root_widget: NewWidget<AppRoot>,
    size: PhysicalSize<u32>,
) -> (RenderRoot, mpsc::Receiver<RenderRootSignal>) {
    let root_id = root_widget.id();
    let (sender, signals) = mpsc::channel();
    let mut root = RenderRoot::new(
        root_widget,
        move |signal| {
            let _ = sender.send(signal);
        },
        RenderRootOptions {
            default_properties: Arc::new(theme::default_properties()),
            use_system_fonts: false,
            size_policy: WindowSizePolicy::User,
            size,
            scale_factor: 1.0,
            // A bundled font keeps rendering identical across machines.
            test_font: Some(Blob::new(Arc::new(masonry::testing::ROBOTO))),
        },
    );
    root.handle_window_event(WindowEvent::EnableAccessTree);
    root.set_focus_fallback(Some(root_id));
    (root, signals)
}

thread_local! {
    /// The mouse cursor the app asked for last.
    static CURSOR: std::cell::Cell<masonry::core::CursorIcon> =
        const { std::cell::Cell::new(masonry::core::CursorIcon::Default) };
}

fn handle_signal(
    root: &mut RenderRoot,
    signal: RenderRootSignal,
    actions: &mut VecDeque<(ErasedAction, WidgetId)>,
) {
    match signal {
        RenderRootSignal::Action(action, id) => actions.push_back((action, id)),
        RenderRootSignal::NewLayer(_, layer, pos) => root.add_layer(layer, pos),
        RenderRootSignal::RemoveLayer(id) => root.remove_layer(id),
        RenderRootSignal::RepositionLayer(id, pos) => root.reposition_layer(id, pos),
        RenderRootSignal::SetCursor(icon) => CURSOR.set(icon),
        // Like a real host: cut and copy in text fields reach the clipboard.
        RenderRootSignal::ClipboardStore(text) => crate::clipboard::write_text(text),
        _ => {}
    }
}

impl Harness {
    /// Builds `view` in a 480×400 window.
    pub fn new<V: View>(view: impl FnOnce() -> V) -> Self {
        Self::with_size(480, 400, view)
    }

    /// Builds `view` in a window of `width` × `height` px.
    pub fn with_size<V: View>(width: u32, height: u32, view: impl FnOnce() -> V) -> Self {
        crate::persist::use_memory_backend();
        let owner = Owner::new_root();
        let root_widget = owner
            .with(|| window::build_root(MAIN_WINDOW, (width as f64, height as f64), false, view));
        let size = PhysicalSize::new(width, height);
        let (root, signals) = new_render_root(root_widget, size);
        let mut harness = Self {
            root,
            signals,
            key: MAIN_WINDOW,
            title: "main".into(),
            size,
            others: Vec::new(),
            exited: false,
            actions: VecDeque::new(),
            owner,
            mouse: PointerState::default(),
            renderer: None,
        };
        harness.pump();
        harness.root.redraw();
        harness
    }

    /// Routes actions to handlers, runs async tasks and applies widget updates until idle.
    pub fn pump(&mut self) {
        loop {
            self.process_signals();
            let mut progressed = false;
            while let Some((action, id)) = self.actions.pop_front() {
                bridge::dispatch_action(id, &*action, &mut self.tree());
                progressed = true;
            }
            run_tasks();
            if window::has_pending_ops() {
                self.apply_window_ops();
                progressed = true;
            }
            if bridge::has_pending_ops() {
                bridge::apply_ops(&mut self.tree());
                progressed = true;
            }
            self.process_signals();
            if !progressed && self.actions.is_empty() && !has_pending_work() {
                break;
            }
        }
    }

    /// Like [`pump`](Self::pump), but also waits for [`unblock`](deltaui_reactive::unblock)ed
    /// functions that are still running and handles their results.
    pub fn pump_settled(&mut self) {
        loop {
            // Asked first: a job that ends in between has queued its result by then.
            let blocking = has_blocking_work();
            self.pump();
            if !blocking {
                break;
            }
            std::thread::yield_now();
        }
    }

    /// Like [`pump`](Self::pump), but keeps going until `condition` holds (for async work
    /// that finishes on other threads). Panics after `timeout`.
    #[track_caller]
    pub fn pump_until(
        &mut self,
        timeout: std::time::Duration,
        mut condition: impl FnMut(&mut Self) -> bool,
    ) {
        let start = std::time::Instant::now();
        loop {
            self.pump();
            if condition(self) {
                return;
            }
            assert!(
                start.elapsed() < timeout,
                "condition not met within {timeout:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn process_signals(&mut self) {
        while let Ok(signal) = self.signals.try_recv() {
            handle_signal(&mut self.root, signal, &mut self.actions);
        }
        for window in &mut self.others {
            while let Ok(signal) = window.signals.try_recv() {
                handle_signal(&mut window.root, signal, &mut self.actions);
            }
        }
    }

    fn tree(&mut self) -> MultiTree<HarnessRoots<'_>> {
        MultiTree(HarnessRoots {
            active: &mut self.root,
            others: &mut self.others,
        })
    }

    fn apply_window_ops(&mut self) {
        for op in window::take_ops() {
            match op {
                WindowOp::Open {
                    key,
                    title,
                    size,
                    root,
                    ..
                } => {
                    let size = PhysicalSize::new(size.0 as u32, size.1 as u32);
                    let (root, signals) = new_render_root(*root, size);
                    self.others.push(HarnessWindow {
                        key,
                        title,
                        size,
                        root,
                        signals,
                    });
                }
                WindowOp::Close(MAIN_WINDOW) => self.exited = true,
                WindowOp::Close(key) => {
                    if self.key == key {
                        self.activate(MAIN_WINDOW);
                    }
                    self.others.retain(|w| w.key != key);
                }
                WindowOp::SetSize(key, size) => {
                    let size = PhysicalSize::new(size.width as u32, size.height as u32);
                    if self.key == key {
                        self.size = size;
                        self.root.handle_window_event(WindowEvent::Resize(size));
                    } else if let Some(w) = self.others.iter_mut().find(|w| w.key == key) {
                        w.size = size;
                        w.root.handle_window_event(WindowEvent::Resize(size));
                    }
                }
                WindowOp::SetMaximized(key, maximized) => {
                    if let Some(handle) = window::handle_of(key) {
                        handle.report_maximized(maximized);
                    }
                }
                WindowOp::SetPosition(key, position) => {
                    if let Some(handle) = window::handle_of(key) {
                        handle.report_position(Some(position));
                    }
                }
                // Not observable without a real window manager.
                WindowOp::SetMinSize(..)
                | WindowOp::SetMaxSize(..)
                | WindowOp::Minimize(..)
                | WindowOp::Focus(..)
                | WindowOp::SetBlur(..)
                | WindowOp::SetResizable(..) => {}
                WindowOp::SetTitle(key, title) => {
                    if self.key == key {
                        self.title = title;
                    } else if let Some(w) = self.others.iter_mut().find(|w| w.key == key) {
                        w.title = title;
                    }
                }
            }
        }
    }

    /// Makes the window `key` the active one (swaps it with the current one).
    fn activate(&mut self, key: WindowKey) {
        if self.key == key {
            return;
        }
        let index = self
            .others
            .iter()
            .position(|w| w.key == key)
            .expect("no such window");
        let other = &mut self.others[index];
        std::mem::swap(&mut self.root, &mut other.root);
        std::mem::swap(&mut self.signals, &mut other.signals);
        std::mem::swap(&mut self.key, &mut other.key);
        std::mem::swap(&mut self.title, &mut other.title);
        std::mem::swap(&mut self.size, &mut other.size);
    }

    /// Distinct property stacks created for custom styles; identical styles share one.
    pub fn shared_style_stacks(&self) -> usize {
        theme::shared_stack_count()
    }

    // --- MARK: Windows

    /// Titles of all open windows, the active one first.
    pub fn window_titles(&self) -> Vec<String> {
        std::iter::once(self.title.clone())
            .chain(self.others.iter().map(|w| w.title.clone()))
            .collect()
    }

    /// Makes the window with `title` the target of input, inspection and rendering.
    /// The main window is called `"main"`.
    #[track_caller]
    pub fn switch_to_window(&mut self, title: &str) {
        let key = if self.title == title {
            self.key
        } else {
            self.others
                .iter()
                .find(|w| w.title == title)
                .unwrap_or_else(|| {
                    panic!(
                        "no window titled {title:?}; open: {:?}",
                        self.window_titles()
                    )
                })
                .key
        };
        self.activate(key);
    }

    /// Simulates the OS close button of the active window.
    pub fn close_active_window(&mut self) {
        let key = self.key;
        if key == MAIN_WINDOW {
            self.exited = true;
        } else if !window::request_close(key) {
            self.activate(MAIN_WINDOW);
            self.others.retain(|w| w.key != key);
        }
        self.pump();
    }

    /// `true` once the main window was closed (the app would have quit).
    pub fn has_exited(&self) -> bool {
        self.exited
    }

    /// Adds a monospace font, like [`App::monospace_font`](crate::App::monospace_font).
    pub fn register_monospace_font(&mut self, data: &'static [u8]) {
        crate::fonts::mark_monospace(data);
        self.register_font(data);
    }

    /// Adds a font, like [`App::font`](crate::App::font).
    pub fn register_font(&mut self, data: &'static [u8]) {
        crate::fonts::register_font(&mut self.root, data);
        self.pump();
    }

    // --- MARK: Input

    /// Moves the mouse to `pos` (window coordinates).
    pub fn mouse_move(&mut self, pos: impl Into<Point>) {
        let pos = pos.into();
        self.mouse.position = PhysicalPosition::new(pos.x, pos.y);
        self.root
            .handle_pointer_event(PointerEvent::Move(PointerUpdate {
                pointer: MOUSE,
                current: self.mouse.clone(),
                coalesced: vec![],
                predicted: vec![],
            }));
        self.pump();
    }

    /// The mouse cursor the app currently asks for.
    pub fn cursor(&self) -> masonry::core::CursorIcon {
        CURSOR.get()
    }

    /// Moves the mouse to the center of widget `id`.
    #[track_caller]
    pub fn hover(&mut self, id: WidgetId) {
        self.root.redraw();
        let center = {
            let widget = self.widget(id);
            widget.ctx().window_transform() * widget.ctx().border_box().center()
        };
        self.mouse_move(center);
    }

    /// Presses the (primary) mouse button at the current position.
    pub fn mouse_down(&mut self) {
        self.root
            .handle_pointer_event(PointerEvent::Down(PointerButtonEvent {
                pointer: MOUSE,
                button: None,
                state: self.mouse.clone(),
            }));
        self.pump();
    }

    /// Releases the mouse button.
    pub fn mouse_up(&mut self) {
        self.root
            .handle_pointer_event(PointerEvent::Up(PointerButtonEvent {
                pointer: MOUSE,
                button: None,
                state: self.mouse.clone(),
            }));
        self.pump();
    }

    /// Right-clicks the center of widget `id` (opens context menus).
    #[track_caller]
    pub fn right_click(&mut self, id: WidgetId) {
        self.hover(id);
        self.press_secondary();
    }

    /// Right-clicks at a window position.
    pub fn right_click_at(&mut self, pos: impl Into<Point>) {
        self.mouse_move(pos);
        self.press_secondary();
    }

    fn press_secondary(&mut self) {
        for down in [true, false] {
            let event = PointerButtonEvent {
                pointer: MOUSE,
                button: Some(masonry::core::PointerButton::Secondary),
                state: self.mouse.clone(),
            };
            self.root.handle_pointer_event(if down {
                PointerEvent::Down(event)
            } else {
                PointerEvent::Up(event)
            });
            self.pump();
        }
    }

    /// The widget with keyboard focus in the active window.
    pub fn focused(&self) -> Option<WidgetId> {
        self.root.focused_widget()
    }

    /// Drags with the mouse from `from` to `to` in `steps` moves (window coordinates).
    pub fn drag(&mut self, from: impl Into<Point>, to: impl Into<Point>, steps: usize) {
        let (from, to) = (from.into(), to.into());
        self.mouse_move(from);
        self.mouse_down();
        for i in 1..=steps.max(1) {
            let t = i as f64 / steps.max(1) as f64;
            self.mouse_move(from.lerp(to, t));
        }
        self.mouse_up();
    }

    fn touch_info(finger: u64) -> PointerInfo {
        PointerInfo {
            pointer_id: PointerId::new(finger + 100),
            persistent_device_id: None,
            pointer_type: PointerType::Touch,
        }
    }

    fn touch_state(pos: Point, pressed: bool) -> PointerState {
        let mut state = PointerState {
            position: PhysicalPosition::new(pos.x, pos.y),
            count: 1,
            ..PointerState::default()
        };
        if pressed {
            state.buttons.insert(masonry::core::PointerButton::Primary);
        }
        state
    }

    /// Pretends the system switched to dark (or light) mode.
    pub fn set_system_dark(&mut self, dark: bool) {
        crate::system::report_dark(dark);
        self.pump();
    }

    /// Pretends the user changed the system's font size setting.
    pub fn set_system_font_scale(&mut self, scale: f64) {
        crate::system::report_font_scale(scale);
        self.pump();
    }

    /// Puts finger `finger` down at `pos` (window coordinates).
    pub fn touch_down(&mut self, finger: u64, pos: impl Into<Point>) {
        self.root
            .handle_pointer_event(PointerEvent::Down(PointerButtonEvent {
                pointer: Self::touch_info(finger),
                button: Some(masonry::core::PointerButton::Primary),
                state: Self::touch_state(pos.into(), true),
            }));
        self.pump();
    }

    /// Moves finger `finger` to `pos`.
    pub fn touch_move(&mut self, finger: u64, pos: impl Into<Point>) {
        self.root
            .handle_pointer_event(PointerEvent::Move(PointerUpdate {
                pointer: Self::touch_info(finger),
                current: Self::touch_state(pos.into(), true),
                coalesced: vec![],
                predicted: vec![],
            }));
        self.pump();
    }

    /// Lifts finger `finger` at `pos`.
    pub fn touch_up(&mut self, finger: u64, pos: impl Into<Point>) {
        self.root
            .handle_pointer_event(PointerEvent::Up(PointerButtonEvent {
                pointer: Self::touch_info(finger),
                button: Some(masonry::core::PointerButton::Primary),
                state: Self::touch_state(pos.into(), false),
            }));
        self.pump();
    }

    /// A touchpad pinch at the mouse position (`delta` > 0 zooms in).
    pub fn touchpad_pinch(&mut self, delta: f32) {
        self.root
            .handle_pointer_event(PointerEvent::Gesture(masonry::core::PointerGestureEvent {
                pointer: MOUSE,
                gesture: masonry::core::PointerGesture::Pinch(delta),
                state: self.mouse.clone(),
            }));
        self.pump();
    }

    /// Scrolls the mouse wheel with modifier keys held (e.g. Ctrl + wheel to zoom).
    pub fn scroll_wheel_with(&mut self, dx: f64, dy: f64, modifiers: Modifiers) {
        let mut state = self.mouse.clone();
        state.modifiers = modifiers;
        self.root
            .handle_pointer_event(PointerEvent::Scroll(masonry::core::PointerScrollEvent {
                pointer: MOUSE,
                delta: masonry::core::ScrollDelta::PixelDelta(PhysicalPosition::new(dx, dy)),
                state,
            }));
        self.pump();
    }

    /// Scrolls the mouse wheel by `(dx, dy)` pixels at the current mouse position.
    pub fn scroll_wheel(&mut self, dx: f64, dy: f64) {
        self.root
            .handle_pointer_event(PointerEvent::Scroll(masonry::core::PointerScrollEvent {
                pointer: MOUSE,
                delta: masonry::core::ScrollDelta::PixelDelta(PhysicalPosition::new(dx, dy)),
                state: self.mouse.clone(),
            }));
        self.pump();
    }

    /// Moves the mouse onto widget `id` and clicks it.
    #[track_caller]
    pub fn click(&mut self, id: WidgetId) {
        self.hover(id);
        self.mouse_down();
        self.mouse_up();
    }

    /// Clicks the center of widget `id` while holding `modifiers` (e.g. Ctrl, Shift).
    #[track_caller]
    pub fn click_with(&mut self, id: WidgetId, modifiers: Modifiers) {
        self.mouse.modifiers = modifiers;
        self.click(id);
        self.mouse.modifiers = Modifiers::empty();
    }

    /// Double-clicks the center of widget `id` (the second click has a click count of 2).
    #[track_caller]
    pub fn double_click(&mut self, id: WidgetId) {
        self.click(id);
        self.mouse.count = 2;
        self.mouse_down();
        self.mouse_up();
        self.mouse.count = 1;
    }

    /// Moves the mouse to the window position `pos` and clicks. For widgets that draw their own
    /// content (the node editor, charts), where there is no child widget to click.
    pub fn click_at(&mut self, pos: impl Into<Point>) {
        self.mouse_move(pos);
        self.mouse_down();
        self.mouse_up();
    }

    /// Double-clicks at the window position `pos` (the second click has a click count of 2).
    pub fn double_click_at(&mut self, pos: impl Into<Point>) {
        self.click_at(pos);
        self.mouse.count = 2;
        self.mouse_down();
        self.mouse_up();
        self.mouse.count = 1;
    }

    /// Finds the first widget showing exactly `label` (a label, or a button containing it).
    pub fn find_text(&self, label: &str) -> Option<WidgetId> {
        fn find(widget: WidgetRef<'_, dyn Widget>, label: &str) -> Option<WidgetId> {
            if let Some(l) = widget.downcast::<Label>()
                && l.inner().text().as_ref() == label
            {
                return Some(widget.id());
            }
            if let Some(r) = widget.downcast::<crate::widgets::RichTextWidget>()
                && r.inner().text() == label
            {
                return Some(widget.id());
            }
            // Selectable text (`text(..).selectable()`) is a read-only text area.
            if let Some(t) = widget.downcast::<masonry::widgets::TextArea<false>>()
                && t.inner().text().into_iter().collect::<String>() == label
            {
                return Some(widget.id());
            }
            widget
                .children()
                .into_iter()
                .find_map(|child| find(child, label))
        }
        self.layer_roots()
            .into_iter()
            .find_map(|root| find(self.widget(root), label))
    }

    /// Clicks the interactive widget that shows `label` (e.g. a button with that text).
    #[track_caller]
    pub fn click_text(&mut self, label: &str) {
        // Labels don't take pointer events: click the closest interactive ancestor.
        fn find(
            widget: WidgetRef<'_, dyn Widget>,
            label: &str,
            interactive: Option<WidgetId>,
        ) -> Option<WidgetId> {
            let interactive = if widget.ctx().accepts_pointer_interaction() {
                Some(widget.id())
            } else {
                interactive
            };
            if let Some(l) = widget.downcast::<Label>()
                && l.inner().text().as_ref() == label
            {
                return Some(interactive.unwrap_or(widget.id()));
            }
            if let Some(r) = widget.downcast::<crate::widgets::RichTextWidget>()
                && r.inner().text() == label
            {
                return Some(interactive.unwrap_or(widget.id()));
            }
            widget
                .children()
                .into_iter()
                .find_map(|child| find(child, label, interactive))
        }
        // Topmost layers first, like the pointer would.
        let target = self
            .layer_roots()
            .into_iter()
            .rev()
            .find_map(|root| find(self.widget(root), label, None))
            .unwrap_or_else(|| panic!("no widget with text {label:?}"));
        self.click(target);
    }

    /// Runs a tiny input script, steps separated by `;`:
    /// `click:<label>`, `hover:<label>`, `input:<n>` (focus the n-th text input), `type:<text>`, and the keys
    /// `enter`, `tab`, `end`, `home`, `backspace`.
    ///
    /// Used by the screenshot mode (`DELTAUI_SCRIPT`), handy in tests too.
    #[track_caller]
    pub fn run_script(&mut self, script: &str) {
        for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (command, arg) = step.split_once(':').unwrap_or((step, ""));
            match command {
                "click" => self.click_text(arg),
                "hover" => {
                    let id = self
                        .find_text(arg)
                        .unwrap_or_else(|| panic!("no widget with text {arg:?}"));
                    self.hover(id);
                }
                "input" => {
                    let n: usize = arg.parse().unwrap_or(0);
                    // Only inputs that are actually shown (not on a hidden tab).
                    let id = self
                        .find_all::<TextInput>()
                        .into_iter()
                        .filter(|id| !self.widget(*id).ctx().is_stashed())
                        .nth(n)
                        .expect("no such text input");
                    self.focus(id);
                }
                "type" => self.type_text(arg),
                "enter" => self.press_key(NamedKey::Enter),
                "tab" => self.press_key(NamedKey::Tab),
                "end" => self.press_key(NamedKey::End),
                "home" => self.press_key(NamedKey::Home),
                "backspace" => self.press_key(NamedKey::Backspace),
                other => panic!("unknown script command {other:?}"),
            }
        }
    }

    /// Ids of all widgets of type `W`, in tree order.
    pub fn find_all<W: Widget>(&self) -> Vec<WidgetId> {
        fn collect<W: Widget>(widget: WidgetRef<'_, dyn Widget>, out: &mut Vec<WidgetId>) {
            if widget.downcast::<W>().is_some() {
                out.push(widget.id());
            }
            for child in widget.children() {
                collect::<W>(child, out);
            }
        }
        let mut out = Vec::new();
        for root in self.layer_roots() {
            collect::<W>(self.widget(root), &mut out);
        }
        out
    }

    /// Gives keyboard focus to `id`. For text inputs, focus goes to the inner text area.
    #[track_caller]
    pub fn focus(&mut self, id: WidgetId) {
        let target = self
            .widget(id)
            .downcast::<TextInput>()
            .map(|input| input.inner().area_pod().id())
            .unwrap_or(id);
        assert!(
            self.root.focus_on(Some(target)),
            "widget {id} can't be focused"
        );
        self.pump();
    }

    /// Types `text` into the focused widget.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.root
                .handle_text_event(TextEvent::Ime(Ime::Commit(c.to_string())));
        }
        self.pump();
    }

    /// Presses a character key with modifiers, e.g. `press_char("s", Modifiers::CONTROL)`.
    pub fn press_char(&mut self, c: &str, modifiers: Modifiers) {
        for state in [KeyState::Down, KeyState::Up] {
            self.root
                .handle_text_event(TextEvent::Keyboard(KeyboardEvent {
                    state,
                    key: Key::Character(c.into()),
                    code: Code::Unidentified,
                    modifiers,
                    ..KeyboardEvent::default()
                }));
        }
        self.pump();
    }

    /// Presses and releases a named key, e.g. `NamedKey::Enter`.
    pub fn press_key(&mut self, key: NamedKey) {
        self.press_key_with(key, Modifiers::empty());
    }

    /// Presses and releases a named key with modifiers, e.g. Shift+ArrowLeft.
    pub fn press_key_with(&mut self, key: NamedKey, modifiers: Modifiers) {
        if crate::shortcuts::captured(key, modifiers) {
            self.pump();
            return;
        }
        for state in [KeyState::Down, KeyState::Up] {
            self.root
                .handle_text_event(TextEvent::Keyboard(KeyboardEvent {
                    state,
                    key: Key::Named(key),
                    code: Code::Unidentified,
                    modifiers,
                    ..KeyboardEvent::default()
                }));
        }
        self.pump();
    }

    /// Triggers the default accessibility action (like a screen reader would).
    pub fn accessibility_click(&mut self, id: WidgetId) {
        self.root.handle_access_event(ActionRequest {
            action: Action::Click,
            target_tree: masonry::accesskit::TreeId::ROOT,
            target_node: id.into(),
            data: None,
        });
        self.pump();
    }

    /// Drags that `drag_out` views asked the OS to start since the last call.
    pub fn take_drag_outs(&mut self) -> Vec<crate::DragData> {
        crate::drag_out::take_requests()
            .into_iter()
            .map(|r| r.data)
            .collect()
    }

    /// Simulates the end of an OS drag (`dropped`: another app accepted it).
    pub fn finish_drag_out(&mut self, dropped: bool) {
        crate::drag_out::finished(dropped);
        self.pump();
    }

    /// Simulates files from the OS being dragged over the active window.
    pub fn hover_files(&mut self, hovering: bool) {
        crate::files::hover(self.key, hovering);
        self.pump();
    }

    /// Simulates files from the OS being dropped onto the active window.
    pub fn drop_files(&mut self, paths: impl IntoIterator<Item = impl Into<std::path::PathBuf>>) {
        let files = paths
            .into_iter()
            .map(|p| crate::files::DroppedFile::from_path(p.into()))
            .collect();
        crate::files::deliver(self.key, files);
        self.pump();
    }

    /// Simulates the active window gaining or losing focus.
    pub fn set_window_focus(&mut self, focused: bool) {
        self.root
            .handle_text_event(TextEvent::WindowFocusChange(focused));
        self.pump();
    }

    /// Resizes the active window.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = PhysicalSize::new(width, height);
        self.root
            .handle_window_event(WindowEvent::Resize(self.size));
        self.pump();
    }

    /// Advances animations by `ms` milliseconds.
    pub fn animate(&mut self, ms: u64) {
        self.root.handle_window_event(WindowEvent::AnimFrame(
            masonry::util::Duration::from_millis(ms),
        ));
        self.pump();
    }

    // --- MARK: Inspection

    /// The base layer's root followed by overlay layers (modals, popovers).
    pub fn layer_roots(&self) -> Vec<WidgetId> {
        let mut roots = vec![self.root.get_layer_root(0).id()];
        roots.extend(
            bridge::overlay_layers()
                .into_iter()
                .filter(|id| self.root.has_widget(*id)),
        );
        roots
    }

    #[track_caller]
    /// The widget with `id`. Panics if it doesn't exist.
    pub fn widget(&self, id: WidgetId) -> WidgetRef<'_, dyn Widget> {
        self.root
            .get_widget(id)
            .unwrap_or_else(|| panic!("widget {id} not found"))
    }

    /// Whether a widget with `id` exists in the active window.
    pub fn exists(&self, id: WidgetId) -> bool {
        self.root.has_widget(id)
    }

    /// Whether the widget (or an ancestor) is disabled.
    pub fn is_disabled(&self, id: WidgetId) -> bool {
        self.widget(id).ctx().is_disabled()
    }

    /// All label texts inside `id` (including `id` itself), in tree order.
    pub fn texts(&self, id: WidgetId) -> Vec<String> {
        fn collect(widget: WidgetRef<'_, dyn Widget>, out: &mut Vec<String>) {
            if let Some(label) = widget.downcast::<Label>() {
                out.push(label.inner().text().to_string());
            }
            if let Some(rich) = widget.downcast::<crate::widgets::RichTextWidget>() {
                out.push(rich.inner().text().to_string());
            }
            if let Some(area) = widget.downcast::<masonry::widgets::TextArea<false>>() {
                out.push(area.inner().text().into_iter().collect());
            }
            for child in widget.children() {
                collect(child, out);
            }
        }
        let mut out = Vec::new();
        collect(self.widget(id), &mut out);
        out
    }

    /// The concatenated label texts inside `id`.
    pub fn text_of(&self, id: WidgetId) -> String {
        self.texts(id).join(" ")
    }

    /// The text of a text input.
    pub fn input_text(&self, id: WidgetId) -> String {
        let widget = self.widget(id);
        let input = widget.downcast::<TextInput>().expect("not a TextInput");
        let area_id = input.inner().area_pod().id();
        let area = self.widget(area_id);
        area.downcast::<masonry::widgets::TextArea<true>>()
            .expect("not a TextArea")
            .inner()
            .text()
            .to_string()
    }

    /// Resolved value of property `P` on widget `id` (after theme, stacks and state).
    pub fn property<P: masonry::core::Property + Clone>(&self, id: WidgetId) -> P {
        self.widget(id).get_prop::<P>().clone()
    }

    /// Like [`property`](Self::property), but a value inherited from an ancestor comes after the
    /// widget's own and before the defaults: the color a text widget draws with.
    pub fn inherited_property<P: masonry::core::Property + Clone>(&self, id: WidgetId) -> P {
        self.widget(id).get_inherited_prop::<P>().clone()
    }

    /// Masonry's render root of the active window, for low-level checks.
    pub fn root(&mut self) -> &mut RenderRoot {
        &mut self.root
    }

    // --- MARK: Rendering

    /// Renders the window into an image (CPU rasterizer, no GPU needed).
    pub fn render(&mut self) -> RgbaImage {
        self.pump();
        let (layers, _) = self.root.redraw();
        let (width, height) = (self.size.width.max(1), self.size.height.max(1));
        let mut scene = Scene::new();
        {
            let mut painter = Painter::new(&mut scene);
            let background = theme::theme_with(|t| t.background);
            painter.fill_rect(
                Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                background,
            );
            for layer in &layers.layers {
                if let VisualLayerKind::Scene(layer_scene) = &layer.kind {
                    replay_transformed(layer_scene, &mut scene, layer.transform);
                }
            }
        }
        let renderer = self
            .renderer
            .get_or_insert_with(|| VelloCpuRenderer::new(1, 1));
        let image = renderer
            .render_source(&mut scene, width, height)
            .expect("rendering failed");
        RgbaImage::from_vec(image.width, image.height, image.data).expect("invalid image")
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.owner.dispose();
    }
}
