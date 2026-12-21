//! Devtools (feature `devtools`): an inspector for the widget tree and the reactive graph,
//! built with deltaui itself.
//!
//! Ctrl+Shift+I (or [`toggle`]) opens it in a window of its own; on the web and on Android, where
//! there are no OS windows, it is a floating panel in the app's window. It has two tabs:
//!
//! - **Elements**: the widget tree of every window, with each node's box, role, label, text,
//!   state, layout and style layers. The selected node is outlined in the app; "Pick" selects the
//!   node you click on next (Escape cancels).
//! - **Reactive**: the owners, signals, memos and effects, nested by owner, with where each was
//!   created, what it reads and who reads it, how often it ran, and the values of named signals
//!   and memos ([`Signal::named`](crate::reactive::Signal::named), the fields of `#[derive(Store)]`).
//!
//! The inspector refreshes twice a second while it is open (pause it to look at one moment). It
//! leaves itself out of both tabs. [`elements`] and
//! [`reactive::inspect::snapshot`](crate::reactive::inspect::snapshot) are the data it shows, for
//! tests or tools of your own.
//!
//! ```no_run
//! deltaui::devtools::toggle();
//! ```

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::rc::Rc;
use std::time::Duration;

use deltaui_reactive::inspect::{self, GraphNode, NodeKind};
use deltaui_reactive::{Owner, Signal, untrack};
use imaging::Painter;
use imaging::record::Scene;
use kurbo::{Affine, Rect, Stroke};
use peniko::Color;
use taffy::NodeId;

use crate::tree::{Ctx, Tree, WinId, with_tree};

// --- MARK: The widget tree

/// One node of the widget tree, as [`elements`] saw it.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementNode {
    /// Stable while the node lives.
    pub id: u64,
    /// The node it is in (`None` for a window's root and its layers: menus, dialogs, popovers).
    pub parent: Option<u64>,
    /// The nodes in it, in order.
    pub children: Vec<u64>,
    /// What it is: the widget's tag (`button`), its accessibility role, `text`, `drawing`, `row`,
    /// `column` or `box`.
    pub kind: String,
    /// The accessible label.
    pub label: Option<String>,
    /// What names it: the label, or else the first text inside it (a button's caption).
    pub name: Option<String>,
    /// The text it shows (a text node).
    pub text: Option<String>,
    /// Its box in the window, in logical pixels (before transforms).
    pub rect: Rect,
    /// `hovered`, `pressed`, `focused`, `disabled`, `hidden`, `clips`, `focusable`.
    pub states: Vec<&'static str>,
    /// Display, direction, padding, border and the like.
    pub layout: Vec<String>,
    /// The style layers the views around it set (a widget's own look first, then the app's),
    /// each as the properties it sets.
    pub styles: Vec<String>,
}

/// The widget tree of one window.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowElements {
    /// The window, for [`select`].
    pub window: u32,
    /// The root and the layers above it (menus, dialogs, popovers, toasts).
    pub roots: Vec<u64>,
    /// Every node, parents before their children.
    pub nodes: Vec<ElementNode>,
}

/// The widget tree of every window, without the inspector itself.
pub fn elements() -> Vec<WindowElements> {
    with_tree(|t| {
        let skip = inspector_parts(t);
        let mut out = Vec::new();
        for (i, w) in t.wins.iter().enumerate() {
            let Some(w) = w else { continue };
            if skip.contains(&w.root) {
                continue;
            }
            let roots: Vec<NodeId> = std::iter::once(w.root)
                .chain(w.layers.iter().map(|l| l.root))
                .filter(|r| !skip.contains(r))
                .collect();
            let mut nodes = Vec::new();
            for &root in &roots {
                t.collect_elements(root, &mut nodes);
            }
            out.push(WindowElements {
                window: i as u32,
                roots: roots.iter().map(|&r| u64::from(r)).collect(),
                nodes,
            });
        }
        out
    })
}

/// The window root or layer roots the inspector lives in (its window on the desktop, its panel's
/// layer on the web and Android).
fn inspector_parts(t: &Tree) -> HashSet<NodeId> {
    let mut out = HashSet::new();
    if let Some(node) = STATE.with(|s| s.borrow().inspector_node)
        && t.exists(node)
    {
        let mut top = node;
        while let Some(p) = t.node(top).parent {
            top = p;
        }
        out.insert(top);
    }
    out
}

