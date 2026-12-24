//! Overlays: modal dialogs, popovers, drawers and the layers that menus, tooltips and toasts are
//! built on. An overlay is an extra root of the window's tree, laid out over the app.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui_reactive::{Effect, Owner, Signal, untrack};
use kurbo::{Point, Rect, Size as KSize};
use taffy::Style as TStyle;
use taffy::prelude::*;

use crate::style::Style;
use crate::tree::*;
use crate::view::{Element, View};
use crate::widgets::empty;

/// Where a drawer docks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// The left side, full height.
    Left,
    /// The right side, full height.
    Right,
    /// The bottom, full width (a bottom sheet).
    Bottom,
}

/// Where an overlay puts its content relative to the anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Side {
    /// Below the anchor (flips above if there's no room).
    Below,
    /// Above the anchor (flips below if there's no room).
    Above,
    /// Right of the anchor (flips left if there's no room).
    Right,
    /// Centered at the bottom of the window (the anchor is ignored).
    WindowBottom,
}

/// Placement of an overlay's content; rects are in window coordinates.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placement {
    pub(crate) anchor: Rect,
    pub(crate) side: Side,
    pub(crate) gap: f64,
    /// Centered on the anchor instead of aligned to its start.
    pub(crate) center: bool,
}

/// Distance kept from the window edges.
const EDGE: f64 = 4.0;

impl Placement {
    pub(crate) fn new(anchor: Rect, side: Side) -> Self {
        Self {
            anchor,
            side,
            gap: 4.0,
            center: false,
        }
    }

    /// The content's origin for a window of size `win`; content never leaves the window.
    pub(crate) fn origin(&self, child: KSize, win: KSize) -> Point {
        let (a, w, h, gap) = (self.anchor, child.width, child.height, self.gap);
        let fits_below = a.y1 + gap + h <= win.height - EDGE;
        let fits_above = a.y0 - gap - h >= EDGE;
        let fits_right = a.x1 + gap + w <= win.width - EDGE;
        let fits_left = a.x0 - gap - w >= EDGE;
        let horizontal = |center: bool| {
            if center {
                a.center().x - w / 2.0
            } else if a.x0 + w <= win.width - EDGE {
                a.x0
            } else {
                // Align the right edges instead (e.g. a menu button at the window edge).
                a.x1 - w
            }
        };
        let (x, y) = match self.side {
            Side::Below => {
                let below = fits_below || !fits_above;
                (
                    horizontal(self.center),
                    if below { a.y1 + gap } else { a.y0 - gap - h },
                )
            }
            Side::Above => {
                let above = fits_above || !fits_below;
                (
                    horizontal(self.center),
                    if above { a.y0 - gap - h } else { a.y1 + gap },
                )
            }
            Side::Right => {
                let x = if fits_right || !fits_left {
                    a.x1 + gap
                } else {
                    a.x0 - gap - w
                };
                let y = if a.y0 + h <= win.height - EDGE {
                    a.y0
                } else {
                    a.y1 - h
                };
                (x, y)
            }
            Side::WindowBottom => ((win.width - w) / 2.0, win.height - 4.0 * EDGE - h),
        };
        Point::new(
            x.clamp(EDGE, (win.width - EDGE - w).max(EDGE)),
            y.clamp(EDGE, (win.height - EDGE - h).max(EDGE)),
        )
    }
}

/// A point an overlay follows: whoever owns it moves the point and calls [`Follow::set`].
#[derive(Default)]
pub(crate) struct Follow {
    at: Cell<Rect>,
    content: Cell<Option<NodeId>>,
}

impl Follow {
    pub(crate) fn set(&self, at: Rect) {
        if self.at.replace(at) != at
            && let Some(c) = self.content.get()
        {
            with_tree(|t| {
                if t.exists(c) {
                    t.invalidate_layout(c);
                }
            });
        }
    }
}

