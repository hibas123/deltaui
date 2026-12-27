//! The node tree: structure, styles and layout on Taffy. Painting is in `paint.rs`, input and
//! focus in `input.rs`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::layout::Dim;
use deltaui_reactive::Signal;
use imaging::Painter;
use imaging::record::Scene;
use kurbo::{Point, Size as KSize};
use peniko::Color;
use taffy::Style as TStyle;
use taffy::prelude::*;

use crate::style::{Style, Variant};
use crate::text::{Overflow, TextAlign, TextLeaf, TextStyle};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Interaction {
    Hovered,
    Focused,
    FocusWithin,
}

impl Interaction {
    // Read the state after releasing the tree. An earlier subscriber can move
    // focus again or remove the node before this binding runs.
    fn publish(self, id: NodeId, signal: Signal<bool>) {
        AFTER_TREE.with(|calls| {
            calls.borrow_mut().push(Box::new(move || {
                let active = try_read_tree(|t| t.live_node(id).is_some_and(|n| self.active(n)));
                signal.try_set_if_changed(active.unwrap_or(false));
            }))
        });
    }

    fn active(self, node: &Node) -> bool {
        match self {
            Self::Hovered => node.hot,
            Self::Focused => node.own_focus,
            Self::FocusWithin => node.focus_within,
        }
    }
}

/// Interaction state a custom leaf draws itself in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintState {
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
    /// The text color the node inherits (icons draw in it).
    pub color: Color,
    /// Physical pixels per logical pixel.
    pub scale: f64,
}

/// Draws a custom leaf in its local coordinates.
pub type DrawFn = Rc<dyn Fn(&mut Painter<'_>, KSize, PaintState)>;
/// Measures a custom leaf for an optional maximum width.
pub type MeasureFn = Rc<dyn Fn(Option<f32>) -> (f32, f32)>;

/// A leaf that draws itself (charts, inputs, icons) and may measure itself.
#[derive(Clone, Default)]
pub struct Custom {
    pub measure: Option<MeasureFn>,
    pub draw: Option<DrawFn>,
    /// Draws in the interaction state of its parent (the focus ring of a labelled checkbox).
    pub inherit: bool,
}

/// Boxed: Taffy keeps a slot of this size for every node, with a context or not.
pub(crate) enum Ctx {
    Text(Box<TextLeaf>),
    Custom(Box<Custom>),
    /// Last custom drawing of a detached subtree. Its callbacks are no longer live.
    Frozen(Box<Scene>),
}

/// How a view wants to sit in its parent, beyond what its style says.
#[derive(Clone, Default)]
pub struct Spec {
    /// Flex factor in a row or column.
    pub flex: Option<f64>,
    /// With `flex`: the share starts from a zero basis, so equal factors give equal sizes.
    pub flex_equal: bool,
    /// Alignment inside a grid or overlay (`zstack`), 0 to 1 on both axes.
    pub align: Option<(f32, f32)>,
    /// A grid cell: column, row, column span, row span.
    pub cell: Option<(u16, u16, u16, u16)>,
    /// Fills the space it is offered on both axes (a `zstack`, `center`).
    pub fill: bool,
}

/// Pointer events as handlers see them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}

/// A pointer event in the coordinates of the node that gets it.
#[derive(Clone, Copy, Debug)]
pub struct Ptr {
    pub phase: Phase,
    /// Position relative to the node's top left corner.
    pub x: f64,
    pub y: f64,
    /// Position in the window.
    pub wx: f64,
    pub wy: f64,
    pub button: u8,
    pub touch: bool,
    pub id: u64,
    /// A node below the one that gets this event took the pointer (a button inside a card).
    pub owned: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

pub type PointerFn = Rc<dyn Fn(&Ptr) -> bool>;
pub type WheelFn = Rc<dyn Fn(f64, f64) -> bool>;
pub type KeyFn = Rc<dyn Fn(&ui_events::keyboard::KeyboardEvent) -> bool>;

#[derive(Clone, Default)]
pub struct Handlers {
    pub click: Option<Rc<dyn Fn()>>,
    pub secondary: Option<Rc<dyn Fn(Point)>>,
    pub pointer: Option<PointerFn>,
    pub wheel: Option<WheelFn>,
    pub key: Option<KeyFn>,
    pub focus: Option<Rc<dyn Fn(bool)>>,
    pub hover: Option<Rc<dyn Fn(bool)>>,
    /// Focus entered or left the node or something inside it.
    pub focus_within: Option<Rc<dyn Fn(bool)>>,
    /// Text typed or pasted into a focused node (IME commit included).
    pub text: Option<Rc<dyn Fn(&str)>>,
    /// Input-method composition in progress: the text and the caret inside it.
    pub preedit: Option<Rc<dyn Fn(&str, Option<(usize, usize)>)>>,
    /// Sees every press that starts inside the node, and what follows it, without taking the
    /// pointer from children (gestures).
    pub observe: Option<PointerFn>,
    /// A pinch: the scale factor and the center, local to the node.
    pub pinch: Option<Rc<dyn Fn(f64, f64, f64) -> bool>>,
    /// Sets the node's number (a screen reader's increment, decrement or new value); see
    /// [`NumericValue`].
    pub set_number: Option<Rc<dyn Fn(f64)>>,
    /// It scrolls its content itself, with its wheel handler (a text area): whether there is
    /// anything to scroll. Asked while the tree is borrowed. A finger scrolls it like a scroll
    /// area, and gives it the focus with a tap, not when it goes down.
    pub(crate) own_scroll: Option<Rc<dyn Fn(&Tree) -> bool>>,
}

/// Access to a node's handlers from [`Tree::handlers_mut`]. When it goes away, every handler
/// that was set through it is bound to the owner that was current when it was made.
pub struct HandlersMut<'a> {
    h: &'a mut Handlers,
    before: Handlers,
    owner: Option<deltaui_reactive::Owner>,
}

impl std::ops::Deref for HandlersMut<'_> {
    type Target = Handlers;
    fn deref(&self) -> &Handlers {
        self.h
    }
}

impl std::ops::DerefMut for HandlersMut<'_> {
    fn deref_mut(&mut self) -> &mut Handlers {
        self.h
    }
}

impl Drop for HandlersMut<'_> {
    fn drop(&mut self) {
        let Some(owner) = self.owner else { return };
        // A queued event can outlive its component. Ignore it in that case.
        macro_rules! bind {
            ($($field:ident ( $($arg:ident : $ty:ty),* ) $(-> $ret:ty)?;)*) => {$(
                if let Some(f) = &self.h.$field
                    && !self.before.$field.as_ref().is_some_and(|b| Rc::ptr_eq(b, f))
                {
                    let f = f.clone();
                    self.h.$field = Some(Rc::new(move |$($arg: $ty),*| {
                        if owner.is_disposed() {
                            Default::default()
                        } else {
                            deltaui_reactive::run_handler(owner, || f($($arg),*))
                        }
                    }));
                }
            )*};
        }
        bind! {
            click();
            secondary(p: Point);
            pointer(e: &Ptr) -> bool;
            wheel(dx: f64, dy: f64) -> bool;
            key(k: &ui_events::keyboard::KeyboardEvent) -> bool;
            focus(f: bool);
            hover(f: bool);
            focus_within(f: bool);
            text(t: &str);
            preedit(t: &str, c: Option<(usize, usize)>);
            observe(e: &Ptr) -> bool;
            pinch(s: f64, x: f64, y: f64) -> bool;
            set_number(v: f64);
        }
    }
}

impl Handlers {
    pub(crate) fn any(&self) -> bool {
        self.click.is_some()
            || self.secondary.is_some()
            || self.pointer.is_some()
            || self.wheel.is_some()
            || self.key.is_some()
            || self.focus.is_some()
            || self.hover.is_some()
            || self.focus_within.is_some()
            || self.text.is_some()
            || self.preedit.is_some()
            || self.observe.is_some()
            || self.pinch.is_some()
            || self.set_number.is_some()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Default,
    Pointer,
    Text,
    Grab,
    Grabbing,
    ResizeH,
    ResizeV,
    /// Diagonal resize, from the top left or the bottom right corner.
    ResizeNwse,
    /// Diagonal resize, from the top right or the bottom left corner.
    ResizeNesw,
    Move,
    NotAllowed,
    Crosshair,
}

pub(crate) struct Node {
    pub(crate) id: NodeId,
    /// Keeps the end of a scroll area in view while its content grows.
    pub(crate) follow_end: bool,
    /// Something below this node may draw outside its layout box (a shadow, a transform), so
    /// paint can't skip the subtree from its overflow box alone. Set when such a style is set or
    /// such a subtree is attached; never cleared (a missed skip costs time, not pixels).
    pub(crate) ink_below: bool,
    /// A row or column: gets the theme's default gap.
    pub(crate) stack: bool,
    /// A transparent wrapper (`dynamic`, `show`): it takes the size wishes of its child.
    pub(crate) mirrored: bool,
    pub(crate) parent: Option<NodeId>,
    pub(crate) children: Vec<NodeId>,
    /// Structure: display, direction, alignment, overflow. Shared between nodes with the same
    /// structure (see `Tree::shared_base`): a Taffy style is 560 bytes.
    pub(crate) base: Rc<TStyle>,
    pub(crate) spec: Spec,
    /// The merged style, shared like `base` (see `Tree::shared_style`).
    pub(crate) style: Rc<Style>,
    pub(crate) shown: bool,
    /// The node's own drawing in its local coordinates; rebuilt when it, or its size, changes.
    pub(crate) scene: Option<Box<(Scene, (f32, f32))>>,
    pub(crate) clip: bool,
    pub(crate) cache_raster: bool,
    pub(crate) scroll: (f64, f64),
    /// Created with the first handler: most nodes have none (see [`Node::h`]).
    pub(crate) handlers: Option<Box<Handlers>>,
    pub(crate) focusable: bool,
    /// Takes part in Tab traversal (default for focusable).
    pub(crate) tab_stop: bool,
    pub(crate) cursor: Cursor,
    /// Blocks pointer events from reaching what is below, without handlers of its own.
    pub(crate) block: bool,
    /// Part of the window's own frame (title bar, resize borders): a modal layer's scrim does
    /// not take pointer events away from it.
    pub(crate) chrome: bool,
    /// Pressing it leaves the keyboard focus where it is (toolbars acting on a text field).
    pub(crate) keep_focus: bool,
    /// A finger that drags over this node scrolls the area around it, although the node has a
    /// pointer handler (text that can be selected: a press-and-hold selects, a drag scrolls).
    pub(crate) touch_scroll_through: bool,
    /// A drag gesture is attached. The value says whether it also accepts presses owned by a child.
    pub(crate) drag_gesture: Option<bool>,
    pub(crate) disabled: bool,
    // interaction state (hover/press/focus "within")
    pub(crate) hot: bool,
    pub(crate) active: bool,
    pub(crate) focus_within: bool,
    /// Focused by a touch: no focus ring until the keyboard is used (it would stay on a button
    /// after a tap).
    pub(crate) focus_hidden: bool,
    pub(crate) own_focus: bool,
    pub(crate) label: Option<Rc<str>>,
    pub(crate) role: Option<accesskit::Role>,
    /// Anything the view layer wants to find again.
    pub(crate) tag: Option<&'static str>,
    /// The text a text input holds, for tests.
    pub(crate) value_fn: Option<Rc<dyn Fn() -> String>>,
    /// What a screen reader is told beyond role, name and value.
    pub(crate) a11y: A11yState,
    /// The node whose text names this one (a form label next to its control).
    pub(crate) labelled_by: Option<NodeId>,
    /// Made interactive by `interact` (tests look for these).
    pub(crate) interactive: bool,
    /// Styles applied by views that wrap each other (a widget's own look, then the user's),
    /// merged in order into `style`. Kept only from the second layer on: with one, `style` is
    /// that layer.
    pub(crate) style_layers: Vec<Style>,
    /// How many layers the node has (`style_layers` is empty while it is one).
    pub(crate) layer_count: u8,
    /// It was painted at least once (a change before that has nothing to move from).
    pub(crate) painted: bool,
    /// On its way from one look to the next (see `motion.rs`).
    pub(crate) motion: Option<Box<crate::motion::NodeMotion>>,
}

thread_local! {
    /// What a node without handlers reads: none of them.
    static NO_HANDLERS: &'static Handlers = Box::leak(Box::default());
}

impl Node {
    /// The node's handlers (none set: all empty).
    pub(crate) fn h(&self) -> &Handlers {
        match &self.handlers {
            Some(h) => h,
            None => NO_HANDLERS.with(|h| *h),
        }
    }
}

/// Accessible state of a node set by `interact`.
#[derive(Clone, Debug, Default)]
pub struct A11yState {
    pub checked: Option<bool>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub level: Option<usize>,
    pub has_popup: bool,
    pub description: Option<String>,
    /// A number with its range (sliders, number inputs, progress bars); boxed, as few nodes
    /// have one.
    pub numeric: Option<Box<NumericValue>>,
    /// Changes of the node's text are announced (toasts, field errors).
    pub live: Option<accesskit::Live>,
}

/// A numeric value as screen readers see it: the value, its range and the step of one
/// increment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NumericValue {
    pub value: f64,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
}