impl Tree {
    fn collect_elements(&self, id: NodeId, out: &mut Vec<ElementNode>) {
        if !self.exists(id) {
            return;
        }
        out.push(self.element(id));
        for &c in &self.node(id).children {
            self.collect_elements(c, out);
        }
    }

    /// The first text at most `depth` levels down.
    fn first_text(&self, id: NodeId, depth: u32) -> Option<String> {
        if depth == 0 {
            return None;
        }
        self.node(id)
            .children
            .iter()
            .find_map(|&c| match self.taffy.get_node_context(c) {
                Some(Ctx::Text(t)) => Some(t.text.to_string()),
                _ => self.first_text(c, depth - 1),
            })
    }

    fn element(&self, id: NodeId) -> ElementNode {
        let n = self.node(id);
        let ctx = self.taffy.get_node_context(id);
        let base = &n.base;
        let kind = if let Some(tag) = n.tag {
            tag.to_string()
        } else if let Some(role) = n.role {
            format!("{role:?}")
        } else {
            match ctx {
                Some(Ctx::Text(_)) => "text".into(),
                Some(Ctx::Custom(_) | Ctx::Frozen(_)) => "drawing".into(),
                None if base.display == taffy::Display::Flex => match base.flex_direction {
                    taffy::FlexDirection::Row | taffy::FlexDirection::RowReverse => "row".into(),
                    _ => "column".into(),
                },
                None => "box".into(),
            }
        };
        let text = match ctx {
            Some(Ctx::Text(t)) => Some(t.text.to_string()),
            _ => None,
        };
        let states = [
            (n.hot, "hovered"),
            (n.active, "pressed"),
            (n.own_focus, "focused"),
            (n.disabled, "disabled"),
            (!n.shown, "hidden"),
            (n.clip, "clips"),
            (n.focusable, "focusable"),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| *name)
        .collect();
        let mut layout = vec![format!(
            "{:?}{}",
            base.display,
            if base.display == taffy::Display::Flex {
                format!(" {:?}", base.flex_direction)
            } else {
                String::new()
            }
        )];
        if base.position == taffy::Position::Absolute {
            layout.push("position absolute".into());
        }
        if let Ok(l) = self.taffy.layout(id) {
            let edges = |r: taffy::Rect<f32>| {
                if r.left == r.right && r.top == r.bottom && r.left == r.top {
                    format!("{}", r.left)
                } else {
                    format!("{} {} {} {}", r.top, r.right, r.bottom, r.left)
                }
            };
            let zero = |r: &taffy::Rect<f32>| r.left + r.right + r.top + r.bottom == 0.0;
            if !zero(&l.padding) {
                layout.push(format!("padding {}", edges(l.padding)));
            }
            if !zero(&l.border) {
                layout.push(format!("border {}", edges(l.border)));
            }
            if !zero(&l.margin) {
                layout.push(format!("margin {}", edges(l.margin)));
            }
        }
        if n.scroll != (0.0, 0.0) {
            layout.push(format!("scrolled {:.0}, {:.0}", n.scroll.0, n.scroll.1));
        }
        let layers: Vec<&crate::style::Style> = if n.style_layers.is_empty() {
            vec![&n.style]
        } else {
            n.style_layers.iter().collect()
        };
        ElementNode {
            id: u64::from(id),
            parent: n.parent.map(u64::from),
            children: n.children.iter().map(|&c| u64::from(c)).collect(),
            kind,
            label: n.label.as_deref().map(str::to_owned),
            name: n
                .label
                .as_deref()
                .map(str::to_owned)
                .or_else(|| text.clone())
                // A widget (a button) is named by its caption; a row or column isn't.
                .or_else(|| {
                    (n.role.is_some() || n.tag.is_some())
                        .then(|| self.first_text(id, 3))
                        .flatten()
                }),
            text,
            rect: self.rect_of(id),
            states,
            layout,
            styles: layers
                .iter()
                .map(|s| crate::debug::style_summary(s))
                .collect(),
        }
    }
}

// --- MARK: Highlight and pick

