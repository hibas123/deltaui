//! The widget that draws and edits a node graph. It keeps a copy of the graph and the selection;
//! what the user does is reported as [`EditorAction`]s, which the view applies to the
//! [`NodeGraph`](super::NodeGraph) (the widget never changes the graph itself, apart from
//! showing nodes where they are dragged to).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use masonry::accesskit::{Node, Role};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, BrushIndex, ChildrenIds, CursorIcon, EventCtx, LayoutCtx, MeasureCtx, Modifiers,
    PaintCtx, PointerButton, PointerButtonEvent, PointerEvent, PointerGesture, PointerGestureEvent,
    PointerId, PointerScrollEvent, PointerState, PointerType, PointerUpdate, PropertiesMut,
    PropertiesRef, QueryCtx, RegisterCtx, ScrollDelta, TextEvent, Update, UpdateCtx, Widget,
    WidgetMut, render_text,
};
use masonry::imaging::Painter;
use masonry::kurbo::{
    Affine, BezPath, Circle, CubicBez, Line, ParamCurve, ParamCurveExtrema, Point, Rect,
    RoundedRect, RoundedRectRadii, Size, Stroke, Vec2,
};
use masonry::layout::{LenReq, Length};
use masonry::parley::style::{FontWeight, GenericFamily, StyleProperty};
use masonry::parley::{FontContext, Layout, LayoutContext};
use masonry::peniko::{Brush, Color};

use super::model::{
    BODY_TOP, BorderStyle, Connection, GraphData, HEADER_HEIGHT, LINE_HEIGHT, MAX_ZOOM, MIN_ZOOM,
    Minimap, Node as GraphNode, NodeId, PORT_RADIUS, PortRef, PortSide, Selection, Viewport,
    connection_curve, grid_step, snap,
};
use crate::theme::{Theme, theme};

// --- MARK: Events

/// What the pointer was over when a context menu was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContextTarget {
    /// Empty canvas.
    Canvas,
    /// A node.
    Node(NodeId),
    /// A connection.
    Connection(Connection),
}

/// A right click (or a long press on a touch screen) in the editor; see
/// [`NodeEditorView::on_context`](super::NodeEditorView::on_context).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContextEvent {
    /// Where, in graph coordinates: the place to put a new node.
    pub position: Point,
    /// Where, in window coordinates: the place to open a menu.
    pub window_position: Point,
    /// What was hit.
    pub target: ContextTarget,
}

/// A connection that was dragged from a port and let go on empty canvas; see
/// [`NodeEditorView::on_connection_dropped`](super::NodeEditorView::on_connection_dropped).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConnectionDrop {
    /// The port the connection started at.
    pub from: PortRef,
    /// Where it was let go, in graph coordinates.
    pub position: Point,
    /// Where it was let go, in window coordinates.
    pub window_position: Point,
}

/// What the widget reports.
#[derive(Clone, Debug)]
pub(crate) enum EditorAction {
    Select(Selection),
    Move(Vec<(NodeId, Point)>),
    Connect {
        from: PortRef,
        to: PortRef,
        replacing: Option<Connection>,
    },
    Dropped {
        drop: ConnectionDrop,
        replacing: Option<Connection>,
    },
    Delete(Selection),
    Context(ContextEvent),
    Activate(NodeId),
    Duplicate,
    Undo,
    Redo,
    Click(NodeId),
    View(Viewport),
    Measured(Vec<(NodeId, f64)>),
}

/// Something to do with the viewport, from code; see [`NodeGraph::fit`](super::NodeGraph::fit).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ViewCommand {
    Fit,
    FitSelection,
    CenterOn(NodeId),
    ZoomBy(f64),
    SetZoom(f64),
}

/// How the editor looks and what it allows; fixed when it is built.
#[derive(Clone, Debug)]
pub(crate) struct Options {
    pub minimap: bool,
    pub controls: bool,
    pub grid: bool,
    pub snap: f64,
    pub read_only: bool,
    pub select_connections: bool,
    pub fit_initially: bool,
    pub auto_fit: bool,
    pub placeholder: String,
    pub description: Option<String>,
    pub height: f64,
    pub fill_height: bool,
}

// --- MARK: Text

/// Laid out texts of one node.
struct NodeText {
    sig: u64,
    title: Layout<BrushIndex>,
    subtitle: Option<Layout<BrushIndex>>,
    inputs: Vec<Layout<BrushIndex>>,
    outputs: Vec<Layout<BrushIndex>>,
    lines: Vec<Layout<BrushIndex>>,
}

#[derive(Default)]
struct TextCache {
    nodes: HashMap<NodeId, NodeText>,
    labels: HashMap<Connection, (String, Layout<BrushIndex>)>,
    ellipsis: Option<Layout<BrushIndex>>,
    sizes: (u32, u32),
    zoom_label: Option<(u32, Layout<BrushIndex>)>,
    placeholder: Option<(String, Layout<BrushIndex>)>,
}

fn make_layout(
    (fonts, contexts): (&mut FontContext, &mut LayoutContext<BrushIndex>),
    text: &str,
    size: f32,
    bold: bool,
) -> Layout<BrushIndex> {
    let mut builder = contexts.ranged_builder(fonts, text, 1.0, true);
    builder.push_default(StyleProperty::FontSize(size));
    builder.push_default(StyleProperty::from(GenericFamily::SystemUi));
    builder.push_default(StyleProperty::Brush(BrushIndex(0)));
    if bold {
        builder.push_default(StyleProperty::FontWeight(FontWeight::BOLD));
    }
    let mut layout = Layout::new();
    builder.build_into(&mut layout, text);
    layout.break_all_lines(None);
    layout
}

fn node_signature(node: &GraphNode, sizes: (u32, u32)) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    node.title.hash(&mut h);
    node.subtitle.hash(&mut h);
    for p in node.inputs.iter().chain(&node.outputs) {
        p.name.hash(&mut h);
    }
    node.inputs.len().hash(&mut h);
    node.lines.hash(&mut h);
    sizes.hash(&mut h);
    h.finish()
}

/// Changes when nodes come, go, move or change height: what a fitted view has to follow.
fn layout_signature(graph: &GraphData) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for n in graph.nodes() {
        n.id.hash(&mut h);
        n.pos.x.to_bits().hash(&mut h);
        n.pos.y.to_bits().hash(&mut h);
        n.h().to_bits().hash(&mut h);
    }
    h.finish()
}

fn layout_width(layout: &Layout<BrushIndex>) -> f64 {
    f64::from(layout.full_width())
}

/// The width a node needs for its texts, in graph units.
fn needed_width(text: &NodeText) -> f64 {
    let head = 12.0
        + layout_width(&text.title)
        + text
            .subtitle
            .as_ref()
            .map_or(0.0, |s| 14.0 + layout_width(s))
        + 12.0;
    let rows = text.inputs.len().max(text.outputs.len());
    let mut body: f64 = 0.0;
    for i in 0..rows {
        let a = text.inputs.get(i).map_or(0.0, layout_width);
        let b = text.outputs.get(i).map_or(0.0, layout_width);
        let gap = if a > 0.0 && b > 0.0 { 24.0 } else { 0.0 };
        body = body.max(14.0 + a + gap + b + 14.0);
    }
    let lines = text
        .lines
        .iter()
        .map(|l| 14.0 + layout_width(l) + 14.0)
        .fold(0.0, f64::max);
    head.max(body).max(lines)
}

/// The longest a connection label is drawn, in graph units.
const LABEL_MAX_WIDTH: f64 = 360.0;

// --- MARK: Interaction state

