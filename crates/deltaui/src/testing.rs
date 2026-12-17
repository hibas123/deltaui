//! A headless harness: runs a view without a window or a GPU. It clicks, types and renders
//! PNGs.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # use deltaui::testing::Harness;
//! # fn counter() -> impl View { text("Count: 0") }
//! # fn main() -> Result<(), Box<dyn std::error::Error>> { let _ = {
//! let mut h = Harness::new(counter);
//! h.click_text("+");
//! assert!(h.find_text("Count: 1").is_some());
//! h.render().save("counter.png")?;
//! # }; Ok(()) }
//! ```

use crate::render::CpuRenderer;
use deltaui_reactive::{Owner, has_blocking_work, has_pending_work, run_tasks};
use image::RgbaImage;
use imaging::Painter;
use imaging::record::Scene;
use kurbo::{Point, Rect};
use taffy::NodeId;
use ui_events::keyboard::{Code, Key, KeyState, Location, NamedKey};
use ui_events::keyboard::{KeyboardEvent, Modifiers};

use crate::input::{self, Mods, PointerEvent};
use crate::theme::theme;
use crate::tree::*;
use crate::view::View;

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

/// A window of the harness.
pub struct Harness {
    win: WinId,
    owner: Owner,
    mouse: Point,
    size: (u32, u32),
    renderer: Option<CpuRenderer>,
    mods: Mods,
    last_click: Vec<(deltaui_reactive::Instant, Point)>,
    in_double: bool,
    /// Key and title of the window `win` is (the main one starts as "main").
    key: crate::window::WindowKey,
    title: String,
    /// The other open windows: key, title, tree window, size.
    others: Vec<(crate::window::WindowKey, String, WinId, (u32, u32))>,
    /// The window each modal window belongs to.
    modal_parents: std::collections::HashMap<crate::window::WindowKey, crate::window::WindowKey>,
    exited: bool,
    /// The next `render_gpu_damaged` starts from an empty texture.
    damage_reset: bool,
}

impl Harness {
    /// Builds `view` in a 480×400 window.
    pub fn new<V: View>(view: impl FnOnce() -> V) -> Self {
        Self::with_size(480, 400, view)
    }

    /// Builds `view` in a window of `width` × `height` px.
    ///
    /// Motion is off ([`reduced_motion`](crate::reduced_motion) is on), so every frame shows
    /// where a change ends up; [`set_motion`](Self::set_motion) turns it on.
    pub fn with_size<V: View>(width: u32, height: u32, view: impl FnOnce() -> V) -> Self {
        Self::build(width, height, None, view)
    }

    /// Like [`with_size`](Self::with_size), in a window with
    /// [custom decorations](crate::App::custom_decorations): a title bar showing `title`.
    pub fn with_decorations<V: View>(
        width: u32,
        height: u32,
        title: &str,
        view: impl FnOnce() -> V,
    ) -> Self {
        let title = title.to_string();
        let frame = crate::decorations::Frame {
            title: std::rc::Rc::new(move || title.clone()),
            icon: None,
            resizable: true,
        };
        Self::build(width, height, Some(frame), view)
    }

    fn build<V: View>(
        width: u32,
        height: u32,
        frame: Option<crate::decorations::Frame>,
        view: impl FnOnce() -> V,
    ) -> Self {
        crate::persist::use_memory_backend();
        crate::notifications::capture();
        // Nothing a test clicks reaches the desktop: links are recorded, files are chosen in
        // the built-in picker.
        crate::widgets::rich_text::capture_urls();
        crate::open_file::capture::start();
        crate::set_file_dialog_mode(crate::FileDialogMode::Builtin);
        crate::motion::set_reduced_motion(true);
        crate::app::init_headless();
        let owner = Owner::new_root();
        let (element, handle) = owner.with(|| {
            crate::window::build_root(
                crate::window::MAIN_WINDOW,
                (width as f64, height as f64),
                false,
                frame,
                view,
            )
        });
        let bg = crate::theme::theme_peek(|t| t.background);
        let win = with_tree(|t| t.new_window(element.id(), (width as f32, height as f32), 1.0, bg));
        crate::window::register(crate::window::MAIN_WINDOW, win);
        let _ = handle;
        let mut h = Self {
            win,
            owner,
            mouse: Point::ZERO,
            size: (width, height),
            renderer: None,
            mods: Mods::default(),
            last_click: Vec::new(),
            in_double: false,
            key: crate::window::MAIN_WINDOW,
            title: "main".into(),
            others: Vec::new(),
            modal_parents: Default::default(),
            exited: false,
            damage_reset: true,
        };
        h.pump();
        h
    }

    /// The window this harness drives.
    pub fn window(&self) -> WinId {
        self.win
    }

    /// Runs async tasks until idle.
    pub fn pump(&mut self) {
        // There is no real first frame here: the harness counts as drawn, so tasks waiting for
        // it (`on_first_frame`, `spawn_idle`) run.
        crate::frames::first_frame_reached();
        // A task that waits for idle in a loop never runs dry: stop after a number of rounds.
        let mut idle_rounds = 0;
        loop {
            idle_rounds += 1;
            crate::frames::wake_idle();
            run_tasks();
            self.apply_window_ops();
            if !has_pending_work()
                && !crate::window::has_pending_ops()
                && !(crate::frames::has_idle_waiters() && idle_rounds < 1000)
            {
                break;
            }
        }
        crate::tree::prepare_frame(self.win);
        for (_, _, win, _) in &self.others {
            crate::tree::prepare_frame(*win);
        }
    }