/// The state of a finger that goes down on content inside a scroll area.
pub(crate) struct TouchScroll {
    pub id: u64,
    pub area: NodeId,
    pub start: (f64, f64),
    pub last: (f64, f64),
    pub moved: bool,
    /// Recent movement for a flick: (time, dx, dy).
    pub samples: Vec<(f64, f64, f64)>,
}

/// Counters, for tests and benchmarks.
#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    pub layouts: usize,
    pub scene_builds: usize,
    pub scene_appends: usize,
    pub culled: usize,
}

pub type WinId = usize;

/// Layers that belong together (a menu and its submenus): a press in any of them doesn't dismiss
/// the others.
pub type LayerGroup = Rc<std::cell::RefCell<Vec<NodeId>>>;

/// How a layer reacts to input outside its content.
#[derive(Clone, Default)]
pub struct LayerBehavior {
    /// Called when the pointer goes down outside the layer (and outside `keep`).
    pub dismiss_outside: Option<Rc<dyn Fn()>>,
    /// Called on Escape while this is the topmost layer with an escape handler.
    pub on_escape: Option<Rc<dyn Fn()>>,
    /// Nodes (and what is inside them) that count as inside: the anchor of a popover.
    pub keep: Vec<NodeId>,
    /// Layers that belong together (a menu and its submenus) list each other's roots here.
    pub group: Option<LayerGroup>,
}

pub(crate) struct Layer {
    pub(crate) root: NodeId,
    pub(crate) pos: (f32, f32),
    pub(crate) behavior: LayerBehavior,
}

pub(crate) struct Win {
    pub(crate) fling: Option<crate::widgets::touch::Fling>,
    /// A scroll area gliding to where the mouse wheel sent it.
    pub(crate) glide: Option<crate::smooth_scroll::Glide>,
    pub(crate) root: NodeId,
    pub(crate) layers: Vec<Layer>,
    /// Removed nodes still painted while they move to their exit look.
    pub(crate) ghosts: Vec<crate::motion::Ghost>,
    pub(crate) size: (f32, f32),
    pub(crate) scale: f64,
    pub(crate) background: Color,
    pub(crate) hovered: Option<NodeId>,
    pub(crate) pressed: Option<NodeId>,
    /// Pointer handlers that took a pointer on its press: the node and the pointer.
    pub(crate) captured: Vec<(NodeId, u64)>,
    /// Observers of the presses in progress: the node and the pointer.
    pub(crate) observing: Vec<(NodeId, u64)>,
    pub(crate) focused: Option<NodeId>,
    pub(crate) cursor: Cursor,
    /// The last press was a touch (not a mouse or the keyboard): focus moved from then on,
    /// also by code (a drawer focusing its first item), shows no ring until a key is used.
    pub(crate) touch: bool,
}

pub struct Tree {
    pub(crate) taffy: TaffyTree<Ctx>,
    pub(crate) nodes: Vec<Option<Node>>,
    pub(crate) wins: Vec<Option<Win>>,
    // Independent of widget handlers, which are skipped when a subtree disappears.
    interactions: HashMap<NodeId, Vec<(Interaction, Signal<bool>)>>,
    pub text_color: Color,
    pub disabled_text_color: Color,
    /// The gap of rows and columns without a gap of their own.
    pub stack_gap: f32,
    pub stats: Stats,
    pub(crate) raster_cache: crate::raster_cache::Cache,
    pub(crate) scroll_layers: crate::scroll_layer::ScrollLayers,
    /// What each pointer that is down would click on release: the pointer and the node.
    pub(crate) press_target: Vec<(u64, NodeId)>,
    /// A scroll bar thumb being dragged: area, vertical, grab offset along the bar.
    pub(crate) bar_drag: Option<(NodeId, bool, f64)>,
    /// The pointer that drags the thumb.
    pub(crate) bar_pointer: u64,
    /// A finger that may scroll a scroll area (it does once it has moved a little).
    pub(crate) touch_scroll: Option<TouchScroll>,
    /// Modifier keys as of the last input event.
    pub mods: crate::input::Mods,
    /// Something changed since the last frame.
    pub(crate) dirty: bool,
    /// What changed since the last frame, to find the windows to redraw (INC-16); past
    /// [`DIRTY_NODES`] entries, or when the node can't be known, `dirty_all` is set instead.
    dirty_nodes: Vec<NodeId>,
    dirty_all: bool,
    /// The scroll areas that keep their end in view (`follow_end`); may hold removed nodes.
    follow: Vec<NodeId>,
    /// Each [`switcher`](crate::switcher) root with the child it takes its size wishes from. A
    /// wrapper that changes what it shows (`dynamic`) passes the change on to the root. Kept
    /// here, not in the node, because only switchers have one; may hold removed nodes.
    pub(crate) switched: Vec<(NodeId, NodeId)>,
    /// Scroll areas whose content is far taller than what the layout holds (a
    /// `virtual_list` of billions of rows): the content's real height, from which the largest
    /// scroll offset follows. May hold removed nodes.
    virtual_extents: Vec<(NodeId, f64)>,
    /// Scroll areas that were scrolled away from the start: a layout clamps them when their
    /// content shrank (a page switched to a shorter one).
    scrolled: Vec<NodeId>,
    /// Recently used structure styles, newest first (see `shared_base`).
    bases: Vec<Rc<TStyle>>,
    /// Recently set merged styles, newest first (see `shared_style`).
    styles: Vec<Rc<Style>>,
    /// Transitions in progress (see `motion.rs`).
    pub(crate) moving: crate::motion::Moving,
    /// Nodes built inside [`themed`](crate::themed): the theme they are painted with.
    pub(crate) theme_of: HashMap<NodeId, deltaui_reactive::Signal<crate::Theme>>,
    /// The soft keyboard came up: after the next layout, scroll the focused node into view.
    pub(crate) reveal_focus_after_layout: bool,
    /// Nodes to scroll into view within the nearest scroll area around them, once they are
    /// laid out.
    pub(crate) reveal_nearest_after_layout: Vec<NodeId>,
}

/// How many structure styles `Tree::shared_base` remembers.
const SHARED_BASES: usize = 8;

/// How many changed nodes are remembered before every window counts as changed.
const DIRTY_NODES: usize = 256;

thread_local! {
    static TREE: RefCell<Tree> = RefCell::new(Tree::new());
}

/// Geometry queries may run inside a custom drawing, while the tree is being painted.
pub(crate) fn try_read_tree<R>(f: impl FnOnce(&Tree) -> R) -> Option<R> {
    TREE.with(|tree| {
        let tree = tree.try_borrow().ok()?;
        Some(f(&tree))
    })
}

/// Runs `f` on the tree of this thread (all windows live in it).
pub fn with_tree<R>(f: impl FnOnce(&mut Tree) -> R) -> R {
    let r = TREE.with(|t| {
        let mut t = t.borrow_mut();
        if ORPHANS_PENDING.with(|p| p.get()) {
            t.free_orphans();
        }
        f(&mut t)
    });
    // Callbacks the tree had to hold back while it was borrowed run now.
    loop {
        let calls = AFTER_TREE.with(|a| std::mem::take(&mut *a.borrow_mut()));
        if calls.is_empty() {
            break;
        }
        for c in calls {
            c();
        }
    }
    r
}

thread_local! {
    /// Callbacks to run once the tree is free again (see [`after_tree`]).
    static AFTER_TREE: RefCell<Vec<Box<dyn FnOnce()>>> = const { RefCell::new(Vec::new()) };
}

/// Runs `calls` once the current [`with_tree`] has let go of the tree: they are user code
/// (focus handlers) that may use the tree themselves.
pub(crate) fn after_tree(calls: Vec<Box<dyn FnOnce()>>) {
    AFTER_TREE.with(|a| a.borrow_mut().extend(calls));
}