#[derive(Default)]
struct State {
    /// The open signal of the inspector, once installed.
    open: Option<Signal<bool>>,
    /// The inspector's root node, left out of [`elements`].
    inspector_node: Option<NodeId>,
    /// The node selected in the inspector, outlined in its window.
    selected: Option<(WinId, NodeId)>,
    /// Picking: the next click in an app window selects the node under it.
    picking: bool,
    /// While picking: the node under the pointer.
    pick_hover: Option<(WinId, NodeId)>,
    /// What picking found, for the inspector to take.
    picked: Option<Signal<Option<u64>>>,
    /// Mirrors `picking` for the inspector's button.
    picking_shown: Option<Signal<bool>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Selects (outlines) a node of [`elements`] in its window, or nothing.
pub fn select(node: Option<u64>) {
    let found = node.and_then(|id| {
        with_tree(|t| {
            let id = NodeId::from(id);
            (t.exists(id))
                .then(|| t.window_of(id).map(|w| (w, id)))
                .flatten()
        })
    });
    let old = STATE.with(|s| std::mem::replace(&mut s.borrow_mut().selected, found));
    redraw(old);
    redraw(found);
}

/// Starts or stops picking: while on, the next click in an app window selects the node under
/// it instead of doing what it does.
pub fn set_picking(on: bool) {
    let (hover, shown) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.picking = on;
        (s.pick_hover.take(), s.picking_shown)
    });
    redraw(hover);
    if let Some(shown) = shown {
        shown.set_if_changed(on);
    }
}

/// Whether the next click selects a node (see [`set_picking`]).
pub fn picking() -> bool {
    STATE.with(|s| s.borrow().picking)
}

fn redraw(at: Option<(WinId, NodeId)>) {
    if let Some((win, _)) = at {
        with_tree(|t| {
            if t.window_alive(win) {
                t.mark_window_dirty(win);
            }
        });
        crate::frames::request_frame();
    }
}

/// A pointer event while picking: the node under it is outlined, a press selects it. Whether
/// the event was used (then it goes no further). The inspector's own window isn't picked from.
pub(crate) fn pick_pointer(win: WinId, ev: &crate::input::PointerEvent) -> bool {
    if !picking() {
        return false;
    }
    let found = with_tree(|t| {
        if !t.window_alive(win) || inspector_parts(t).contains(&t.win(win).root) {
            return None;
        }
        Some(t.hit(win, ev.x, ev.y).map(|id| (win, id)))
    });
    let Some(hit) = found else { return false };
    if ev.phase == crate::tree::Phase::Down {
        let picked = STATE.with(|s| s.borrow().picked);
        set_picking(false);
        let id = hit.map(|(_, id)| u64::from(id));
        select(id);
        if let Some(picked) = picked {
            picked.set(id);
        }
    } else {
        let old = STATE.with(|s| std::mem::replace(&mut s.borrow_mut().pick_hover, hit));
        if old != hit {
            redraw(old);
            redraw(hit);
        }
    }
    true
}

impl Tree {
    /// Outlines the selected node (and, while picking, the one under the pointer) over `win`.
    pub(crate) fn paint_devtools(&mut self, win: WinId, scale: f64, out: &mut Scene) {
        let (selected, hover) = STATE.with(|s| {
            let s = s.borrow();
            (s.selected, s.pick_hover)
        });
        let mut p = Painter::new(&mut *out);
        let xf = Affine::scale(scale);
        for (at, fill, line) in [
            (
                hover,
                Color::from_rgba8(80, 160, 255, 40),
                Color::from_rgb8(80, 160, 255),
            ),
            (
                selected,
                Color::from_rgba8(255, 170, 40, 45),
                Color::from_rgb8(255, 170, 40),
            ),
        ] {
            let Some((w, id)) = at else { continue };
            if w != win || !self.exists(id) {
                continue;
            }
            let r = self.rect_of(id);
            p.fill(r, fill).transform(xf).draw();
            p.stroke(r, &Stroke::new(2.0), line).transform(xf).draw();
        }
    }
}

/// Whether there is something to outline (checked before painting).
pub(crate) fn highlights() -> bool {
    STATE.with(|s| {
        let s = s.borrow();
        s.selected.is_some() || s.pick_hover.is_some()
    })
}

// --- MARK: Opening

/// Opens the inspector.
pub fn open() {
    set_open(true);
}

/// Closes the inspector.
pub fn close() {
    set_open(false);
}

/// Opens the inspector if it is closed, closes it if it is open.
pub fn toggle() {
    set_open(!is_open());
}

/// Whether the inspector is open.
pub fn is_open() -> bool {
    STATE
        .with(|s| s.borrow().open)
        .is_some_and(|o| o.try_with_untracked(|v| *v).unwrap_or(false))
}

