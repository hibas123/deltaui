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

use image::RgbaImage;
use imaging_vello_cpu::VelloCpuRenderer;
use masonry::accesskit::{Action, ActionRequest};
use masonry::app::{
    RenderRoot, RenderRootOptions, RenderRootSignal, VisualLayerKind, WindowSizePolicy,
};
use masonry::core::keyboard::{Code, Key, KeyState, NamedKey};
use masonry::core::{
    ErasedAction, Ime, KeyboardEvent, Modifiers, PointerButtonEvent, PointerEvent, PointerId,
    PointerInfo, PointerState, PointerType, PointerUpdate, TextEvent, Widget, WidgetId, WidgetRef,
    WindowEvent,
};
use masonry::dpi::{PhysicalPosition, PhysicalSize};
use masonry::imaging::record::{Scene, replay_transformed};
use masonry::imaging::{ImageRenderer as _, Painter};
use masonry::kurbo::{Point, Rect};
use masonry::peniko::Blob;
use masonry::widgets::{Label, TextInput};
use nativegui_reactive::{Owner, has_pending_work, run_tasks};

use crate::bridge;
use crate::theme;
use crate::view::View;

const MOUSE: PointerInfo = PointerInfo {
    pointer_id: Some(PointerId::PRIMARY),
    persistent_device_id: None,
    pointer_type: PointerType::Mouse,
};

/// A window without a window: drives a view like the real app does.
pub struct Harness {
    root: RenderRoot,
    signals: mpsc::Receiver<RenderRootSignal>,
    actions: VecDeque<(ErasedAction, WidgetId)>,
    owner: Owner,
    size: PhysicalSize<u32>,
    mouse: PointerState,
    renderer: Option<VelloCpuRenderer>,
}

impl Harness {
    /// Builds `view` in a 480×400 window.
    pub fn new<V: View>(view: impl FnOnce() -> V) -> Self {
        Self::with_size(480, 400, view)
    }

    pub fn with_size<V: View>(width: u32, height: u32, view: impl FnOnce() -> V) -> Self {
        let owner = Owner::new_root();
        let root_widget = owner.with(|| crate::shortcuts::wrap_root(view().build().widget));
        let root_id = root_widget.id();
        let (sender, signals) = mpsc::channel();
        let size = PhysicalSize::new(width, height);
        let root = RenderRoot::new(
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
        let mut harness = Self {
            root,
            signals,
            actions: VecDeque::new(),
            owner,
            size,
            mouse: PointerState::default(),
            renderer: None,
        };
        harness
            .root
            .handle_window_event(WindowEvent::EnableAccessTree);
        harness.root.set_focus_fallback(Some(root_id));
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
                bridge::dispatch_action(id, &*action, &mut self.root);
                progressed = true;
            }
            run_tasks();
            if bridge::has_pending_ops() {
                bridge::apply_ops(&mut self.root);
                progressed = true;
            }
            self.process_signals();
            if !progressed && self.actions.is_empty() && !has_pending_work() {
                break;
            }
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
            match signal {
                RenderRootSignal::Action(action, id) => self.actions.push_back((action, id)),
                RenderRootSignal::NewLayer(_, root, pos) => self.root.add_layer(root, pos),
                RenderRootSignal::RemoveLayer(id) => self.root.remove_layer(id),
                RenderRootSignal::RepositionLayer(id, pos) => self.root.reposition_layer(id, pos),
                _ => {}
            }
        }
    }

    /// Adds a font, like [`App::font`](crate::App::font).
    pub fn register_font(&mut self, data: &'static [u8]) {
        crate::fonts::register_font(&mut self.root, data);
        self.pump();
    }

    // --- MARK: Input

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

    pub fn mouse_down(&mut self) {
        self.root
            .handle_pointer_event(PointerEvent::Down(PointerButtonEvent {
                pointer: MOUSE,
                button: None,
                state: self.mouse.clone(),
            }));
        self.pump();
    }

    pub fn mouse_up(&mut self) {
        self.root
            .handle_pointer_event(PointerEvent::Up(PointerButtonEvent {
                pointer: MOUSE,
                button: None,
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

    /// Finds the first widget showing exactly `label` (a label, or a button containing it).
    pub fn find_text(&self, label: &str) -> Option<WidgetId> {
        fn find(widget: WidgetRef<'_, dyn Widget>, label: &str) -> Option<WidgetId> {
            if let Some(l) = widget.downcast::<Label>()
                && l.inner().text().as_ref() == label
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
    /// `click:<label>`, `input:<n>` (focus the n-th text input), `type:<text>`, and the keys
    /// `enter`, `tab`, `end`, `home`, `backspace`.
    ///
    /// Used by the screenshot mode (`NATIVEGUI_SCRIPT`), handy in tests too.
    #[track_caller]
    pub fn run_script(&mut self, script: &str) {
        for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (command, arg) = step.split_once(':').unwrap_or((step, ""));
            match command {
                "click" => self.click_text(arg),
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

    pub fn press_key(&mut self, key: NamedKey) {
        for state in [KeyState::Down, KeyState::Up] {
            self.root
                .handle_text_event(TextEvent::Keyboard(KeyboardEvent {
                    state,
                    key: Key::Named(key),
                    code: Code::Unidentified,
                    modifiers: Modifiers::empty(),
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
    pub fn widget(&self, id: WidgetId) -> WidgetRef<'_, dyn Widget> {
        self.root
            .get_widget(id)
            .unwrap_or_else(|| panic!("widget {id} not found"))
    }

    pub fn exists(&self, id: WidgetId) -> bool {
        self.root.has_widget(id)
    }

    pub fn is_disabled(&self, id: WidgetId) -> bool {
        self.widget(id).ctx().is_disabled()
    }

    /// All label texts inside `id` (including `id` itself), in tree order.
    pub fn texts(&self, id: WidgetId) -> Vec<String> {
        fn collect(widget: WidgetRef<'_, dyn Widget>, out: &mut Vec<String>) {
            if let Some(label) = widget.downcast::<Label>() {
                out.push(label.inner().text().to_string());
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