    fn apply_window_ops(&mut self) {
        use crate::window::WindowOp;
        for op in crate::window::take_ops() {
            match op {
                WindowOp::Open {
                    key,
                    title,
                    attrs,
                    root,
                } => {
                    let size = attrs.size;
                    if let Some(parent) = attrs.parent {
                        self.modal_parents.insert(key, parent);
                    }
                    if let Some(h) = crate::window::handle_of(key) {
                        h.report_fullscreen(attrs.fullscreen);
                    }
                    let bg = crate::theme::theme_peek(|t| t.background);
                    let win =
                        with_tree(|t| t.new_window(root, (size.0 as f32, size.1 as f32), 1.0, bg));
                    crate::window::register(key, win);
                    self.others
                        .push((key, title, win, (size.0 as u32, size.1 as u32)));
                }
                WindowOp::Close(key) => {
                    if key == crate::window::MAIN_WINDOW {
                        self.exited = true;
                        continue;
                    }
                    if key == self.key {
                        // The active window closes: the main one takes over.
                        if let Some(i) = self
                            .others
                            .iter()
                            .position(|w| w.0 == crate::window::MAIN_WINDOW)
                        {
                            self.activate(i);
                        }
                    }
                    if let Some(i) = self.others.iter().position(|w| w.0 == key) {
                        let (key, _, win, _) = self.others.remove(i);
                        crate::window::unregister(key);
                        with_tree(|t| t.close_window(win));
                    }
                }
                WindowOp::SetSize(key, size) => {
                    let win = if key == self.key {
                        Some(self.win)
                    } else {
                        self.others.iter().find(|w| w.0 == key).map(|w| w.2)
                    };
                    if let Some(win) = win {
                        with_tree(|t| t.resize(win, (size.width as f32, size.height as f32), 1.0));
                        if key == self.key {
                            self.size = (size.width as u32, size.height as u32);
                        } else if let Some(w) = self.others.iter_mut().find(|w| w.0 == key) {
                            w.3 = (size.width as u32, size.height as u32);
                        }
                        if let Some(h) = crate::window::handle_of(key) {
                            h.report_resized(size, 1.0);
                        }
                    }
                }
                WindowOp::SetFullscreen(key, f) => {
                    if let Some(h) = crate::window::handle_of(key) {
                        h.report_fullscreen(f);
                    }
                }
                WindowOp::SetMaximized(key, m) => {
                    if let Some(h) = crate::window::handle_of(key) {
                        h.report_maximized(m);
                    }
                }
                WindowOp::SetPosition(key, p) => {
                    if let Some(h) = crate::window::handle_of(key) {
                        h.report_position(Some(p));
                    }
                }
                WindowOp::SetTitle(key, t) => {
                    if key == self.key {
                        self.title = t;
                    } else if let Some(w) = self.others.iter_mut().find(|w| w.0 == key) {
                        w.1 = t;
                    }
                }
                _ => {}
            }
        }
    }

    /// Makes `others[i]` the active window (the active one goes to `others`).
    fn activate(&mut self, i: usize) {
        let (key, title, win, size) = self.others.remove(i);
        let old = (
            self.key,
            std::mem::replace(&mut self.title, title),
            self.win,
            self.size,
        );
        self.key = key;
        self.win = win;
        self.size = size;
        self.others.push(old);
        self.renderer = None;
    }

    /// Whether the main window was closed (the app would quit).
    pub fn has_exited(&self) -> bool {
        self.exited
    }

    /// Simulates the active window gaining or losing focus.
    pub fn set_window_focus(&mut self, focused: bool) {
        if let Some(h) = crate::window::handle_of(self.key) {
            h.report_focus(focused);
        }
        self.pump();
    }

    /// Titles of all open windows, the active one first.
    pub fn window_titles(&self) -> Vec<String> {
        std::iter::once(self.title.clone())
            .chain(self.others.iter().map(|w| w.1.clone()))
            .collect()
    }

    /// The title of the window that the modal window `title` belongs to (`None` if it isn't
    /// modal).
    #[track_caller]
    pub fn modal_parent(&self, title: &str) -> Option<String> {
        let key_of = |title: &str| {
            if self.title == title {
                Some(self.key)
            } else {
                self.others.iter().find(|w| w.1 == title).map(|w| w.0)
            }
        };
        let key = key_of(title).unwrap_or_else(|| panic!("no window titled {title:?}"));
        let parent = *self.modal_parents.get(&key)?;
        if parent == self.key {
            return Some(self.title.clone());
        }
        self.others
            .iter()
            .find(|w| w.0 == parent)
            .map(|w| w.1.clone())
    }

    /// Makes the window with `title` the target of input, inspection and rendering.
    /// The main window is called `"main"`.
    #[track_caller]
    pub fn switch_to_window(&mut self, title: &str) {
        if self.title == title {
            return;
        }
        let i = self
            .others
            .iter()
            .position(|w| w.1 == title)
            .unwrap_or_else(|| {
                panic!(
                    "no window titled {title:?}; open: {:?}",
                    self.window_titles()
                )
            });
        self.activate(i);
        self.pump();
    }