#[derive(Clone, Copy, Debug, PartialEq)]
enum Control {
    ZoomOut,
    Reset,
    ZoomIn,
    Fit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hover {
    Nothing,
    Port(PortRef),
    Node(NodeId),
    Connection(Connection),
    Control(Control),
    /// On the zoom controls or the minimap, but not on a button.
    Hud,
    Minimap,
}

enum Mode {
    Idle,
    Pan,
    Marquee {
        start: Point,
        current: Point,
        additive: bool,
        base: Selection,
    },
    MoveNodes {
        start: Point,
        origin: Vec<(NodeId, Point)>,
        moved: bool,
    },
    Connect {
        from: PortRef,
        replacing: Option<Connection>,
        at: Point,
        target: Option<PortRef>,
        moved: bool,
    },
    Minimap,
}

const LONG_PRESS_NS: u64 = 500_000_000;
const HUD_MARGIN: f64 = 12.0;
const CONTROL_H: f64 = 32.0;
const MINIMAP_SIZE: Size = Size::new(176.0, 116.0);

/// See the module docs.
pub(crate) struct NodeEditorWidget {
    graph: Rc<GraphData>,
    selection: Selection,
    opts: Options,
    view: Viewport,
    size: Size,
    fitted: bool,
    text: TextCache,
    text_dirty: bool,
    mode: Mode,
    hover: Hover,
    space: bool,
    touches: Vec<(Option<PointerId>, Point)>,
    pinch: Option<(f64, Point)>,
    /// A touch that may become a long press: where it started, how long it has been held.
    long_press: Option<(Point, u64, ContextTarget)>,
    last_window_pos: Point,
    /// Where the pointer was at the last event (screen), for panning.
    pan_anchor: Point,
    /// Viewport changes from code, applied once there is a size.
    commands: Vec<ViewCommand>,
    /// The viewport the app was told about last.
    reported: Option<Viewport>,
    /// Node widths measured but not reported yet.
    unreported: Vec<(NodeId, f64)>,
    /// Fit again when the graph's layout changes, until the user moves the view.
    following: bool,
    refit: bool,
    fits: u64,
}

impl NodeEditorWidget {
    pub(crate) fn new(
        graph: Rc<GraphData>,
        selection: Selection,
        opts: Options,
        commands: Vec<ViewCommand>,
    ) -> Self {
        let opts_auto_fit = opts.auto_fit;
        NodeEditorWidget {
            graph,
            selection,
            opts,
            view: Viewport::default(),
            size: Size::ZERO,
            fitted: false,
            text: TextCache::default(),
            text_dirty: true,
            mode: Mode::Idle,
            hover: Hover::Nothing,
            space: false,
            touches: Vec::new(),
            pinch: None,
            long_press: None,
            last_window_pos: Point::ORIGIN,
            pan_anchor: Point::ORIGIN,
            commands,
            reported: None,
            unreported: Vec::new(),
            following: opts_auto_fit,
            refit: opts_auto_fit,
            fits: 0,
        }
    }

    pub(crate) fn run_commands(this: &mut WidgetMut<'_, Self>, commands: Vec<ViewCommand>) {
        this.widget.commands.extend(commands);
        this.ctx.request_layout();
        this.ctx.request_paint_only();
    }

    fn apply_commands(&mut self) {
        for command in std::mem::take(&mut self.commands) {
            match command {
                ViewCommand::Fit => self.fit(true),
                ViewCommand::FitSelection => self.fit(false),
                ViewCommand::CenterOn(id) => {
                    if let Some(node) = self.graph.node(id) {
                        self.center_on(node.rect().center());
                    }
                    self.following = false;
                }
                ViewCommand::ZoomBy(factor) => {
                    self.view.zoom_at(self.center(), factor);
                    self.fitted = true;
                    self.following = false;
                }
                ViewCommand::SetZoom(zoom) => {
                    let c = self.center();
                    let factor = zoom.clamp(MIN_ZOOM, MAX_ZOOM) / self.view.zoom;
                    self.view.zoom_at(c, factor);
                    self.fitted = true;
                    self.following = false;
                }
            }
        }
    }

    /// The user moved the view by hand (and didn't ask to fit): stop following the graph.
    fn user_moved(&mut self, before: Viewport, fits: u64) {
        if self.view != before && self.fits == fits {
            self.following = false;
        }
    }

    /// The viewport if the app hasn't been told about it yet.
    fn view_to_report(&mut self) -> Option<Viewport> {
        (self.reported != Some(self.view)).then(|| {
            self.reported = Some(self.view);
            self.view
        })
    }

    // --- Updates from the reactive side

    pub(crate) fn set_graph(this: &mut WidgetMut<'_, Self>, graph: Rc<GraphData>) {
        let w = &mut *this.widget;
        // A drag in progress keeps showing its own positions.
        // What the editor shows already (a node the user just dragged) is not a change.
        let changed = layout_signature(&w.graph) != layout_signature(&graph);
        w.graph = graph;
        w.refit |= changed && w.following;
        w.text_dirty = true;
        w.prune_selection();
        this.ctx.request_layout();
        this.ctx.request_paint_only();
    }

    pub(crate) fn set_selection(this: &mut WidgetMut<'_, Self>, selection: Selection) {
        if this.widget.selection != selection {
            this.widget.selection = selection;
            this.ctx.request_paint_only();
        }
    }

    pub(crate) fn theme_changed(this: &mut WidgetMut<'_, Self>) {
        this.widget.text_dirty = true;
        this.widget.text.sizes = (0, 0);
        this.ctx.request_layout();
        this.ctx.request_paint_only();
    }

    fn prune_selection(&mut self) {
        let graph = &self.graph;
        self.selection.nodes.retain(|id| graph.node(*id).is_some());
        self.selection
            .connections
            .retain(|e| graph.connections().contains(e));
    }

    // --- Geometry

    fn to_graph(&self, p: Point) -> Point {
        self.view.to_graph(p)
    }

    fn controls_rect(&self) -> Option<Rect> {
        if !self.opts.controls || self.size.width < 220.0 || self.size.height < 120.0 {
            return None;
        }
        let w = CONTROL_H + 56.0 + CONTROL_H + CONTROL_H;
        Some(Rect::new(
            HUD_MARGIN,
            self.size.height - HUD_MARGIN - CONTROL_H,
            HUD_MARGIN + w,
            self.size.height - HUD_MARGIN,
        ))
    }

    fn control_rects(&self) -> Option<[(Control, Rect); 4]> {
        let r = self.controls_rect()?;
        let mut x = r.x0;
        let mut next = |w: f64, c: Control| {
            let rect = Rect::new(x, r.y0, x + w, r.y1);
            x += w;
            (c, rect)
        };
        Some([
            next(CONTROL_H, Control::ZoomOut),
            next(56.0, Control::Reset),
            next(CONTROL_H, Control::ZoomIn),
            next(CONTROL_H, Control::Fit),
        ])
    }

    fn minimap(&self) -> Option<Minimap> {
        if !self.opts.minimap
            || self.graph.nodes().is_empty()
            || self.size.width < 480.0
            || self.size.height < 260.0
        {
            return None;
        }
        let rect = Rect::from_origin_size(
            Point::new(
                self.size.width - HUD_MARGIN - MINIMAP_SIZE.width,
                self.size.height - HUD_MARGIN - MINIMAP_SIZE.height,
            ),
            MINIMAP_SIZE,
        );
        let visible = self.view.visible(self.size);
        let world = self.graph.bounds()?.union(visible).inflate(40.0, 40.0);
        Some(Minimap::new(rect, world))
    }

    fn slop(&self, touch: bool) -> f64 {
        (if touch { 16.0 } else { 7.0 }) / self.view.zoom
    }

    fn hit(&self, screen: Point, touch: bool) -> Hover {
        if let Some(controls) = self.control_rects() {
            if let Some((c, _)) = controls.iter().find(|(_, r)| r.contains(screen)) {
                return Hover::Control(*c);
            }
            if self.controls_rect().is_some_and(|r| r.contains(screen)) {
                return Hover::Hud;
            }
        }
        if self.minimap().is_some_and(|m| m.rect.contains(screen)) {
            return Hover::Minimap;
        }
        let g = self.to_graph(screen);
        if let Some(port) = self.graph.port_at(g, self.slop(touch)) {
            return Hover::Port(port);
        }
        if let Some(id) = self.graph.node_at(g) {
            return Hover::Node(id);
        }
        if self.opts.select_connections
            && let Some(edge) = self
                .graph
                .connection_at(g, self.slop(touch).max(6.0 / self.view.zoom))
        {
            return Hover::Connection(edge);
        }
        Hover::Nothing
    }

    fn fit(&mut self, all: bool) {
        self.fits += 1;
        self.following = self.opts.auto_fit;
        self.refit = false;
        let selected: Vec<Rect> = self
            .selection
            .nodes
            .iter()
            .filter_map(|id| self.graph.node(*id))
            .map(GraphNode::rect)
            .collect();
        let area = if all || selected.is_empty() {
            self.graph.bounds()
        } else {
            selected.into_iter().reduce(|a, b| a.union(b))
        };
        if let Some(area) = area {
            self.view = Viewport::fit(area, self.size, 56.0);
        }
        self.fitted = true;
    }

    fn zoom_by(&mut self, ctx: &mut EventCtx<'_>, at: Point, factor: f64) {
        self.view.zoom_at(at, factor);
        self.fitted = true;
        ctx.request_layout();
        ctx.request_paint_only();
    }

    fn center(&self) -> Point {
        Point::new(self.size.width / 2.0, self.size.height / 2.0)
    }

    fn center_on(&mut self, g: Point) {
        let c = self.center();
        self.view.pan = Vec2::new(c.x - g.x * self.view.zoom, c.y - g.y * self.view.zoom);
        self.fitted = true;
    }

