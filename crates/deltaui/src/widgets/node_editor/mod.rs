//! A node editor: a large canvas of nodes with typed ports that are connected by dragging,
//! driven by a [`NodeGraph`] whose state lives in signals.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! let graph = NodeGraph::new();
//! let value = graph.add_node(
//!     NodeSpec::new("Number").at(0.0, 0.0).output(Port::typed("value", 1)),
//! );
//! let add = graph.add_node(
//!     NodeSpec::new("Add")
//!         .at(260.0, 0.0)
//!         .input(Port::typed("A", 1))
//!         .input(Port::typed("B", 1))
//!         .output(Port::typed("sum", 1)),
//! );
//! graph.connect(PortRef::output(value, 0), PortRef::input(add, 0)).unwrap();
//!
//! node_editor(graph)
//!     .on_context(move |e| {
//!         graph.add_node(NodeSpec::new("Number").at(e.position.x, e.position.y));
//!     })
//!     .height(520.0)
//! # }; }
//! ```
//!
//! **Mouse and touch.** Drag a node to move it (everything selected moves along); drag from a
//! port to connect, or pull on a connected input to pick its connection up; drop on empty canvas
//! to get [`on_connection_dropped`](NodeEditorView::on_connection_dropped). Drag on the canvas to
//! select with a box (Shift adds), with the middle button, Space or a finger to pan. The wheel
//! zooms; a touchpad pans (and zooms with Ctrl or a pinch), two fingers pan and zoom. Right click
//! or a long press asks for a menu ([`on_context`](NodeEditorView::on_context)); double click on a
//! node reports [`on_activate`](NodeEditorView::on_activate).
//!
//! **Keyboard** (the editor takes focus when clicked): arrows move the selected nodes (Shift:
//! further), Delete removes the selection, Ctrl+A selects all, Ctrl+D duplicates, Ctrl+Z and
//! Ctrl+Shift+Z undo and redo, F or Home frame the selection or everything, + and − zoom, 0
//! resets the zoom, Escape cancels a drag or clears the selection.
//!
//! **From code.** [`NodeGraph::fit`], [`center_on`](NodeGraph::center_on) and
//! [`zoom_by`](NodeGraph::zoom_by) move the view (applied at the next layout, also before the
//! first one), [`viewport`](NodeGraph::viewport) reads it. [`update_node`](NodeGraph::update_node)
//! changes a node without losing its id, selection or connections; connections can carry a label
//! ([`connect_labeled`](NodeGraph::connect_labeled)); [`Port::multi`] makes an input take several
//! connections; [`NodeSpec::line`] and [`NodeSpec::style`] add body text and a border, background
//! and text look.
//!
//! The editor draws grid, minimap and zoom buttons itself; ports are colored by type, and nodes
//! grow to fit their texts. A screen reader hears the number of nodes and what is selected.

mod model;
mod widget;

use std::rc::Rc;

use std::collections::HashMap;

use std::cell::RefCell;

use deltaui_reactive::{Effect, Signal, StoredValue};
use kurbo::{Point, Size, Vec2};

pub use model::{
    Arrange, ArrangeDirection, BODY_BOTTOM, BODY_TOP, BorderStyle, ConnectError, Connection,
    GraphData, HEADER_HEIGHT, LINE_HEIGHT, MIN_NODE_WIDTH, Node, NodeId, NodeSpec, NodeStyle,
    PORT_RADIUS, Port, PortRef, PortSide, ROW_HEIGHT, Selection, Viewport, type_color,
};
pub use widget::{ConnectionDrop, ContextEvent, ContextTarget};

use widget::{Btn, Ctx, Editor, EditorAction, Options, Press, ViewCommand};

use crate::theme::theme;
use crate::tree::*;
use crate::view::Element;
use crate::widgets::controls::custom_leaf;

const HISTORY: usize = 100;

#[derive(Default)]
struct History {
    undo: Vec<Rc<GraphData>>,
    redo: Vec<Rc<GraphData>>,
}