    /// Simulates the OS close button of the active window.
    pub fn close_active_window(&mut self) {
        let key = self.key;
        if !crate::window::request_close(key) {
            crate::window::queue_close_for_tests(key);
        }
        self.pump();
    }

    /// Pretends the system switched to dark (or light) mode.
    pub fn set_system_dark(&mut self, dark: bool) {
        crate::system::report_dark(dark);
        self.pump();
    }

    /// The URLs [`open_url`](crate::open_url) was asked to open: in the harness nothing opens.
    pub fn opened_urls(&self) -> Vec<String> {
        crate::widgets::rich_text::opened_urls()
    }

    /// The files [`open_with_default`](crate::open_with_default), [`open_path_with_default`](crate::open_path_with_default)
    /// and [`share_file`](crate::share_file) were asked to open, as (name, mime, bytes; `None`
    /// for a path): in the harness nothing opens.
    pub fn opened_files(&self) -> Vec<(String, Option<String>, Option<Vec<u8>>)> {
        crate::open_file::capture::opened()
    }

    /// The notifications on screen, as (id, title, body): in the harness they never reach the
    /// system, and [`notify`](crate::notify) always may.
    pub fn notifications(&self) -> Vec<(i32, String, String)> {
        crate::notifications::captured()
    }

    /// Turns transitions, enter and exit animations on (or off again): with them on, a frame
    /// right after a change shows where it starts; [`animate`](Self::animate) moves time on.
    pub fn set_motion(&mut self, on: bool) {
        crate::motion::set_reduced_motion(!on);
        self.pump();
    }

