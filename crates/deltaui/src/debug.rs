//! A debug overlay over the app (feature `debug-overlay`): the box of every node, a flash where
//! a node was drawn anew, the node under the pointer with its style layers, and per-frame
//! counters (layouts, scenes built, effects and memos run).
//!
//! F12 turns it on and off (in the browser, where F12 opens the browser's tools, Shift+F12), and
//! so does [`set_overlay`]. It starts on with the environment variable `DELTAUI_DEBUG_OVERLAY=1`
//! on the desktop, or `?debug-overlay` in the page's URL on the web. While it is off it costs a
//! flag check per painted node.
//!
//! The boxes are colored by depth; a node whose drawing was built anew flashes magenta for half
//! a second (a node that flashes on every frame is drawn more often than it changes). The panel
//! counts what happened since the previous frame: layout passes, drawings built, boxes drawn,
//! effects and memos run, and the reactive nodes alive. The node under the pointer is outlined,
//! its content box in green; the panel lists its role, label, state, text, the style layers the
//! views around it set (a widget's own look first, then the app's) and its ancestors.
//!
//! ```no_run
//! deltaui::debug::set_overlay(true);
//! ```

use std::cell::RefCell;
use std::fmt::Write as _;
use std::time::Duration;

use deltaui_reactive::Instant;
use imaging::Painter;
use imaging::record::Scene;
use kurbo::{Affine, Point, Rect, Stroke};
use peniko::{Brush, Color};
use taffy::NodeId;

use crate::style::Style;
use crate::text::{TextStyle, shape};
use crate::tree::{Ctx, Tree, WinId, ix, with_tree};

/// How long a node that was drawn anew stays marked.
const FLASH: Duration = Duration::from_millis(500);

/// The colors of the boxes, by depth in the tree.
const DEPTH_COLORS: [(u8, u8, u8); 6] = [
    (80, 160, 255),
    (90, 220, 140),
    (250, 200, 70),
    (250, 120, 90),
    (200, 120, 250),
    (80, 220, 230),
];

#[derive(Default)]
struct State {
    on: bool,
    /// The window and position of the last pointer event.
    pointer: Option<(WinId, f64, f64)>,
    /// The boxes painted in the current frame: node, layout box, transform to the target.
    boxes: Vec<(NodeId, Rect, Affine)>,
    /// Nodes whose drawing was built anew, and when.
    flashes: Vec<(NodeId, Instant)>,
    /// The tree's and the reactive graph's counters at the end of the last frame.
    last: Counters,
    /// What happened between the last two frames.
    delta: Counters,
    last_frame: Option<Instant>,
    frame_gap: Duration,
    /// What the panel said last.
    panel: String,
}

#[derive(Clone, Copy, Default)]
struct Counters {
    layouts: usize,
    scene_builds: usize,
    effects: u64,
    memos: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        on: env_on(),
        ..Default::default()
    });
}

fn env_on() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("DELTAUI_DEBUG_OVERLAY").is_ok_and(|v| v != "0" && !v.is_empty())
    }
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.location().search().ok())
            .is_some_and(|q| q.contains("debug-overlay"))
    }
}

/// Shows or hides the debug overlay in every window.
pub fn set_overlay(on: bool) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.on = on;
        s.flashes.clear();
        s.boxes.clear();
    });
    with_tree(|t| t.mark_all_dirty());
}

/// Whether the debug overlay is shown.
pub fn overlay_shown() -> bool {
    STATE.with(|s| s.borrow().on)
}

/// Shows the debug overlay if it is hidden and hides it if it is shown.
pub fn toggle_overlay() {
    set_overlay(!overlay_shown());
}

/// The text of the panel as last painted (for tests).
#[doc(hidden)]
pub fn panel_text() -> String {
    STATE.with(|s| s.borrow().panel.clone())
}

/// Whether the overlay is on; the hooks in paint and input check this first.
pub(crate) fn on() -> bool {
    STATE.with(|s| s.borrow().on)
}