/// The nodes, connections and selection of a node editor. A cheap `Copy` handle: pass it to
/// [`node_editor`] and keep it to read or change the graph from anywhere.
///
/// Reading ([`nodes`](Self::nodes), [`connections`](Self::connections), [`selection`](Self::selection), …)
/// inside a closure makes it reactive. Changes the user makes in the editor can be undone
/// ([`undo`](Self::undo)); changes made in code are not recorded, unless you call
/// [`checkpoint`](Self::checkpoint) first.
#[derive(Clone, Copy)]
pub struct NodeGraph {
    data: Signal<Rc<GraphData>>,
    selection: Signal<Selection>,
    history: Signal<History>,
    /// Where the editor looks, as the widget last reported it.
    view: Signal<Viewport>,
    /// Viewport changes asked for from code, and a counter that wakes the editor.
    commands: StoredValue<Vec<ViewCommand>>,
    tick: Signal<u64>,
    /// The widths the editor measured for the nodes' texts.
    widths: Signal<HashMap<NodeId, f64>>,
}

impl Default for NodeGraph {
    fn default() -> Self {
        Self::new()
    }
}

impl NodeGraph {
    /// An empty graph.
    pub fn new() -> Self {
        Self::from_data(GraphData::new())
    }

    /// A graph that starts as `data`.
    pub fn from_data(data: GraphData) -> Self {
        NodeGraph {
            data: Signal::new(Rc::new(data)),
            selection: Signal::new(Selection::default()),
            history: Signal::new(History::default()),
            view: Signal::new(Viewport::default()),
            commands: StoredValue::new(Vec::new()),
            tick: Signal::new(0),
            widths: Signal::new(HashMap::new()),
        }
    }

    // --- The viewport

    fn command(&self, command: ViewCommand) {
        self.commands.update_value(|c| c.push(command));
        self.tick.update(|t| *t += 1);
    }

    /// Where the editor looks (tracked): the pan and zoom as the editor last drew them. Before
    /// the editor has its first layout this is the default (zoom 1).
    pub fn viewport(&self) -> Viewport {
        self.view.get()
    }

    /// Shows every node. Takes effect at the editor's next layout, also when called before the
    /// editor has a size.
    pub fn fit(&self) {
        self.command(ViewCommand::Fit);
    }

    /// Shows the selected nodes, or every node if none is selected.
    pub fn fit_selection(&self) {
        self.command(ViewCommand::FitSelection);
    }

    /// Moves the view so that node `id` is in the middle, keeping the zoom.
    pub fn center_on(&self, id: NodeId) {
        self.command(ViewCommand::CenterOn(id));
    }

    /// Zooms by `factor` around the middle of the editor (2.0 doubles, within the limits).
    pub fn zoom_by(&self, factor: f64) {
        self.command(ViewCommand::ZoomBy(factor));
    }

    /// Sets the zoom (1.0 is 100 %) around the middle of the editor.
    pub fn set_zoom(&self, zoom: f64) {
        self.command(ViewCommand::SetZoom(zoom));
    }

    /// The size of a node as drawn (tracked): the width includes what its texts need, which the
    /// editor only knows after its first layout; until then the width is the node's own.
    pub fn node_size(&self, id: NodeId) -> Option<Size> {
        let node = self.node(id)?;
        let measured = self.widths.with(|w| w.get(&id).copied().unwrap_or(0.0));
        Some(Size::new(
            node.width.max(measured).max(MIN_NODE_WIDTH),
            node.h(),
        ))
    }

    // --- Reading

    /// Runs `f` on the graph (tracked).
    pub fn with<R>(&self, f: impl FnOnce(&GraphData) -> R) -> R {
        self.data.with(|d| f(d))
    }

    /// The nodes, bottom to top (tracked).
    pub fn nodes(&self) -> Vec<Node> {
        self.with(|g| g.nodes().to_vec())
    }

    /// The connections (tracked).
    pub fn connections(&self) -> Vec<Connection> {
        self.with(|g| g.connections().to_vec())
    }

    /// One node (tracked).
    pub fn node(&self, id: NodeId) -> Option<Node> {
        self.with(|g| g.node(id).cloned())
    }

    /// How many nodes there are (tracked).
    pub fn node_count(&self) -> usize {
        self.with(|g| g.nodes().len())
    }

    /// The selection (tracked).
    pub fn selection(&self) -> Selection {
        self.selection.get()
    }

    // --- Changing