    /// Pretends the user changed the system's font size setting.
    pub fn set_system_font_scale(&mut self, scale: f64) {
        crate::system::report_font_scale(scale);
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

    /// A touchpad pinch at the mouse position (`delta` > 0 zooms in).
    pub fn touchpad_pinch(&mut self, delta: f32) {
        input::pinch(self.win, self.mouse.x, self.mouse.y, 1.0 + delta as f64);
        self.pump();
    }

    /// The mouse cursor the app currently asks for.
    pub fn cursor(&self) -> Cursor {
        with_tree(|t| t.cursor(self.win))
    }

    /// The accessibility tree a screen reader would get.
    pub fn accessibility_tree(&self) -> accesskit::TreeUpdate {
        with_tree(|t| crate::a11y::tree_update(t, self.win, "", true))
    }

    /// What changed in the accessibility tree since the last call (or `accessibility_tree`):
    /// the update a running screen reader gets after a frame.
    pub fn accessibility_changes(&self) -> accesskit::TreeUpdate {
        with_tree(|t| crate::a11y::tree_update(t, self.win, "", false))
    }

    /// Sends an action request as a screen reader would.
    pub fn accessibility_action(&mut self, request: accesskit::ActionRequest) {
        crate::a11y::do_action(self.win, &request);
        self.pump();
    }

    /// Triggers the default accessibility action (like a screen reader would).
    pub fn accessibility_click(&mut self, id: NodeId) {
        let h = with_tree(|t| t.node(id).h().click.clone());
        if let Some(h) = h {
            h();
        }
        self.pump();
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
    /// that finishes on other threads, or timers). Panics after `timeout` of real time; the
    /// app's clock runs ahead a frame per round, so timers don't make the test wait.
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
            deltaui_reactive::advance_clock(std::time::Duration::from_millis(16));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    pub fn register_font(&mut self, data: impl Into<crate::text::FontData>) {
        crate::text::register_font(data);
        self.pump();
    }

    pub fn register_default_font(&mut self, data: impl Into<crate::text::FontData>) {
        let data = data.into();
        crate::text::mark_default(data.clone());
        self.register_font(data);
    }

    pub fn register_monospace_font(&mut self, data: impl Into<crate::text::FontData>) {
        let data = data.into();
        crate::text::mark_monospace(data.clone());
        self.register_font(data);
    }

    // --- MARK: Pointer

    fn pointer(&mut self, phase: Phase, pos: Point, button: u8, touch: bool, id: u64) {
        input::pointer(
            self.win,
            PointerEvent {
                phase,
                x: pos.x,
                y: pos.y,
                button,
                touch,
                id,
                mods: self.mods,
                time_ns: 0,
            },
        );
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
        with_tree(|t| t.reveal(id));
        let p = self.center_of(id);
        self.click_at(p);
    }

    pub fn click_with(&mut self, id: NodeId, modifiers: Modifiers) {
        let saved = self.mods;
        self.mods = Mods {
            shift: modifiers.shift(),
            ctrl: modifiers.ctrl(),
            alt: modifiers.alt(),
            meta: modifiers.meta(),
        };
        self.click(id);
        self.mods = saved;
    }

    /// A click right after one at the same spot would count as a double click: wait it out
    /// (a person doesn't click that fast).
    fn wait_out_double_click(&mut self, pos: Point) {
        if !self.in_double {
            let gap = std::time::Duration::from_millis(480);
            for (t, p) in &self.last_click {
                if (*p - pos).hypot() < 8.0 && t.elapsed() < gap {
                    deltaui_reactive::advance_clock(gap - t.elapsed());
                }
            }
        }
        self.last_click
            .retain(|(t, _)| t.elapsed() < std::time::Duration::from_millis(480));
        self.last_click
            .push((deltaui_reactive::Instant::now(), pos));
    }

    pub fn click_at(&mut self, pos: impl Into<Point>) {
        let pos = pos.into();
        self.wait_out_double_click(pos);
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

    /// A click with the middle button (Linux pastes the primary selection with it).
    pub fn middle_click_at(&mut self, pos: impl Into<Point>) {
        self.mouse = pos.into();
        self.pointer(Phase::Move, self.mouse, 0, false, 1);
        self.pointer(Phase::Down, self.mouse, 1, false, 1);
        self.pointer(Phase::Up, self.mouse, 1, false, 1);
    }

    pub fn drag(&mut self, from: impl Into<Point>, to: impl Into<Point>, steps: usize) {
        let (from, to) = (from.into(), to.into());
        self.mouse_move(from);
        self.mouse_down();
        for i in 1..=steps.max(1) {
            let f = i as f64 / steps.max(1) as f64;
            self.mouse_move(Point::new(
                from.x + (to.x - from.x) * f,
                from.y + (to.y - from.y) * f,
            ));
        }
        self.mouse_up();
    }

    pub fn touch_down(&mut self, finger: u64, pos: impl Into<Point>) {
        let p = pos.into();
        self.wait_out_double_click(p);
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
        KeyboardEvent {
            state: KeyState::Down,
            key,
            code: Code::Unidentified,
            location: Location::Standard,
            modifiers,
            repeat: false,
            is_composing: false,
        }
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
                    let id = self
                        .find_text(arg)
                        .unwrap_or_else(|| panic!("no node shows {arg:?}"));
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

    /// Every visible node showing exactly `label`, in tree order.
    pub fn find_texts(&self, label: &str) -> Vec<NodeId> {
        with_tree(|t| {
            t.window_nodes(self.win)
                .into_iter()
                .filter(|n| t.visible(*n) && t.is_text(*n) && t.text_of(*n) == label)
                .collect()
        })
    }

    /// The layout style of a node, for debugging.
    pub fn debug_style(&self, id: NodeId) -> String {
        with_tree(|t| format!("{:?}", t.taffy.style(id).unwrap()))
    }

    /// The style colors along the chain of ancestors of a node, for debugging.
    pub fn debug_chain(&self, id: NodeId) -> String {
        with_tree(|t| {
            let mut out = String::new();
            let mut cur = Some(id);
            while let Some(i) = cur {
                let n = t.node(i);
                out += &format!(
                    "\n  {:?} hot={} role={:?} color={:?} hovered_color={:?} hovered_bg={:?}",
                    i,
                    n.hot,
                    n.role,
                    n.style.color.map(|c| c.color.to_rgba8()),
                    n.style
                        .variants
                        .iter()
                        .find(|(v, _)| *v == crate::style::Variant::Hovered)
                        .and_then(|(_, s)| s.color.map(|c| c.color.to_rgba8())),
                    n.style
                        .variants
                        .iter()
                        .find(|(v, _)| *v == crate::style::Variant::Hovered)
                        .map(|(_, s)| s.background.is_some())
                );
                cur = n.parent;
            }
            out
        })
    }

    /// Whether something visible redraws every frame (a spinner).
    pub fn needs_anim(&self) -> bool {
        crate::widgets::controls::animating()
    }

    /// Whether a text node shows an ellipsis where it is cut.
    pub fn is_ellipsized(&self, id: NodeId) -> bool {
        with_tree(|t| {
            let width = t.size_of(id).0;
            match t.taffy.get_node_context_mut(id) {
                Some(crate::tree::Ctx::Text(leaf)) => leaf.is_cut(width),
                _ => false,
            }
        })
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
        let id = self
            .find_text(label)
            .or_else(|| self.find_label(label))
            .unwrap_or_else(|| panic!("no node shows {label:?}"));
        self.click(id);
    }

    /// Visible nodes with this accessibility role, in tree order.
    pub fn find_role(&self, role: accesskit::Role) -> Vec<NodeId> {
        with_tree(|t| {
            t.window_nodes(self.win)
                .into_iter()
                .filter(|n| t.visible(*n) && t.role_of(*n) == Some(role))
                .collect()
        })
    }

    /// Visible nodes made interactive by the toolkit's `interact` (rows, tabs, chips…), in tree
    /// order. Not every control is one (a plain [`button`](crate::button) isn't); see
    /// [`controls`](Self::controls) for all.
    pub fn interactives(&self) -> Vec<NodeId> {
        with_tree(|t| {
            t.window_nodes(self.win)
                .into_iter()
                .filter(|n| t.visible(*n) && t.is_interactive(*n))
                .collect()
        })
    }

    /// Visible nodes a person can use, in tree order: everything that takes clicks, the pointer
    /// or typed text, or can take focus (buttons, fields, sliders, rows, tabs…).
    pub fn controls(&self) -> Vec<NodeId> {
        with_tree(|t| {
            t.window_nodes(self.win)
                .into_iter()
                .filter(|n| {
                    let h = t.node(*n).h();
                    t.visible(*n)
                        && (t.is_interactive(*n)
                            || t.node(*n).focusable
                            || h.click.is_some()
                            || h.pointer.is_some()
                            || h.text.is_some())
                })
                .collect()
        })
    }

    /// Every node of the window and its layers, in tree order.
    pub fn all_nodes(&self) -> Vec<NodeId> {
        with_tree(|t| t.window_nodes(self.win))
    }

    /// Visible self-drawn leaves (canvases, color areas, charts…), in tree order.
    pub fn canvases(&self) -> Vec<NodeId> {
        self.find_tag("canvas")
            .into_iter()
            .chain(self.find_tag("rich_text"))
            .filter(|n| with_tree(|t| t.visible(*n)))
            .collect()
    }

    /// Visible nodes that show this mouse cursor, in tree order.
    pub fn find_cursor(&self, cursor: Cursor) -> Vec<NodeId> {
        with_tree(|t| {
            t.window_nodes(self.win)
                .into_iter()
                .filter(|n| t.visible(*n) && t.cursor_of(*n) == cursor)
                .collect()
        })
    }

    /// Visible scroll areas, in tree order.
    pub fn scrollers(&self) -> Vec<NodeId> {
        with_tree(|t| {
            t.window_nodes(self.win)
                .into_iter()
                .filter(|n| t.visible(*n) && t.is_scroll_area(*n))
                .collect()
        })
    }

    /// How far a scroll area can scroll, in x and y.
    pub fn scroll_max(&self, id: NodeId) -> (f64, f64) {
        with_tree(|t| t.scroll_max(id))
    }

    /// How far a scroll area is scrolled, in x and y.
    pub fn scroll_offset(&self, id: NodeId) -> (f64, f64) {
        with_tree(|t| t.node(id).scroll)
    }

    /// Visible SVG images, in tree order.
    pub fn svgs(&self) -> Vec<NodeId> {
        self.find_tag("svg")
            .into_iter()
            .filter(|n| with_tree(|t| t.visible(*n)))
            .collect()
    }

    /// Visible icons, in tree order.
    pub fn icons(&self) -> Vec<NodeId> {
        self.find_tag("icon")
            .into_iter()
            .filter(|n| with_tree(|t| t.visible(*n)))
            .collect()
    }

    /// Visible text inputs (single or multi-line, and password fields), in tree order.
    pub fn inputs(&self) -> Vec<NodeId> {
        use accesskit::Role;
        with_tree(|t| {
            t.window_nodes(self.win)
                .into_iter()
                .filter(|n| {
                    t.visible(*n)
                        && matches!(
                            t.role_of(*n),
                            Some(Role::TextInput | Role::PasswordInput | Role::MultilineTextInput)
                        )
                })
                .collect()
        })
    }

    /// The text a text input holds.
    pub fn input_text(&self, id: NodeId) -> String {
        with_tree(|t| t.value_of(id).unwrap_or_default())
    }

    /// Geometry and visibility of a node.
    pub fn widget(&self, id: NodeId) -> WidgetInfo {
        with_tree(|t| widget_info(t, id))
    }

    /// A style property of a node as it is drawn now (state variants applied).
    pub fn property<P: StyleProp>(&self, id: NodeId) -> P {
        with_tree(|t| P::read(&t.displayed_style(id)))
    }

    /// The opacity a node is drawn with now (1 when it sets none).
    pub fn opacity(&self, id: NodeId) -> f32 {
        with_tree(|t| t.displayed_style(id).opacity.unwrap_or(1.0))
    }

    /// The text color a node inherits as it is drawn now.
    pub fn inherited_property<P: InheritedProp>(&self, id: NodeId) -> P {
        with_tree(|t| P::read(t.inherited_color(id)))
    }

    /// Lets `ms` milliseconds pass, frame by frame: animations and timers see the time go by
    /// (on this thread's clock, see [`advance_clock`](deltaui_reactive::advance_clock)) without
    /// the test waiting for it.
    pub fn animate(&mut self, ms: u64) {
        const FRAME: u64 = 16;
        let mut left = ms;
        self.pump();
        while left > 0 {
            let step = left.min(FRAME);
            deltaui_reactive::advance_clock(std::time::Duration::from_millis(step));
            left -= step;
            self.pump();
        }
    }

    /// Like [`scroll_wheel`](Self::scroll_wheel), for a mouse wheel that moves in notches: scroll
    /// areas glide to where it leads instead of jumping (let the time pass with
    /// [`animate`](Self::animate)).
    pub fn scroll_wheel_notch(&mut self, dx: f64, dy: f64) {
        input::wheel_notched(self.win, self.mouse.x, self.mouse.y, dx, dy);
        self.pump();
    }

    pub fn scroll_wheel_with(&mut self, dx: f64, dy: f64, modifiers: Modifiers) {
        let m = Mods {
            shift: modifiers.shift(),
            ctrl: modifiers.ctrl(),
            alt: modifiers.alt(),
            meta: modifiers.meta(),
        };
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
        with_tree(|t| {
            t.walk(id)
                .into_iter()
                .filter(|n| t.is_text(*n) && t.visible(*n))
                .map(|n| t.text_of(n))
                .collect()
        })
    }

    /// All texts in the window, in tree order.
    pub fn all_texts(&self) -> Vec<String> {
        with_tree(|t| {
            t.window_nodes(self.win)
                .into_iter()
                .filter(|n| t.is_text(*n) && t.visible(*n))
                .map(|n| t.text_of(n))
                .collect()
        })
    }

    /// The base layer's root followed by overlay layers (modals, popovers).
    pub fn layer_roots(&self) -> Vec<NodeId> {
        with_tree(|t| {
            let mut v = vec![t.window_root(self.win)];
            v.extend(t.layers(self.win));
            v
        })
    }

    /// Reports the window's safe area (system bars, cutout and soft keyboard), as a phone does
    /// when the keyboard comes up: `Insets { bottom: 300.0, ..Default::default() }`.
    pub fn set_safe_area(&mut self, insets: crate::Insets) {
        if let Some(h) = crate::window::handle_of(self.key) {
            h.report_safe_area(insets);
        }
        with_tree(|t| t.mark_all_dirty());
        self.pump();
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = (width, height);
        with_tree(|t| t.resize(self.win, (width as f32, height as f32), 1.0));
        if let Some(h) = crate::window::handle_of(self.key) {
            h.report_resized(kurbo::Size::new(width as f64, height as f64), 1.0);
        }
        self.pump();
    }

    // --- MARK: Rendering

    /// Renders the window into an image (CPU rasterizer, no GPU needed).
    pub fn render(&mut self) -> RgbaImage {
        self.pump();
        let (w, h) = self.size;
        let scene = with_tree(|t| t.frame(self.win));
        let renderer = self.renderer.get_or_insert_with(CpuRenderer::new);
        let mut pixels = Vec::new();
        renderer
            .render_into(&scene, w.max(1), h.max(1), &mut pixels)
            .expect("rendering failed");
        let _ = (Painter::new(&mut Scene::new()), theme());
        RgbaImage::from_vec(w.max(1), h.max(1), pixels).expect("invalid image")
    }
}

impl Harness {
    /// Like [`render`](Self::render), with the GPU renderer offscreen; `None` where there is no
    /// GPU adapter.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render_gpu(&mut self) -> Option<RgbaImage> {
        self.pump();
        let (w, h) = self.size;
        let scene = with_tree(|t| t.frame(self.win));
        rasterize_gpu(&scene, w, h)
    }
}

/// The commands of one frame, by kind (for finding out what the renderer is asked to draw).
/// `fills`, `strokes` and `clips` count `[rectangles, rounded rectangles, paths]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SceneStats {
    pub fills: [u32; 3],
    pub strokes: [u32; 3],
    pub clips: [u32; 3],
    pub glyph_runs: u32,
    pub glyphs: u32,
    pub blurred: u32,
    pub groups: u32,
}

/// What the scroll tiles did over the frames drawn with
/// [`render_gpu_tiled`](Harness::render_gpu_tiled), for finding out what keeps content from
/// being drawn from them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileCounts {
    /// Scroll areas drawn from tiles alone.
    pub from_tiles: u32,
    /// Scroll areas drawn from tiles and, where a tile was missing, from the content.
    pub mixed: u32,
    /// Scroll areas drawn from their content.
    pub live: u32,
    /// Tiles rendered.
    pub rendered: u32,
    /// Changes that dropped tiles.
    pub changes: u32,
}

thread_local! {
    static TILE_TOTALS: std::cell::Cell<TileCounts> = std::cell::Cell::new(TileCounts::default());
}

/// How a frame drawn from the rectangles that changed compares with the same frame drawn whole
/// (see [`Harness::render_gpu_damaged`]).
#[derive(Clone, Debug)]
pub struct DamagedFrame {
    /// The frame drawn into a texture that kept the one before, from what changed.
    pub partial: RgbaImage,
    /// The same frame drawn whole.
    pub whole: RgbaImage,
    /// How many rectangles were drawn; `None`: the whole frame was (nothing to compare with, or
    /// too much changed).
    pub rects: Option<usize>,
}

impl Harness {
    /// What the scroll tiles did since the last call (see [`TileCounts`]).
    pub fn take_tile_counts(&mut self) -> TileCounts {
        TILE_TOTALS.with(|t| t.take())
    }