    fn pointer_event(&mut self, ctx: &mut EventCtx<'_>, event: &PointerEvent) {
        match event {
            PointerEvent::Down(e) => {
                let at = Self::local(ctx, &e.state);
                if e.pointer.pointer_type == PointerType::Touch {
                    self.touches.push((e.pointer.pointer_id, at));
                    if self.touches.len() == 2 {
                        // A second finger turns whatever the first began into a pinch.
                        self.cancel(ctx);
                        self.pinch = self.touch_pair();
                        ctx.set_handled();
                        return;
                    }
                }
                self.pan_anchor = at;
                self.press(ctx, e);
                // A right click goes on to the parent, so that `.context_menu(..)` around the
                // editor opens its menu.
                if e.button != Some(PointerButton::Secondary) {
                    ctx.set_handled();
                }
            }
            PointerEvent::Move(PointerUpdate {
                pointer, current, ..
            }) => {
                self.moved(ctx, pointer, current);
            }
            PointerEvent::Up(PointerButtonEvent { pointer, state, .. }) => {
                self.touches.retain(|(id, _)| *id != pointer.pointer_id);
                if self.touches.len() < 2 {
                    self.pinch = None;
                }
                self.release(ctx, state);
            }
            PointerEvent::Cancel(_) => {
                self.touches.clear();
                self.pinch = None;
                self.cancel(ctx);
            }
            PointerEvent::Leave(_) if matches!(self.mode, Mode::Idle) => {
                self.set_hover(ctx, Hover::Nothing);
            }
            PointerEvent::Gesture(PointerGestureEvent {
                gesture: PointerGesture::Pinch(delta),
                state,
                ..
            }) => {
                let at = Self::local(ctx, state);
                self.zoom_by(ctx, at, 1.0 + f64::from(*delta));
                ctx.set_handled();
            }
            PointerEvent::Scroll(PointerScrollEvent { delta, state, .. }) => {
                let at = Self::local(ctx, state);
                let scale = ctx.scale_factor();
                let line = masonry::dpi::PhysicalPosition {
                    x: 40.0 * scale,
                    y: 40.0 * scale,
                };
                let page = masonry::dpi::PhysicalPosition {
                    x: self.size.width * scale,
                    y: self.size.height * scale,
                };
                let px = delta.to_pixel_delta(line, page).to_logical::<f64>(scale);
                let m = state.modifiers;
                // A mouse wheel zooms; a touchpad's two-finger scroll pans, and zooms with Ctrl.
                let wheel = !matches!(delta, ScrollDelta::PixelDelta(_));
                if wheel || m.ctrl() || m.meta() {
                    self.zoom_by(ctx, at, (px.y * 0.0025).exp());
                } else {
                    self.view.pan += Vec2::new(px.x, px.y);
                    self.fitted = true;
                    ctx.request_paint_only();
                }
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn text_event(&mut self, ctx: &mut EventCtx<'_>, event: &TextEvent) {
        let TextEvent::Keyboard(key) = event else {
            return;
        };
        if key.key == Key::Character(" ".into()) {
            let down = key.state == KeyState::Down;
            if self.space != down {
                self.space = down;
                ctx.request_paint_only();
            }
            if down {
                ctx.set_handled();
            }
            return;
        }
        if key.state != KeyState::Down || !ctx.is_focus_target() {
            return;
        }
        if self.key(ctx, &key.key, key.modifiers) {
            ctx.set_handled();
        }
    }

    fn local(ctx: &EventCtx<'_>, state: &PointerState) -> Point {
        ctx.local_position(state.position)
    }

    fn window_point(state: &PointerState) -> Point {
        state.logical_point()
    }

    // --- Selection

    fn select(&mut self, ctx: &mut EventCtx<'_>, selection: Selection) {
        if self.selection != selection {
            self.selection = selection.clone();
            ctx.submit_action::<EditorAction>(EditorAction::Select(selection));
            ctx.request_paint_only();
        }
    }

    // --- Pointer

    fn press(&mut self, ctx: &mut EventCtx<'_>, event: &PointerButtonEvent) {
        let at = Self::local(ctx, &event.state);
        let m = event.state.modifiers;
        let touch = event.pointer.pointer_type == PointerType::Touch;
        let hit = self.hit(at, touch);
        let g = self.to_graph(at);
        ctx.request_focus();
        self.last_window_pos = Self::window_point(&event.state);
        match event.button {
            Some(PointerButton::Secondary) => {
                let target = self.select_for_context(ctx, hit);
                ctx.submit_action::<EditorAction>(EditorAction::Context(ContextEvent {
                    position: g,
                    window_position: self.last_window_pos,
                    target,
                }));
                return;
            }
            Some(PointerButton::Auxiliary) => {
                self.mode = Mode::Pan;
                ctx.capture_pointer();
                return;
            }
            Some(PointerButton::Primary) | None => {}
            Some(_) => return,
        }
        ctx.capture_pointer();
        let shift = m.shift() || m.ctrl() || m.meta();
        // Space held: any press pans.
        if self.space && !matches!(hit, Hover::Control(_) | Hover::Hud | Hover::Minimap) {
            self.mode = Mode::Pan;
            return;
        }
        match hit {
            Hover::Control(c) => {
                self.control(ctx, c);
            }
            Hover::Hud => {}
            Hover::Minimap => {
                if let Some(map) = self.minimap() {
                    self.center_on(map.to_world(at));
                    self.mode = Mode::Minimap;
                    ctx.request_paint_only();
                }
            }
            Hover::Port(port) if !self.opts.read_only => {
                // Pulling on a connected input picks its connection up.
                let multi = self.graph.port(port).is_some_and(|p| p.multi);
                let held = (port.side == PortSide::Input && !multi)
                    .then(|| self.graph.connections_at(port).next().copied())
                    .flatten();
                self.mode = Mode::Connect {
                    from: held.map_or(port, |e| e.from),
                    replacing: held,
                    at: g,
                    target: None,
                    moved: false,
                };
                ctx.request_paint_only();
            }
            Hover::Port(port) => {
                self.select(ctx, Selection::node(port.node));
            }
            Hover::Node(id) => {
                let mut next = self.selection.clone();
                if shift {
                    next.toggle_node(id);
                } else if !next.has_node(id) {
                    next = Selection::node(id);
                }
                let selected = next.has_node(id);
                self.select(ctx, next);
                ctx.submit_action::<EditorAction>(EditorAction::Click(id));
                if event.state.count == 2 {
                    ctx.submit_action::<EditorAction>(EditorAction::Activate(id));
                    return;
                }
                if selected && !self.opts.read_only {
                    let origin = self
                        .selection
                        .nodes
                        .iter()
                        .filter_map(|id| self.graph.node(*id).map(|n| (*id, n.pos)))
                        .collect();
                    self.mode = Mode::MoveNodes {
                        start: g,
                        origin,
                        moved: false,
                    };
                }
                if touch {
                    self.long_press = Some((at, 0, ContextTarget::Node(id)));
                    ctx.request_anim_frame();
                }
            }
            Hover::Connection(edge) => {
                let mut next = if shift {
                    self.selection.clone()
                } else {
                    Selection::default()
                };
                next.toggle_connection(edge);
                self.select(ctx, next);
                if touch {
                    self.long_press = Some((at, 0, ContextTarget::Connection(edge)));
                    ctx.request_anim_frame();
                }
            }
            Hover::Nothing => {
                if touch || self.space {
                    self.mode = Mode::Pan;
                    if touch {
                        self.long_press = Some((at, 0, ContextTarget::Canvas));
                        ctx.request_anim_frame();
                    }
                } else {
                    let base = if shift {
                        self.selection.clone()
                    } else {
                        Selection::default()
                    };
                    if !shift {
                        self.select(ctx, Selection::default());
                    }
                    self.mode = Mode::Marquee {
                        start: g,
                        current: g,
                        additive: shift,
                        base,
                    };
                }
            }
        }
    }

    /// A right click selects what it hits (unless it is selected already), then asks for a menu.
    fn select_for_context(&mut self, ctx: &mut EventCtx<'_>, hit: Hover) -> ContextTarget {
        match hit {
            Hover::Node(id) | Hover::Port(PortRef { node: id, .. }) => {
                if !self.selection.has_node(id) {
                    self.select(ctx, Selection::node(id));
                }
                ContextTarget::Node(id)
            }
            Hover::Connection(edge) => {
                if !self.selection.has_connection(&edge) {
                    self.select(ctx, Selection::connection(edge));
                }
                ContextTarget::Connection(edge)
            }
            _ => ContextTarget::Canvas,
        }
    }

    fn control(&mut self, ctx: &mut EventCtx<'_>, control: Control) {
        let c = self.center();
        match control {
            Control::ZoomOut => self.zoom_by(ctx, c, 1.0 / 1.25),
            Control::ZoomIn => self.zoom_by(ctx, c, 1.25),
            Control::Reset => self.zoom_by(ctx, c, 1.0 / self.view.zoom),
            Control::Fit => {
                self.fit(false);
                ctx.request_layout();
                ctx.request_paint_only();
            }
        }
    }

    fn moved(
        &mut self,
        ctx: &mut EventCtx<'_>,
        pointer: &masonry::core::PointerInfo,
        state: &PointerState,
    ) {
        let at = Self::local(ctx, state);
        let touch = pointer.pointer_type == PointerType::Touch;
        self.last_window_pos = Self::window_point(state);

        // Two fingers: pinch and pan.
        if let Some(t) = self
            .touches
            .iter_mut()
            .find(|(id, _)| *id == pointer.pointer_id)
        {
            t.1 = at;
        }
        if let (Some((last, last_center)), Some((distance, center))) =
            (self.pinch, self.touch_pair())
        {
            if last > 0.0 && distance > 0.0 {
                self.view.pan += center - last_center;
                self.view.zoom_at(center, distance / last);
                self.fitted = true;
                ctx.request_layout();
                ctx.request_paint_only();
            }
            self.pinch = Some((distance, center));
            ctx.set_handled();
            return;
        }

        if let Some((start, ..)) = self.long_press
            && (at - start).hypot() > 8.0
        {
            self.long_press = None;
        }

        let g = self.to_graph(at);
        match &mut self.mode {
            Mode::Idle => {
                let hover = if state.buttons.is_empty() {
                    self.hit(at, touch)
                } else {
                    self.hover
                };
                self.set_hover(ctx, hover);
            }
            Mode::Pan => {
                self.view.pan += at - self.pan_anchor;
                self.fitted = true;
                ctx.request_paint_only();
            }
            Mode::Marquee {
                start,
                current,
                additive,
                base,
            } => {
                *current = g;
                let area = Rect::from_points(*start, g);
                let mut next = if *additive {
                    base.clone()
                } else {
                    Selection::default()
                };
                for id in self.graph.nodes_in(area) {
                    if !next.has_node(id) {
                        next.nodes.push(id);
                    }
                }
                self.selection = next;
                ctx.request_paint_only();
            }
            Mode::MoveNodes {
                start,
                origin,
                moved,
            } => {
                let delta = g - *start;
                if !*moved && delta.hypot() * self.view.zoom < 3.0 {
                    return;
                }
                *moved = true;
                let step = self.opts.snap;
                let graph = Rc::make_mut(&mut self.graph);
                for (id, pos) in origin.iter() {
                    if let Some(node) = graph.node_mut(*id) {
                        node.pos =
                            Point::new(snap(pos.x + delta.x, step), snap(pos.y + delta.y, step));
                    }
                }
                ctx.request_paint_only();
            }
            Mode::Connect {
                from,
                replacing,
                at: end,
                target,
                moved,
            } => {
                *end = g;
                *moved = true;
                let slop = (if touch { 18.0 } else { 9.0 }) / self.view.zoom;
                let found = self.graph.port_at(g, slop).filter(|p| {
                    match self.graph.can_connect(*from, *p) {
                        Ok(_) => true,
                        // Dropping a picked-up connection back where it was is allowed.
                        Err(super::model::ConnectError::Duplicate) => replacing.is_some(),
                        Err(_) => false,
                    }
                });
                *target = found;
                ctx.request_paint_only();
            }
            Mode::Minimap => {
                if let Some(map) = self.minimap() {
                    self.center_on(map.to_world(at));
                    ctx.request_paint_only();
                }
            }
        }
        self.pan_anchor = at;
    }

    fn release(&mut self, ctx: &mut EventCtx<'_>, state: &PointerState) {
        self.long_press = None;
        let at = Self::local(ctx, state);
        let window = Self::window_point(state);
        match std::mem::replace(&mut self.mode, Mode::Idle) {
            Mode::MoveNodes { origin, moved, .. } => {
                if moved {
                    let positions: Vec<_> = origin
                        .iter()
                        .filter_map(|(id, _)| self.graph.node(*id).map(|n| (*id, n.pos)))
                        .collect();
                    ctx.submit_action::<EditorAction>(EditorAction::Move(positions));
                }
            }
            Mode::Connect {
                from,
                replacing,
                target,
                moved,
                ..
            } => {
                if let Some(to) = target {
                    // Dropped back on the input it was picked up from: nothing changes.
                    let same = replacing.is_some_and(|e| {
                        (e.from == from && e.to == to) || (e.to == from && e.from == to)
                    });
                    if !same {
                        ctx.submit_action::<EditorAction>(EditorAction::Connect {
                            from,
                            to,
                            replacing,
                        });
                    }
                } else if moved {
                    ctx.submit_action::<EditorAction>(EditorAction::Dropped {
                        drop: ConnectionDrop {
                            from,
                            position: self.to_graph(at),
                            window_position: window,
                        },
                        replacing,
                    });
                }
            }
            Mode::Marquee { .. } => {
                ctx.submit_action::<EditorAction>(EditorAction::Select(self.selection.clone()));
            }
            Mode::Idle | Mode::Pan | Mode::Minimap => {}
        }
        self.hover = self.hit(at, false);
        ctx.request_paint_only();
    }

    /// Abandons the interaction under way (a second finger, Escape): nodes go back.
    fn cancel(&mut self, ctx: &mut EventCtx<'_>) {
        self.long_press = None;
        if let Mode::MoveNodes { origin, .. } = std::mem::replace(&mut self.mode, Mode::Idle) {
            let graph = Rc::make_mut(&mut self.graph);
            for (id, pos) in origin {
                if let Some(node) = graph.node_mut(id) {
                    node.pos = pos;
                }
            }
        }
        self.mode = Mode::Idle;
        ctx.request_paint_only();
    }

    fn set_hover(&mut self, ctx: &mut EventCtx<'_>, hover: Hover) {
        if self.hover != hover {
            self.hover = hover;
            ctx.request_paint_only();
        }
    }

    fn touch_pair(&self) -> Option<(f64, Point)> {
        let [(_, a), (_, b)] = self.touches[..] else {
            return None;
        };
        Some(((a - b).hypot(), a.midpoint(b)))
    }

    // --- Keyboard

    fn key(&mut self, ctx: &mut EventCtx<'_>, key: &Key, m: Modifiers) -> bool {
        let action = m.ctrl() || m.meta();
        let selected = self.selection.clone();
        match key {
            Key::Named(NamedKey::Delete | NamedKey::Backspace) => {
                if !self.opts.read_only && !selected.is_empty() {
                    ctx.submit_action::<EditorAction>(EditorAction::Delete(selected));
                }
            }
            Key::Named(NamedKey::Escape) => {
                if matches!(self.mode, Mode::Idle) {
                    self.select(ctx, Selection::default());
                } else {
                    self.cancel(ctx);
                }
            }
            Key::Named(NamedKey::Home) => {
                self.fit(true);
                ctx.request_layout();
                ctx.request_paint_only();
            }
            Key::Named(
                dir @ (NamedKey::ArrowLeft
                | NamedKey::ArrowRight
                | NamedKey::ArrowUp
                | NamedKey::ArrowDown),
            ) => {
                if self.opts.read_only || selected.nodes.is_empty() {
                    return false;
                }
                let step = if m.shift() { 50.0 } else { 10.0 };
                let d = match dir {
                    NamedKey::ArrowLeft => Vec2::new(-step, 0.0),
                    NamedKey::ArrowRight => Vec2::new(step, 0.0),
                    NamedKey::ArrowUp => Vec2::new(0.0, -step),
                    _ => Vec2::new(0.0, step),
                };
                let graph = Rc::make_mut(&mut self.graph);
                let mut positions = Vec::new();
                for id in &selected.nodes {
                    if let Some(node) = graph.node_mut(*id) {
                        node.pos += d;
                        positions.push((*id, node.pos));
                    }
                }
                ctx.submit_action::<EditorAction>(EditorAction::Move(positions));
                ctx.request_paint_only();
            }
            Key::Character(c) if action && c.eq_ignore_ascii_case("a") => {
                let all = self.graph.nodes().iter().map(|n| n.id).collect();
                self.select(
                    ctx,
                    Selection {
                        nodes: all,
                        connections: Vec::new(),
                    },
                );
            }
            Key::Character(c) if action && c.eq_ignore_ascii_case("z") => {
                let a = if m.shift() {
                    EditorAction::Redo
                } else {
                    EditorAction::Undo
                };
                ctx.submit_action::<EditorAction>(a);
            }
            Key::Character(c) if action && c.eq_ignore_ascii_case("y") => {
                ctx.submit_action::<EditorAction>(EditorAction::Redo);
            }
            Key::Character(c) if action && c.eq_ignore_ascii_case("d") => {
                if !self.opts.read_only && !selected.nodes.is_empty() {
                    ctx.submit_action::<EditorAction>(EditorAction::Duplicate);
                }
            }
            Key::Character(c) if !action && c.eq_ignore_ascii_case("f") => {
                self.fit(false);
                ctx.request_layout();
                ctx.request_paint_only();
            }
            Key::Character(c) if !action && (c == "+" || c == "=") => {
                let at = self.center();
                self.zoom_by(ctx, at, 1.25);
            }
            Key::Character(c) if !action && (c == "-" || c == "_") => {
                let at = self.center();
                self.zoom_by(ctx, at, 1.0 / 1.25);
            }
            Key::Character(c) if !action && c == "0" => {
                let at = self.center();
                let reset = 1.0 / self.view.zoom;
                self.zoom_by(ctx, at, reset);
            }
            _ => return false,
        }
        true
    }

    // --- Text

    fn rebuild_text(&mut self, contexts: (&mut FontContext, &mut LayoutContext<BrushIndex>)) {
        let (title_size, small_size) = theme_with_sizes();
        let sizes = (title_size.to_bits(), small_size.to_bits());
        if self.text.sizes != sizes {
            self.text.nodes.clear();
            self.text.labels.clear();
            self.text.ellipsis = None;
            self.text.zoom_label = None;
            self.text.placeholder = None;
            self.text.sizes = sizes;
        }
        if self.text_dirty {
            self.text_dirty = false;
            let ids: Vec<NodeId> = self.graph.nodes().iter().map(|n| n.id).collect();
            self.text.nodes.retain(|id, _| ids.contains(id));
            let mut measured = Vec::new();
            for node in self.graph.nodes() {
                let sig = node_signature(node, sizes);
                let fresh = self.text.nodes.get(&node.id).is_none_or(|t| t.sig != sig);
                if fresh {
                    let mut make = |text: &str, size: f32, bold: bool| {
                        make_layout((&mut *contexts.0, &mut *contexts.1), text, size, bold)
                    };
                    let text = NodeText {
                        sig,
                        title: make(&node.title, title_size, true),
                        subtitle: node.subtitle.as_deref().map(|s| make(s, small_size, false)),
                        inputs: node
                            .inputs
                            .iter()
                            .map(|p| make(&p.name, small_size, false))
                            .collect(),
                        outputs: node
                            .outputs
                            .iter()
                            .map(|p| make(&p.name, small_size, false))
                            .collect(),
                        lines: node
                            .lines
                            .iter()
                            .map(|l| make(l, small_size, false))
                            .collect(),
                    };
                    self.text.nodes.insert(node.id, text);
                }
                let need = needed_width(&self.text.nodes[&node.id]);
                if (node.measured - need).abs() > 0.01 {
                    measured.push((node.id, need));
                }
            }
            // Connection labels, cut to a sane length.
            let connections: Vec<Connection> = self.graph.connections().to_vec();
            self.text.labels.retain(|e, _| connections.contains(e));
            for edge in connections {
                let Some(label) = self.graph.label_of(&edge) else {
                    self.text.labels.remove(&edge);
                    continue;
                };
                let fresh = self
                    .text
                    .labels
                    .get(&edge)
                    .is_none_or(|(text, _)| text != label);
                if fresh {
                    let mut layout = make_layout(
                        (&mut *contexts.0, &mut *contexts.1),
                        label,
                        small_size,
                        false,
                    );
                    let width = layout_width(&layout);
                    let mut shown = label.to_string();
                    if width > LABEL_MAX_WIDTH {
                        let keep = ((shown.chars().count() as f64 * LABEL_MAX_WIDTH / width)
                            as usize)
                            .saturating_sub(1)
                            .max(1);
                        shown = shown.chars().take(keep).collect::<String>() + "…";
                        layout = make_layout(
                            (&mut *contexts.0, &mut *contexts.1),
                            &shown,
                            small_size,
                            false,
                        );
                    }
                    self.text.labels.insert(edge, (label.to_string(), layout));
                }
            }
            self.unreported = self
                .text
                .nodes
                .iter()
                .map(|(id, t)| (*id, needed_width(t)))
                .collect();
            if !measured.is_empty() {
                let graph = Rc::make_mut(&mut self.graph);
                for (id, need) in measured {
                    if let Some(node) = graph.node_mut(id) {
                        node.measured = need;
                    }
                }
            }
        }
        if self.text.ellipsis.is_none() {
            self.text.ellipsis = Some(make_layout(
                (&mut *contexts.0, &mut *contexts.1),
                "…",
                small_size,
                false,
            ));
        }
        let pct = (self.view.zoom * 100.0).round() as u32;
        if self.text.zoom_label.as_ref().is_none_or(|(p, _)| *p != pct) {
            let layout = make_layout(
                (&mut *contexts.0, &mut *contexts.1),
                &format!("{pct}%"),
                small_size,
                false,
            );
            self.text.zoom_label = Some((pct, layout));
        }
        if !self.opts.placeholder.is_empty()
            && self
                .text
                .placeholder
                .as_ref()
                .is_none_or(|(s, _)| *s != self.opts.placeholder)
        {
            let layout = make_layout(
                (&mut *contexts.0, &mut *contexts.1),
                &self.opts.placeholder,
                title_size,
                false,
            );
            self.text.placeholder = Some((self.opts.placeholder.clone(), layout));
        }
    }

    // --- Painting

    fn paint_grid(&self, painter: &mut Painter<'_>, t: &Theme) {
        let step = grid_step(self.view.zoom);
        let visible = self.view.visible(self.size);
        let (x0, y0) = ((visible.x0 / step).floor(), (visible.y0 / step).floor());
        let (x1, y1) = ((visible.x1 / step).ceil(), (visible.y1 / step).ceil());
        let minor = t.text_muted.with_alpha(if t.is_dark { 0.28 } else { 0.32 });
        let major = t.text_muted.with_alpha(if t.is_dark { 0.5 } else { 0.55 });
        let r = (0.9 * self.view.zoom.sqrt()).clamp(0.7, 1.6);
        let mut y = y0;
        while y <= y1 {
            let mut x = x0;
            while x <= x1 {
                let p = self.view.to_screen(Point::new(x * step, y * step));
                let is_major = (x as i64) % 5 == 0 && (y as i64) % 5 == 0;
                let half = if is_major { r * 1.35 } else { r };
                painter
                    .fill(
                        Rect::from_center_size(p, (half * 2.0, half * 2.0)),
                        if is_major { major } else { minor },
                    )
                    .draw();
                x += 1.0;
            }
            y += 1.0;
        }
    }

    fn connection_path(&self, curve: &CubicBez) -> BezPath {
        let v = &self.view;
        let mut path = BezPath::new();
        path.move_to(v.to_screen(curve.p0));
        path.curve_to(
            v.to_screen(curve.p1),
            v.to_screen(curve.p2),
            v.to_screen(curve.p3),
        );
        path
    }

    fn port_color(&self, port: PortRef, t: &Theme) -> Color {
        self.graph
            .port(port)
            .map_or(t.text_muted, |p| p.display_color(t.text_muted))
    }

    fn paint_connections(&self, painter: &mut Painter<'_>, t: &Theme) {
        let screen = Rect::from_origin_size(Point::ORIGIN, self.size).inflate(40.0, 40.0);
        let z = self.view.zoom;
        // Connections of selected nodes and the selected ones are drawn last, brighter.
        let mut order: Vec<(&Connection, u8)> = self
            .graph
            .connections()
            .iter()
            .map(|e| {
                let rank = if self.selection.has_connection(e) {
                    3
                } else if self.hover == Hover::Connection(*e) {
                    2
                } else if self.selection.has_node(e.from.node) || self.selection.has_node(e.to.node)
                {
                    1
                } else {
                    0
                };
                (e, rank)
            })
            .collect();
        order.sort_by_key(|(_, rank)| *rank);
        for (edge, rank) in order {
            let Some(curve) = self.graph.curve_of(edge) else {
                continue;
            };
            let bounds = curve.bounding_box();
            let on_screen = self.view.rect_to_screen(bounds);
            if on_screen.x1 < screen.x0
                || on_screen.x0 > screen.x1
                || on_screen.y1 < screen.y0
                || on_screen.y0 > screen.y1
            {
                continue;
            }
            let path = self.connection_path(&curve);
            let color = self.port_color(edge.from, t);
            let width = (2.0 * z).clamp(1.25, 4.0);
            match rank {
                3 => {
                    painter
                        .stroke(&path, &Stroke::new(width + 6.0), t.accent.with_alpha(0.28))
                        .draw();
                    painter
                        .stroke(&path, &Stroke::new(width + 0.5), t.accent)
                        .draw();
                }
                2 => {
                    painter
                        .stroke(&path, &Stroke::new(width + 5.0), color.with_alpha(0.25))
                        .draw();
                    painter
                        .stroke(&path, &Stroke::new(width + 0.5), color)
                        .draw();
                }
                1 => {
                    painter
                        .stroke(&path, &Stroke::new(width + 0.5), color)
                        .draw();
                }
                _ => {
                    painter
                        .stroke(&path, &Stroke::new(width), color.with_alpha(0.7))
                        .draw();
                }
            }
        }
        if z >= 0.5 {
            self.paint_labels(painter, t);
        }
    }

    /// The text of labeled connections, on a small plate in the gap between the two nodes, next
    /// to the target (so several connections leaving one output don't pile up in the middle).
    /// A label longer than the gap is cut with an ellipsis; the plate never runs under a node.
    fn paint_labels(&self, painter: &mut Painter<'_>, t: &Theme) {
        const PAD: f64 = 12.0;
        const MIN_PLATE: f64 = 44.0;
        let screen = Rect::from_origin_size(Point::ORIGIN, self.size);
        let z = self.view.zoom;
        let hint = (z - 1.0).abs() < 0.001;
        for edge in self.graph.connections() {
            let (Some((_, layout)), Some(curve)) =
                (self.text.labels.get(edge), self.graph.curve_of(edge))
            else {
                continue;
            };
            let (x0, x1) = (curve.p0.x, curve.p3.x);
            let free = x1 - x0 - 2.0 * PAD;
            let wanted = layout_width(layout) + 10.0;
            let (plate_w, at) = if free >= MIN_PLATE {
                let plate_w = wanted.min(free);
                // Where the curve passes the middle of the plate: x grows with t.
                let target_x = x1 - PAD - plate_w / 2.0;
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..24 {
                    let mid = (lo + hi) / 2.0;
                    if curve.eval(mid).x < target_x {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                (plate_w, curve.eval((lo + hi) / 2.0))
            } else {
                // Nodes too close (or the connection runs backwards): the middle of the curve.
                (wanted.min(MIN_PLATE.max(free)), curve.eval(0.5))
            };
            let at = self.view.to_screen(at);
            let h = f64::from(layout.height()) * z;
            let plate = Rect::from_center_size(at, Size::new(plate_w * z, h + 4.0 * z));
            if plate.x1 < screen.x0
                || plate.x0 > screen.x1
                || plate.y1 < screen.y0
                || plate.y0 > screen.y1
            {
                continue;
            }
            let selected = self.selection.has_connection(edge);
            let round = RoundedRect::from_rect(plate, (h / 2.0).min(8.0));
            painter.fill(round, t.surface.with_alpha(0.92)).draw();
            painter
                .stroke(
                    round,
                    &Stroke::new(1.0),
                    if selected { t.accent } else { t.border },
                )
                .draw();
            let ink = Brush::from(if selected { t.text } else { t.text_muted });
            let cut = wanted > plate_w + 0.5;
            let room = (plate_w - 10.0) * z;
            let origin = (plate.x0 + 5.0 * z, plate.y0 + 2.0 * z);
            if cut && let Some(dots) = &self.text.ellipsis {
                let dots_w = layout_width(dots) * z;
                painter.push_fill_clip(Rect::new(
                    origin.0,
                    plate.y0,
                    origin.0 + (room - dots_w).max(0.0),
                    plate.y1,
                ));
                render_text(
                    painter,
                    Affine::translate(origin) * Affine::scale(z),
                    layout,
                    std::slice::from_ref(&ink),
                    hint,
                );
                painter.pop_clip();
                render_text(
                    painter,
                    Affine::translate((origin.0 + room - dots_w, origin.1)) * Affine::scale(z),
                    dots,
                    std::slice::from_ref(&ink),
                    hint,
                );
            } else {
                render_text(
                    painter,
                    Affine::translate(origin) * Affine::scale(z),
                    layout,
                    std::slice::from_ref(&ink),
                    hint,
                );
            }
        }
    }

    fn paint_preview(&self, painter: &mut Painter<'_>, t: &Theme) {
        let Mode::Connect {
            from,
            at,
            target,
            moved,
            ..
        } = &self.mode
        else {
            return;
        };
        if !*moved {
            return;
        }
        let Some(start) = self.graph.port_pos(*from) else {
            return;
        };
        let end = target.and_then(|p| self.graph.port_pos(p)).unwrap_or(*at);
        // The curve always runs from the output to the input, whichever end was grabbed.
        let curve = if from.side == PortSide::Output {
            connection_curve(start, end)
        } else {
            connection_curve(end, start)
        };
        let path = self.connection_path(&curve);
        let color = self.port_color(*from, t);
        let width = (2.0 * self.view.zoom).clamp(1.5, 4.0);
        if target.is_some() {
            painter
                .stroke(&path, &Stroke::new(width + 5.0), color.with_alpha(0.25))
                .draw();
            painter
                .stroke(&path, &Stroke::new(width + 0.5), color)
                .draw();
        } else {
            let dashed = Stroke::new(width).with_dashes(0.0, [7.0, 5.0]);
            painter.stroke(&path, &dashed, color.with_alpha(0.9)).draw();
        }
    }

    fn paint_node(&self, painter: &mut Painter<'_>, node: &GraphNode, t: &Theme) {
        let v = &self.view;
        let z = v.zoom;
        let rect = v.rect_to_screen(node.rect());
        let selected = self.selection.has_node(node.id);
        let hovered = self.hover == Hover::Node(node.id);
        let detail = z >= 0.3;
        let labels = z >= 0.5;

        // While a connection is dragged, nodes that cannot take it step back.
        let dim = match &self.mode {
            Mode::Connect { from, .. } => {
                node.id != from.node
                    && !(0..node.inputs.len())
                        .map(|i| PortRef::input(node.id, i))
                        .chain((0..node.outputs.len()).map(|i| PortRef::output(node.id, i)))
                        .any(|p| self.graph.can_connect(*from, p).is_ok())
            }
            _ => false,
        };
        let fade: f32 = (if dim { 0.4 } else { 1.0 }) * (if node.style.dim { 0.55 } else { 1.0 });
        let ink = node.style.text.unwrap_or(t.text);
        let ink_muted = node.style.text.map_or(t.text_muted, |c| c.with_alpha(0.7));
        // The theme's corner shape: Cybercore rounds only two opposite corners.
        let radius = (t.radius_large() * z).max(2.0);
        let round = RoundedRect::from_rect(rect, corner_radii(radius, 0.0, t));

        if detail {
            // The theme's shadow (a glow in Cybercore) as a few widening layers.
            let shadow = t.shadow_small();
            for (share, weight) in [(0.75, 0.2), (0.4, 0.35), (0.15, 0.6)] {
                let grow = shadow.blur * share * z;
                let mut color = shadow.color;
                color = color.with_alpha(color.components[3] * weight * fade);
                painter
                    .fill(
                        RoundedRect::from_rect(
                            rect.inflate(grow, grow) + Vec2::new(shadow.x * z, shadow.y * z),
                            corner_radii(radius, grow, t),
                        ),
                        color,
                    )
                    .draw();
            }
        }
        painter
            .fill(
                round,
                node.style.background.unwrap_or(t.surface).with_alpha(fade),
            )
            .draw();

        // The title bar, tinted with the node's color.
        let tint = node.color.unwrap_or(t.accent);
        let head = Rect::new(rect.x0, rect.y0, rect.x1, rect.y0 + HEADER_HEIGHT * z);
        let top = corner_radii(radius, 0.0, t);
        let head_round = RoundedRect::from_rect(
            head,
            RoundedRectRadii::new(top.top_left, top.top_right, 0.0, 0.0),
        );
        painter
            .fill(
                head_round,
                tint.with_alpha((if t.is_dark { 0.30 } else { 0.22 }) * fade),
            )
            .draw();
        if detail {
            let accent_bar = Rect::new(head.x0, head.y1 - 1.5 * z, head.x1, head.y1);
            painter
                .fill(accent_bar, tint.with_alpha(0.75 * fade))
                .draw();
        }

        let bw = node.style.border_width.unwrap_or_else(|| t.border_width());
        let own = node.style.border.unwrap_or(t.border);
        let (border, border_w) = if selected {
            (t.accent, bw.max(2.0))
        } else if hovered {
            (node.style.border.unwrap_or(t.border_hover), bw)
        } else {
            (own, bw)
        };
        if let Some(ring) = node.style.ring {
            painter
                .stroke(
                    RoundedRect::from_rect(
                        rect.inflate(4.5 * z, 4.5 * z),
                        corner_radii(radius, 4.5 * z, t),
                    ),
                    &Stroke::new((2.5 * z).max(1.5)),
                    ring.with_alpha(0.9 * fade),
                )
                .draw();
        }
        if selected {
            painter
                .stroke(
                    RoundedRect::from_rect(
                        rect.inflate(3.0 * z, 3.0 * z),
                        corner_radii(radius, 3.0 * z, t),
                    ),
                    &Stroke::new((3.0 * z).max(2.0)),
                    t.accent.with_alpha(0.25),
                )
                .draw();
        }
        let width = border_w * z.max(0.5);
        match node.style.border_style {
            BorderStyle::Solid => {
                painter
                    .stroke(round, &Stroke::new(border_w), border.with_alpha(fade))
                    .draw();
            }
            BorderStyle::Dashed => {
                let dashed = Stroke::new(border_w.max(1.5))
                    .with_dashes(0.0, [6.0 * z.max(0.5), 4.0 * z.max(0.5)]);
                painter
                    .stroke(round, &dashed, border.with_alpha(fade))
                    .draw();
            }
            BorderStyle::Double => {
                let thin = Stroke::new((border_w * 0.75).max(1.0));
                let gap = width.max(1.0) + 2.5 * z.max(0.5);
                painter.stroke(round, &thin, border.with_alpha(fade)).draw();
                painter
                    .stroke(
                        RoundedRect::from_rect(
                            rect.inset(-gap),
                            corner_radii((radius - gap).max(0.0), 0.0, t),
                        ),
                        &thin,
                        border.with_alpha(fade),
                    )
                    .draw();
            }
        }

        // Texts.
        if let Some(text) = self.text.nodes.get(&node.id).filter(|_| detail) {
            let hint = (z - 1.0).abs() < 0.001;
            let affine_at = |x: f64, y: f64| {
                Affine::translate(v.to_screen(Point::new(x, y)).to_vec2()) * Affine::scale(z)
            };
            let title_h = f64::from(text.title.height());
            render_text(
                painter,
                affine_at(
                    node.pos.x + 12.0,
                    node.pos.y + (HEADER_HEIGHT - title_h) / 2.0,
                ),
                &text.title,
                &[Brush::from(ink.with_alpha(fade))],
                hint,
            );
            if let Some(sub) = &text.subtitle {
                let h = f64::from(sub.height());
                render_text(
                    painter,
                    affine_at(
                        node.pos.x + node.w() - 12.0 - layout_width(sub),
                        node.pos.y + (HEADER_HEIGHT - h) / 2.0,
                    ),
                    sub,
                    &[Brush::from(ink_muted.with_alpha(fade))],
                    hint,
                );
            }
            for (i, line) in text.lines.iter().enumerate() {
                let h = f64::from(line.height());
                render_text(
                    painter,
                    affine_at(
                        node.pos.x + 14.0,
                        node.pos.y
                            + HEADER_HEIGHT
                            + BODY_TOP
                            + i as f64 * LINE_HEIGHT
                            + (LINE_HEIGHT - h) / 2.0,
                    ),
                    line,
                    &[Brush::from(ink_muted.with_alpha(fade))],
                    hint,
                );
            }
            if labels {
                for (side, layouts) in [
                    (PortSide::Input, &text.inputs),
                    (PortSide::Output, &text.outputs),
                ] {
                    for (i, layout) in layouts.iter().enumerate() {
                        let port = PortRef {
                            node: node.id,
                            side,
                            index: i,
                        };
                        let at = node.port_pos(side, i);
                        let h = f64::from(layout.height());
                        let x = match side {
                            PortSide::Input => at.x + 14.0,
                            PortSide::Output => at.x - 14.0 - layout_width(layout),
                        };
                        let lit = self.hover == Hover::Port(port) || self.graph.is_connected(port);
                        let color = if lit { ink } else { ink_muted };
                        render_text(
                            painter,
                            affine_at(x, at.y - h / 2.0),
                            layout,
                            &[Brush::from(color.with_alpha(fade))],
                            hint,
                        );
                    }
                }
            }
        }

        // Ports last, on the border.
        for (side, count) in [
            (PortSide::Input, node.inputs.len()),
            (PortSide::Output, node.outputs.len()),
        ] {
            for index in 0..count {
                let port = PortRef {
                    node: node.id,
                    side,
                    index,
                };
                self.paint_port(painter, node, port, t, fade);
            }
        }
    }

    fn paint_port(
        &self,
        painter: &mut Painter<'_>,
        node: &GraphNode,
        port: PortRef,
        t: &Theme,
        fade: f32,
    ) {
        let z = self.view.zoom;
        let at = self.view.to_screen(node.port_pos(port.side, port.index));
        let color = self.port_color(port, t);
        let connected = self.graph.is_connected(port);
        let hovered = self.hover == Hover::Port(port);
        let (target, source) = match &self.mode {
            Mode::Connect { from, target, .. } => (*target == Some(port), *from == port),
            _ => (false, false),
        };
        let compatible = match &self.mode {
            Mode::Connect {
                from, replacing, ..
            } => match self.graph.can_connect(*from, port) {
                Ok(_) => true,
                Err(super::model::ConnectError::Duplicate) => replacing.is_some(),
                Err(_) => false,
            },
            _ => false,
        };
        let grow = if hovered || target { 1.3 } else { 1.0 };
        let r = (PORT_RADIUS * z * grow).max(2.5);
        if hovered || target || (compatible && !source) {
            let halo = if target || hovered { 0.30 } else { 0.18 };
            painter
                .fill(Circle::new(at, r * 2.0), color.with_alpha(halo * fade))
                .draw();
        }
        // A ring of the card's color separates the dot from the border it sits on.
        painter
            .fill(
                Circle::new(at, r + 2.0 * z.min(1.0)),
                t.surface.with_alpha(fade),
            )
            .draw();
        if connected || source || target {
            painter
                .fill(Circle::new(at, r), color.with_alpha(fade))
                .draw();
        } else {
            painter
                .fill(Circle::new(at, r), t.surface.with_alpha(fade))
                .draw();
            painter
                .stroke(
                    Circle::new(at, r - 0.75),
                    &Stroke::new(1.75),
                    color.with_alpha(fade),
                )
                .draw();
        }
    }

    fn paint_controls(&self, painter: &mut Painter<'_>, t: &Theme) {
        let (Some(whole), Some(items)) = (self.controls_rect(), self.control_rects()) else {
            return;
        };
        let pill = RoundedRect::from_rect(whole, corner_radii(t.radius_large(), 0.0, t));
        painter.fill(pill, t.surface.with_alpha(0.96)).draw();
        for (control, rect) in items {
            if self.hover == Hover::Control(control) {
                painter
                    .fill(
                        RoundedRect::from_rect(rect.inset(-2.0), 6.0),
                        t.control_hover,
                    )
                    .draw();
            }
            let c = rect.center();
            let stroke = Stroke::new(1.6).with_caps(masonry::kurbo::Cap::Round);
            let ink = t.text;
            match control {
                Control::ZoomOut => {
                    painter
                        .stroke(Line::new((c.x - 5.0, c.y), (c.x + 5.0, c.y)), &stroke, ink)
                        .draw();
                }
                Control::ZoomIn => {
                    painter
                        .stroke(Line::new((c.x - 5.0, c.y), (c.x + 5.0, c.y)), &stroke, ink)
                        .draw();
                    painter
                        .stroke(Line::new((c.x, c.y - 5.0), (c.x, c.y + 5.0)), &stroke, ink)
                        .draw();
                }
                Control::Fit => {
                    // Four corner brackets.
                    let mut path = BezPath::new();
                    let s = 6.5;
                    let k = 3.5;
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                        path.move_to((c.x + sx * s, c.y + sy * (s - k)));
                        path.line_to((c.x + sx * s, c.y + sy * s));
                        path.line_to((c.x + sx * (s - k), c.y + sy * s));
                    }
                    painter.stroke(&path, &stroke, ink).draw();
                }
                Control::Reset => {
                    if let Some((_, layout)) = &self.text.zoom_label {
                        let w = layout_width(layout);
                        let h = f64::from(layout.height());
                        render_text(
                            painter,
                            Affine::translate((c.x - w / 2.0, c.y - h / 2.0)),
                            layout,
                            &[Brush::from(t.text_muted)],
                            true,
                        );
                    }
                }
            }
        }
        // Hairlines between the buttons.
        for (_, rect) in &items[1..] {
            painter
                .stroke(
                    Line::new((rect.x0, rect.y0 + 7.0), (rect.x0, rect.y1 - 7.0)),
                    &Stroke::new(1.0),
                    t.border.with_alpha(0.6),
                )
                .draw();
        }
        painter.stroke(pill, &Stroke::new(1.0), t.border).draw();
    }

    fn paint_minimap(&self, painter: &mut Painter<'_>, t: &Theme) {
        let Some(map) = self.minimap() else { return };
        let frame = RoundedRect::from_rect(map.rect, corner_radii(t.radius_large(), 0.0, t));
        painter.fill(frame, t.surface.with_alpha(0.96)).draw();
        let inner = map.rect.inset(-1.0);
        for node in self.graph.nodes() {
            let r = map.rect_to_mini(node.rect());
            let selected = self.selection.has_node(node.id);
            let color = if selected {
                t.accent
            } else {
                node.color.unwrap_or(t.accent).with_alpha(0.55)
            };
            let r = r.intersect(inner);
            if r.width() > 0.0 && r.height() > 0.0 {
                painter.fill(RoundedRect::from_rect(r, 1.5), color).draw();
            }
        }
        let view = map
            .rect_to_mini(self.view.visible(self.size))
            .intersect(inner);
        if view.width() > 0.0 && view.height() > 0.0 {
            painter.fill(view, t.accent.with_alpha(0.10)).draw();
            painter
                .stroke(view, &Stroke::new(1.5), t.accent.with_alpha(0.9))
                .draw();
        }
        painter.stroke(frame, &Stroke::new(1.0), t.border).draw();
    }
}

/// `radius` in the theme's corner shape, `grow` px more for a shape around another; a square
/// corner stays square.
fn corner_radii(radius: f64, grow: f64, t: &Theme) -> RoundedRectRadii {
    let c = t.shape.corners;
    let one = |f: f64| if f > 0.0 { radius * f + grow } else { 0.0 };
    RoundedRectRadii::new(
        one(c.top_left),
        one(c.top_right),
        one(c.bottom_right),
        one(c.bottom_left),
    )
}

fn theme_with_sizes() -> (f32, f32) {
    crate::theme_with(|t| (t.font_size, t.font_small()))
}

impl Widget for NodeEditorWidget {
    type Action = EditorAction;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        let (view, fits) = (self.view, self.fits);
        self.pointer_event(ctx, event);
        self.user_moved(view, fits);
        // Pan and zoom end up in the layout, which tells the app.
        if self.reported != Some(self.view) {
            ctx.request_layout();
        }
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        let (view, fits) = (self.view, self.fits);
        self.text_event(ctx, event);
        self.user_moved(view, fits);
        // Pan and zoom end up in the layout, which tells the app.
        if self.reported != Some(self.view) {
            ctx.request_layout();
        }
    }

    fn on_anim_frame(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, interval: u64) {
        let Some((start, held, target)) = &mut self.long_press else {
            return;
        };
        *held += interval;
        if *held >= LONG_PRESS_NS {
            let event = ContextEvent {
                position: self.view.to_graph(*start),
                window_position: self.last_window_pos,
                target: *target,
            };
            self.long_press = None;
            self.mode = Mode::Idle;
            crate::haptics::haptic(crate::haptics::Haptic::LongPress);
            ctx.submit_action::<EditorAction>(EditorAction::Context(event));
        } else {
            ctx.request_anim_frame();
        }
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        match event {
            Update::HoveredChanged(false) if matches!(self.mode, Mode::Idle) => {
                self.hover = Hover::Nothing;
                ctx.request_paint_only();
            }
            Update::FocusChanged(focused) => {
                if !focused {
                    self.space = false;
                }
                ctx.request_paint_only();
            }
            _ => {}
        }
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: masonry::kurbo::Axis,
        len_req: LenReq,
        _: Option<Length>,
    ) -> Length {
        use masonry::kurbo::Axis;
        match (axis, len_req) {
            (Axis::Vertical, LenReq::FitContent(space)) if self.opts.fill_height => space,
            (Axis::Vertical, _) => Length::px(self.opts.height),
            (Axis::Horizontal, LenReq::FitContent(space)) => space,
            (Axis::Horizontal, LenReq::MinContent) => Length::px(160.0),
            (Axis::Horizontal, LenReq::MaxContent) => Length::px(720.0),
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        ctx.set_clip_path(size.to_rect());
        // Keep the graph point at the center where it was when the editor grows or shrinks.
        if self.size.width > 1.0 && size.width > 1.0 && self.size != size {
            self.view.pan += Vec2::new(
                (size.width - self.size.width) / 2.0,
                (size.height - self.size.height) / 2.0,
            );
        }
        self.size = size;
        self.rebuild_text(ctx.text_contexts());
        if !self.fitted
            && self.opts.fit_initially
            && !self.graph.nodes().is_empty()
            && size.width > 1.0
        {
            self.fit(true);
            // The zoom changed: the percentage needs its text.
            self.rebuild_text(ctx.text_contexts());
        }
        if self.refit && size.width > 1.0 && !self.graph.nodes().is_empty() {
            self.fit(true);
            self.rebuild_text(ctx.text_contexts());
        }
        if size.width > 1.0 && !self.commands.is_empty() {
            self.apply_commands();
            self.rebuild_text(ctx.text_contexts());
        }
        if !self.unreported.is_empty() {
            let measured = std::mem::take(&mut self.unreported);
            ctx.submit_action::<EditorAction>(EditorAction::Measured(measured));
        }
        if let Some(view) = self.view_to_report() {
            ctx.submit_action::<EditorAction>(EditorAction::View(view));
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        let t = theme();
        let frame = RoundedRect::from_rect(self.size.to_rect(), corner_radii(t.radius, 0.0, &t));
        painter.fill(frame, t.background).draw();
        if self.opts.grid {
            self.paint_grid(painter, &t);
        }
        self.paint_connections(painter, &t);
        let visible = self.view.visible(self.size).inflate(40.0, 40.0);
        for node in self.graph.nodes() {
            let r = node.rect();
            if r.x0 < visible.x1 && r.x1 > visible.x0 && r.y0 < visible.y1 && r.y1 > visible.y0 {
                self.paint_node(painter, node, &t);
            }
        }
        self.paint_preview(painter, &t);
        if let Mode::Marquee { start, current, .. } = &self.mode {
            let area = self
                .view
                .rect_to_screen(Rect::from_points(*start, *current));
            painter.fill(area, t.accent.with_alpha(0.08)).draw();
            painter
                .stroke(area, &Stroke::new(1.0), t.accent.with_alpha(0.8))
                .draw();
        }
        if self.graph.nodes().is_empty()
            && let Some((_, layout)) = &self.text.placeholder
        {
            let w = layout_width(layout);
            let h = f64::from(layout.height());
            render_text(
                painter,
                Affine::translate(((self.size.width - w) / 2.0, (self.size.height - h) / 2.0)),
                layout,
                &[Brush::from(t.text_muted)],
                true,
            );
        }
        self.paint_minimap(painter, &t);
        self.paint_controls(painter, &t);
        painter.stroke(frame, &Stroke::new(1.0), t.border).draw();
        if ctx.is_focus_target() {
            let outline = ctx.content_box().inset(-1.0);
            painter
                .stroke(
                    RoundedRect::from_rect(outline, corner_radii(t.radius, 0.0, &t)),
                    &Stroke::new(2.0),
                    t.focus,
                )
                .draw();
        }
    }

    fn get_cursor(&self, _: &QueryCtx<'_>, _: Point) -> CursorIcon {
        match (&self.mode, self.hover) {
            (Mode::Pan, _) => CursorIcon::Grabbing,
            (Mode::MoveNodes { .. }, _) => CursorIcon::Move,
            (
                Mode::Connect {
                    target: Some(_), ..
                },
                _,
            ) => CursorIcon::Pointer,
            (Mode::Connect { .. }, _) => CursorIcon::Crosshair,
            (Mode::Idle, _) if self.space => CursorIcon::Grab,
            (_, Hover::Port(_)) => CursorIcon::Crosshair,
            (_, Hover::Node(_)) => CursorIcon::Move,
            (_, Hover::Connection(_) | Hover::Control(_) | Hover::Minimap) => CursorIcon::Pointer,
            _ => CursorIcon::Default,
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::Group
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        let default = format!(
            "Node editor: {} nodes, {} connections",
            self.graph.nodes().len(),
            self.graph.connections().len()
        );
        node.set_label(self.opts.description.clone().unwrap_or(default));
        let names: Vec<_> = self
            .selection
            .nodes
            .iter()
            .filter_map(|id| self.graph.node(*id))
            .map(|n| n.title.as_str())
            .collect();
        if !names.is_empty() {
            node.set_value(format!("Selected: {}", names.join(", ")));
        }
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[])
    }
}