/// What an overlay looks like and how it reacts to input.
#[derive(Clone, Default)]
pub(crate) struct OverlaySpec {
    /// Placed next to this node (a popover's trigger).
    pub anchor: Option<NodeId>,
    pub placement: Option<(Side, f64, bool)>,
    /// At least as wide as the anchor (dropdown lists).
    pub match_anchor_width: bool,
    /// Dims the app, centers the content and takes all pointer input.
    pub modal: bool,
    /// Docked to an edge (drawers); implies a scrim.
    pub edge: Option<Edge>,
    pub dismiss_outside: bool,
    pub escape: bool,
    /// Takes no pointer input at all (tooltips).
    pub passive: bool,
    /// Gives the first focusable node of the content the focus.
    pub focus: bool,
    /// Things that count as inside (the anchor).
    pub keep: Vec<NodeId>,
    pub group: Option<LayerGroup>,
    /// Placed at a point of the window (context menus) instead of next to an anchor.
    pub at_point: Option<(f64, f64)>,
    /// Gets the focus when the overlay opens (instead of the first focusable of the content).
    pub focus_node: Option<Option<NodeId>>,
    /// Like `at_point`, for a point that moves.
    pub follow: Option<Rc<Follow>>,
}

/// A shown overlay: its root and the node focused before it opened.
pub(crate) struct Overlay {
    pub root: NodeId,
    win: WinId,
    previous_focus: Option<NodeId>,
    group: Option<LayerGroup>,
    hook: Option<u64>,
}