    /// Scroll tiles on or off for this thread, whatever the environment says (`None`: as it says).
    pub fn force_scroll_tiles(&mut self, on: Option<bool>) {
        crate::scroll_layer::force(on);
    }

    /// Draws the next frame twice on the GPU: whole, and into a texture that holds the frames
    /// before it, from the rectangles that changed (the way a window is drawn). Call it for every
    /// frame of a sequence; `None` where there is no GPU adapter.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render_gpu_damaged(&mut self) -> Option<DamagedFrame> {
        self.pump();
        let (w, h) = self.size;
        let win = self.win;
        let mut scene = Scene::new();
        with_tree(|t| t.frame_into(win, 1.0, &mut scene));
        let whole = crate::render::offscreen(&scene, w, h)?.expect("GPU rendering failed");
        let reset = std::mem::take(&mut self.damage_reset);
        let (pixels, rects) =
            crate::render::offscreen_damaged(&scene, w, h, reset)?.expect("GPU rendering failed");
        let image = |p: Vec<u8>| RgbaImage::from_vec(w.max(1), h.max(1), p).expect("invalid image");
        Some(DamagedFrame {
            partial: image(pixels),
            whole: image(whole),
            rects,
        })
    }

    /// What the window's frame is made of (see [`SceneStats`]).
    pub fn scene_stats(&mut self) -> SceneStats {
        use imaging::record::{Clip, Command, Draw, Geometry};
        self.pump();
        let win = self.win;
        let mut scene = Scene::new();
        with_tree(|t| t.frame_into(win, 1.0, &mut scene));
        let mut stats = SceneStats::default();
        let shape = |g: &Geometry, counts: &mut [u32; 3]| match g {
            Geometry::Rect(_) => counts[0] += 1,
            Geometry::RoundedRect(_) => counts[1] += 1,
            Geometry::Path(_) => counts[2] += 1,
        };
        for command in scene.commands() {
            match command {
                Command::Draw(id) => match scene.draw_op(*id) {
                    Draw::Fill { shape: g, .. } => shape(g, &mut stats.fills),
                    Draw::Stroke { shape: g, .. } => shape(g, &mut stats.strokes),
                    Draw::GlyphRun(run) => {
                        stats.glyph_runs += 1;
                        stats.glyphs += run.glyphs.len() as u32;
                    }
                    Draw::BlurredRoundedRect(_) => stats.blurred += 1,
                },
                Command::PushClip(id) => match scene.clip(*id) {
                    Clip::Fill { shape: g, .. } | Clip::Stroke { shape: g, .. } => {
                        shape(g, &mut stats.clips)
                    }
                },
                Command::PushGroup(_) => stats.groups += 1,
                _ => {}
            }
        }
        stats
    }

