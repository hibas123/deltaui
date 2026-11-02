//! A headless harness: runs a view without a window or a GPU. It clicks, types and renders
//! PNGs.
//!
//! ```ignore
//! let mut h = Harness::new(counter);
//! h.click_text("+");
//! assert!(h.find_text("Count: 1").is_some());
//! h.render().save("counter.png")?;
//! ```

use deltaui_reactive::{has_blocking_work, has_pending_work, run_tasks, Owner};
use image::RgbaImage;
use masonry::core::keyboard::{Code, Key, KeyState, Location, NamedKey};
use masonry::core::{KeyboardEvent, Modifiers};
use masonry::imaging::record::Scene;
use masonry::imaging::Painter;
use masonry::kurbo::{Point, Rect};
use imaging_vello_cpu::VelloCpuRenderer;
use masonry::imaging::ImageRenderer as _;
use taffy::NodeId;

use crate::input::{self, Mods, PointerEvent};
use crate::theme::theme;
use crate::tree::*;
use crate::view::View;

/// Records a measurement for tooling (`DELTAUI_METRICS`), see the test suite.
pub fn record_metric(name: &str, value: f64, unit: &str) {
    if let Ok(path) = std::env::var("DELTAUI_METRICS") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{name}\t{value}\t{unit}");
        }
    }
}

/// A window of the harness.
pub struct Harness {
    win: WinId,
    owner: Owner,
    mouse: Point,
    size: (u32, u32),
    renderer: Option<VelloCpuRenderer>,
    mods: Mods,
    last_click: Option<(std::time::Instant, Point)>,
    in_double: bool,
}

impl Harness {
    /// Builds `view` in a 480×400 window.
    pub fn new<V: View>(view: impl FnOnce() -> V) -> Self {
        Self::with_size(480, 400, view)
    }

    /// Builds `view` in a window of `width` × `height` px.
    pub fn with_size<V: View>(width: u32, height: u32, view: impl FnOnce() -> V) -> Self {
        crate::persist::use_memory_backend();
        crate::app::init_headless();
        let owner = Owner::new_root();
        let (element, handle) = owner.with(|| crate::window::build_root(crate::window::MAIN_WINDOW, (width as f64, height as f64), false, view));
        let bg = crate::theme::theme_peek(|t| t.background);
        let win = with_tree(|t| t.new_window(element.id(), (width as f32, height as f32), 1.0, bg));
        crate::window::register(crate::window::MAIN_WINDOW, win);
        let _ = handle;
        let mut h = Self { win, owner, mouse: Point::ZERO, size: (width, height), renderer: None, mods: Mods::default(), last_click: None, in_double: false };
        h.pump();
        h
    }

    /// The window this harness drives.
    pub fn window(&self) -> WinId {
        self.win
    }

    /// Runs async tasks until idle.
    pub fn pump(&mut self) {
        loop {
            run_tasks();
            if !has_pending_work() {
                break;
            }
        }
        crate::tree::settle(self.win);
    }