/// The pointer moved: the node under it changes, so the window is drawn again.
pub(crate) fn note_pointer(t: &mut Tree, win: WinId, x: f64, y: f64) {
    if !on() {
        return;
    }
    STATE.with(|s| s.borrow_mut().pointer = Some((win, x, y)));
    t.mark_window_dirty(win);
}

/// Called at the start of painting a window.
pub(crate) fn begin_frame() {
    STATE.with(|s| s.borrow_mut().boxes.clear());
}

/// `id` was painted at `abs` (layout coordinates) under `xf`.
pub(crate) fn note_box(id: NodeId, abs: Rect, xf: Affine) {
    STATE.with(|s| s.borrow_mut().boxes.push((id, abs, xf)));
}

/// The drawing of `id` was built anew.
pub(crate) fn note_build(id: NodeId) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let now = Instant::now();
        match s.flashes.iter_mut().find(|(i, _)| *i == id) {
            Some(f) => f.1 = now,
            None => s.flashes.push((id, now)),
        }
    });
}

/// F12 (Shift+F12 on the web): toggles the overlay. Whether the key was used.
pub(crate) fn key(ev: &crate::KeyboardEvent) -> bool {
    use ui_events::keyboard::{Key, KeyState, NamedKey};
    if ev.key == Key::Named(NamedKey::F12) && !ev.modifiers.ctrl() && !ev.modifiers.alt() {
        // The browser keeps F12 for its own tools.
        if cfg!(target_arch = "wasm32") && !ev.modifiers.shift() {
            return false;
        }
        if ev.state == KeyState::Down && !ev.repeat {
            toggle_overlay();
        }
        return true;
    }
    false
}