    /// Forgets the frames [`render_gpu_damaged`](Self::render_gpu_damaged) compares with.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn forget_damage_history(&mut self) {
        self.damage_reset = true;
    }

    /// Scrolls the scroll area `id` to `(x, y)`.
    pub fn scroll_area_to(&mut self, id: NodeId, x: f64, y: f64) {
        with_tree(|t| t.scroll_to(id, x, y));
    }

    /// Like [`render_gpu`](Self::render_gpu), as a host draws it with scroll tiles at `scale`:
    /// the tiles the frame asked for are rendered first, one is rendered per frame, so draw
    /// several frames to get a window drawn from tiles. Returns the pixels (size × scale) and
    /// whether a scroll area was drawn from its tiles; `None` where there is no GPU adapter.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render_gpu_tiled(&mut self, scale: f64) -> Option<(RgbaImage, bool)> {
        self.pump();
        let (w, h) = self.size;
        let win = self.win;
        let mut scene = Scene::new();
        let (builds, retired) = with_tree(|t| {
            t.frame_into(win, scale, &mut scene);
            t.scroll_layers.take_work(win)
        });
        let (pw, ph) = (
            (f64::from(w) * scale).round() as u32,
            (f64::from(h) * scale).round() as u32,
        );
        let (pixels, built) =
            crate::render::offscreen_with_tiles(&scene, &builds, &retired, pw, ph)?;
        let drawn = with_tree(|t| {
            for (build, ok) in builds.iter().zip(built) {
                t.scroll_layers.finished(build, ok);
            }
            let c = std::mem::take(&mut t.scroll_layers.counts);
            TILE_TOTALS.with(|total| {
                let mut x = total.get();
                x.from_tiles += c.from_tiles;
                x.mixed += c.mixed;
                x.live += c.live;
                x.rendered += c.rendered;
                x.changes += c.changes;
                total.set(x);
            });
            c.from_tiles > 0
        });
        let pixels = pixels.expect("GPU rendering failed");
        Some((
            RgbaImage::from_vec(pw.max(1), ph.max(1), pixels).expect("invalid image"),
            drawn,
        ))
    }
}