/// Shows `content` in a layer of `win`. `dismiss` is called when the user closes it.
pub(crate) fn open_overlay(
    win: WinId,
    content: Element,
    spec: &OverlaySpec,
    dismiss: Rc<dyn Fn()>,
) -> Overlay {
    let scrim = crate::theme::theme_peek(|t| t.scrim_color());
    let content = content.id();
    let (root, previous_focus) = with_tree(|t| {
        let scrimmed = spec.modal || spec.edge.is_some();
        let bottom = matches!(spec.placement, Some((Side::WindowBottom, ..)));
        let root = t.new_box(TStyle {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            align_items: if bottom {
                AlignItems::FLEX_END
            } else {
                AlignItems::CENTER
            },
            padding: if bottom {
                taffy::Rect {
                    left: length(12.0),
                    right: length(12.0),
                    top: length(0.0),
                    bottom: length(12.0),
                }
            } else {
                taffy::Rect::zero()
            },
            justify_content: JustifyContent::CENTER,
            size: Size {
                width: percent(1.0),
                height: percent(1.0),
            },
            ..Default::default()
        });
        // The whole layer (scrim and content) fades in, and out when it closes.
        let look = Style::default().fade();
        if scrimmed {
            t.set_style(root, look.background(scrim));
            t.set_block(root, true);
        } else {
            t.set_style(root, look);
        }
        t.add_child(root, content);
        if !spec.passive {
            // Presses inside the content stay there.
            t.set_block(content, true);
        }
        if let Some(edge) = spec.edge {
            t.set_base(content, move |s| {
                s.position = Position::Absolute;
                s.inset = match edge {
                    Edge::Left => taffy::Rect {
                        left: length(0.0),
                        right: auto(),
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    Edge::Right => taffy::Rect {
                        left: auto(),
                        right: length(0.0),
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    Edge::Bottom => taffy::Rect {
                        left: length(0.0),
                        right: length(0.0),
                        top: auto(),
                        bottom: length(0.0),
                    },
                };
            });
        } else if (spec.anchor.is_some()
            || spec.placement.is_some()
            || spec.at_point.is_some()
            || spec.follow.is_some())
            && !bottom
        {
            t.set_base(content, |s| {
                s.position = Position::Absolute;
                s.inset = taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: auto(),
                    bottom: auto(),
                };
            });
        }
        let behavior = LayerBehavior {
            dismiss_outside: spec.dismiss_outside.then(|| dismiss.clone()),
            on_escape: spec.escape.then(|| dismiss.clone()),
            keep: spec.keep.clone(),
            group: spec.group.clone(),
        };
        let previous = t.focused(win);
        if let Some(g) = &spec.group {
            g.borrow_mut().push(root);
        }
        t.add_layer_with(win, root, (0.0, 0.0), behavior);
        if scrimmed {
            let d = dismiss.clone();
            t.set_on_click(root, Rc::new(move || d()));
        }
        (root, previous)
    });
    // Docked at the bottom: above the system's bars and, on Android, the soft keyboard (both in
    // the window's insets), so a toast or a panel with a text field stays in view.
    if matches!(spec.placement, Some((Side::WindowBottom, ..)))
        && let Some(window) = crate::window::current_window_handle()
    {
        Effect::new(move || {
            let bars = window.safe_area();
            with_tree(|t| {
                if t.exists(root) {
                    t.set_base(root, move |s| {
                        s.padding.left = length((12.0 + bars.left) as f32);
                        s.padding.right = length((12.0 + bars.right) as f32);
                        s.padding.bottom = length((12.0 + bars.bottom) as f32);
                    });
                }
            });
        });
    }
    // A dialog is in the middle of what the system's bars and the soft keyboard leave free.
    if spec.modal
        && spec.edge.is_none()
        && let Some(window) = crate::window::current_window_handle()
    {
        Effect::new(move || {
            let bars = window.safe_area();
            with_tree(|t| {
                if t.exists(root) {
                    t.set_base(root, move |s| {
                        s.padding = taffy::Rect {
                            left: length(bars.left as f32),
                            right: length(bars.right as f32),
                            top: length(bars.top as f32),
                            bottom: length(bars.bottom as f32),
                        };
                    });
                }
            });
        });
    }
    if let Some(edge) = spec.edge {
        slide::attach(content, edge, dismiss.clone());
    }
    // Measure, then place next to the anchor (and keep it there while anchor or size change).
    let mut hook = None;
    if let Some(f) = &spec.follow {
        f.content.set(Some(content));
    }
    if (spec.anchor.is_some() || spec.at_point.is_some() || spec.follow.is_some())
        && spec.edge.is_none()
    {
        if spec.match_anchor_width
            && let Some(anchor) = spec.anchor
        {
            with_tree(|t| {
                let w = t.rect_of(anchor).width() as f32;
                t.set_base(content, move |s| s.min_size.width = length(w));
            });
        }
        let (anchor, placement) = (spec.anchor, spec.placement);
        let (at_fixed, follow) = (spec.at_point, spec.follow.clone());
        let match_width = spec.match_anchor_width;
        let window = crate::window::current_window_handle();
        let place = move || -> bool {
            // Nothing opens behind the keyboard.
            let covered = window.map_or(0.0, |w| untrack(|| w.safe_area()).bottom);
            with_tree(|t| {
                if !t.exists(content) || !t.exists(win_root_guard(t, root)) {
                    return false;
                }
                let mut changed = false;
                let at = follow
                    .as_ref()
                    .map(|f| f.at.get())
                    .or(at_fixed.map(|(x, y)| Rect::new(x, y, x, y)));
                let a = match (at, anchor) {
                    (Some(r), _) => r,
                    (None, Some(anchor)) if t.exists(anchor) => {
                        if match_width {
                            let w = t.rect_of(anchor).width() as f32;
                            if t.base_of(content).min_size.width != length(w) {
                                t.set_base(content, move |s| s.min_size.width = length(w));
                                changed = true;
                            }
                        }
                        t.rect_of(anchor)
                    }
                    _ => return false,
                };
                let size = t.size_of(content);
                let win_size = t.window_size(win);
                let (side, gap, center) = if at.is_some() {
                    placement.unwrap_or((Side::Below, 0.0, false))
                } else {
                    placement.unwrap_or((Side::Below, 4.0, false))
                };
                let mut p = Placement::new(a, side);
                p.gap = gap;
                p.center = center;
                let o = p.origin(
                    KSize::new(size.0 as f64, size.1 as f64),
                    KSize::new(win_size.0 as f64, (win_size.1 as f64 - covered).max(0.0)),
                );
                let want = taffy::Rect {
                    left: length(o.x as f32),
                    top: length(o.y as f32),
                    right: auto(),
                    bottom: auto(),
                };
                if t.base_of(content).inset != want {
                    t.set_base(content, move |s| s.inset = want);
                    changed = true;
                }
                changed
            })
        };
        // Once now (the content has its size after a layout), then after every layout.
        with_tree(|t| t.layout(win));
        place();
        with_tree(|t| t.layout(win));
        hook = Some(add_layout_hook(Rc::new(place)));
    }
    match spec.focus_node {
        Some(Some(n)) => {
            crate::input::focus(n);
        }
        Some(None) => {}
        None if spec.focus => {
            crate::input::focus(content);
        }
        None => {}
    }
    Overlay {
        root,
        win,
        previous_focus,
        group: spec.group.clone(),
        hook,
    }
}

/// Removes an overlay; focus that was inside goes back to where it came from.
pub(crate) fn close_overlay(o: &Overlay) {
    if let Some(h) = o.hook {
        remove_layout_hook(h);
    }
    let restore = with_tree(|t| {
        if !t.exists(o.root) {
            return None;
        }
        let inside = t
            .focused(o.win)
            .is_some_and(|f| t.descendants(o.root).contains(&f));
        t.remove_layer(o.root);
        if let Some(g) = &o.group {
            g.borrow_mut().retain(|r| *r != o.root);
        }
        if inside {
            o.previous_focus.filter(|p| t.exists(*p))
        } else {
            None
        }
    });
    if let Some(p) = restore {
        // Later: the overlay's owner may be in the middle of being disposed, and focus
        // handlers of the node behind it read signals. Detached: it must not end with that
        // owner (`focus` checks that the node is still there).
        deltaui_reactive::spawn_detached(async move {
            crate::input::focus(p);
        });
    }
}

/// Shared logic: show `content` in a layer while `open` is true.
pub(crate) fn layer_view(
    open: Signal<bool>,
    spec: impl Fn() -> OverlaySpec + 'static,
    content: Rc<dyn Fn() -> Element>,
) -> Element {
    let parent = Owner::current();
    let win_of = crate::window::capture_window_context();
    let _ = win_of;
    let win = crate::window::current_win_lazy();
    let current: Rc<RefCell<Option<(Owner, Rc<RefCell<Option<Overlay>>>, Rc<Cell<bool>>)>>> =
        Rc::default();
    let spec = Rc::new(spec);
    let close = {
        let current = current.clone();
        move || {
            if let Some((owner, slot, cancelled)) = current.borrow_mut().take() {
                cancelled.set(true);
                owner.dispose();
                if let Some(o) = slot.borrow_mut().take() {
                    close_overlay(&o);
                }
            }
        }
    };
    deltaui_reactive::on_cleanup(close.clone());
    Effect::new(move || {
        let is_open = open.get();
        untrack(|| {
            close();
            if !is_open {
                return;
            }
            let owner = match parent {
                Some(p) if !p.is_disposed() => p.with(Owner::new),
                _ => Owner::new_root(),
            };
            let element = owner.with(|| content());
            let slot: Rc<RefCell<Option<Overlay>>> = Rc::default();
            let cancelled = Rc::new(Cell::new(false));
            {
                let (slot, cancelled, spec) = (slot.clone(), cancelled.clone(), spec.clone());
                let win = win.clone();
                // The window may not exist yet while the app is being built: open on the next turn.
                deltaui_reactive::spawn_local(async move {
                    if cancelled.get() {
                        return;
                    }
                    let Some(w) = win() else { return };
                    let dismiss: Rc<dyn Fn()> = Rc::new(move || open.set(false));
                    let spec = spec();
                    *slot.borrow_mut() = Some(open_overlay(w, element, &spec, dismiss));
                });
            }
            *current.borrow_mut() = Some((owner, slot, cancelled));
        });
    });
    crate::view::View::build(empty())
}

/// A panel sliding in from `edge` while `open` is true, above a dimmed app. Clicking
/// outside or pressing Escape closes it.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let menu_open = signal(false);
/// # let (go_home, settings) = (|| {}, || {});
/// ui! {
///     drawer(menu_open, Edge::Left, move || ui! {
///         column { link("Home", go_home), link("Settings", settings) }
///     })
/// }
/// # }; }
/// ```
pub fn drawer<V: View>(
    open: Signal<bool>,
    edge: Edge,
    content: impl Fn() -> V + 'static,
) -> DrawerView {
    let content: Rc<dyn Fn() -> Element> = Rc::new(move || {
        let window = crate::window::current_window_handle();
        crate::view::ViewExt::style(content(), move |s| {
            let inset = window.map(|w| w.safe_area()).unwrap_or_default();
            let t = crate::theme::theme();
            let pad = crate::space(16.0);
            // Docked to a screen edge: keep clear of the system bars.
            s.padding_each(
                pad + inset.top,
                pad + inset.right,
                pad + inset.bottom,
                pad + inset.left,
            )
            .background(t.surface)
            .color(t.text)
            // 300 px, but a strip of 56 px stays free to tap outside, in a narrow window too.
            .width(crate::window::fit_width(window, 300.0, 28.0))
        })
        .build()
    });
    DrawerView {
        mods: Default::default(),
        open,
        edge,
        content,
        swipe_open: false,
    }
}

/// A drawer; see [`drawer`].
pub struct DrawerView {
    open: Signal<bool>,
    edge: Edge,
    content: Rc<dyn Fn() -> Element>,
    swipe_open: bool,
    mods: crate::view::Mods,
}

impl DrawerView {
    /// Also opens when a finger swipes in from the drawer's screen edge (touch screens).
    pub fn swipe_open(mut self) -> Self {
        self.swipe_open = true;
        self
    }
}

impl crate::view::Widget for DrawerView {
    fn build_node(self) -> Element {
        let (open, edge, content) = (self.open, self.edge, self.content);
        if self.swipe_open && edge != Edge::Bottom {
            #[cfg(target_os = "android")]
            {
                crate::android::exclude_gesture_edge(edge == Edge::Right, true);
                deltaui_reactive::on_cleanup(move || {
                    crate::android::exclude_gesture_edge(edge == Edge::Right, false)
                });
            }
            crate::edge_swipe::on_edge_swipe(edge, move || {
                if open.get_untracked() {
                    return false;
                }
                open.set(true);
                true
            });
        }
        layer_view(
            open,
            move || OverlaySpec {
                edge: Some(edge),
                dismiss_outside: false,
                escape: true,
                focus: true,
                ..Default::default()
            },
            Rc::new(move || content()),
        )
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget DrawerView);

crate::view::element_view!(
    /// What [`modal`] returns.
    ModalView
);

/// A modal dialog shown above the app while `open` is true. Clicking outside of it or
/// pressing Escape closes it (sets `open` to false).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let show_dialog = signal(false);
/// # let delete = || {};
/// ui! {
///     modal(show_dialog, move || ui! {
///         card {
///             column {
///                 text("Delete?"),
///                 button("Yes", on_click: delete),
///             }
///         }
///     })
/// }
/// # }; }
/// ```
pub fn modal<V: View>(open: Signal<bool>, content: impl Fn() -> V + 'static) -> ModalView {
    ModalView::new(move || {
        layer_view(
            open,
            || OverlaySpec {
                modal: true,
                escape: true,
                focus: true,
                ..Default::default()
            },
            Rc::new(move || content().build()),
        )
    })
}

crate::view::element_view!(
    /// What [`popover`] returns.
    PopoverView
);

/// A floating panel anchored below `anchor` while `open` is true. Clicking elsewhere or
/// pressing Escape closes it.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let open = signal(false);
/// let trigger = ui! { button("Menu", on_click: move || open.update(|o| *o = !*o)) }.build();
/// let anchor = trigger.id();
/// ui! {
///     column {
///         trigger,
///         popover(open, anchor, || ui! { column { button("Copy"), button("Paste") } }),
///     }
/// }
/// # }; }
/// ```
pub fn popover<V: View>(
    open: Signal<bool>,
    anchor: NodeId,
    content: impl Fn() -> V + 'static,
) -> PopoverView {
    PopoverView::new(move || {
        layer_view(
            open,
            move || OverlaySpec {
                anchor: Some(anchor),
                dismiss_outside: true,
                escape: true,
                keep: vec![anchor],
                ..Default::default()
            },
            Rc::new(move || content().build()),
        )
    })
}

/// The layer root itself (a hook outliving its overlay finds nothing to place).
fn win_root_guard(_t: &Tree, root: NodeId) -> NodeId {
    root
}

/// The slide of a drawer: in when it opens, and with a finger when it is dragged away.
mod slide {
    use super::*;
    use deltaui_reactive::Instant;
    use std::time::Duration;

    /// How long a drawer takes to slide in or out.
    const SLIDE: f64 = 0.18;
    /// Pixels a finger must move toward the edge before it drags the drawer.
    const DRAG_START: f64 = 8.0;

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Idle,
        Opening(f64),
        Settle(f64),
        Held,
    }

    struct State {
        mode: Mode,
        /// 0 = fully shown, 1 = hidden.
        hidden: f64,
        extent: f64,
        start: (f64, f64),
        from: f64,
        active: bool,
        down: bool,
        last: (f64, f64, Instant),
        velocity: f64,
        since: Instant,
    }

    fn apply(content: NodeId, edge: Edge, st: &State) {
        let off = -(st.extent * st.hidden) as f32;
        with_tree(|t| {
            if t.exists(content) {
                t.set_base(content, move |s| match edge {
                    Edge::Left => s.inset.left = length(off),
                    Edge::Right => s.inset.right = length(off),
                    Edge::Bottom => s.inset.bottom = length(off),
                });
            }
        });
    }

    pub(super) fn attach(content: NodeId, edge: Edge, dismiss: Rc<dyn Fn()>) {
        let st = Rc::new(RefCell::new(State {
            mode: Mode::Opening(0.0),
            hidden: 1.0,
            extent: 0.0,
            start: (0.0, 0.0),
            from: 0.0,
            active: false,
            down: false,
            last: (0.0, 0.0, Instant::now()),
            velocity: 0.0,
            since: Instant::now(),
        }));
        let running = Signal::new(false);
        let tick_state = st.clone();
        let tick_dismiss = dismiss;
        let last_tick = Cell::new(Instant::now());
        let start = Rc::new(move |running: Signal<bool>| {
            if !running.get_untracked() {
                last_tick.set(Instant::now());
                running.set(true);
            }
        });
        let kick = start.clone();
        let tick = {
            let last_tick = Cell::new(Instant::now());
            move || {
                let now = Instant::now();
                let dt = now
                    .duration_since(last_tick.replace(now))
                    .as_secs_f64()
                    .min(0.05);
                // Under reduced motion it gets where it goes in one step.
                let slide = if crate::motion::reduced_motion().get_untracked() {
                    1e-9
                } else {
                    SLIDE
                };
                let mut st = tick_state.borrow_mut();
                let alive = with_tree(|t| t.exists(content));
                if !alive {
                    running.set(false);
                    return;
                }
                if st.extent <= 0.0 {
                    st.extent = with_tree(|t| match edge {
                        Edge::Bottom => t.size_of(content).1,
                        _ => t.size_of(content).0,
                    }) as f64;
                }
                match st.mode {
                    Mode::Opening(p) => {
                        let p = (p + dt / slide).min(1.0);
                        st.hidden = 1.0 - p * (2.0 - p);
                        st.mode = if p >= 1.0 {
                            Mode::Idle
                        } else {
                            Mode::Opening(p)
                        };
                    }
                    Mode::Settle(target) => {
                        let step = dt / slide;
                        st.hidden = if target > st.hidden {
                            (st.hidden + step).min(target)
                        } else {
                            (st.hidden - step).max(target)
                        };
                        if (st.hidden - target).abs() < f64::EPSILON {
                            st.mode = Mode::Idle;
                            if target >= 1.0 {
                                drop(st);
                                running.set(false);
                                tick_dismiss();
                                return;
                            }
                        }
                    }
                    Mode::Idle | Mode::Held => {}
                }
                apply(content, edge, &st);
                if matches!(st.mode, Mode::Idle) {
                    running.set(false);
                }
            }
        };
        // Hidden before the first frame, so it doesn't flash at its place.
        with_tree(|t| {
            t.set_base(content, move |s| match edge {
                Edge::Left => s.inset.left = length(-100_000.0),
                Edge::Right => s.inset.right = length(-100_000.0),
                Edge::Bottom => s.inset.bottom = length(-100_000.0),
            });
        });
        deltaui_reactive::interval_while(move || running.get(), Duration::from_millis(16), tick);
        kick(running);

        let st_ptr = st;
        let kick = start;
        with_tree(|t| {
            t.handlers_mut(content).observe = Some(Rc::new(move |e: &Ptr| {
                if !e.touch {
                    return false;
                }
                let dir = match edge {
                    Edge::Left => (-1.0, 0.0),
                    Edge::Right => (1.0, 0.0),
                    Edge::Bottom => (0.0, 1.0),
                };
                let mut st = st_ptr.borrow_mut();
                let at = (e.wx, e.wy);
                match e.phase {
                    Phase::Down => {
                        st.start = at;
                        st.from = st.hidden;
                        st.active = false;
                        st.down = true;
                        st.last = (at.0, at.1, Instant::now());
                        st.velocity = 0.0;
                    }
                    Phase::Move if st.down => {
                        let (mx, my) = (at.0 - st.start.0, at.1 - st.start.1);
                        let along = mx * dir.0 + my * dir.1;
                        let across = (mx * dir.1).abs() + (my * dir.0).abs();
                        if !st.active && along > DRAG_START && along > across {
                            st.active = true;
                            st.mode = Mode::Held;
                            st.since = Instant::now();
                            crate::input::cancel_press();
                        }
                        if st.active {
                            let now = Instant::now();
                            let dt = now.duration_since(st.last.2).as_secs_f64();
                            if dt > 0.0 {
                                let speed =
                                    ((at.0 - st.last.0) * dir.0 + (at.1 - st.last.1) * dir.1) / dt;
                                st.velocity = st.velocity * 0.4 + speed * 0.6;
                            }
                            st.last = (at.0, at.1, now);
                            let extent = st.extent.max(1.0);
                            st.hidden = (st.from + along.max(0.0) / extent).clamp(0.0, 1.0);
                            apply(content, edge, &st);
                        }
                    }
                    Phase::Up | Phase::Cancel if st.down => {
                        st.down = false;
                        if st.active {
                            st.active = false;
                            // A flick needs a few frames of movement to count (not a jump between two events).
                            let v = if st.since.elapsed().as_secs_f64() > 0.04 {
                                st.velocity
                            } else {
                                0.0
                            };
                            let away = e.phase == Phase::Up
                                && (v > 600.0 || (st.hidden > 0.5 && v > -600.0));
                            st.mode = Mode::Settle(if away { 1.0 } else { 0.0 });
                            drop(st);
                            kick(running);
                        }
                    }
                    _ => {}
                }
                false
            }));
        });
    }
}