thread_local! {
    /// The nodes built under each owner, to free those that were never mounted when the owner
    /// goes (INC-07).
    static BUILT_IN: RefCell<std::collections::HashMap<deltaui_reactive::Owner, Vec<NodeId>>> =
        RefCell::default();
    /// Nodes of disposed owners, checked the next time the tree is free.
    static ORPHANS: RefCell<Vec<NodeId>> = const { RefCell::new(Vec::new()) };
    static ORPHANS_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Remembers that `id` was built under the current owner.
fn note_built(id: NodeId) {
    let Some(owner) = deltaui_reactive::Owner::current() else {
        return;
    };
    let first = BUILT_IN.with(|b| {
        let mut b = b.borrow_mut();
        let list = b.entry(owner).or_default();
        list.push(id);
        list.len() == 1
    });
    if first {
        deltaui_reactive::on_cleanup(move || {
            let Some(nodes) = BUILT_IN.with(|b| b.borrow_mut().remove(&owner)) else {
                return;
            };
            ORPHANS.with(|o| o.borrow_mut().extend(nodes));
            ORPHANS_PENDING.with(|p| p.set(true));
            // Usually the tree is free now; otherwise the next `with_tree` does it.
            TREE.with(|t| {
                if let Ok(mut t) = t.try_borrow_mut() {
                    t.free_orphans();
                }
            });
        });
    }
}

/// Taffy's ids are slotmap keys: the slot is the low 32 bits, the generation sits above.
pub(crate) fn ix(id: NodeId) -> usize {
    (u64::from(id) & 0xffff_ffff) as usize
}

fn len(v: f64) -> LengthPercentage {
    length(v as f32)
}

impl Tree {
    fn new() -> Self {
        let mut taffy = TaffyTree::new();
        // Rounded when read (`rounded_at`): Taffy's own pass walks the whole tree after every
        // layout, the main cost of a small change in a long list (PERF-02).
        taffy.disable_rounding();
        Self {
            taffy,
            nodes: Vec::new(),
            wins: Vec::new(),
            interactions: HashMap::new(),
            text_color: Color::from_rgb8(225, 228, 235),
            disabled_text_color: Color::from_rgb8(120, 124, 135),
            stack_gap: 8.0,
            stats: Stats::default(),
            raster_cache: Default::default(),
            scroll_layers: Default::default(),
            press_target: Vec::new(),
            bar_drag: None,
            bar_pointer: 0,
            touch_scroll: None,
            mods: Default::default(),
            dirty: true,
            dirty_nodes: Vec::new(),
            dirty_all: true,
            follow: Vec::new(),
            scrolled: Vec::new(),
            switched: Vec::new(),
            virtual_extents: Vec::new(),
            bases: Vec::new(),
            styles: Vec::new(),
            moving: Default::default(),
            theme_of: HashMap::new(),
            reveal_focus_after_layout: false,
            reveal_nearest_after_layout: Vec::new(),
        }
    }

    /// The node `id`. Panics for an id whose node is gone, also when its slot holds a newer
    /// node (the generation differs), instead of addressing that one.
    pub(crate) fn node(&self, id: NodeId) -> &Node {
        self.nodes[ix(id)]
            .as_ref()
            .filter(|n| n.id == id)
            .expect("live node")
    }

    pub(crate) fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.note_dirty(id);
        self.nodes[ix(id)]
            .as_mut()
            .filter(|n| n.id == id)
            .expect("live node")
    }

    /// `id` changed: its window has to be drawn again.
    pub(crate) fn note_dirty(&mut self, id: NodeId) {
        self.dirty = true;
        self.scroll_layer_note(id);
        if self.dirty_all || self.dirty_nodes.last() == Some(&id) {
            return;
        }
        if self.dirty_nodes.len() >= DIRTY_NODES {
            self.dirty_all = true;
            self.dirty_nodes.clear();
        } else {
            self.dirty_nodes.push(id);
        }
    }

    /// Something in `win` changed.
    pub(crate) fn mark_window_dirty(&mut self, win: WinId) {
        match self.wins.get(win).and_then(|w| w.as_ref()).map(|w| w.root) {
            Some(root) => self.note_dirty(root),
            None => self.mark_all_dirty(),
        }
    }

    /// Something changed that may concern every window.
    pub(crate) fn mark_all_dirty(&mut self) {
        self.dirty = true;
        self.scroll_layers.changed_all();
        self.dirty_all = true;
        self.dirty_nodes.clear();
    }

    /// The windows that changed since the last call (`None`: none did), and forgets the changes.
    // The web host has one window and uses `take_dirty`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn take_dirty_windows(&mut self) -> Option<Vec<WinId>> {
        if !std::mem::replace(&mut self.dirty, false) {
            return None;
        }
        let nodes = std::mem::take(&mut self.dirty_nodes);
        let all = std::mem::replace(&mut self.dirty_all, false);
        let live = |w: &Option<Win>| w.is_some();
        if all {
            return Some(
                (0..self.wins.len())
                    .filter(|&i| live(&self.wins[i]))
                    .collect(),
            );
        }
        let mut wins: Vec<WinId> = Vec::new();
        for id in nodes {
            if !self.exists(id) {
                continue;
            }
            if let Some(w) = self.window_of(id)
                && !wins.contains(&w)
            {
                wins.push(w);
            }
        }
        Some(wins)
    }

    /// `win` was just drawn: what changed in it is on the screen. Changes in other windows stay.
    // The web host has one window and uses `take_dirty`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn clear_dirty_for(&mut self, win: WinId) {
        let others = self.wins.iter().flatten().count() > 1;
        if self.dirty_all {
            // Which windows the changes were in is unknown: with one window, it was this one.
            if !others {
                self.dirty_all = false;
                self.dirty = false;
            }
            self.keep_moving();
            return;
        }
        let mut nodes = std::mem::take(&mut self.dirty_nodes);
        nodes.retain(|&id| self.exists(id) && self.window_of(id).is_some_and(|w| w != win));
        self.dirty = !nodes.is_empty();
        self.dirty_nodes = nodes;
        self.keep_moving();
    }

    pub fn exists(&self, id: NodeId) -> bool {
        // (A slot is reused for a new node: the id must be the same one, not just its index.)
        self.nodes
            .get(ix(id))
            .is_some_and(|n| n.as_ref().is_some_and(|n| n.id == id))
            && self.taffy.style(id).is_ok()
    }

    /// Removes the nodes of disposed owners that never got a parent (built but not mounted)
    /// with everything below them. Window and layer roots stay: their windows remove them.
    fn free_orphans(&mut self) {
        ORPHANS_PENDING.with(|p| p.set(false));
        let orphans = ORPHANS.with(|o| std::mem::take(&mut *o.borrow_mut()));
        for id in orphans {
            if !self.exists(id) || self.node(id).parent.is_some() {
                continue;
            }
            let is_root = self
                .wins
                .iter()
                .flatten()
                .any(|w| w.root == id || w.layers.iter().any(|l| l.root == id));
            if !is_root {
                self.remove_subtree(id);
            }
        }
    }

    /// One shared copy of each structure in use: nodes of the same kind (the rows of a list)
    /// point to the same style. A few recent ones are remembered; the newest is tried first.
    fn shared_base(&mut self, base: TStyle) -> Rc<TStyle> {
        if let Some(i) = self.bases.iter().position(|b| **b == base) {
            let b = self.bases.remove(i);
            self.bases.insert(0, b.clone());
            return b;
        }
        let b = Rc::new(base);
        if self.bases.len() >= SHARED_BASES {
            self.bases.pop();
        }
        self.bases.insert(0, b.clone());
        b
    }

    /// Like `shared_base`, for the merged styles: the buttons of a list share theirs.
    fn shared_style(&mut self, style: Style) -> Rc<Style> {
        if let Some(i) = self.styles.iter().position(|s| **s == style) {
            let s = self.styles.remove(i);
            self.styles.insert(0, s.clone());
            return s;
        }
        let s = Rc::new(style);
        if self.styles.len() >= SHARED_BASES {
            self.styles.pop();
        }
        self.styles.insert(0, s.clone());
        s
    }

    fn register(&mut self, id: NodeId, base: TStyle) -> NodeId {
        note_built(id);
        if let Some(scoped) = crate::theme::scoped_theme() {
            self.theme_of.insert(id, scoped);
        }
        let base = self.shared_base(base);
        if self.nodes.len() <= ix(id) {
            self.nodes.resize_with(ix(id) + 1, || None);
        }
        self.nodes[ix(id)] = Some(Node {
            id,
            follow_end: false,
            ink_below: false,
            stack: false,
            mirrored: false,
            parent: None,
            children: Vec::new(),
            base,
            spec: Spec::default(),
            style: self.shared_style(Style::default()),
            shown: true,
            scene: None,
            clip: false,
            cache_raster: false,
            scroll: (0.0, 0.0),
            handlers: None,
            focusable: false,
            tab_stop: true,
            cursor: Cursor::Default,
            block: false,
            chrome: false,
            keep_focus: false,
            touch_scroll_through: false,
            drag_gesture: None,
            disabled: false,
            hot: false,
            active: false,
            focus_within: false,
            own_focus: false,
            focus_hidden: false,
            label: None,
            role: None,
            tag: None,
            value_fn: None,
            a11y: A11yState::default(),
            labelled_by: None,
            interactive: false,
            style_layers: Vec::new(),
            layer_count: 0,
            painted: false,
            motion: None,
        });
        id
    }

    // ---- Creation

    /// A flex container (column by default).
    pub fn new_box(&mut self, mut base: TStyle) -> NodeId {
        // A containing block for absolute children, like every composed node (see `compose`).
        if base.position == Position::Static {
            base.position = Position::Relative;
        }
        let id = self.taffy.new_leaf(base.clone()).unwrap();
        self.register(id, base)
    }

    pub fn new_text(
        &mut self,
        text: String,
        style: TextStyle,
        color: Option<Color>,
        overflow: Overflow,
    ) -> NodeId {
        let leaf = TextLeaf::new(text, style, color, overflow);
        let mut base = TStyle::default();
        if matches!(overflow, Overflow::Clip | Overflow::Ellipsis) {
            base.min_size.width = length(0.0);
            // What is cut off must not widen the scroll extent of the page around it.
            base.overflow.x = taffy::Overflow::Clip;
        }
        let id = self
            .taffy
            .new_leaf_with_context(base.clone(), Ctx::Text(Box::new(leaf)))
            .unwrap();
        self.register(id, base)
    }

    pub fn new_custom(&mut self, custom: Custom) -> NodeId {
        let base = TStyle {
            flex_shrink: 0.0,
            ..Default::default()
        };
        let id = self
            .taffy
            .new_leaf_with_context(base.clone(), Ctx::Custom(Box::new(custom)))
            .unwrap();
        self.register(id, base)
    }

    // ---- Structure

    fn live_node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(ix(id))?.as_ref().filter(|n| n.id == id)
    }

    pub fn children(&self, id: NodeId) -> &[NodeId] {
        self.live_node(id).map_or(&[], |n| n.children.as_slice())
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.live_node(id)?.parent
    }

    pub fn index_in_parent(&self, id: NodeId) -> Option<usize> {
        let p = self.parent(id)?;
        self.children(p).iter().position(|c| *c == id)
    }

    // A detached node with children may itself be an ancestor of the target.
    fn can_attach(&self, parent: NodeId, child: NodeId) -> bool {
        let Some(node) = self.live_node(child) else {
            return false;
        };
        if parent == child || node.parent.is_some() {
            return false;
        }
        if !node.children.is_empty() {
            let mut up = self.parent(parent);
            while let Some(id) = up {
                if id == child {
                    return false;
                }
                up = self.parent(id);
            }
        }
        true
    }

    /// Inserts a detached child. Ignores stale IDs, cycles and already mounted children.
    pub fn insert_child(&mut self, parent: NodeId, index: usize, child: NodeId) {
        let Some(node) = self.live_node(parent) else {
            return;
        };
        if !self.can_attach(parent, child) {
            return;
        }
        let index = index.min(node.children.len());
        self.taffy
            .insert_child_at_index(parent, index, child)
            .unwrap();
        self.scroll_layer_layout(parent);
        self.node_mut(parent).children.insert(index, child);
        self.node_mut(child).parent = Some(parent);
        self.node_mut(parent).scene = None;
        self.compose(child);
        self.compose(parent);
        self.note_ink(child);
    }

    /// Notes on the ancestors of `id` that something below them draws outside its box, if `id`
    /// or its subtree does.
    fn note_ink(&mut self, id: NodeId) {
        let n = self.node(id);
        if !(n.ink_below || n.style.draws_outside()) {
            return;
        }
        let mut cur = n.parent;
        while let Some(p) = cur {
            let Some(node) = self.nodes[ix(p)].as_mut() else {
                return;
            };
            if node.ink_below {
                return;
            }
            node.ink_below = true;
            cur = node.parent;
        }
    }

    pub fn add_child(&mut self, parent: NodeId, child: NodeId) {
        let n = self.children(parent).len();
        self.insert_child(parent, n, child);
    }

    /// Replaces all children of `parent` (the old ones stay alive, detached).
    pub fn set_children(&mut self, parent: NodeId, kids: &[NodeId]) {
        for c in self.children(parent).to_vec() {
            self.detach(c);
        }
        for (i, k) in kids.iter().enumerate() {
            self.insert_child(parent, i, *k);
        }
    }

    /// Replaces the `len` children of `parent` from `start` on with `kids`, in one step: a
    /// child of that range that is in `kids` moves to its new place, one that isn't is
    /// detached (still alive), and the rest of `kids` must be detached nodes. Any reordering
    /// costs one pass over the children, not one per moved child (PERF-06).
    pub fn splice_children(&mut self, parent: NodeId, start: usize, len: usize, kids: &[NodeId]) {
        let Some(node) = self.live_node(parent) else {
            return;
        };
        let Some(end) = start.checked_add(len) else {
            return;
        };
        let Some(old) = node.children.get(start..end) else {
            return;
        };
        let staying: HashSet<NodeId> = kids.iter().copied().collect();
        if staying.len() != kids.len()
            || kids
                .iter()
                .any(|&kid| self.parent(kid) != Some(parent) && !self.can_attach(parent, kid))
            || node.children[..start]
                .iter()
                .chain(&node.children[end..])
                .any(|kid| staying.contains(kid))
        {
            return;
        }
        let gone: Vec<NodeId> = old
            .iter()
            .copied()
            .filter(|c| !staying.contains(c))
            .collect();
        if !gone.is_empty() {
            let mut all = Vec::new();
            for g in &gone {
                all.extend(self.descendants(*g));
            }
            self.drop_interaction_state(&all);
            for g in &gone {
                self.node_mut(*g).parent = None;
            }
        }
        let mut children = std::mem::take(&mut self.node_mut(parent).children);
        children.splice(start..end, kids.iter().copied());
        self.taffy.set_children(parent, &children).unwrap();
        self.scroll_layer_layout(parent);
        self.node_mut(parent).children = children;
        for k in kids {
            if self.node(*k).parent.is_none() {
                self.node_mut(*k).parent = Some(parent);
                self.compose(*k);
                self.note_ink(*k);
            }
        }
        self.node_mut(parent).scene = None;
        self.compose(parent);
    }

    /// Takes `id` out of its parent without destroying it.
    pub fn detach(&mut self, id: NodeId) {
        if let Some(p) = self.parent(id) {
            let all = self.descendants(id);
            self.drop_interaction_state(&all);
            let _ = self.taffy.remove_child(p, id);
            self.scroll_layer_layout(p);
            self.node_mut(p).children.retain(|c| *c != id);
            self.node_mut(p).scene = None;
            self.node_mut(id).parent = None;
        }
    }

    /// Moves a child to another index of the same parent.
    pub fn move_child(&mut self, id: NodeId, to: usize) {
        let Some(p) = self.parent(id) else {
            return;
        };
        let _ = self.taffy.remove_child(p, id);
        self.scroll_layer_layout(p);
        self.node_mut(p).children.retain(|c| *c != id);
        let to = to.min(self.node(p).children.len());
        self.taffy.insert_child_at_index(p, to, id).unwrap();
        self.node_mut(p).children.insert(to, id);
        self.node_mut(p).scene = None;
    }

    pub fn swap_children(&mut self, parent: NodeId, a: usize, b: usize) {
        if a == b {
            return;
        }
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        let kids = self.children(parent);
        if hi >= kids.len() {
            return;
        }
        let (c_lo, c_hi) = (kids[lo], kids[hi]);
        self.move_child(c_hi, lo);
        self.move_child(c_lo, hi);
    }

    /// Removes a node and everything below it.
    pub fn remove_subtree(&mut self, id: NodeId) {
        if !self.exists(id) {
            return;
        }
        if self.exit_if_styled(id) {
            return;
        }
        let all = self.descendants(id);
        self.detach(id);
        self.drop_interaction_state(&all);
        let places = !self.moving.places.is_empty();
        let themed = !self.theme_of.is_empty();
        for n in all.iter().rev() {
            if let Some(bindings) = self.interactions.remove(n) {
                // Closing a whole window bypasses the normal hover and focus transitions.
                for (kind, signal) in bindings {
                    if kind.active(self.node(*n)) {
                        kind.publish(*n, signal);
                    }
                }
            }
            if self.node(*n).cache_raster {
                self.raster_cache.remove(*n);
            }
            let _ = self.taffy.remove(*n);
            self.nodes[ix(*n)] = None;
            if places {
                self.moving.places.remove(n);
            }
            if themed {
                self.theme_of.remove(n);
            }
        }
    }

    pub fn descendants(&self, id: NodeId) -> Vec<NodeId> {
        if self.live_node(id).is_none() {
            return Vec::new();
        }
        let mut all = vec![id];
        let mut i = 0;
        while i < all.len() {
            all.extend(self.node(all[i]).children.iter().copied());
            i += 1;
        }
        all
    }

    // ---- Styles

    /// Adds a layer to the style of a node and returns its slot; see [`set_style_layer`](Self::set_style_layer).
    pub(crate) fn add_style_layer(&mut self, id: NodeId) -> usize {
        let n = self.node_mut(id);
        n.layer_count += 1;
        if n.layer_count == 2 {
            // The first layer was the node's style: from now on the layers are kept.
            let first = Style::clone(&n.style);
            n.style_layers = vec![first, Style::default()];
        } else if n.layer_count > 2 {
            n.style_layers.push(Style::default());
        }
        usize::from(n.layer_count) - 1
    }

    /// Sets one layer of a node's style; the node shows the layers merged, later over earlier.
    pub(crate) fn set_style_layer(&mut self, id: NodeId, slot: usize, style: Style) {
        if self.node(id).layer_count <= 1 {
            self.set_style(id, style);
            return;
        }
        let merged = {
            let n = self.node_mut(id);
            if slot >= n.style_layers.len() {
                n.style_layers.resize(slot + 1, Style::default());
            }
            n.style_layers[slot] = style;
            n.style_layers
                .iter()
                .fold(Style::default(), |acc, l| acc.merged(l))
        };
        self.set_style(id, merged);
    }

    /// Sets the style of a node: visual look, padding, border, gap and size.
    pub fn set_style(&mut self, id: NodeId, style: Style) {
        let n = self.node(id);
        if *n.style == style {
            return;
        }
        let color_changed = n.style.color != style.color
            || n.style.variants.iter().any(|(_, s)| s.color.is_some())
            || style.variants.iter().any(|(_, s)| s.color.is_some());
        let layout_changed = n.style.padding != style.padding
            || n.style.border_width != style.border_width
            || n.style.gap != style.gap
            || n.style.width != style.width
            || n.style.height != style.height
            || n.style.min_width != style.min_width
            || n.style.max_width != style.max_width
            || n.style.min_height != style.min_height
            || n.style.max_height != style.max_height
            || n.style.aspect_ratio != style.aspect_ratio
            || n.style.margin != style.margin
            || n.style.border_sides != style.border_sides
            || n.style.inset != style.inset;
        // Opacity and transform are applied when the window scene is put together: changing
        // them keeps the node's own cached scene.
        let layer_only = n.style.without_layer() == style.without_layer();
        let enters = style.enter.is_some() && n.style.enter.is_none();
        self.before_style_change(id, &style);
        let style = self.shared_style(style);
        let node = self.node_mut(id);
        node.style = style;
        self.note_ink(id);
        if enters {
            self.begin_enter(id);
        }
        let node = self.node_mut(id);
        if layer_only {
            return;
        }
        node.scene = None;
        if color_changed {
            self.invalidate_text_below(id);
        }
        if layout_changed {
            self.compose(id);
            for c in self.node(id).children.clone() {
                self.compose(c);
            }
        }
    }

    pub fn style_of(&self, id: NodeId) -> &Style {
        &self.node(id).style
    }

    /// Changes the structure style (direction, alignment, …) of a node.
    pub fn set_base(&mut self, id: NodeId, f: impl FnOnce(&mut TStyle)) {
        let mut b = TStyle::clone(&self.node(id).base);
        f(&mut b);
        let b = self.shared_base(b);
        self.node_mut(id).base = b;
        self.compose(id);
        for c in self.node(id).children.clone() {
            self.compose(c);
        }
    }

    pub fn set_spec(&mut self, id: NodeId, f: impl FnOnce(&mut Spec)) {
        let mut s = self.node(id).spec.clone();
        f(&mut s);
        self.node_mut(id).spec = s;
        self.compose(id);
        if let Some(p) = self.node(id).parent {
            self.compose(p);
        }
    }

    pub fn spec_of(&self, id: NodeId) -> &Spec {
        &self.node(id).spec
    }

    pub fn base_of(&self, id: NodeId) -> &TStyle {
        &self.node(id).base
    }

    /// Composes the Taffy style of a node from its structure, its style and its place in the
    /// parent.
    pub(crate) fn compose(&mut self, id: NodeId) {
        let n = self.node(id);
        let mut s = TStyle::clone(&n.base);
        let st = &n.style;
        if let Some(p) = st.padding {
            s.padding = taffy::Rect {
                left: len(p.left.get()),
                right: len(p.right.get()),
                top: len(p.top.get()),
                bottom: len(p.bottom.get()),
            };
        }
        if let Some(b) = st.border_width {
            let w = len(b.width.get());
            s.border = taffy::Rect {
                left: w,
                right: w,
                top: w,
                bottom: w,
            };
        }
        if let Some([top, right, bottom, left]) = st.border_sides {
            s.border = taffy::Rect {
                left: len(left),
                right: len(right),
                top: len(top),
                bottom: len(bottom),
            };
        }
        if let Some([top, right, bottom, left]) = st.margin {
            let m = |v: f64| length(v as f32);
            s.margin = taffy::Rect {
                left: m(left),
                right: m(right),
                top: m(top),
                bottom: m(bottom),
            };
        }
        if let Some(inset) = st.inset {
            let side = |v: Option<f64>| v.map_or(auto(), |v| length(v as f32));
            s.position = Position::Absolute;
            s.inset = taffy::Rect {
                left: side(inset.left),
                right: side(inset.right),
                top: side(inset.top),
                bottom: side(inset.bottom),
            };
        }
        if let Some(a) = st.aspect_ratio {
            s.aspect_ratio = Some(a as f32);
        }
        if let Some(g) = st.gap {
            let v = len(g.gap.get());
            s.gap = taffy::Size {
                width: v,
                height: v,
            };
        } else if n.stack {
            let v = length(self.stack_gap);
            s.gap = taffy::Size {
                width: v,
                height: v,
            };
        }
        // What the parent lays out with decides what "stretch" means.
        let (pdisp, pdir) = match n.parent {
            Some(p) => {
                let b = &self.node(p).base;
                (b.display, b.flex_direction)
            }
            None => (Display::Flex, FlexDirection::Column),
        };
        let main_is_x = matches!(pdir, FlexDirection::Row | FlexDirection::RowReverse);
        // A container in a column is as wide as the column (CSS's block): rows, columns, cards.
        // Leaves (text, buttons, icons) stay as wide as their content, and so does everything
        // in a column that aligns its children to the center or the end, or that the app told
        // `shrink_width()`.
        let block_default = pdisp == Display::Flex
            && !main_is_x
            && n.parent.is_some_and(|p| {
                !self.is_scroll_area(p)
                    && matches!(
                        self.node(p).base.align_items,
                        AlignItems::START | AlignItems::FLEX_START
                    )
            })
            && s.display == Display::Flex
            && !n.children.is_empty()
            && n.role.is_none()
            && !n.focusable
            && !n.spec.fill
            && s.size.width == auto()
            && s.align_self.is_none();
        #[cfg(feature = "testing")]
        if let (Some(Dim::Stretch), Some(loc)) = (st.width, st.fill_loc) {
            let parent_mirrored = n.parent.is_some_and(|p| self.node(p).mirrored);
            crate::testing::note_fill_width(
                ix(n.id) as u64,
                loc,
                block_default && !parent_mirrored,
            );
        }
        let mut blocked = false;
        let fill = if n.spec.fill {
            Some(Dim::Stretch)
        } else {
            None
        };
        for (is_x, dim) in [(true, st.width.or(fill)), (false, st.height.or(fill))] {
            let Some(dim) = dim else { continue };
            let v = match dim {
                Dim::Fixed(l) => {
                    // A fixed size along the parent's main axis doesn't shrink; one across it
                    // (the height of a field in a row) leaves the other free to.
                    blocked |= is_x == main_is_x;
                    length(l.get() as f32)
                }
                Dim::Ratio(r) => percent(r as f32),
                Dim::Stretch
                    if n.parent.is_none()
                        && (if is_x { s.size.width } else { s.size.height }) != auto() =>
                {
                    // A window's root has the window's size already.
                    if is_x { s.size.width } else { s.size.height }
                }
                Dim::Stretch => {
                    // (Not with a margin: the full width would overflow by it.)
                    let capped = if is_x { st.max_width } else { st.max_height }.is_some()
                        && st.margin.is_none();
                    if pdisp == Display::Grid {
                        // grid items stretch by default
                        auto()
                    } else if is_x == main_is_x {
                        s.flex_grow = s.flex_grow.max(1.0);
                        if is_x {
                            if s.min_size.width == auto() {
                                s.min_size.width = length(0.0);
                            }
                        } else if s.min_size.height == auto() {
                            s.min_size.height = length(0.0);
                        }
                        auto()
                    } else if capped {
                        // The full width up to the cap, placed by the parent's alignment
                        // (centred in a centred column); stretched, the capped box would sit
                        // at the start, as in CSS.
                        percent(1.0)
                    } else {
                        s.align_self = Some(AlignItems::STRETCH);
                        auto()
                    }
                }
                _ => auto(),
            };
            if is_x {
                s.size.width = v;
            } else {
                s.size.height = v;
            }
        }
        if blocked {
            s.flex_shrink = 0.0;
        }
        if let Some(m) = st.max_width {
            s.max_size.width = length(m as f32);
        }
        if let Some(m) = st.min_width {
            s.min_size.width = length(m as f32);
        }
        if let Some(m) = st.max_height {
            s.max_size.height = length(m as f32);
        }
        if let Some(m) = st.min_height {
            s.min_size.height = length(m as f32);
        }
        // A box in a column is as wide as its content, but never wider than the column (CSS's
        // fit-content): Taffy doesn't clamp a flex container to the room it is offered.
        if pdisp == Display::Flex
            && !main_is_x
            && n.parent.is_some_and(|p| !self.is_scroll_area(p))
            && s.display != Display::None
            && matches!(s.display, Display::Flex | Display::Grid)
            && s.size.width == auto()
            && s.max_size.width == auto()
        {
            s.max_size.width = percent(1.0);
        }
        if block_default && st.width.is_none() {
            s.align_self = Some(AlignItems::STRETCH);
        }
        // A stack with a growing child fills the parent's cross axis: otherwise the child has
        // nothing to grow into.
        if pdisp == Display::Flex
            && n.parent.is_some()
            && s.display == Display::Flex
            && s.align_self.is_none()
        {
            let self_main_is_x = matches!(
                s.flex_direction,
                FlexDirection::Row | FlexDirection::RowReverse
            );
            let own = if self_main_is_x {
                s.size.width
            } else {
                s.size.height
            };
            if self_main_is_x != main_is_x
                && own == auto()
                && n.children.iter().any(|c| {
                    self.taffy
                        .style(*c)
                        .map(|cs| cs.flex_grow > 0.0 && cs.display != Display::None)
                        .unwrap_or(false)
                })
            {
                s.align_self = Some(AlignItems::STRETCH);
            }
        }
        let sp = &n.spec;
        if let Some(f) = sp.flex {
            s.flex_grow = f as f32;
            if sp.flex_equal {
                s.flex_basis = length(0.0);
            }
            if main_is_x {
                s.min_size.width = length(0.0);
            } else {
                s.min_size.height = length(0.0);
            }
        }
        if let Some((ax, ay)) = sp.align {
            let al = |v: f32| {
                if v <= 0.01 {
                    AlignItems::START
                } else if v >= 0.99 {
                    AlignItems::END
                } else {
                    AlignItems::CENTER
                }
            };
            // A fill (stretch) dimension takes the whole cell; the rest is placed.
            let stretches = |d: Option<Dim>| sp.fill || matches!(d, Some(Dim::Stretch));
            s.justify_self = Some(if stretches(st.width) {
                AlignItems::STRETCH
            } else {
                al(ax)
            });
            s.align_self = Some(if stretches(st.height) {
                AlignItems::STRETCH
            } else {
                al(ay)
            });
        }
        if let Some((c, r, cs, rs)) = sp.cell {
            s.grid_column = Line {
                start: line(c as i16 + 1),
                end: taffy::style_helpers::span(cs),
            };
            s.grid_row = Line {
                start: line(r as i16 + 1),
                end: taffy::style_helpers::span(rs),
            };
        }
        if !n.shown {
            s.display = Display::None;
        }
        // Absolute children are placed in their parent (Taffy follows CSS: in the nearest
        // positioned ancestor).
        if s.position == Position::Static {
            s.position = Position::Relative;
        }
        if self.taffy.style(id).map(|old| *old != s).unwrap_or(true) {
            self.taffy.set_style(id, s).unwrap();
            self.scroll_layer_layout(id);
            self.note_dirty(id);
        }
    }

    pub fn set_displayed(&mut self, id: NodeId, shown: bool) {
        if self.node(id).shown != shown {
            self.node_mut(id).shown = shown;
            if !shown {
                let all = self.descendants(id);
                self.drop_interaction_state(&all);
            }
            self.compose(id);
        }
    }

    pub fn displayed(&self, id: NodeId) -> bool {
        self.node(id).shown
    }

    /// Marks a node as a row or column (it gets the theme's default gap).
    pub fn set_stack(&mut self, id: NodeId, stack: bool) {
        self.node_mut(id).stack = stack;
        self.compose(id);
    }

    /// Sets the default gap of rows and columns and the text colors of the theme.
    pub fn set_theme_values(&mut self, text: Color, disabled_text: Color, stack_gap: f32) {
        let colors = self.text_color != text || self.disabled_text_color != disabled_text;
        self.text_color = text;
        self.disabled_text_color = disabled_text;
        if colors {
            for n in self.nodes.iter_mut().flatten() {
                n.scene = None;
            }
        }
        if self.stack_gap != stack_gap {
            self.stack_gap = stack_gap;
            let ids: Vec<NodeId> = self
                .nodes
                .iter()
                .flatten()
                .filter(|n| n.stack)
                .map(|n| n.id)
                .collect();
            for id in ids {
                self.compose(id);
            }
        }
    }

    /// Gives every text node whose size follows the theme its new size.
    pub fn retheme_text(&mut self, theme: &crate::Theme) {
        let ids: Vec<NodeId> = self.nodes.iter().flatten().map(|n| n.id).collect();
        for id in ids {
            let size = match self.taffy.get_node_context(id) {
                Some(Ctx::Text(t)) => t.rule.map(|r| r(theme)),
                _ => None,
            };
            if let Some(size) = size {
                self.set_text_style(id, |s| s.size = size);
            }
        }
    }

    pub fn set_text_rule(&mut self, id: NodeId, rule: Option<fn(&crate::Theme) -> f32>) {
        if let Some(Ctx::Text(t)) = self.taffy.get_node_context_mut(id) {
            t.rule = rule;
        }
    }

    pub fn set_clip(&mut self, id: NodeId, clip: bool) {
        self.node_mut(id).clip = clip;
    }

    /// Makes the node a scroll area on the given axes (it clips and keeps an offset).
    pub fn set_scrollable(&mut self, id: NodeId, x: bool, y: bool) {
        self.node_mut(id).clip = true;
        self.set_base(id, |b| {
            b.overflow = taffy::Point {
                x: if x {
                    taffy::Overflow::Scroll
                } else {
                    taffy::Overflow::Hidden
                },
                y: if y {
                    taffy::Overflow::Scroll
                } else {
                    taffy::Overflow::Hidden
                },
            };
            b.scrollbar_width = 0.0;
        });
        self.node_mut(id).block = true;
    }

    pub fn set_follow_end(&mut self, id: NodeId, follow: bool) {
        self.node_mut(id).follow_end = follow;
        if follow && !self.follow.contains(&id) {
            self.follow.push(id);
        }
    }

    /// Sets what `interact` knows of a node; its number and live setting stay (they are set
    /// on their own, see [`set_numeric`](Self::set_numeric)).
    pub(crate) fn set_a11y(&mut self, id: NodeId, mut state: A11yState) {
        let old = &self.node(id).a11y;
        state.numeric = state.numeric.or_else(|| old.numeric.clone());
        state.live = state.live.or(old.live);
        self.node_mut(id).a11y = state;
    }

    /// The number a screen reader reads on the node (a slider's value and range).
    pub fn set_numeric(&mut self, id: NodeId, value: Option<NumericValue>) {
        if self.node(id).a11y.numeric.as_deref() != value.as_ref() {
            self.node_mut(id).a11y.numeric = value.map(Box::new);
        }
    }

    /// Makes a screen reader announce changes of the node's text (`Polite`: when it is done
    /// speaking; `Assertive`: at once).
    pub fn set_live(&mut self, id: NodeId, live: Option<accesskit::Live>) {
        if self.node(id).a11y.live != live {
            self.node_mut(id).a11y.live = live;
        }
    }

    pub fn set_label(&mut self, id: NodeId, label: Option<Rc<str>>) {
        self.node_mut(id).label = label;
    }

    pub fn set_role(&mut self, id: NodeId, role: accesskit::Role) {
        self.node_mut(id).role = Some(role);
    }

    pub fn set_tag(&mut self, id: NodeId, tag: &'static str) {
        self.node_mut(id).tag = Some(tag);
    }

    pub fn is_interactive(&self, id: NodeId) -> bool {
        self.node(id).interactive
    }

    pub(crate) fn set_interactive(&mut self, id: NodeId) {
        self.node_mut(id).interactive = true;
    }

    pub(crate) fn bind_interaction(&mut self, id: NodeId, kind: Interaction, signal: Signal<bool>) {
        self.interactions
            .entry(id)
            .or_default()
            .push((kind, signal));
        kind.publish(id, signal);
    }

    pub(crate) fn watches_hover(&self, id: NodeId) -> bool {
        self.interactions.get(&id).is_some_and(|bindings| {
            bindings
                .iter()
                .any(|(kind, _)| *kind == Interaction::Hovered)
        })
    }

    pub(crate) fn sync_interaction(&self, id: NodeId, kind: Interaction) {
        let Some(bindings) = self.interactions.get(&id) else {
            return;
        };
        for &(watched, signal) in bindings {
            if watched == kind {
                kind.publish(id, signal);
            }
        }
    }

    pub fn cursor_of(&self, id: NodeId) -> Cursor {
        self.node(id).cursor
    }

    pub fn is_scroll_area(&self, id: NodeId) -> bool {
        self.node(id).clip
            && self
                .taffy
                .style(id)
                .map(|s| {
                    s.overflow.x == taffy::Overflow::Scroll
                        || s.overflow.y == taffy::Overflow::Scroll
                })
                .unwrap_or(false)
    }

    pub fn role_of(&self, id: NodeId) -> Option<accesskit::Role> {
        self.node(id).role
    }

    pub fn value_of(&self, id: NodeId) -> Option<String> {
        self.node(id).value_fn.as_ref().map(|f| f())
    }

    pub(crate) fn set_value_fn(&mut self, id: NodeId, f: Rc<dyn Fn() -> String>) {
        self.node_mut(id).value_fn = Some(f);
    }

    pub fn set_cursor(&mut self, id: NodeId, cursor: Cursor) {
        self.node_mut(id).cursor = cursor;
        // The pointer may be over it already.
        if self.node(id).hot
            && let Some(win) = self.window_of(id)
        {
            self.update_cursor(win);
        }
    }

    pub fn set_touch_scroll_through(&mut self, id: NodeId, through: bool) {
        self.node_mut(id).touch_scroll_through = through;
    }

    pub fn set_keep_focus(&mut self, id: NodeId, keep: bool) {
        self.node_mut(id).keep_focus = keep;
    }

    pub fn set_block(&mut self, id: NodeId, block: bool) {
        self.node_mut(id).block = block;
    }

    pub(crate) fn set_chrome(&mut self, id: NodeId) {
        self.node_mut(id).chrome = true;
    }

    pub fn set_focusable(&mut self, id: NodeId, focusable: bool) {
        self.node_mut(id).focusable = focusable;
    }

    pub fn set_tab_stop(&mut self, id: NodeId, stop: bool) {
        self.node_mut(id).tab_stop = stop;
    }

    pub fn set_disabled(&mut self, id: NodeId, disabled: bool) {
        if self.node(id).disabled != disabled {
            self.node_mut(id).disabled = disabled;
            for d in self.descendants(id) {
                self.node_mut(d).scene = None;
            }
            if disabled {
                self.drop_focus_if_disabled(id);
            }
        }
    }

    /// Whether the node or an ancestor is disabled.
    pub fn is_disabled(&self, mut id: NodeId) -> bool {
        loop {
            let n = self.node(id);
            if n.disabled {
                return true;
            }
            match n.parent {
                Some(p) => id = p,
                None => return false,
            }
        }
    }

    /// The node's handlers, to set some. Handlers set through it run inside the owner that is
    /// current now (the component's), so `use_window`, `use_context` and `on_cleanup` work in them.
    pub fn handlers_mut(&mut self, id: NodeId) -> HandlersMut<'_> {
        let h = &mut **self.node_mut(id).handlers.get_or_insert_default();
        HandlersMut {
            before: h.clone(),
            owner: deltaui_reactive::Owner::current(),
            h,
        }
    }

    pub fn set_on_click(&mut self, id: NodeId, f: Rc<dyn Fn()>) {
        self.handlers_mut(id).click = Some(f);
    }

    // ---- Content setters: each marks only what the change affects.

    /// Redraws a node (a canvas whose data changed). Paint only.
    pub fn invalidate(&mut self, id: NodeId) {
        if self.exists(id) {
            self.node_mut(id).scene = None;
        }
    }

    /// The node's measured size changed (custom leaf): lay out again.
    pub fn invalidate_layout(&mut self, id: NodeId) {
        if self.exists(id) {
            self.scroll_layer_layout(id);
            self.node_mut(id).scene = None;
            let _ = self.taffy.mark_dirty(id);
        }
    }

    /// Shapes all text again (fonts were registered: glyphs that were missing may exist now).
    pub(crate) fn reshape_all(&mut self) {
        self.scroll_layers.changed_all();
        let wins = self.wins.len();
        for w in 0..wins {
            if !self.window_alive(w) {
                continue;
            }
            for id in self.window_nodes(w) {
                if let Some(Ctx::Text(leaf)) = self.taffy.get_node_context_mut(id) {
                    leaf.invalidate();
                    let _ = self.taffy.mark_dirty(id);
                    self.node_mut(id).scene = None;
                } else if matches!(self.taffy.get_node_context(id), Some(Ctx::Custom(_))) {
                    let _ = self.taffy.mark_dirty(id);
                    self.node_mut(id).scene = None;
                }
            }
        }
    }

    pub fn set_text(&mut self, id: NodeId, text: &str) {
        if let Some(Ctx::Text(leaf)) = self.taffy.get_node_context_mut(id) {
            if leaf.text == text {
                return;
            }
            // Text that does not wrap is as big as its glyphs and nothing else: if the new
            // text takes the same room, nothing around it moves (a counter, a clock, a price
            // in tabular digits), and only it is drawn again.
            let before = leaf.fixed_size();
            leaf.text = text.to_string();
            leaf.invalidate();
            if before.is_some() && before == Some(leaf.measure(None)) {
                self.scroll_layer_note(id);
                self.node_mut(id).scene = None;
                return;
            }
        } else {
            return;
        }
        self.taffy.mark_dirty(id).unwrap();
        self.scroll_layer_layout(id);
        self.node_mut(id).scene = None;
    }

    pub fn set_text_style(&mut self, id: NodeId, f: impl FnOnce(&mut TextStyle)) {
        if let Some(Ctx::Text(leaf)) = self.taffy.get_node_context_mut(id) {
            let mut st = leaf.style;
            f(&mut st);
            if st == leaf.style {
                return;
            }
            leaf.style = st;
            leaf.invalidate();
        } else {
            return;
        }
        self.taffy.mark_dirty(id).unwrap();
        self.scroll_layer_layout(id);
        self.node_mut(id).scene = None;
    }

    pub fn set_text_color(&mut self, id: NodeId, color: Option<Color>) {
        if let Some(Ctx::Text(leaf)) = self.taffy.get_node_context_mut(id)
            && leaf.color != color
        {
            leaf.color = color; // no relayout: color is not part of the shaped layout
            self.node_mut(id).scene = None;
        }
    }

    /// Where the lines of a text node sit, and at most how many there are (wrapping text).
    pub fn set_text_layout(&mut self, id: NodeId, align: TextAlign, max_lines: Option<u32>) {
        if let Some(Ctx::Text(leaf)) = self.taffy.get_node_context_mut(id) {
            if leaf.align == align && leaf.max_lines == max_lines {
                return;
            }
            leaf.align = align;
            leaf.max_lines = max_lines;
            leaf.invalidate();
        } else {
            return;
        }
        self.taffy.mark_dirty(id).unwrap();
        self.scroll_layer_layout(id);
        self.node_mut(id).scene = None;
    }

    /// How the text of a text node is cut off; `None` for other nodes.
    pub fn text_overflow(&self, id: NodeId) -> Option<Overflow> {
        match self.taffy.get_node_context(id) {
            Some(Ctx::Text(leaf)) => Some(leaf.overflow),
            _ => None,
        }
    }

    pub fn set_text_overflow(&mut self, id: NodeId, overflow: Overflow) {
        if let Some(Ctx::Text(leaf)) = self.taffy.get_node_context_mut(id) {
            if leaf.overflow != overflow {
                leaf.overflow = overflow;
                leaf.invalidate();
            } else {
                return;
            }
        } else {
            return;
        }
        let cut = matches!(overflow, Overflow::Clip | Overflow::Ellipsis);
        let min = if cut { length(0.0) } else { auto() };
        let ox = if cut {
            taffy::Overflow::Clip
        } else {
            taffy::Overflow::Visible
        };
        self.set_base(id, |b| {
            b.min_size.width = min;
            b.overflow.x = ox;
        });
        self.taffy.mark_dirty(id).unwrap();
        self.scroll_layer_layout(id);
        self.node_mut(id).scene = None;
    }

    pub fn set_custom(&mut self, id: NodeId, custom: Custom) {
        if let Some(Ctx::Custom(c)) = self.taffy.get_node_context_mut(id) {
            **c = custom;
        }
        self.invalidate_layout(id);
    }

    pub fn text_of(&self, id: NodeId) -> String {
        match self.taffy.get_node_context(id) {
            Some(Ctx::Text(t)) => t.text.clone(),
            // Rich text: its plain text is the label.
            Some(Ctx::Custom(_)) if self.node(id).tag == Some("rich_text") => {
                self.node(id).label.as_deref().unwrap_or("").to_string()
            }
            _ => String::new(),
        }
    }

    pub fn is_text(&self, id: NodeId) -> bool {
        match self.taffy.get_node_context(id) {
            Some(Ctx::Text(_)) => true,
            Some(Ctx::Custom(_)) => {
                self.node(id).tag == Some("rich_text") && self.node(id).label.is_some()
            }
            _ => false,
        }
    }

    /// Clears the cached drawing of text and custom nodes below `id` (their inherited color
    /// changed).
    pub(crate) fn invalidate_text_below(&mut self, id: NodeId) {
        for d in self.descendants(id) {
            if matches!(
                self.taffy.get_node_context(d),
                Some(Ctx::Text(_)) | Some(Ctx::Custom(_))
            ) {
                self.node_mut(d).scene = None;
            }
        }
    }

    // ---- Windows

    pub fn new_window(
        &mut self,
        root: NodeId,
        size: (f32, f32),
        scale: f64,
        background: Color,
    ) -> WinId {
        let win = Win {
            fling: None,
            glide: None,
            root,
            layers: Vec::new(),
            ghosts: Vec::new(),
            size,
            scale,
            background,
            hovered: None,
            pressed: None,
            captured: Vec::new(),
            observing: Vec::new(),
            focused: None,
            cursor: Cursor::Default,
            touch: false,
        };
        self.set_base(root, |b| {
            b.size = taffy::Size {
                width: length(size.0),
                height: length(size.1),
            }
        });
        if let Some(i) = self.wins.iter().position(|w| w.is_none()) {
            self.wins[i] = Some(win);
            i
        } else {
            self.wins.push(Some(win));
            self.wins.len() - 1
        }
    }

    /// Closes a window and destroys its nodes.
    pub fn close_window(&mut self, win: WinId) {
        if let Some(w) = self.wins.get_mut(win).and_then(|w| w.take()) {
            self.raster_cache.close_window(win);
            for l in w.layers {
                self.remove_subtree(l.root);
            }
            for g in w.ghosts {
                self.remove_subtree(g.root);
            }
            self.remove_subtree(w.root);
        }
    }

    pub(crate) fn win(&self, win: WinId) -> &Win {
        self.wins[win].as_ref().expect("live window")
    }

    pub(crate) fn win_mut(&mut self, win: WinId) -> &mut Win {
        self.wins[win].as_mut().expect("live window")
    }

    pub fn window_alive(&self, win: WinId) -> bool {
        self.wins.get(win).is_some_and(|w| w.is_some())
    }

    pub fn window_root(&self, win: WinId) -> NodeId {
        self.win(win).root
    }

    /// Returns zero size for an already closed window.
    pub fn window_size(&self, win: WinId) -> (f32, f32) {
        self.wins
            .get(win)
            .and_then(Option::as_ref)
            .map_or((0.0, 0.0), |w| w.size)
    }

    pub fn set_window_root(&mut self, win: WinId, root: NodeId) {
        let size = self.win(win).size;
        let old = self.win(win).root;
        self.win_mut(win).root = root;
        self.set_base(root, |b| {
            b.size = taffy::Size {
                width: length(size.0),
                height: length(size.1),
            }
        });
        if old != root {
            self.remove_subtree(old);
        }
    }

    pub fn resize(&mut self, win: WinId, size: (f32, f32), scale: f64) {
        let w = self.win_mut(win);
        let changed = w.size != size;
        let rescaled = w.scale != scale;
        w.size = size;
        w.scale = scale;
        if changed {
            let root = w.root;
            let layers: Vec<_> = w.layers.iter().map(|l| l.root).collect();
            self.set_base(root, |b| {
                b.size = taffy::Size {
                    width: length(size.0),
                    height: length(size.1),
                }
            });
            for l in layers {
                let _ = self.taffy.mark_dirty(l);
            }
        }
        if rescaled {
            // Custom drawings are told the scale (`PaintState::scale`) and may put their edges
            // on device pixels with it; at the same size their scenes would be kept otherwise.
            for id in self.window_nodes(win) {
                if matches!(self.taffy.get_node_context(id), Some(Ctx::Custom(_))) {
                    self.node_mut(id).scene = None;
                }
            }
        }
    }

    pub fn window_scale(&self, win: WinId) -> f64 {
        self.win(win).scale
    }

    pub fn set_background(&mut self, win: WinId, color: Color) {
        self.win_mut(win).background = color;
    }

    /// The window a node belongs to.
    pub fn window_of(&self, mut id: NodeId) -> Option<WinId> {
        while let Some(p) = self.node(id).parent {
            id = p;
        }
        self.wins.iter().position(|w| {
            w.as_ref().is_some_and(|w| {
                w.root == id
                    || w.layers.iter().any(|l| l.root == id)
                    || w.ghosts.iter().any(|g| g.root == id)
            })
        })
    }

    // ---- Layers (popups, dialogs, tooltips)

    /// Shows `root` over the window at `pos`. The root should not have a parent.
    pub fn add_layer(&mut self, win: WinId, root: NodeId, pos: (f32, f32)) {
        self.add_layer_with(win, root, pos, LayerBehavior::default());
    }

    pub fn add_layer_with(
        &mut self,
        win: WinId,
        root: NodeId,
        pos: (f32, f32),
        behavior: LayerBehavior,
    ) {
        self.win_mut(win).layers.push(Layer {
            root,
            pos,
            behavior,
        });
        self.mark_window_dirty(win);
    }

    /// Whether `id` is inside the layer's root or one of its kept nodes.
    pub(crate) fn inside_layer(
        &self,
        layer_root: NodeId,
        keep: &[NodeId],
        id: Option<NodeId>,
    ) -> bool {
        let mut cur = id;
        while let Some(i) = cur {
            if i == layer_root || keep.contains(&i) {
                return true;
            }
            cur = self.node(i).parent;
        }
        false
    }

    pub fn remove_layer(&mut self, root: NodeId) {
        let win = self.window_of(root);
        if let Some(win) = win {
            self.mark_window_dirty(win);
        }
        for w in self.wins.iter_mut().flatten() {
            w.layers.retain(|l| l.root != root);
        }
        if let Some(win) = win
            && self.exists(root)
            && self.begin_exit(root, win)
        {
            return;
        }
        self.remove_subtree(root);
    }

    pub fn move_layer(&mut self, root: NodeId, pos: (f32, f32)) {
        for w in self.wins.iter_mut().flatten() {
            if let Some(l) = w.layers.iter_mut().find(|l| l.root == root) {
                l.pos = pos;
            }
        }
    }

    pub fn layers(&self, win: WinId) -> Vec<NodeId> {
        self.win(win).layers.iter().map(|l| l.root).collect()
    }

    // ---- Layout

    /// Lays out whatever is dirty in the window.
    pub fn layout(&mut self, win: WinId) -> bool {
        let (size, root, layers) = {
            let w = self.win(win);
            (
                w.size,
                w.root,
                w.layers.iter().map(|l| l.root).collect::<Vec<_>>(),
            )
        };
        let mut did = false;
        let mut kept = std::mem::take(&mut self.follow);
        kept.retain(|n| self.exists(*n) && self.node(*n).follow_end);
        self.follow = kept;
        let follow: Vec<(NodeId, bool)> = self
            .follow
            .iter()
            .copied()
            .filter(|n| self.window_of(*n) == Some(win))
            .map(|n| {
                let (_, my) = self.scroll_max(n);
                (n, self.node(n).scroll.1 >= my - 1.0)
            })
            .collect();
        for r in std::iter::once(root).chain(layers) {
            if !self.taffy.dirty(r).unwrap_or(true) {
                continue;
            }
            did = true;
            self.stats.layouts += 1;
            self.taffy
                .compute_layout_with_measure(
                    r,
                    taffy::Size {
                        width: AvailableSpace::Definite(size.0),
                        height: AvailableSpace::Definite(size.1),
                    },
                    |mut inputs, _id, ctx, style| {
                        // During intrinsic flex sizing, padding can exceed the provisional
                        // parent width. Taffy 0.16 can pass that negative inner size through
                        // a percentage cap to a stretched leaf. Its overflow uses the raw
                        // measurement, before the final box is floored at zero.
                        let nonnegative = |size: Option<f32>| size.map(|v| v.max(0.0));
                        inputs.parent_size = inputs.parent_size.map(nonnegative);
                        inputs.known_dimensions = inputs.known_dimensions.map(nonnegative);
                        taffy::compute_leaf_layout(
                            inputs,
                            style,
                            |_, _| 0.0,
                            |known, avail| {
                                let max_w = known.width.or(match avail.width {
                                    AvailableSpace::Definite(w) => Some(w.max(0.0)),
                                    AvailableSpace::MinContent => Some(0.0),
                                    AvailableSpace::MaxContent => None,
                                });
                                let (w, h) = match ctx {
                                    Some(Ctx::Text(t)) => t.measure(max_w),
                                    Some(Ctx::Custom(c)) => {
                                        c.measure.as_ref().map(|m| m(max_w)).unwrap_or((0.0, 0.0))
                                    }
                                    Some(Ctx::Frozen(_)) | None => (0.0, 0.0),
                                };
                                taffy::Size {
                                    width: known.width.unwrap_or(w).max(0.0),
                                    height: known.height.unwrap_or(h).max(0.0),
                                }
                            },
                        )
                    },
                )
                .unwrap();
        }
        #[cfg(debug_assertions)]
        if did {
            for r in std::iter::once(root).chain(self.layers(win)) {
                self.warn_overflow(r);
            }
        }
        for (n, at_end) in follow {
            if at_end && self.exists(n) {
                let (_, my) = self.scroll_max(n);
                self.node_mut(n).scroll.1 = my;
            }
        }
        if did {
            self.clamp_scrolled(win);
        }
        if std::mem::take(&mut self.reveal_focus_after_layout)
            && let Some(focused) = self.win(win).focused
            && self.exists(focused)
        {
            self.reveal(focused);
        }
        if !self.reveal_nearest_after_layout.is_empty() {
            for id in std::mem::take(&mut self.reveal_nearest_after_layout) {
                if !self.exists(id) {
                    continue;
                }
                if self.window_of(id) == Some(win) {
                    self.reveal_in_nearest(id);
                } else {
                    self.reveal_nearest_after_layout.push(id);
                }
            }
        }
        #[cfg(feature = "testing")]
        crate::testing::flush_fill_width();
        did
    }

    /// Debug builds: says (once per node and size) where a child sticks out of a parent that
    /// neither clips nor scrolls, which is how long text runs over the layout around it. Turned
    /// off with `DELTAUI_OVERFLOW_WARN=0`.
    #[cfg(debug_assertions)]
    fn warn_overflow(&self, root: NodeId) {
        use std::cell::RefCell;
        use std::collections::HashSet;
        thread_local! {
            static SEEN: RefCell<HashSet<(NodeId, i32, i32)>> = RefCell::new(HashSet::new());
            static ON: bool = std::env::var("DELTAUI_OVERFLOW_WARN").map_or(true, |v| v != "0");
        }
        if !ON.with(|on| *on) || !self.exists(root) {
            return;
        }
        let describe = |id: NodeId| -> String {
            match self.taffy.get_node_context(id) {
                Some(Ctx::Text(t)) => {
                    format!("text {:?}", t.text.chars().take(40).collect::<String>())
                }
                _ => match self.label_of(id) {
                    Some(l) => format!("node {:?}", &*l),
                    None => format!("node {id:?}"),
                },
            }
        };
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let n = self.node(id);
            stack.extend(n.children.iter().copied().filter(|c| self.exists(*c)));
            if n.clip
                || matches!(self.taffy.get_node_context(id), Some(Ctx::Text(_)))
                || n.children.is_empty()
            {
                continue;
            }
            let mine = self.taffy.unrounded_layout(id);
            let (cx, cy) = (
                n.base.overflow.x == taffy::Overflow::Visible,
                n.base.overflow.y == taffy::Overflow::Visible,
            );
            for &c in &n.children {
                if !self.exists(c) || self.node(c).base.position == taffy::Position::Absolute {
                    continue;
                }
                let l = self.taffy.unrounded_layout(c);
                let (right, bottom) = (
                    l.location.x + l.size.width - mine.size.width,
                    l.location.y + l.size.height - mine.size.height,
                );
                let (wide, tall) = (cx && right > 1.0, cy && bottom > 1.0);
                if (wide || tall)
                    && SEEN.with_borrow_mut(|s| {
                        s.insert((c, mine.size.width as i32, mine.size.height as i32))
                    })
                {
                    eprintln!(
                        "deltaui: {} sticks out of its parent ({}) by {:.0}x{:.0} px (parent {:.0}x{:.0}); \
                         make text ellipsize or wrap, or let the parent grow or clip \
                         (DELTAUI_OVERFLOW_WARN=0 hides this)",
                        describe(c),
                        describe(id),
                        right.max(0.0),
                        bottom.max(0.0),
                        mine.size.width,
                        mine.size.height,
                    );
                }
            }
        }
    }

    // ---- Geometry

    /// The node's layout rounded to whole pixels as Taffy's rounding pass does it
    /// (`taffy::round_layout`), for a node whose parent sits at `at` (unrounded, from the layout
    /// root). Rounding on read touches only the nodes that are read.
    pub(crate) fn rounded_at(&self, id: NodeId, at: (f64, f64)) -> taffy::Layout {
        let u = *self.taffy.unrounded_layout(id);
        // In `f64`: far from the layout root (a list of billions of rows) `f32` cannot tell
        // the pixels apart any more. What is read back is small again.
        let (px, py) = at;
        let f = |v: f32| f64::from(v);
        let (x, y) = (px + f(u.location.x), py + f(u.location.y));
        let r = f64::round;
        let d = |a: f64, b: f64| (r(a) - r(b)) as f32;
        let mut l = u;
        l.location.x = d(x, px);
        l.location.y = d(y, py);
        l.size.width = d(x + f(u.size.width), x);
        l.size.height = d(y + f(u.size.height), y);
        l.scrollbar_size.width = u.scrollbar_size.width.round();
        l.scrollbar_size.height = u.scrollbar_size.height.round();
        l.border.left = d(x + f(u.border.left), x);
        l.border.right = d(x + f(u.size.width), x + f(u.size.width - u.border.right));
        l.border.top = d(y + f(u.border.top), y);
        l.border.bottom = d(y + f(u.size.height), y + f(u.size.height - u.border.bottom));
        l.padding.left = d(x + f(u.padding.left), x);
        l.padding.right = d(x + f(u.size.width), x + f(u.size.width - u.padding.right));
        l.padding.top = d(y + f(u.padding.top), y);
        l.padding.bottom = d(
            y + f(u.size.height),
            y + f(u.size.height - u.padding.bottom),
        );
        let o = u.scrollable_overflow_rect;
        l.scrollable_overflow_rect = taffy::ScrollableOverflow::new(
            taffy::Rect {
                left: d(x + f(o.left()), x),
                right: d(x + f(o.right()), x),
                top: d(y + f(o.top()), y),
                bottom: d(y + f(o.bottom()), y),
            },
            o.is_reversed(),
        );
        l
    }

    /// Where a node's children are measured from, unrounded, from the layout root: the input of
    /// [`rounded_at`](Self::rounded_at) for its children.
    pub(crate) fn unrounded_below(&self, at: (f64, f64), id: NodeId) -> (f64, f64) {
        let u = self.taffy.unrounded_layout(id);
        (
            at.0 + f64::from(u.location.x),
            at.1 + f64::from(u.location.y),
        )
    }

    /// The node's layout, rounded to whole pixels the way Taffy's rounding pass does it
    /// (`taffy::round_layout`).
    pub fn layout_of(&self, id: NodeId) -> taffy::Layout {
        let mut at = (0.0, 0.0);
        let mut cur = self.node(id).parent;
        while let Some(p) = cur {
            let u = self.taffy.unrounded_layout(p);
            at.0 += f64::from(u.location.x);
            at.1 += f64::from(u.location.y);
            cur = self.node(p).parent;
        }
        self.rounded_at(id, at)
    }

    /// Scrolls the scroll areas around `id` so that it is inside their views (like a person
    /// scrolling to what they want to click).
    pub fn reveal(&mut self, id: NodeId) {
        let mut cur = self.node(id).parent;
        while let Some(area) = cur {
            if self.is_scroll_area(area) {
                self.scroll_to_show(area, id);
            }
            cur = self.node(area).parent;
        }
    }

    /// Like [`reveal`](Self::reveal), but only the nearest scroll area around `id` moves:
    /// for what should not drag the page along, like the tab that was selected.
    fn reveal_in_nearest(&mut self, id: NodeId) {
        let mut cur = self.node(id).parent;
        while let Some(area) = cur {
            if self.is_scroll_area(area) {
                self.scroll_to_show(area, id);
                return;
            }
            cur = self.node(area).parent;
        }
    }

    fn scroll_to_show(&mut self, area: NodeId, id: NodeId) {
        let (a, r) = (self.rect_of(area), self.rect_of(id));
        let dy = if r.y1 > a.y1 {
            (r.y1 - a.y1).min(r.y0 - a.y0).max(0.0)
        } else if r.y0 < a.y0 {
            r.y0 - a.y0
        } else {
            0.0
        };
        let dx = if r.x1 > a.x1 {
            (r.x1 - a.x1).min(r.x0 - a.x0).max(0.0)
        } else if r.x0 < a.x0 {
            r.x0 - a.x0
        } else {
            0.0
        };
        if dx != 0.0 || dy != 0.0 {
            self.scroll_by(area, dx, dy);
        }
    }

    /// The rectangle of a node in its window (scroll offsets applied), in logical pixels.
    /// Returns the empty rectangle for a stale id.
    pub fn rect_of(&self, id: NodeId) -> kurbo::Rect {
        if !self.exists(id) {
            return kurbo::Rect::ZERO;
        }
        let mut chain = vec![id];
        while let Some(p) = self.node(*chain.last().unwrap()).parent {
            chain.push(p);
        }
        let top = *chain.last().unwrap();
        let (mut x, mut y) = (0.0, 0.0);
        if let Some(w) = self
            .wins
            .iter()
            .flatten()
            .find(|w| w.root == top || w.layers.iter().any(|l| l.root == top))
            && let Some(l) = w.layers.iter().find(|l| l.root == top)
        {
            x += l.pos.0 as f64;
            y += l.pos.1 as f64;
        }
        let mut at = (0.0, 0.0);
        let mut size = (0.0, 0.0);
        for (i, n) in chain.iter().rev().enumerate() {
            let l = self.rounded_at(*n, at);
            at = self.unrounded_below(at, *n);
            size = (l.size.width as f64, l.size.height as f64);
            if i > 0 {
                x += l.location.x as f64;
                y += l.location.y as f64;
            }
            if i + 1 < chain.len() {
                let s = self.node(*n).scroll;
                x -= s.0;
                y -= s.1;
            }
        }
        kurbo::Rect::from_origin_size((x, y), size)
    }

    /// Size of a node as laid out.
    pub fn size_of(&self, id: NodeId) -> (f32, f32) {
        let l = self.layout_of(id);
        (l.size.width, l.size.height)
    }

    /// The position of a node relative to its parent.
    pub fn location_of(&self, id: NodeId) -> (f32, f32) {
        let l = self.layout_of(id);
        (l.location.x, l.location.y)
    }

    /// Size of the content of a scroll area.
    pub fn content_size(&self, id: NodeId) -> (f32, f32) {
        let l = self.layout_of(id);
        (
            l.scrollable_overflow_rect.right() - l.scrollable_overflow_rect.left(),
            l.scrollable_overflow_rect.bottom() - l.scrollable_overflow_rect.top(),
        )
    }

    // ---- Scrolling

    pub fn scroll_offset(&self, id: NodeId) -> (f64, f64) {
        self.node(id).scroll
    }

    /// The largest scroll offset on both axes.
    pub fn scroll_max(&self, id: NodeId) -> (f64, f64) {
        let l = self.layout_of(id);
        let y = match self.virtual_extents.iter().find(|(n, _)| *n == id) {
            Some((_, extent)) => (extent - f64::from(l.size.height)).max(0.0),
            None => l.scroll_height() as f64,
        };
        (l.scroll_width() as f64, y)
    }

    /// Tells that the content of scroll area `id` is `extent` px tall although the layout holds
    /// less of it (`None`: it holds all of it). The scroll offset, its range and the scroll bar
    /// follow `extent`; what is drawn follows the layout.
    pub(crate) fn set_virtual_extent(&mut self, id: NodeId, extent: Option<f64>) {
        let known = self.virtual_extents.iter().position(|(n, _)| *n == id);
        match (known, extent) {
            (Some(at), Some(e)) => self.virtual_extents[at].1 = e,
            (None, Some(e)) => {
                let mut list = std::mem::take(&mut self.virtual_extents);
                list.retain(|(n, _)| self.exists(*n));
                list.push((id, e));
                self.virtual_extents = list;
            }
            (Some(at), None) => {
                self.virtual_extents.swap_remove(at);
            }
            (None, None) => {}
        }
    }

    /// Moves the offset (clamped). Returns whether it changed.
    pub fn scroll_to(&mut self, id: NodeId, x: f64, y: f64) -> bool {
        let (mx, my) = self.scroll_max(id);
        let n = self.node_mut(id);
        let new = (x.clamp(0.0, mx.max(0.0)), y.clamp(0.0, my.max(0.0)));
        let moved = new != n.scroll;
        n.scroll = new;
        self.note_scrolled(id, new);
        if moved {
            self.scroll_layer_scrolled(id);
        }
        moved
    }

    /// Sets the offset as it is, beyond the ends too (a pull past the top shows as a negative one).
    pub(crate) fn set_scroll_raw(&mut self, id: NodeId, scroll: (f64, f64)) {
        let n = self.node_mut(id);
        let moved = n.scroll != scroll;
        n.scroll = scroll;
        self.note_scrolled(id, scroll);
        if moved {
            self.scroll_layer_scrolled(id);
        }
    }

    fn note_scrolled(&mut self, id: NodeId, scroll: (f64, f64)) {
        if (scroll.0 > 0.0 || scroll.1 > 0.0) && !self.scrolled.contains(&id) {
            self.scrolled.push(id);
        }
    }

    /// After a layout: an offset past the end of content that shrank moves back to the end,
    /// so nothing stays out of reach. A pull past the start (negative) is left alone.
    fn clamp_scrolled(&mut self, win: WinId) {
        let mut scrolled = std::mem::take(&mut self.scrolled);
        scrolled.retain(|&n| {
            if !self.exists(n) {
                return false;
            }
            if self.window_of(n) != Some(win) {
                return true;
            }
            let (mx, my) = self.scroll_max(n);
            let s = self.node(n).scroll;
            let clamped = (s.0.min(mx.max(0.0)), s.1.min(my.max(0.0)));
            if clamped != s {
                // `node_mut` marks it to be drawn again.
                self.node_mut(n).scroll = clamped;
                self.scroll_layer_scrolled(n);
            }
            clamped.0 > 0.0 || clamped.1 > 0.0
        });
        self.scrolled = scrolled;
    }

    pub fn scroll_by(&mut self, id: NodeId, dx: f64, dy: f64) -> bool {
        let s = self.node(id).scroll;
        self.scroll_to(id, s.0 + dx, s.1 + dy)
    }

    /// Whether anything changed since the last call.
    pub fn take_dirty(&mut self) -> bool {
        self.dirty_nodes.clear();
        self.dirty_all = false;
        let was = std::mem::replace(&mut self.dirty, false);
        self.keep_moving();
        was
    }

    pub fn node_count(&self) -> usize {
        self.taffy.total_node_count()
    }
}