/// Draws a scene into an image of `width` × `height` with the CPU rasterizer the harness uses.
pub fn rasterize(scene: &mut Scene, width: u32, height: u32) -> RgbaImage {
    let mut pixels = Vec::new();
    CpuRenderer::new()
        .render_into(scene, width.max(1), height.max(1), &mut pixels)
        .expect("rendering failed");
    RgbaImage::from_vec(width.max(1), height.max(1), pixels).expect("invalid image")
}

/// Draws a scene into an image of `width` × `height` with the GPU renderer, offscreen (no
/// window), or `None` where there is no GPU adapter. For comparing the two renderers.
#[cfg(not(target_arch = "wasm32"))]
pub fn rasterize_gpu(scene: &Scene, width: u32, height: u32) -> Option<RgbaImage> {
    let pixels = crate::render::offscreen(scene, width, height)?.expect("GPU rendering failed");
    Some(RgbaImage::from_vec(width.max(1), height.max(1), pixels).expect("invalid image"))
}

impl Harness {
    /// The window as a display with `scale` device pixels per logical pixel shows it (1.25 and
    /// 1.5 are common laptop settings): the frame is scaled as a host scales it.
    pub fn render_scaled(&mut self, scale: f64) -> RgbaImage {
        self.pump();
        let (w, h) = self.size;
        let mut scene = Scene::new();
        with_tree(|t| t.frame_into(self.win, scale, &mut scene));
        let (w, h) = (
            (f64::from(w) * scale).round() as u32,
            (f64::from(h) * scale).round() as u32,
        );
        rasterize(&mut scene, w, h)
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        // `DELTAUI_SHOT_DIR=<dir>`: the last frame of every harness as `<dir>/<test name>.png`, to
        // compare the look of an app before and after a change.
        if let Some(dir) = std::env::var_os("DELTAUI_SHOT_DIR")
            && !std::thread::panicking()
        {
            let name = std::thread::current()
                .name()
                .unwrap_or("harness")
                .replace("::", "_");
            let dir = std::path::PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&dir);
            let mut path = dir.join(format!("{name}.png"));
            let mut n = 1;
            while path.exists() {
                n += 1;
                path = dir.join(format!("{name}-{n}.png"));
            }
            let _ = self.render().save(path);
        }
        self.owner.dispose();
        crate::window::unregister(self.key);
        with_tree(|t| t.close_window(self.win));
        for (key, _, win, _) in std::mem::take(&mut self.others) {
            crate::window::unregister(key);
            with_tree(|t| t.close_window(win));
        }
    }
}