    fn edit<R>(&self, f: impl FnOnce(&mut GraphData) -> R) -> R {
        self.data.update(|d| f(Rc::make_mut(d)))
    }

    /// Adds a node.
    pub fn add_node(&self, spec: NodeSpec) -> NodeId {
        self.edit(|g| g.add(spec))
    }

    /// Removes a node and its connections.
    pub fn remove_node(&self, id: NodeId) -> bool {
        let removed = self.edit(|g| g.remove(id));
        self.prune_selection();
        removed
    }

    /// Connects two ports, an output and an input in either order. An input takes one
    /// connection: it replaces an existing one.
    pub fn connect(&self, a: PortRef, b: PortRef) -> Result<Connection, ConnectError> {
        // Check first, so a refusal doesn't notify anyone.
        self.with(|g| g.can_connect(a, b))?;
        self.edit(|g| g.connect(a, b))
    }

    /// Like [`connect`](Self::connect), with a text drawn on the connection.
    pub fn connect_labeled(
        &self,
        a: PortRef,
        b: PortRef,
        label: impl Into<String>,
    ) -> Result<Connection, ConnectError> {
        self.with(|g| g.can_connect(a, b))?;
        let label = label.into();
        self.edit(|g| {
            let edge = g.connect(a, b)?;
            g.set_label(&edge, Some(label));
            Ok(edge)
        })
    }

    /// Sets or removes (`None`) the text on a connection (tracked by [`connection_label`](Self::connection_label)).
    pub fn set_connection_label(&self, edge: &Connection, label: Option<String>) -> bool {
        if self.with(|g| g.label_of(edge).map(str::to_owned))
            == label.clone().filter(|l| !l.is_empty())
        {
            return self.with(|g| g.connections().contains(edge));
        }
        self.edit(|g| g.set_label(edge, label))
    }

    /// The text on a connection (tracked).
    pub fn connection_label(&self, edge: &Connection) -> Option<String> {
        self.with(|g| g.label_of(edge).map(str::to_owned))
    }

    /// Removes a connection.
    pub fn disconnect(&self, edge: &Connection) -> bool {
        let removed = self.edit(|g| g.disconnect(edge));
        self.prune_selection();
        removed
    }

    /// Moves a node.
    pub fn set_position(&self, id: NodeId, position: Point) {
        self.edit(|g| {
            if let Some(n) = g.node_mut(id) {
                n.pos = position;
            }
        });
    }

    /// Replaces a node's title, subtitle, color, ports, lines and style by `spec` (including its
    /// position), keeping its id, its place in the stack, the selection, and every connection
    /// whose ports still exist and fit. Returns whether the node exists.
    pub fn replace_node(&self, id: NodeId, spec: NodeSpec) -> bool {
        if !self.with(|g| g.node(id).is_some()) {
            return false;
        }
        let replaced = self.edit(|g| g.replace(id, spec));
        self.prune_selection();
        replaced
    }

    /// Changes a node in place: `f` gets the node as a [`NodeSpec`] (with its current position)
    /// and edits it; see [`replace_node`](Self::replace_node).
    pub fn update_node(&self, id: NodeId, f: impl FnOnce(&mut NodeSpec)) -> bool {
        let Some(mut spec) = self.with(|g| g.node(id).map(Node::spec)) else {
            return false;
        };
        f(&mut spec);
        self.replace_node(id, spec)
    }

    /// Renames a node.
    pub fn set_title(&self, id: NodeId, title: impl Into<String>) {
        let title = title.into();
        self.edit(|g| {
            if let Some(n) = g.node_mut(id) {
                n.title = title;
            }
        });
    }

    /// Sets the text next to a node's title.
    pub fn set_subtitle(&self, id: NodeId, subtitle: Option<String>) {
        self.edit(|g| {
            if let Some(n) = g.node_mut(id) {
                n.subtitle = subtitle;
            }
        });
    }

    /// Allows or forbids connections that form loops (default: forbidden). Doesn't touch
    /// connections that exist.
    pub fn allow_cycles(&self, allow: bool) {
        self.edit(|g| g.allow_cycles = allow);
    }

    /// Orders the nodes in columns from left to right along their connections.
    pub fn arrange(&self) {
        self.edit(GraphData::arrange);
    }