// ---- Queries (tests, accessibility)

impl Tree {
    /// All nodes below `root` (and `root` itself) in tree order.
    pub fn walk(&self, root: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            out.push(id);
            stack.extend(self.node(id).children.iter().rev());
        }
        out
    }

    /// Everything in the window (layers last), in paint order.
    pub fn window_nodes(&self, win: WinId) -> Vec<NodeId> {
        let w = self.win(win);
        let mut v = self.walk(w.root);
        for l in &w.layers {
            v.extend(self.walk(l.root));
        }
        v
    }

    /// Whether the node and all its ancestors are displayed.
    /// Whether typed text goes to this node (a text field).
    pub fn node_accepts_text(&self, id: NodeId) -> bool {
        self.node(id).h().text.is_some()
    }

    pub fn visible(&self, mut id: NodeId) -> bool {
        loop {
            let n = self.node(id);
            if !n.shown {
                return false;
            }
            match n.parent {
                Some(p) => id = p,
                None => return true,
            }
        }
    }

    pub fn find_text_in(&self, win: WinId, s: &str) -> Option<NodeId> {
        self.window_nodes(win)
            .into_iter()
            .find(|id| self.visible(*id) && self.is_text(*id) && self.text_of(*id) == s)
    }

    pub fn find_label_in(&self, win: WinId, s: &str) -> Option<NodeId> {
        self.window_nodes(win)
            .into_iter()
            .find(|id| self.visible(*id) && self.node(*id).label.as_deref() == Some(s))
    }

    pub fn find_tag_in(&self, win: WinId, tag: &str) -> Vec<NodeId> {
        self.window_nodes(win)
            .into_iter()
            .filter(|id| self.node(*id).tag == Some(tag))
            .collect()
    }

    pub fn tag_of(&self, id: NodeId) -> Option<&'static str> {
        self.node(id).tag
    }

    pub fn label_of(&self, id: NodeId) -> Option<Rc<str>> {
        self.node(id).label.clone()
    }
}