impl Tree {
    /// Paints the overlay over window `win`, after everything else.
    pub(crate) fn paint_debug_overlay(&mut self, win: WinId, scale: f64, out: &mut Scene) {
        let mut s = STATE.with(|s| std::mem::take(&mut *s.borrow_mut()));
        let now = Instant::now();
        // Counters since the last frame.
        let r = deltaui_reactive::stats();
        let current = Counters {
            layouts: self.stats.layouts,
            scene_builds: self.stats.scene_builds,
            effects: r.effect_runs,
            memos: r.memo_runs,
        };
        s.delta = Counters {
            layouts: current.layouts.saturating_sub(s.last.layouts),
            scene_builds: current.scene_builds.saturating_sub(s.last.scene_builds),
            effects: current.effects.saturating_sub(s.last.effects),
            memos: current.memos.saturating_sub(s.last.memos),
        };
        s.last = current;
        if let Some(prev) = s.last_frame {
            s.frame_gap = now.duration_since(prev);
        }
        s.last_frame = Some(now);
        s.flashes.retain(|(_, at)| now.duration_since(*at) < FLASH);

        let mut p = Painter::new(&mut *out);
        let thin = Stroke::new(1.0 / scale.max(0.5));
        for (id, abs, xf) in &s.boxes {
            let (r, g, b) = DEPTH_COLORS[self.depth(*id) % DEPTH_COLORS.len()];
            let c = Color::from_rgba8(r, g, b, 110);
            p.stroke(*abs, &thin, c).transform(*xf).draw();
        }
        // Lookups by id: on a first frame every node flashes.
        let painted: std::collections::HashMap<NodeId, (Rect, Affine)> =
            s.boxes.iter().map(|(i, r, x)| (*i, (*r, *x))).collect();
        let flashing: std::collections::HashSet<NodeId> =
            s.flashes.iter().map(|(i, _)| *i).collect();
        for (id, at) in &s.flashes {
            let Some(&(abs, xf)) = painted.get(id) else {
                continue;
            };
            // Inside a node that flashes too: covered by its flash, which would add up.
            if self.ancestors(*id).any(|a| flashing.contains(&a)) {
                continue;
            }
            let fade = 1.0 - now.duration_since(*at).as_secs_f32() / FLASH.as_secs_f32();
            let c = Color::from_rgba8(255, 40, 200, (90.0 * fade.clamp(0.0, 1.0)) as u8);
            p.fill(abs, c).transform(xf).draw();
        }
        // The node under the pointer: the last painted box that holds it.
        let hovered = s.pointer.filter(|(w, ..)| *w == win).and_then(|(_, x, y)| {
            let at = Point::new(x * scale, y * scale);
            s.boxes
                .iter()
                .rev()
                .find(|(_, abs, xf)| abs.contains(xf.inverse() * at))
                .copied()
        });
        if let Some((id, abs, xf)) = hovered {
            p.fill(abs, Color::from_rgba8(80, 160, 255, 50))
                .transform(xf)
                .draw();
            if let Ok(l) = self.taffy.layout(id) {
                let content = Rect::new(
                    abs.x0 + (l.border.left + l.padding.left) as f64,
                    abs.y0 + (l.border.top + l.padding.top) as f64,
                    abs.x1 - (l.border.right + l.padding.right) as f64,
                    abs.y1 - (l.border.bottom + l.padding.bottom) as f64,
                );
                if content.width() > 0.0 && content.height() > 0.0 && content != abs {
                    p.stroke(content, &thin, Color::from_rgb8(90, 220, 140))
                        .transform(xf)
                        .draw();
                }
            }
            p.stroke(
                abs,
                &Stroke::new(2.0 / scale.max(0.5)),
                Color::from_rgb8(80, 160, 255),
            )
            .transform(xf)
            .draw();
        }

        // The panel.
        let mut text = format!(
            "deltaui debug (F12)\nframe {:.1} ms · {} layout · {} scenes built · {} drawn\n\
             {} effects · {} memos run · {} reactive nodes",
            s.frame_gap.as_secs_f64() * 1000.0,
            s.delta.layouts,
            s.delta.scene_builds,
            s.boxes.len(),
            s.delta.effects,
            s.delta.memos,
            r.nodes,
        );
        if let Some((id, abs, _)) = hovered {
            text.push('\n');
            self.describe(id, abs, &mut text);
        }
        let style = TextStyle {
            size: 12.0,
            mono: true,
            line_height: Some(1.35),
            ..Default::default()
        };
        let (win_w, win_h) = self.win(win).size;
        let (win_w, win_h) = (win_w as f64, win_h as f64);
        let pad = 8.0;
        let mut layout = shape(&text, &style, 1.0);
        layout.break_all_lines(Some((win_w - 4.0 * pad).clamp(120.0, 520.0) as f32));
        s.panel = text;
        let (w, h) = (layout.full_width() as f64, layout.height() as f64);
        // In the bottom right corner; in the top right one while the pointer is over it.
        let x = (win_w - w - 3.0 * pad).max(pad);
        let bottom = Rect::new(x, win_h - h - 3.0 * pad, x + w + 2.0 * pad, win_h - pad);
        let over = s
            .pointer
            .is_some_and(|(pw, px, py)| pw == win && bottom.inflate(pad, pad).contains((px, py)));
        let panel = if over {
            bottom.with_origin((x, pad))
        } else {
            bottom
        };
        let xf = Affine::scale(scale);
        p.fill(
            panel.to_rounded_rect(6.0),
            Color::from_rgba8(10, 12, 18, 225),
        )
        .transform(xf)
        .draw();
        crate::paint_util::render_text(
            &mut p,
            xf * Affine::translate((panel.x0 + pad, panel.y0 + pad)),
            &layout,
            &[Brush::Solid(Color::from_rgb8(230, 232, 240))],
            true,
        );

        if !s.flashes.is_empty() {
            crate::frames::request_frame();
        }
        s.boxes.clear();
        STATE.with(|st| *st.borrow_mut() = s);
    }

    fn depth(&self, id: NodeId) -> usize {
        self.ancestors(id).count()
    }

    fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.node(id).parent, |p| self.node(*p).parent)
    }

    /// The node, its place among its ancestors and its style layers, for the panel.
    fn describe(&mut self, id: NodeId, abs: Rect, out: &mut String) {
        let n = self.node(id);
        let _ = write!(
            out,
            "\n#{}  {:.0}×{:.0} at {:.0},{:.0}",
            ix(id),
            abs.width(),
            abs.height(),
            abs.x0,
            abs.y0
        );
        if let Some(tag) = n.tag {
            let _ = write!(out, "  tag {tag}");
        }
        if let Some(role) = n.role {
            let _ = write!(out, "  {role:?}");
        }
        if let Some(label) = &n.label {
            let _ = write!(out, "  \"{}\"", short(label, 30));
        }
        let state: Vec<&str> = [
            (n.hot, "hovered"),
            (n.active, "pressed"),
            (n.own_focus, "focused"),
            (n.disabled, "disabled"),
            (n.clip, "clips"),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| *name)
        .collect();
        if !state.is_empty() {
            let _ = write!(out, "\n  {}", state.join(" · "));
        }
        match self.taffy.get_node_context(id) {
            Some(Ctx::Text(t)) => {
                let _ = write!(
                    out,
                    "\n  text \"{}\" {}px {}",
                    short(&t.text, 30),
                    t.style.size,
                    t.style.weight
                );
            }
            Some(Ctx::Custom(_) | Ctx::Frozen(_)) => out.push_str("\n  custom drawing"),
            None => {}
        }
        let n = self.node(id);
        let layers: Vec<&Style> = if n.style_layers.is_empty() {
            vec![&n.style]
        } else {
            n.style_layers.iter().collect()
        };
        let _ = write!(
            out,
            "\n  style: {} layer{}",
            layers.len(),
            if layers.len() == 1 { "" } else { "s" }
        );
        for (i, l) in layers.iter().enumerate() {
            let _ = write!(out, "\n   {}. {}", i + 1, style_summary(l));
        }
        // The ancestors, innermost first, by what names them.
        let mut chain = Vec::new();
        let mut cur = n.parent;
        while let Some(p) = cur {
            if chain.len() == 6 {
                chain.push("…".to_string());
                break;
            }
            let pn = self.node(p);
            chain.push(match (pn.tag, pn.role) {
                (Some(tag), _) => tag.to_string(),
                (None, Some(role)) => format!("{role:?}"),
                (None, None) => format!("#{}", ix(p)),
            });
            cur = pn.parent;
        }
        if !chain.is_empty() {
            let _ = write!(out, "\n  in {}", chain.join(" < "));
        }
    }
}

fn short(s: &str, max: usize) -> String {
    let one_line = s.replace('\n', "⏎");
    if one_line.chars().count() <= max {
        one_line
    } else {
        one_line.chars().take(max).collect::<String>() + "…"
    }
}

/// The properties a style sets, by name.
pub(crate) fn style_summary(s: &Style) -> String {
    let set = [
        (s.padding.is_some(), "padding"),
        (s.background.is_some(), "background"),
        (s.border_color.is_some(), "border-color"),
        (s.border_width.is_some(), "border"),
        (s.border_sides.is_some(), "border-sides"),
        (s.corner_radius.is_some(), "radius"),
        (s.shadow.is_some(), "shadow"),
        (s.accent_bar.is_some(), "accent-bar"),
        (s.corner_marks.is_some(), "corner-marks"),
        (s.width.is_some(), "width"),
        (s.height.is_some(), "height"),
        (s.min_width.is_some(), "min-width"),
        (s.max_width.is_some(), "max-width"),
        (s.min_height.is_some(), "min-height"),
        (s.max_height.is_some(), "max-height"),
        (s.aspect_ratio.is_some(), "aspect"),
        (s.margin.is_some(), "margin"),
        (s.inset.is_some(), "inset"),
        (s.gap.is_some(), "gap"),
        (s.color.is_some(), "color"),
        (s.opacity.is_some(), "opacity"),
        (s.translate.is_some(), "translate"),
        (s.scale.is_some(), "scale"),
        (s.rotate.is_some(), "rotate"),
        (s.text_shadow.is_some(), "text-shadow"),
        (s.transition.is_some(), "transition"),
        (s.enter.is_some(), "enter"),
        (s.exit.is_some(), "exit"),
    ];
    let mut out: Vec<String> = set
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| name.to_string())
        .collect();
    for (v, vs) in &s.variants {
        out.push(format!("\n      {v:?}: {}", style_summary(vs)));
    }
    if out.is_empty() {
        "(empty)".into()
    } else {
        out.join(", ").replace(", \n", "\n")
    }
}