fn set_open(on: bool) {
    if let Some(open) = STATE.with(|s| s.borrow().open) {
        open.set(on);
    }
    if !on {
        set_picking(false);
        select(None);
    }
}

/// Ctrl+Shift+I toggles the inspector; Escape stops picking. Whether the key was used.
pub(crate) fn key(ev: &crate::KeyboardEvent) -> bool {
    use ui_events::keyboard::{Key, KeyState, NamedKey};
    let down = ev.state == KeyState::Down;
    if ev.key == Key::Named(NamedKey::Escape) && picking() {
        if down {
            set_picking(false);
        }
        return true;
    }
    let i = matches!(&ev.key, Key::Character(c) if c.eq_ignore_ascii_case("i"));
    if i && ev.modifiers.ctrl() && ev.modifiers.shift() && !ev.modifiers.alt() {
        if down && !ev.repeat {
            toggle();
        }
        return true;
    }
    false
}

/// Puts the inspector into the app, closed. `App::run` does it while the main window's root is
/// built (the panel on the web and Android needs a window to live in); call it yourself in the
/// root of a test harness. Everything it creates is left out of the reactive tab.
#[doc(hidden)]
pub fn install() {
    if STATE.with(|s| s.borrow().open.is_some()) {
        return;
    }
    let owner = Owner::new();
    inspect::hide(&owner);
    owner.with(|| {
        let open = Signal::new(false);
        STATE.with(|s| s.borrow_mut().open = Some(open));
        deltaui_reactive::on_cleanup(|| STATE.with(|s| s.borrow_mut().open = None));
        // Not part of the app's tree: a window of its own, or a layer over the app.
        let _ = place(open);
    });
}

/// A window of its own on the desktop.
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn place(open: Signal<bool>) -> crate::view::Element {
    crate::view::View::build(crate::window(
        open,
        crate::WindowOptions::new("deltaui devtools").size(960.0, 680.0),
        ui::inspector,
    ))
}

/// On the web and Android: a panel docked at the bottom of the app's window. Not modal, so the
/// app can be used, and picked from, while it is open.
#[cfg(any(target_arch = "wasm32", target_os = "android"))]
fn place(open: Signal<bool>) -> crate::view::Element {
    use crate::prelude::*;
    use crate::view::ViewExt;
    use crate::widgets::overlay::{OverlaySpec, Side, layer_view};
    let window = crate::window::current_window_handle();
    layer_view(
        open,
        || OverlaySpec {
            placement: Some((Side::WindowBottom, 0.0, false)),
            ..Default::default()
        },
        Rc::new(move || {
            crate::view::View::build(
                column((
                    row((
                        text("deltaui devtools").bold().flex(1.0),
                        crate::widgets::icon_button(crate::widgets::Icon::Close, "Close")
                            .on_click(move || open.set(false)),
                    ))
                    .style(|s| s.padding(6.0)),
                    ui::inspector().flex(1.0),
                ))
                .style(move |s| {
                    // As wide as the window (less the layer's margins), half as tall.
                    let (w, h) = window.map_or((360.0, 400.0), |w| {
                        (w.width() - 24.0, (w.height() * 0.5).max(240.0))
                    });
                    crate::widgets::dialog_style(s).width(w).height(h)
                })
                .clip(),
            )
        }),
    )
}

// --- MARK: The inspector

mod ui {
    use super::*;
    use crate::prelude::*;
    use crate::view::{AnyView, ViewExt};

    /// Code-like text: monospace where there is a good one (not on Android, whose fallback
    /// spaces digits apart, nor on the web).
    trait Code {
        fn code(self) -> Self;
    }

    impl Code for crate::widgets::TextView {
        fn code(self) -> Self {
            if cfg!(any(target_os = "android", target_arch = "wasm32")) {
                self
            } else {
                self.mono()
            }
        }
    }

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Tab {
        Elements,
        Reactive,
    }

    /// What a tab remembers while the other one is shown.
    #[derive(Clone, Copy)]
    struct TabState {
        selected: Signal<Option<u64>>,
        expanded: Signal<HashSet<u64>>,
        filter: Signal<String>,
    }

    impl TabState {
        fn new() -> Self {
            Self {
                selected: signal(None),
                expanded: signal(HashSet::new()),
                filter: signal(String::new()),
            }
        }
    }

    /// The data both tabs show, refreshed together.
    #[derive(Clone, Default, PartialEq)]
    struct Data {
        windows: Rc<Vec<WindowElements>>,
        graph: Rc<Vec<GraphNode>>,
    }