    /// Places the nodes with `how`, e.g. [`Arrange::tree`] for a tree growing top to bottom. The
    /// editor's measured node widths are used when it has laid out, so nodes of any size keep
    /// clear of each other.
    pub fn arrange_with(&self, how: Arrange) {
        let widths = self.widths.get_untracked();
        self.edit(|g| {
            g.set_measured(&widths);
            g.arrange_with(how);
        });
    }

    /// Removes everything.
    pub fn clear(&self) {
        let allow = self.with(|g| g.allow_cycles);
        let mut empty = GraphData::new();
        empty.allow_cycles = allow;
        self.data.set(Rc::new(empty));
        self.selection.set(Selection::default());
    }

    /// Selects `selection`.
    pub fn set_selection(&self, selection: Selection) {
        self.selection.set_if_changed(selection);
    }

    /// Selects every node.
    pub fn select_all(&self) {
        let nodes = self.with(|g| g.nodes().iter().map(|n| n.id).collect());
        self.set_selection(Selection {
            nodes,
            connections: Vec::new(),
        });
    }

    /// Removes what is selected.
    pub fn delete_selection(&self) {
        let selection = self.selection.get_untracked();
        self.edit(|g| {
            for e in &selection.connections {
                g.disconnect(e);
            }
            for id in &selection.nodes {
                g.remove(*id);
            }
        });
        self.selection.set(Selection::default());
    }

    /// Copies the selected nodes (with the connections between them), a little to the lower
    /// right, and selects the copies.
    pub fn duplicate_selection(&self) -> Vec<NodeId> {
        let ids = self.selection.get_untracked().nodes;
        let copies = self.edit(|g| g.duplicate(&ids, Vec2::new(28.0, 28.0)));
        self.set_selection(Selection {
            nodes: copies.clone(),
            connections: Vec::new(),
        });
        copies
    }

    fn prune_selection(&self) {
        let (nodes, connections) = self.with(|g| (g.nodes().to_vec(), g.connections().to_vec()));
        self.selection.update(|s| {
            s.nodes.retain(|id| nodes.iter().any(|n| n.id == *id));
            s.connections.retain(|e| connections.contains(e));
        });
    }

    // --- History

    /// Remembers the graph as it is, so that [`undo`](Self::undo) comes back to it. The editor
    /// does this before every change the user makes.
    pub fn checkpoint(&self) {
        let now = self.data.get_untracked();
        self.history.update(|h| {
            if h.undo.last().is_none_or(|last| **last != *now) {
                h.undo.push(now);
                if h.undo.len() > HISTORY {
                    h.undo.remove(0);
                }
            }
            h.redo.clear();
        });
    }

    /// Goes back to the last checkpoint.
    pub fn undo(&self) {
        let now = self.data.get_untracked();
        if let Some(previous) = self.history.update(|h| {
            let previous = h.undo.pop()?;
            h.redo.push(now);
            Some(previous)
        }) {
            self.data.set(previous);
            self.prune_selection();
        }
    }

    /// Undoes an undo.
    pub fn redo(&self) {
        let now = self.data.get_untracked();
        if let Some(next) = self.history.update(|h| {
            let next = h.redo.pop()?;
            h.undo.push(now);
            Some(next)
        }) {
            self.data.set(next);
            self.prune_selection();
        }
    }

    /// Whether there is anything to undo (tracked).
    pub fn can_undo(&self) -> bool {
        self.history.with(|h| !h.undo.is_empty())
    }

    /// Whether there is anything to redo (tracked).
    pub fn can_redo(&self) -> bool {
        self.history.with(|h| !h.redo.is_empty())
    }

    /// Forgets the history (after building the initial graph, say).
    pub fn clear_history(&self) {
        self.history.set(History::default());
    }
}

type Handler<E> = Option<Box<dyn FnMut(E)>>;

/// A node editor; see [`node_editor`].
pub struct NodeEditorView {
    graph: NodeGraph,
    opts: Options,
    on_context: Handler<ContextEvent>,
    on_activate: Handler<NodeId>,
    on_click: Handler<NodeId>,
    on_connect: Handler<Connection>,
    on_dropped: Handler<ConnectionDrop>,
    mods: crate::view::Mods,
}