impl Variant {
    pub(crate) fn active_in(self, n: &Node, disabled: bool) -> bool {
        match self {
            Variant::Hovered => n.hot,
            Variant::Pressed => n.active,
            Variant::Focused => n.focus_within && !n.focus_hidden,
            Variant::Disabled => disabled,
        }
    }
}

// ---- Layout hooks

thread_local! {
    static HOOKS: RefCell<Vec<(u64, Rc<dyn Fn() -> bool>)>> = const { RefCell::new(Vec::new()) };
    static NEXT_HOOK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Registers `f`, which runs after every layout pass (outside the tree borrow) and returns
/// whether it changed the tree (then the layout runs again). Virtualized lists use it to build
/// the rows that scroll into view. Returns an id for [`remove_layout_hook`].
pub fn add_layout_hook(f: Rc<dyn Fn() -> bool>) -> u64 {
    let id = NEXT_HOOK.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    HOOKS.with(|h| h.borrow_mut().push((id, f)));
    id
}

pub fn remove_layout_hook(id: u64) {
    HOOKS.with(|h| h.borrow_mut().retain(|(i, _)| *i != id));
}

/// Advances kinetic scrolling once before laying out a frame. A moving list needs another frame.
pub(crate) fn prepare_frame(win: WinId) -> bool {
    let (gliding, own) = with_tree(|t| {
        let (fling, own) = crate::widgets::touch::advance_fling(t, win);
        (crate::smooth_scroll::advance(t, win) | fling, own)
    });
    // What scrolls itself does it outside the tree, and says when it is at its end.
    if let Some((scroll, dx, dy)) = own
        && !scroll(dx, dy)
    {
        with_tree(|t| t.win_mut(win).fling = None);
    }
    settle(win);
    gliding
}

/// Lays `win` out and runs the layout hooks until they have nothing to change.
pub fn settle(win: WinId) {
    for _ in 0..8 {
        with_tree(|t| {
            if t.window_alive(win) {
                t.layout(win);
            }
        });
        let hooks: Vec<_> = HOOKS.with(|h| h.borrow().iter().map(|(_, f)| f.clone()).collect());
        let mut changed = false;
        for f in hooks {
            changed |= f();
        }
        if !changed {
            break;
        }
    }
}

#[cfg(test)]
mod dirty_tests {
    use super::*;

    /// INC-16: a change redraws only the window it is in.
    #[test]
    fn a_change_marks_only_its_window() {
        with_tree(|t| {
            let (a, b) = (t.new_box(TStyle::default()), t.new_box(TStyle::default()));
            let wa = t.new_window(a, (100.0, 100.0), 1.0, Color::BLACK);
            let wb = t.new_window(b, (100.0, 100.0), 1.0, Color::BLACK);
            let child = t.new_box(TStyle::default());
            t.add_child(a, child);
            t.take_dirty_windows();
            assert_eq!(t.take_dirty_windows(), None, "nothing changed");

            t.set_label(child, Some("x".into()));
            assert_eq!(t.take_dirty_windows(), Some(vec![wa]));

            // A change in B while A is drawn stays for B.
            t.set_label(b, Some("y".into()));
            t.set_label(child, Some("z".into()));
            t.clear_dirty_for(wa);
            assert_eq!(t.take_dirty_windows(), Some(vec![wb]));

            // A node that isn't in a window redraws nothing.
            let loose = t.new_box(TStyle::default());
            t.take_dirty_windows();
            t.set_label(loose, Some("w".into()));
            assert_eq!(t.take_dirty_windows(), Some(vec![]));

            // Too many changes to remember: every window.
            let kids: Vec<NodeId> = (0..DIRTY_NODES + 10)
                .map(|_| {
                    let n = t.new_box(TStyle::default());
                    t.add_child(a, n);
                    n
                })
                .collect();
            t.take_dirty_windows();
            for (i, k) in kids.iter().enumerate() {
                t.set_label(*k, Some(i.to_string().into()));
            }
            assert_eq!(t.take_dirty_windows(), Some(vec![wa, wb]));
        });
    }
}

#[cfg(test)]
mod text_layout_tests {
    use super::*;

    /// New text that takes the same room is drawn again without laying anything out; text of
    /// another size lays out.
    #[test]
    fn text_of_the_same_size_does_not_lay_out_again() {
        with_tree(|t| {
            let root = t.new_box(TStyle::default());
            let win = t.new_window(root, (300.0, 100.0), 1.0, Color::BLACK);
            let text = t.new_text("1111".into(), TextStyle::default(), None, Overflow::Clip);
            t.add_child(root, text);
            t.layout(win);
            let layouts = t.stats.layouts;

            // Digits are as wide as each other (tabular), so the size stays.
            t.set_text(text, "2222");
            assert!(!t.taffy.dirty(root).unwrap_or(true), "nothing to lay out");
            t.layout(win);
            assert_eq!(t.stats.layouts, layouts);
            assert_eq!(t.text_of(text), "2222");

            // Longer text is bigger.
            t.set_text(text, "2222 2222 2222");
            assert!(t.taffy.dirty(root).unwrap_or(true));
            t.layout(win);
            assert_eq!(t.stats.layouts, layouts + 1);
        });
    }
}

#[cfg(test)]
mod sizes {
    /// What every node costs besides Taffy's own data (PERF-03): the tree's node and the slot
    /// Taffy keeps for its context. Shared and boxed parts keep these small.
    #[test]
    fn a_node_stays_small() {
        assert!(
            std::mem::size_of::<super::Node>() <= 320,
            "{}",
            std::mem::size_of::<super::Node>()
        );
        assert!(std::mem::size_of::<super::Ctx>() <= 16);
    }
}