fn widget_info(t: &Tree, id: NodeId) -> WidgetInfo {
    WidgetInfo {
        id,
        rect: t.rect_of(id),
        stashed: !t.visible(id),
        scroll: t.is_scroll_area(id),
        clips: t.node(id).clip,
        children: t
            .children(id)
            .to_vec()
            .into_iter()
            .map(|c| widget_info(t, c))
            .collect(),
        text: if t.is_text(id) {
            t.text_of(id)
        } else {
            t.value_of(id).unwrap_or_default()
        },
    }
}

/// What [`Harness::widget`] reports: where a node is and whether it shows.
#[derive(Clone)]
pub struct WidgetInfo {
    id: NodeId,
    rect: Rect,
    stashed: bool,
    scroll: bool,
    clips: bool,
    children: Vec<WidgetInfo>,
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
    pub fn window_transform(&self) -> kurbo::Affine {
        kurbo::Affine::translate((self.rect.x0, self.rect.y0))
    }

    pub fn border_box(&self) -> Rect {
        Rect::new(0.0, 0.0, self.rect.width(), self.rect.height())
    }

    pub fn short_type_name(&self) -> &str {
        if self.scroll { "Portal" } else { "node" }
    }

    /// Whether what lies outside the node's box is cut off (scroll areas and `clip()`).
    pub fn clips(&self) -> bool {
        self.clips
    }

    pub fn is_stashed(&self) -> bool {
        self.stashed
    }

    pub fn children(&self) -> Vec<WidgetInfo> {
        self.children.clone()
    }

    pub fn get_debug_text(&self) -> Option<String> {
        (!self.text.is_empty()).then(|| self.text.clone())
    }
}

/// Style properties [`Harness::property`] can read.
pub trait StyleProp: Sized {
    fn read(style: &crate::Style) -> Self;
}

macro_rules! style_prop {
    ($ty:ident, $field:ident) => {
        impl StyleProp for crate::properties::$ty {
            fn read(style: &crate::Style) -> Self {
                style.$field.clone().unwrap_or_default()
            }
        }
    };
}
style_prop!(Background, background);
style_prop!(BorderWidth, border_width);
style_prop!(BoxShadow, shadow);
style_prop!(CornerMarks, corner_marks);
style_prop!(CornerRadius, corner_radius);
style_prop!(Padding, padding);

/// Inherited properties [`Harness::inherited_property`] can read.
pub trait InheritedProp: Sized {
    fn read(color: peniko::Color) -> Self;
}

impl InheritedProp for crate::properties::ContentColor {
    fn read(color: peniko::Color) -> Self {
        crate::properties::ContentColor { color }
    }
}

// --- MARK: Migration report

/// Where `fill_width` was called and whether the call was redundant at each layout it took part
/// in (a container in a column, which is as wide as the column anyway), for removing calls the
/// containers' default made unnecessary.
///
/// With the environment variable `DELTAUI_FILL_REPORT=<file>` every new observation is appended
/// to the file as a line `file:line:column<TAB>redundant` or `...<TAB>needed`. A call is safe
/// to remove when it was seen redundant and never needed.
pub(crate) fn note_fill_width(
    node: u64,
    location: &'static std::panic::Location<'static>,
    redundant: bool,
) {
    if std::env::var_os("DELTAUI_FILL_REPORT").is_none() {
        return;
    }
    PENDING.with(|p| p.borrow_mut().insert(node, (location, redundant)));
}

type Pending = std::collections::HashMap<u64, (&'static std::panic::Location<'static>, bool)>;

thread_local! {
    /// The latest observation per node: a node is styled several times while it is built (before
    /// it has children or a parent); only the state at layout time counts.
    static PENDING: std::cell::RefCell<Pending> = Default::default();
}

/// Writes the pending observations of the layout that just ran.
pub(crate) fn flush_fill_width() {
    use std::collections::HashSet;
    use std::io::Write;
    use std::sync::{Mutex, OnceLock};

    static SEEN: OnceLock<Mutex<HashSet<(u32, u32, &'static str, bool)>>> = OnceLock::new();
    let Some(path) = std::env::var_os("DELTAUI_FILL_REPORT") else {
        return;
    };
    let pending = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    for (location, redundant) in pending.into_values() {
        let key = (
            location.line(),
            location.column(),
            location.file(),
            redundant,
        );
        if !SEEN
            .get_or_init(Default::default)
            .lock()
            .unwrap()
            .insert(key)
        {
            continue;
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            // One write, so lines of test processes running at the same time don't interleave.
            let _ = file.write_all(
                format!(
                    "{}:{}:{}\t{}\n",
                    location.file(),
                    location.line(),
                    location.column(),
                    if redundant { "redundant" } else { "needed" }
                )
                .as_bytes(),
            );
        }
    }
}