/// An editor for `graph`. The canvas is clipped to the editor's bounds.
pub fn node_editor(graph: NodeGraph) -> NodeEditorView {
    NodeEditorView {
        mods: Default::default(),
        graph,
        opts: Options {
            minimap: true,
            controls: true,
            grid: true,
            snap: 0.0,
            read_only: false,
            select_connections: true,
            fit_initially: true,
            auto_fit: false,
            placeholder: String::new(),
            description: None,
            height: 480.0,
            fill_height: false,
        },
        on_context: None,
        on_activate: None,
        on_click: None,
        on_connect: None,
        on_dropped: None,
    }
}

impl NodeEditorView {
    /// The height in logical pixels (default 480). The width is what the parent offers.
    pub fn height(mut self, px: f64) -> Self {
        self.opts.height = px;
        self
    }

    /// Takes all the height the parent offers instead of a fixed one.
    pub fn fill_height(mut self) -> Self {
        self.opts.fill_height = true;
        self
    }

    /// Shows or hides the minimap (default: shown, on windows big enough for it).
    pub fn minimap(mut self, show: bool) -> Self {
        self.opts.minimap = show;
        self
    }

    /// Shows or hides the zoom buttons.
    pub fn controls(mut self, show: bool) -> Self {
        self.opts.controls = show;
        self
    }

    /// Shows or hides the dotted grid.
    pub fn grid(mut self, show: bool) -> Self {
        self.opts.grid = show;
        self
    }

    /// Snaps moved nodes to a grid of this many graph units (default: no snapping).
    pub fn snap(mut self, step: f64) -> Self {
        self.opts.snap = step;
        self
    }

    /// Lets only nodes be selected: a click on a connection does nothing.
    pub fn select_nodes_only(mut self) -> Self {
        self.opts.select_connections = false;
        self
    }

    /// Called on every click on a node, including one on a node that is selected already (the
    /// selection signal doesn't change then), before [`on_activate`](Self::on_activate).
    pub fn on_click(mut self, f: impl FnMut(NodeId) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }

    /// A viewer: nodes can be selected, the view moved, but nothing is changed.
    pub fn read_only(mut self) -> Self {
        self.opts.read_only = true;
        self
    }

    /// Keeps the view fitted to the graph while it changes (nodes added, removed or moved by
    /// code), until the user pans or zooms. [`NodeGraph::fit`] and the fit button start following
    /// again. Implies the initial fit.
    pub fn auto_fit(mut self, follow: bool) -> Self {
        self.opts.auto_fit = follow;
        self
    }

    /// Whether the view is fitted to the graph when it first shows (default: yes). Without it,
    /// the graph's origin is at the top left corner.
    pub fn fit_initially(mut self, fit: bool) -> Self {
        self.opts.fit_initially = fit;
        self
    }

    /// What shows in the middle of an empty editor (default: nothing).
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.opts.placeholder = text.into();
        self
    }

    /// What a screen reader says (default: the number of nodes and connections).
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.opts.description = Some(description.into());
        self
    }

    /// Called on a right click or a long press, on a node, a connection or the canvas. The
    /// thing hit has been selected. Open a menu at [`ContextEvent::window_position`], or add a
    /// node at [`ContextEvent::position`].
    pub fn on_context(mut self, f: impl FnMut(ContextEvent) + 'static) -> Self {
        self.on_context = Some(Box::new(f));
        self
    }

    /// Called when a node is double clicked.
    pub fn on_activate(mut self, f: impl FnMut(NodeId) + 'static) -> Self {
        self.on_activate = Some(Box::new(f));
        self
    }

    /// Called after the user made a connection.
    pub fn on_connect(mut self, f: impl FnMut(Connection) + 'static) -> Self {
        self.on_connect = Some(Box::new(f));
        self
    }

    /// Called when the user dragged a connection from a port and let go on empty canvas: the
    /// moment to offer a menu of nodes to connect to (the usual "drag out, pick a node").
    pub fn on_connection_dropped(mut self, f: impl FnMut(ConnectionDrop) + 'static) -> Self {
        self.on_dropped = Some(Box::new(f));
        self
    }
}