    pub(super) fn inspector() -> impl View {
        let tab = signal(Tab::Elements);
        let paused = signal(false);
        let data = signal(Data::default());
        let refresh = move || {
            data.set_if_changed(Data {
                windows: Rc::new(elements()),
                graph: Rc::new(inspect::snapshot()),
            });
        };
        untrack(refresh);
        deltaui_reactive::interval_while(
            move || !paused.get(),
            Duration::from_millis(500),
            refresh,
        );
        let picked = signal(None::<u64>);
        let picking_shown = signal(false);
        let elements_state = TabState::new();
        let reactive_state = TabState::new();
        // Selecting an element outlines it in the app.
        Effect::new(move || {
            let id = elements_state.selected.get();
            untrack(|| super::select(id));
        });
        // A picked node is selected, its ancestors open and the Elements tab shown.
        Effect::new(move || {
            let Some(id) = picked.get() else { return };
            untrack(|| {
                let d = data.get_untracked();
                let parents: HashMap<u64, u64> = d
                    .windows
                    .iter()
                    .flat_map(|w| w.nodes.iter())
                    .filter_map(|n| Some((n.id, n.parent?)))
                    .collect();
                elements_state.expanded.update(|e| {
                    let mut cur = parents.get(&id).copied();
                    while let Some(p) = cur {
                        e.insert(p);
                        cur = parents.get(&p).copied();
                    }
                });
                elements_state.selected.set(Some(id));
                tab.set(Tab::Elements);
            });
        });
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.picked = Some(picked);
            s.picking_shown = Some(picking_shown);
        });
        on_cleanup(move || {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.picked = None;
                s.picking_shown = None;
            });
            set_picking(false);
            super::select(None);
        });

        let root = column((
            row((
                button(text(move || if paused.get() { "Resume" } else { "Pause" }))
                    .on_click(move || paused.update(|p| *p = !*p)),
                button("Refresh").on_click(refresh),
                text(move || {
                    let d = data.get();
                    let elements: usize = d.windows.iter().map(|w| w.nodes.len()).sum();
                    format!("{elements} elements · {} reactive nodes", d.graph.len())
                })
                .muted()
                .ellipsis()
                .style(|s| s.min_width(0.0))
                .flex(1.0),
            ))
            .style(|s| s.padding(8.0).gap(8.0)),
            row((segmented(
                tab,
                [(Tab::Elements, "Elements"), (Tab::Reactive, "Reactive")],
            ),))
            .style(|s| s.padding_xy(8.0, 0.0)),
            // Rebuilt on switching; the state of each tab lives here and stays.
            dynamic(
                move || tab.get(),
                move |t| match t {
                    Tab::Elements => elements_tab(data, elements_state, picking_shown),
                    Tab::Reactive => reactive_tab(data, reactive_state),
                },
            )
            .flex(1.0),
        ))
        .align(Align::Fill)
        .style(|s| s.fill_width().fill_height());
        let element = root.build();
        STATE.with(|s| s.borrow_mut().inspector_node = Some(element.id()));
        element
    }

    // --- Elements

    fn elements_tab(data: Signal<Data>, state: TabState, picking_now: Signal<bool>) -> AnyView {
        let TabState {
            selected, expanded, ..
        } = state;
        let by_id = memo(move || {
            let d = data.get();
            let map: HashMap<u64, ElementNode> = d
                .windows
                .iter()
                .flat_map(|w| w.nodes.iter())
                .map(|n| (n.id, n.clone()))
                .collect();
            Rc::new(map)
        });
        let list = tree(
            move || {
                data.with(|d| {
                    d.windows
                        .iter()
                        .flat_map(|w| w.roots.iter().copied())
                        .collect()
                })
            },
            move |id: &u64| {
                by_id.with(|m| m.get(id).map(|n| n.children.clone()).unwrap_or_default())
            },
            move |id: &u64| {
                let id = *id;
                text(move || by_id.with(|m| m.get(&id).map(row_label).unwrap_or_default()))
                    .code()
                    .font_small()
            },
        )
        .has_children(move |id| by_id.with(|m| m.get(id).is_some_and(|n| !n.children.is_empty())))
        .expanded(expanded)
        .selection(selected);
        let details = dynamic(
            move || {
                selected
                    .get()
                    .and_then(|id| by_id.with(|m| m.get(&id).cloned()))
            },
            |node| match node {
                Some(node) => scroll(text(element_details(&node)).code().font_small().wrap())
                    .style(|s| s.fill_width().fill_height())
                    .into_any(),
                None => text("Select a node, or pick one in the app.")
                    .muted()
                    .wrap()
                    .into_any(),
            },
        );
        column((
            row((
                button(text(move || {
                    if picking_now.get() {
                        "Picking… (Esc)"
                    } else {
                        "Pick"
                    }
                }))
                .on_click(move || set_picking(!picking())),
                text("Click a node in the app to select it.").muted(),
            ))
            .style(|s| s.padding(8.0).gap(8.0)),
            split(
                list.style(|s| s.fill_width().fill_height()),
                column((details,)).style(|s| s.padding(8.0).fill_width().fill_height()),
            )
            .fraction(0.55)
            .style(|s| s.fill_width())
            .flex(1.0),
        ))
        .align(Align::Fill)
        .style(|s| s.fill_width().fill_height())
        .into_any()
    }

    /// The index part of an id (the rest tells apart nodes that used the same slot).
    fn short_id(id: u64) -> u32 {
        id as u32
    }

    fn row_label(n: &ElementNode) -> String {
        let mut s = n.kind.clone();
        if let Some(name) = &n.name {
            let _ = write!(s, " \"{}\"", short(name, 40));
        }
        let _ = write!(s, "  {:.0}×{:.0}", n.rect.width(), n.rect.height());
        s
    }

    fn element_details(n: &ElementNode) -> String {
        let mut s = format!("{}  #{}\n", n.kind, short_id(n.id));
        let r = n.rect;
        let _ = writeln!(
            s,
            "box {:.1}×{:.1} at {:.1}, {:.1}",
            r.width(),
            r.height(),
            r.x0,
            r.y0
        );
        if let Some(label) = &n.label {
            let _ = writeln!(s, "label \"{label}\"");
        } else if let Some(name) = n.name.as_ref().filter(|_| n.text.is_none()) {
            let _ = writeln!(s, "named by its text \"{name}\"");
        }
        if let Some(text) = &n.text {
            let _ = writeln!(s, "text \"{text}\"");
        }
        if !n.states.is_empty() {
            let _ = writeln!(s, "state {}", n.states.join(" · "));
        }
        let _ = writeln!(s, "\nlayout\n  {}", n.layout.join("\n  "));
        let _ = writeln!(
            s,
            "\nstyle ({} layer{})",
            n.styles.len(),
            if n.styles.len() == 1 { "" } else { "s" }
        );
        for (i, l) in n.styles.iter().enumerate() {
            let _ = writeln!(s, "  {}. {}", i + 1, l);
        }
        let _ = write!(
            s,
            "\n{} {}",
            n.children.len(),
            if n.children.len() == 1 {
                "child"
            } else {
                "children"
            }
        );
        s
    }

    // --- Reactive

    fn reactive_tab(data: Signal<Data>, state: TabState) -> AnyView {
        let TabState {
            selected,
            expanded,
            filter,
        } = state;
        let by_id = memo(move || {
            let d = data.get();
            let map: HashMap<u64, GraphNode> = d.graph.iter().map(|n| (n.id, n.clone())).collect();
            Rc::new(map)
        });
        let list = tree(
            move || {
                let f = filter.get().to_lowercase();
                data.with(|d| {
                    if f.is_empty() {
                        d.graph
                            .iter()
                            .filter(|n| n.parent.is_none())
                            .map(|n| n.id)
                            .collect()
                    } else {
                        // Searching: every node whose name, kind or origin matches, flat.
                        d.graph
                            .iter()
                            .filter(|n| node_label(n).to_lowercase().contains(&f))
                            .map(|n| n.id)
                            .collect()
                    }
                })
            },
            move |id: &u64| {
                if !filter.get().is_empty() {
                    return Vec::new();
                }
                by_id.with(|m| m.get(id).map(|n| n.children.clone()).unwrap_or_default())
            },
            move |id: &u64| {
                let id = *id;
                text(move || by_id.with(|m| m.get(&id).map(node_label).unwrap_or_default()))
                    .code()
                    .font_small()
            },
        )
        .has_children(move |id| {
            filter.with(String::is_empty)
                && by_id.with(|m| m.get(id).is_some_and(|n| !n.children.is_empty()))
        })
        .expanded(expanded)
        .selection(selected);
        let details = dynamic(
            move || {
                selected
                    .get()
                    .and_then(|id| by_id.with(|m| m.get(&id).cloned()))
            },
            move |node| match node {
                Some(node) => scroll(graph_details(&node, by_id, selected))
                    .style(|s| s.fill_width().fill_height())
                    .into_any(),
                None => text("Select a node. Name signals with .named(\"…\") to see their values.")
                    .muted()
                    .wrap()
                    .into_any(),
            },
        );
        column((
            row((text_input(filter)
                .placeholder("Filter by name, kind or file")
                .flex(1.0),))
            .style(|s| s.padding(8.0).fill_width()),
            split(
                list.style(|s| s.fill_width().fill_height()),
                column((details,)).style(|s| s.padding(8.0).fill_width().fill_height()),
            )
            .fraction(0.5)
            .style(|s| s.fill_width())
            .flex(1.0),
        ))
        .align(Align::Fill)
        .style(|s| s.fill_width().fill_height())
        .into_any()
    }

    fn kind_name(k: NodeKind) -> &'static str {
        match k {
            NodeKind::Owner => "owner",
            NodeKind::Signal => "signal",
            NodeKind::Memo => "memo",
            NodeKind::Effect => "effect",
        }
    }

    fn node_label(n: &GraphNode) -> String {
        let mut s = kind_name(n.kind).to_string();
        if let Some(name) = &n.name {
            let _ = write!(s, " {name}");
        }
        if let Some(v) = &n.value {
            let _ = write!(s, " = {}", short(v, 40));
        }
        if let Some(at) = n.origin {
            let _ = write!(s, "  {}:{}", file_name(at.file()), at.line());
        }
        if n.runs > 0 {
            let _ = write!(s, "  ×{}", n.runs);
        }
        s
    }

    fn file_name(path: &str) -> &str {
        path.rsplit(['/', '\\']).next().unwrap_or(path)
    }

    fn graph_details(
        n: &GraphNode,
        by_id: Memo<Rc<HashMap<u64, GraphNode>>>,
        selected: Signal<Option<u64>>,
    ) -> impl View {
        let mut s = kind_name(n.kind).to_string();
        if let Some(name) = &n.name {
            let _ = write!(s, " {name}");
        }
        let _ = writeln!(s, "  #{}", short_id(n.id));
        if let Some(at) = n.origin {
            let _ = writeln!(s, "created at {}:{}:{}", at.file(), at.line(), at.column());
        }
        if let Some(v) = &n.value {
            let _ = writeln!(s, "value {v}");
        } else if matches!(n.kind, NodeKind::Signal | NodeKind::Memo) && n.name.is_none() {
            let _ = writeln!(s, "value: name it with .named(\"…\") to see it");
        }
        if matches!(n.kind, NodeKind::Memo | NodeKind::Effect) {
            let _ = writeln!(
                s,
                "ran {} time{}{}",
                n.runs,
                if n.runs == 1 { "" } else { "s" },
                if n.stale { " · waits to run" } else { "" }
            );
        }
        let _ = write!(
            s,
            "owns {} node{}",
            n.children.len(),
            if n.children.len() == 1 { "" } else { "s" }
        );
        let links = |title: &'static str, ids: Vec<u64>| -> AnyView {
            if ids.is_empty() {
                return empty().into_any();
            }
            column((
                text(title).bold().font_small(),
                for_each(
                    move || ids.clone(),
                    |id| *id,
                    move |id| {
                        let label = by_id.with_untracked(|m| {
                            m.get(&id)
                                .map(node_label)
                                .unwrap_or_else(|| format!("#{} (hidden)", short_id(id)))
                        });
                        button(text(label).code().font_small())
                            .on_click(move || selected.set(Some(id)))
                    },
                ),
            ))
            .style(|s| s.gap(2.0))
            .into_any()
        };
        let parent = n.parent.into_iter().collect::<Vec<_>>();
        column((
            text(s).code().font_small().wrap(),
            links("reads", n.sources.clone()),
            links("read by", n.subscribers.clone()),
            links("owner", parent),
        ))
        .style(|s| s.gap(10.0))
    }

    fn short(s: &str, max: usize) -> String {
        let one_line = s.replace('\n', "⏎");
        if one_line.chars().count() <= max {
            one_line
        } else {
            one_line.chars().take(max).collect::<String>() + "…"
        }
    }
}