    /// Like [`pump`](Self::pump), but also waits for [`unblock`](deltaui_reactive::unblock)ed
    /// functions that are still running and handles their results.
    pub fn pump_settled(&mut self) {
        loop {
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
    pub fn pump_until(&mut self, timeout: std::time::Duration, mut condition: impl FnMut(&mut Self) -> bool) {
        let start = std::time::Instant::now();
        loop {
            self.pump();
            if condition(self) {
                return;
            }
            assert!(start.elapsed() < timeout, "condition not met within {timeout:?}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    pub fn register_font(&mut self, data: &'static [u8]) {
        crate::text::register_font(data);
        self.pump();
    }

    pub fn register_monospace_font(&mut self, data: &'static [u8]) {
        crate::text::mark_monospace(data);
        self.register_font(data);
    }

    // --- MARK: Pointer

    fn pointer(&mut self, phase: Phase, pos: Point, button: u8, touch: bool, id: u64) {
        input::pointer(self.win, PointerEvent { phase, x: pos.x, y: pos.y, button, touch, id, mods: self.mods });
        self.pump();
    }

    pub fn mouse_move(&mut self, pos: impl Into<Point>) {
        self.mouse = pos.into();
        self.pointer(Phase::Move, self.mouse, 0, false, 1);
    }

    pub fn mouse_down(&mut self) {
        self.pointer(Phase::Down, self.mouse, 0, false, 1);
    }

    pub fn mouse_up(&mut self) {
        self.pointer(Phase::Up, self.mouse, 0, false, 1);
    }

    /// The centre of a node, in window coordinates.
    pub fn center_of(&self, id: NodeId) -> Point {
        with_tree(|t| t.rect_of(id).center())
    }

    pub fn rect_of(&self, id: NodeId) -> Rect {
        with_tree(|t| t.rect_of(id))
    }

    pub fn hover(&mut self, id: NodeId) {
        let p = self.center_of(id);
        self.mouse_move(p);
    }

    pub fn click(&mut self, id: NodeId) {
        let p = self.center_of(id);
        self.click_at(p);
    }

    pub fn click_with(&mut self, id: NodeId, modifiers: Modifiers) {
        let saved = self.mods;
        self.mods = Mods { shift: modifiers.shift(), ctrl: modifiers.ctrl(), alt: modifiers.alt(), meta: modifiers.meta() };
        self.click(id);
        self.mods = saved;
    }

    pub fn click_at(&mut self, pos: impl Into<Point>) {
        let pos = pos.into();
        // A click right after one at the same spot would count as a double click: wait it out
        // (a person doesn't click that fast).
        if !self.in_double {
            if let Some((t, p)) = self.last_click {
                let gap = std::time::Duration::from_millis(480);
                if (p - pos).hypot() < 8.0 && t.elapsed() < gap {
                    std::thread::sleep(gap - t.elapsed());
                }
            }
        }
        self.last_click = Some((std::time::Instant::now(), pos));
        self.mouse_move(pos);
        self.mouse_down();
        self.mouse_up();
    }

    pub fn double_click(&mut self, id: NodeId) {
        let p = self.center_of(id);
        self.double_click_at(p);
    }

    pub fn double_click_at(&mut self, pos: impl Into<Point>) {
        let p = pos.into();
        self.click_at(p);
        self.in_double = true;
        self.click_at(p);
        self.in_double = false;
    }

    pub fn right_click(&mut self, id: NodeId) {
        let p = self.center_of(id);
        self.right_click_at(p);
    }

    pub fn right_click_at(&mut self, pos: impl Into<Point>) {
        self.mouse = pos.into();
        self.pointer(Phase::Move, self.mouse, 0, false, 1);
        self.pointer(Phase::Down, self.mouse, 2, false, 1);
        self.pointer(Phase::Up, self.mouse, 2, false, 1);
    }

    pub fn drag(&mut self, from: impl Into<Point>, to: impl Into<Point>, steps: usize) {
        let (from, to) = (from.into(), to.into());
        self.mouse_move(from);
        self.mouse_down();
        for i in 1..=steps.max(1) {
            let f = i as f64 / steps.max(1) as f64;
            self.mouse_move(Point::new(from.x + (to.x - from.x) * f, from.y + (to.y - from.y) * f));
        }
        self.mouse_up();
    }

    pub fn touch_down(&mut self, finger: u64, pos: impl Into<Point>) {
        let p = pos.into();
        self.pointer(Phase::Move, p, 0, true, finger);
        self.pointer(Phase::Down, p, 0, true, finger);
    }

    pub fn touch_move(&mut self, finger: u64, pos: impl Into<Point>) {
        self.pointer(Phase::Move, pos.into(), 0, true, finger);
    }

    pub fn touch_up(&mut self, finger: u64, pos: impl Into<Point>) {
        self.pointer(Phase::Up, pos.into(), 0, true, finger);
    }

    pub fn scroll_wheel(&mut self, dx: f64, dy: f64) {
        input::wheel(self.win, self.mouse.x, self.mouse.y, dx, dy);
        self.pump();
    }

    // --- MARK: Keyboard

    pub fn focus(&mut self, id: NodeId) {
        input::focus(id);
        self.pump();
    }

    pub fn focused(&self) -> Option<NodeId> {
        input::focused_node(self.win)
    }

    fn key_event(&self, key: Key, modifiers: Modifiers) -> KeyboardEvent {
        KeyboardEvent { state: KeyState::Down, key, code: Code::Unidentified, location: Location::Standard, modifiers, repeat: false, is_composing: false }
    }

    pub fn press_key(&mut self, key: NamedKey) {
        self.press_key_with(key, Modifiers::default());
    }

    pub fn press_key_with(&mut self, key: NamedKey, modifiers: Modifiers) {
        let ev = self.key_event(Key::Named(key), modifiers);
        input::key(self.win, &ev);
        self.pump();
    }

    pub fn press_char(&mut self, c: &str, modifiers: Modifiers) {
        let ev = self.key_event(Key::Character(c.into()), modifiers);
        input::key(self.win, &ev);
        self.pump();
    }

    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.press_char(&c.to_string(), Modifiers::default());
        }
    }

    /// Runs a tiny input script, steps separated by `;`:
    /// `click:<label>`, `hover:<label>`, `input:<n>` (focus the n-th text input), `type:<text>`,
    /// and the keys `enter`, `tab`, `end`, `home`, `backspace`.
    ///
    /// Used by the screenshot mode (`DELTAUI_SCRIPT`), handy in tests too.
    #[track_caller]
    pub fn run_script(&mut self, script: &str) {
        for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (command, arg) = step.split_once(':').unwrap_or((step, ""));
            match command {
                "click" => self.click_text(arg),
                "hover" => {
                    let id = self.find_text(arg).unwrap_or_else(|| panic!("no node shows {arg:?}"));
                    self.hover(id);
                }
                "input" => {
                    let n: usize = arg.parse().unwrap_or(0);
                    // Only inputs that are actually shown (not on a hidden tab).
                    let id = with_tree(|t| {
                        t.window_nodes(self.win)
                            .into_iter()
                            .filter(|id| t.node_accepts_text(*id) && t.visible(*id))
                            .nth(n)
                    })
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

    // --- MARK: Finding

    pub fn find_text(&self, label: &str) -> Option<NodeId> {
        with_tree(|t| t.find_text_in(self.win, label))
    }

    pub fn find_label(&self, label: &str) -> Option<NodeId> {
        with_tree(|t| t.find_label_in(self.win, label))
    }

    pub fn find_tag(&self, tag: &str) -> Vec<NodeId> {
        with_tree(|t| t.find_tag_in(self.win, tag))
    }

    /// Clicks the first node showing `label` (as text or as accessible label).
    #[track_caller]
    pub fn click_text(&mut self, label: &str) {
        let id = self.find_text(label).or_else(|| self.find_label(label)).unwrap_or_else(|| panic!("no node shows {label:?}"));
        self.click(id);
    }

    /// Visible nodes with this accessibility role, in tree order.
    pub fn find_role(&self, role: masonry::accesskit::Role) -> Vec<NodeId> {
        with_tree(|t| t.window_nodes(self.win).into_iter().filter(|n| t.visible(*n) && t.role_of(*n) == Some(role)).collect())
    }

    /// Visible text inputs (single or multi-line, and password fields), in tree order.
    pub fn inputs(&self) -> Vec<NodeId> {
        use masonry::accesskit::Role;
        with_tree(|t| {
            t.window_nodes(self.win)
                .into_iter()
                .filter(|n| t.visible(*n) && matches!(t.role_of(*n), Some(Role::TextInput | Role::PasswordInput | Role::MultilineTextInput)))
                .collect()
        })
    }

    /// The text a text input holds.
    pub fn input_text(&self, id: NodeId) -> String {
        with_tree(|t| t.value_of(id).unwrap_or_default())
    }

    /// Geometry and visibility of a node, in the shape the Masonry-based tests expected.
    pub fn widget(&self, id: NodeId) -> WidgetInfo {
        let (rect, stashed, children) = with_tree(|t| (t.rect_of(id), !t.visible(id), t.children(id).to_vec()));
        WidgetInfo { id, rect, stashed, children, text: with_tree(|t| if t.is_text(id) { t.text_of(id) } else { t.value_of(id).unwrap_or_default() }) }
    }

    /// Lets `ms` milliseconds pass (animations and timers run on the wall clock).
    pub fn animate(&mut self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms.min(600)));
        self.pump();
    }

    pub fn scroll_wheel_with(&mut self, dx: f64, dy: f64, modifiers: Modifiers) {
        let m = Mods { shift: modifiers.shift(), ctrl: modifiers.ctrl(), alt: modifiers.alt(), meta: modifiers.meta() };
        let before = with_tree(|t| std::mem::replace(&mut t.mods, m));
        self.scroll_wheel(dx, dy);
        with_tree(|t| t.mods = before);
    }

    pub fn exists(&self, id: NodeId) -> bool {
        with_tree(|t| t.exists(id))
    }

    pub fn is_disabled(&self, id: NodeId) -> bool {
        with_tree(|t| t.is_disabled(id))
    }

    pub fn text_of(&self, id: NodeId) -> String {
        with_tree(|t| t.text_of(id))
    }

    /// All text below `id`, in order.
    pub fn texts(&self, id: NodeId) -> Vec<String> {
        with_tree(|t| t.walk(id).into_iter().filter(|n| t.is_text(*n) && t.visible(*n)).map(|n| t.text_of(n)).collect())
    }

    /// All texts in the window, in tree order.
    pub fn all_texts(&self) -> Vec<String> {
        with_tree(|t| t.window_nodes(self.win).into_iter().filter(|n| t.is_text(*n) && t.visible(*n)).map(|n| t.text_of(n)).collect())
    }

    /// The base layer's root followed by overlay layers (modals, popovers).
    pub fn layer_roots(&self) -> Vec<NodeId> {
        with_tree(|t| {
            let mut v = vec![t.window_root(self.win)];
            v.extend(t.layers(self.win));
            v
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = (width, height);
        with_tree(|t| t.resize(self.win, (width as f32, height as f32), 1.0));
        self.pump();
    }

    // --- MARK: Rendering

    /// Renders the window into an image (CPU rasterizer, no GPU needed).
    pub fn render(&mut self) -> RgbaImage {
        self.pump();
        let (w, h) = self.size;
        let scene = with_tree(|t| t.frame(self.win));
        let mut scene: Scene = scene;
        let renderer = self.renderer.get_or_insert_with(|| VelloCpuRenderer::new(1, 1));
        let image = renderer.render_source(&mut scene, w.max(1), h.max(1)).expect("rendering failed");
        let _ = (Painter::new(&mut Scene::new()), theme());
        RgbaImage::from_vec(image.width, image.height, image.data).expect("invalid image")
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.owner.dispose();
        crate::window::unregister(crate::window::MAIN_WINDOW);
        with_tree(|t| t.close_window(self.win));
    }
}

/// What [`Harness::widget`] reports: where a node is and whether it shows.
pub struct WidgetInfo {
    id: NodeId,
    rect: Rect,
    stashed: bool,
    children: Vec<NodeId>,
    text: String,
}

impl WidgetInfo {
    pub fn ctx(&self) -> &Self {
        self
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    /// The node's position in the window as a transform (so `* Point::ORIGIN` is its corner).
    pub fn window_transform(&self) -> masonry::kurbo::Affine {
        masonry::kurbo::Affine::translate((self.rect.x0, self.rect.y0))
    }

    pub fn border_box(&self) -> Rect {
        Rect::new(0.0, 0.0, self.rect.width(), self.rect.height())
    }

    pub fn is_stashed(&self) -> bool {
        self.stashed
    }

    pub fn children(&self) -> Vec<WidgetInfo> {
        self.children.iter().map(|c| WidgetInfo { id: *c, rect: Rect::ZERO, stashed: false, children: Vec::new(), text: String::new() }).collect()
    }

    pub fn get_debug_text(&self) -> Option<String> {
        (!self.text.is_empty()).then(|| self.text.clone())
    }
}