impl crate::view::Widget for NodeEditorView {
    fn build_node(self) -> Element {
        let NodeEditorView {
            mods: _,
            graph,
            opts,
            mut on_context,
            mut on_activate,
            mut on_click,
            mut on_connect,
            mut on_dropped,
        } = self;
        // Viewport changes asked for before the editor exists wait for its first layout.
        let initial = graph.commands.update_value(std::mem::take);
        let (height, fill_height) = (opts.height as f32, opts.fill_height);
        let description = opts.description.clone();
        let editor = Rc::new(RefCell::new(Editor::new(
            graph.data.get_untracked(),
            graph.selection.get_untracked(),
            opts,
            initial,
        )));
        let draw_editor = editor.clone();
        let id = custom_leaf(
            Some(Rc::new(move |max_w| {
                (max_w.unwrap_or(720.0).max(160.0), height)
            })),
            false,
            move |p, size, st| {
                let mut e = draw_editor.borrow_mut();
                // The layout hook below sizes it; a first paint before that uses what it has.
                if e.size().width < 1.0 {
                    e.set_size_for_paint(Size::new(size.width, size.height));
                }
                e.paint(p, st.focused);
            },
        );
        if fill_height {
            with_tree(|t| t.set_spec(id, |s| s.flex = Some(1.0)));
        }
        // The graph and the selection flow into the editor; the first run is the state it was
        // built with.
        let redraw = move || {
            with_tree(|t| {
                if t.exists(id) {
                    t.invalidate(id)
                }
            })
        };
        let mut first = true;
        let e = editor.clone();
        Effect::new(move || {
            let data = graph.data.get();
            if std::mem::take(&mut first) {
                return;
            }
            e.borrow_mut().set_graph(data);
            redraw();
        });
        let mut first = true;
        let e = editor.clone();
        Effect::new(move || {
            let selection = graph.selection.get();
            if std::mem::take(&mut first) {
                return;
            }
            e.borrow_mut().set_selection(selection);
            redraw();
        });
        let mut first = true;
        let e = editor.clone();
        Effect::new(move || {
            let _ = graph.tick.get();
            if std::mem::take(&mut first) {
                return;
            }
            let commands = graph.commands.update_value(std::mem::take);
            e.borrow_mut().run_commands(commands);
            redraw();
        });
        // Colors and text sizes come from the theme.
        let mut first = true;
        let e = editor.clone();
        Effect::new(move || {
            let _ = theme();
            if std::mem::take(&mut first) {
                return;
            }
            e.borrow_mut().theme_changed();
            redraw();
        });

        let apply = move |action: EditorAction| {
            deltaui_reactive::batch(|| match action {
                EditorAction::Select(selection) => {
                    // The node you pick is the one on top.
                    if let [only] = selection.nodes[..]
                        && selection.connections.is_empty()
                    {
                        graph.edit(|g| g.raise(only));
                    }
                    graph.set_selection(selection);
                }
                EditorAction::Move(positions) => {
                    graph.checkpoint();
                    graph.edit(|g| {
                        for (id, pos) in positions {
                            if let Some(n) = g.node_mut(id) {
                                n.pos = pos;
                            }
                        }
                    });
                }
                EditorAction::Connect {
                    from,
                    to,
                    replacing,
                } => {
                    graph.checkpoint();
                    let made = graph.edit(|g| {
                        if let Some(old) = replacing {
                            g.disconnect(&old);
                        }
                        g.connect(from, to)
                    });
                    match made {
                        Ok(edge) => {
                            if let Some(f) = &mut on_connect {
                                f(edge);
                            }
                        }
                        // Cannot happen for what the widget offers; put the old one back.
                        Err(_) => {
                            if let Some(old) = replacing {
                                graph.edit(|g| g.connect(old.from, old.to).ok());
                            }
                        }
                    }
                }
                EditorAction::Dropped { drop, replacing } => {
                    if let Some(old) = replacing {
                        graph.checkpoint();
                        graph.disconnect(&old);
                    }
                    if let Some(f) = &mut on_dropped {
                        f(drop);
                    }
                }
                EditorAction::Delete(selection) => {
                    graph.checkpoint();
                    graph.edit(|g| {
                        for e in &selection.connections {
                            g.disconnect(e);
                        }
                        for id in &selection.nodes {
                            g.remove(*id);
                        }
                    });
                    graph.selection.set(Selection::default());
                }
                EditorAction::Context(event) => {
                    if let Some(f) = &mut on_context {
                        f(event);
                    }
                }
                EditorAction::Activate(node) => {
                    if let Some(f) = &mut on_activate {
                        f(node);
                    }
                }
                EditorAction::Duplicate => {
                    graph.checkpoint();
                    graph.duplicate_selection();
                }
                EditorAction::Click(node) => {
                    if let Some(f) = &mut on_click {
                        f(node);
                    }
                }
                EditorAction::View(view) => graph.view.set_if_changed(view),
                EditorAction::Measured(widths) => {
                    graph.widths.update(|w| {
                        w.retain(|id, _| widths.iter().any(|(n, _)| n == id));
                        w.extend(widths);
                    });
                }
                EditorAction::Undo => graph.undo(),
                EditorAction::Redo => graph.redo(),
            });
        };

        let apply = Rc::new(RefCell::new(apply));
        let deliver = {
            let apply = apply.clone();
            Rc::new(move |actions: Vec<EditorAction>| {
                for a in actions {
                    (apply.borrow_mut())(a);
                }
            })
        };

        // After every layout: the editor learns its size and tells the app what it measured.
        let (e, d) = (editor.clone(), deliver.clone());
        let hook = add_layout_hook(Rc::new(move || {
            let (w, h) = with_tree(|t| {
                if t.exists(id) {
                    t.size_of(id)
                } else {
                    (0.0, 0.0)
                }
            });
            if w < 1.0 {
                return false;
            }
            let actions = e.borrow_mut().lay_out(Size::new(w as f64, h as f64));
            let changed = !actions.is_empty();
            if changed {
                d(actions);
                redraw();
            }
            false
        }));
        deltaui_reactive::on_cleanup(move || remove_layout_hook(hook));

        // A touch held on the canvas becomes a context menu: a timer ticks while one may.
        let ticking = Signal::new(false);
        let handle = {
            let (e, d) = (editor.clone(), deliver.clone());
            Rc::new(move |ctx: Ctx| {
                if ctx.relayout {
                    with_tree(|t| {
                        if t.exists(id) {
                            t.invalidate_layout(id)
                        }
                    });
                }
                if ctx.focus {
                    crate::input::focus(id);
                }
                if ctx.redraw {
                    redraw();
                }
                if ctx.anim && !ticking.get_untracked() {
                    ticking.set(true);
                    let (e, d) = (e.clone(), d.clone());
                    let last = std::cell::Cell::new(deltaui_reactive::Instant::now());
                    deltaui_reactive::interval_while(
                        move || ticking.get(),
                        std::time::Duration::from_millis(16),
                        move || {
                            let now = deltaui_reactive::Instant::now();
                            let ns = now.duration_since(last.replace(now)).as_nanos() as u64;
                            let mut ctx = Ctx::default();
                            e.borrow_mut().tick(&mut ctx, ns);
                            if !ctx.anim {
                                ticking.set(false);
                            }
                            let actions = std::mem::take(&mut ctx.actions);
                            if ctx.redraw {
                                redraw();
                            }
                            d(actions);
                        },
                    );
                }
                d(ctx.actions)
            })
        };
        // Reports a view change after every interaction (the layout hook does the rest).
        let after = {
            let e = editor.clone();
            move || {
                if e.borrow().needs_relayout() {
                    with_tree(|t| {
                        if t.exists(id) {
                            t.invalidate_layout(id)
                        }
                    });
                }
            }
        };

        let last_at = Rc::new(std::cell::Cell::new(Point::ZERO));
        with_tree(|t| {
            t.set_clip(id, true);
            t.set_focusable(id, true);
            t.set_role(id, accesskit::Role::Group);
            let (label, _) = editor.borrow().description();
            t.set_label(id, Some(Rc::from(label.as_str())));
            let (pe, pe_handle, la, after_p) = (
                editor.clone(),
                handle.clone(),
                last_at.clone(),
                after.clone(),
            );
            let clicks: Rc<std::cell::Cell<(deltaui_reactive::Instant, Point, u8)>> = Rc::new(
                std::cell::Cell::new((deltaui_reactive::Instant::now(), Point::ZERO, 0)),
            );
            let mut h = t.handlers_mut(id);
            h.pointer = Some(Rc::new(move |e: &Ptr| {
                let at = Point::new(e.x, e.y);
                let window = Point::new(e.wx, e.wy);
                la.set(at);
                let mut ctx = Ctx::default();
                let mut ed = pe.borrow_mut();
                let (view, fits) = ed.view_marker();
                match e.phase {
                    Phase::Down => {
                        let now = deltaui_reactive::Instant::now();
                        let (t0, p0, n0) = clicks.get();
                        let count = if now.duration_since(t0).as_millis() < 450
                            && (at - p0).hypot() < 6.0
                        {
                            n0 + 1
                        } else {
                            1
                        };
                        clicks.set((now, at, count));
                        let button = match e.button {
                            2 => Btn::Secondary,
                            1 => Btn::Auxiliary,
                            _ => Btn::Primary,
                        };
                        ed.down(
                            &mut ctx,
                            &Press {
                                at,
                                window,
                                button,
                                touch: e.touch,
                                count,
                                mods: mods_of(e),
                                id: e.id,
                            },
                        );
                    }
                    Phase::Move => {
                        let pr = e.button != 0 || ed.is_pressed();
                        ed.moved(&mut ctx, at, window, e.touch, e.id, pr)
                    }
                    Phase::Up => ed.up(&mut ctx, at, window, e.id),
                    Phase::Cancel => ed.cancelled(&mut ctx),
                }
                ed.user_moved(view, fits);
                drop(ed);
                pe_handle(ctx);
                after_p();
                true
            }));
            let (he, hh) = (editor.clone(), handle.clone());
            h.hover = Some(Rc::new(move |over| {
                if !over {
                    let mut ctx = Ctx::default();
                    he.borrow_mut().left(&mut ctx);
                    hh(ctx);
                }
            }));
            let (fe, fh) = (editor.clone(), handle.clone());
            h.focus = Some(Rc::new(move |focused| {
                fe.borrow_mut().focus_changed(focused);
                fh(Ctx {
                    redraw: true,
                    ..Ctx::default()
                });
            }));
            let (ke, kh, ka) = (editor.clone(), handle.clone(), after.clone());
            h.key = Some(Rc::new(move |k: &ui_events::keyboard::KeyboardEvent| {
                let mut ctx = Ctx::default();
                let mut ed = ke.borrow_mut();
                let (view, fits) = ed.view_marker();
                let used = ed.key_event(&mut ctx, k);
                ed.user_moved(view, fits);
                drop(ed);
                kh(ctx);
                ka();
                used
            }));
            let (we, wh, wa, wla) = (
                editor.clone(),
                handle.clone(),
                after.clone(),
                last_at.clone(),
            );
            h.wheel = Some(Rc::new(move |dx, dy| {
                let mut ctx = Ctx::default();
                let mut ed = we.borrow_mut();
                let (view, fits) = ed.view_marker();
                ed.wheel(&mut ctx, wla.get(), dx, dy);
                ed.user_moved(view, fits);
                drop(ed);
                wh(ctx);
                wa();
                true
            }));
            let (ne, nh, na, nla) = (editor.clone(), handle.clone(), after, last_at);
            h.pinch = Some(Rc::new(move |scale, cx, cy| {
                let mut ctx = Ctx::default();
                let mut ed = ne.borrow_mut();
                let (view, fits) = ed.view_marker();
                let at = if cx == 0.0 && cy == 0.0 {
                    nla.get()
                } else {
                    Point::new(cx, cy)
                };
                ed.pinch_by(&mut ctx, at, scale);
                ed.user_moved(view, fits);
                drop(ed);
                nh(ctx);
                na();
                true
            }));
        });
        // Cursor follows the interaction (set when hovering; cheap).
        let _ = description;
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget NodeEditorView);

fn mods_of(e: &Ptr) -> ui_events::keyboard::Modifiers {
    use ui_events::keyboard::Modifiers;
    let mut m = Modifiers::empty();
    if e.shift {
        m |= Modifiers::SHIFT;
    }
    if e.ctrl {
        m |= Modifiers::CONTROL;
    }
    if e.alt {
        m |= Modifiers::ALT;
    }
    if e.meta {
        m |= Modifiers::META;
    }
    m
}
