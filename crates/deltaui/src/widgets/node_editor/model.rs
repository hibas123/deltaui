//! The graph behind a node editor: nodes with ports, connections between them, and the geometry
//! (where a port sits, which curve a connection takes, what a point hits). No widgets in here.

use std::collections::HashMap;
use std::fmt;

use kurbo::{CubicBez, ParamCurveNearest, Point, Rect, Size, Vec2};
use peniko::Color;

// --- MARK: Ids

/// Identifies a node. Ids are never reused within one graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u64);

/// The side of a node a port is on: inputs on the left, outputs on the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PortSide {
    /// Left side; takes one connection, or many for a [`Port::multi`] port.
    Input,
    /// Right side; any number of connections.
    Output,
}

/// One port of one node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PortRef {
    /// The node the port belongs to.
    pub node: NodeId,
    /// Input or output.
    pub side: PortSide,
    /// Position among the node's ports on that side, from the top.
    pub index: usize,
}

impl PortRef {
    /// Input `index` of `node`.
    pub fn input(node: NodeId, index: usize) -> Self {
        PortRef {
            node,
            side: PortSide::Input,
            index,
        }
    }

    /// Output `index` of `node`.
    pub fn output(node: NodeId, index: usize) -> Self {
        PortRef {
            node,
            side: PortSide::Output,
            index,
        }
    }
}

/// A connection from an output port to an input port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Connection {
    /// The output the data comes from.
    pub from: PortRef,
    /// The input it goes to.
    pub to: PortRef,
}

// --- MARK: Ports and nodes

/// A port: a name and a type. Ports connect when their types match; type 0 matches every type.
/// The type also picks the color (unless one is set).
#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    /// Shown next to the port.
    pub name: String,
    /// Connections are made between equal types; 0 connects to anything.
    pub ty: u32,
    /// Overrides the color the type would give.
    pub color: Option<Color>,
    /// An input that takes any number of connections instead of replacing the old one.
    pub multi: bool,
}

impl Port {
    /// A port of type 0 (connects to everything).
    pub fn new(name: impl Into<String>) -> Self {
        Port {
            name: name.into(),
            ty: 0,
            color: None,
            multi: false,
        }
    }

    /// A port of data type `ty` (1 and up; see [`Port::ty`]).
    pub fn typed(name: impl Into<String>, ty: u32) -> Self {
        Port::new(name).ty(ty)
    }

    /// Sets the type.
    pub fn ty(mut self, ty: u32) -> Self {
        self.ty = ty;
        self
    }

    /// Sets the color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Lets an input take several connections (fan-in); a new one no longer replaces the old.
    /// Has no effect on outputs, which always take any number.
    pub fn multi(mut self) -> Self {
        self.multi = true;
        self
    }

    /// Whether data can flow from `self` (an output) into `other` (an input).
    pub fn accepts(&self, other: &Port) -> bool {
        self.ty == 0 || other.ty == 0 || self.ty == other.ty
    }

    /// The color the port is drawn in; `neutral` for type 0.
    pub fn display_color(&self, neutral: Color) -> Color {
        self.color.unwrap_or_else(|| match self.ty {
            0 => neutral,
            ty => type_color(ty),
        })
    }
}

impl From<&str> for Port {
    fn from(name: &str) -> Self {
        Port::new(name)
    }
}

impl From<String> for Port {
    fn from(name: String) -> Self {
        Port::new(name)
    }
}

/// The color of a port type: a palette whose neighbors stay apart.
pub fn type_color(ty: u32) -> Color {
    const PALETTE: [(u8, u8, u8); 8] = [
        (0x5b, 0x8d, 0xef), // blue
        (0xe0, 0x8e, 0x3c), // orange
        (0x4f, 0xb3, 0x8a), // green
        (0xc7, 0x6b, 0xd6), // purple
        (0xe0, 0x5d, 0x6f), // red
        (0x3f, 0xb7, 0xc9), // teal
        (0xd4, 0xb1, 0x3e), // yellow
        (0x8c, 0x93, 0xa6), // gray
    ];
    let (r, g, b) = PALETTE[(ty.max(1) as usize - 1) % PALETTE.len()];
    Color::from_rgb8(r, g, b)
}

/// Height of the title bar in graph units.
pub const HEADER_HEIGHT: f64 = 32.0;
/// Height of one row of ports.
pub const ROW_HEIGHT: f64 = 24.0;
/// Space between the title bar and the first row.
pub const BODY_TOP: f64 = 6.0;
/// Space below the last row.
pub const BODY_BOTTOM: f64 = 8.0;
/// Height of one text line of a node's body (see [`NodeSpec::line`]) in graph units.
pub const LINE_HEIGHT: f64 = 18.0;
/// Radius of a port's dot.
pub const PORT_RADIUS: f64 = 5.5;
/// The narrowest a node gets.
pub const MIN_NODE_WIDTH: f64 = 120.0;

/// A node: a title bar and rows of ports.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The node's id.
    pub id: NodeId,
    /// Shown in the title bar.
    pub title: String,
    /// Smaller text right of the title (the kind of node, a value).
    pub subtitle: Option<String>,
    /// Top left corner in graph coordinates.
    pub pos: Point,
    /// Width in graph units; a node grows past this when its texts need it.
    pub width: f64,
    /// Color of the title bar (default: the theme's accent).
    pub color: Option<Color>,
    /// Ports on the left.
    pub inputs: Vec<Port>,
    /// Ports on the right.
    pub outputs: Vec<Port>,
    /// Text lines between the title bar and the ports.
    pub lines: Vec<String>,
    /// Border, background and text look.
    pub style: NodeStyle,
    /// The width the texts need, measured by the widget; 0 until then.
    pub(crate) measured: f64,
}

/// How a node's border is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderStyle {
    /// A solid line (default).
    #[default]
    Solid,
    /// A dashed line, e.g. for something replaced or excluded.
    Dashed,
    /// Two thin lines, e.g. for a group.
    Double,
}

/// The look of a node beyond its title bar color. Every field is optional; the theme fills in
/// what is not set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NodeStyle {
    /// Border color (default: the theme's border; the accent while selected).
    pub border: Option<Color>,
    /// Border width in graph units (default: the theme's border width).
    pub border_width: Option<f64>,
    /// Solid, dashed or double.
    pub border_style: BorderStyle,
    /// Color of the body (default: the theme's surface).
    pub background: Option<Color>,
    /// Color of the texts in the body (default: the theme's text).
    pub text: Option<Color>,
    /// Draws the whole node faded, for something inactive.
    pub dim: bool,
    /// A ring around the node, outside the border, to highlight it (e.g. "expanded").
    pub ring: Option<Color>,
}

impl NodeStyle {
    /// The default look.
    pub fn new() -> Self {
        Self::default()
    }

    /// Border color.
    pub fn border(mut self, color: Color) -> Self {
        self.border = Some(color);
        self
    }

    /// Border width in graph units.
    pub fn border_width(mut self, width: f64) -> Self {
        self.border_width = Some(width);
        self
    }

    /// Border line style.
    pub fn border_style(mut self, style: BorderStyle) -> Self {
        self.border_style = style;
        self
    }

    /// Body color.
    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    /// Text color of the body.
    pub fn text(mut self, color: Color) -> Self {
        self.text = Some(color);
        self
    }

    /// Draws the node faded.
    pub fn dim(mut self, dim: bool) -> Self {
        self.dim = dim;
        self
    }

    /// A highlight ring around the node.
    pub fn ring(mut self, color: Color) -> Self {
        self.ring = Some(color);
        self
    }
}

impl Node {
    /// Width in graph units.
    pub fn w(&self) -> f64 {
        self.width.max(self.measured).max(MIN_NODE_WIDTH)
    }

    /// Height in graph units: the title bar and one row per port of the longer side.
    pub fn h(&self) -> f64 {
        let rows = self.inputs.len().max(self.outputs.len());
        self.ports_top() + rows as f64 * ROW_HEIGHT + BODY_BOTTOM
    }

    /// Where the port rows start, relative to the node's top.
    pub fn ports_top(&self) -> f64 {
        HEADER_HEIGHT + BODY_TOP + self.lines.len() as f64 * LINE_HEIGHT
    }

    /// The node's rectangle in graph coordinates.
    pub fn rect(&self) -> Rect {
        Rect::from_origin_size(self.pos, Size::new(self.w(), self.h()))
    }

    /// The title bar's rectangle.
    pub fn header_rect(&self) -> Rect {
        Rect::from_origin_size(self.pos, Size::new(self.w(), HEADER_HEIGHT))
    }

    /// Where the dot of a port sits.
    pub fn port_pos(&self, side: PortSide, index: usize) -> Point {
        let x = match side {
            PortSide::Input => self.pos.x,
            PortSide::Output => self.pos.x + self.w(),
        };
        let y = self.pos.y + self.ports_top() + (index as f64 + 0.5) * ROW_HEIGHT;
        Point::new(x, y)
    }

    /// The spec that would build this node again (with its current position).
    pub fn spec(&self) -> NodeSpec {
        NodeSpec {
            title: self.title.clone(),
            subtitle: self.subtitle.clone(),
            pos: self.pos,
            width: self.width,
            color: self.color,
            inputs: self.inputs.clone(),
            outputs: self.outputs.clone(),
            lines: self.lines.clone(),
            style: self.style,
        }
    }

    /// The port on `side` at `index`.
    pub fn port(&self, side: PortSide, index: usize) -> Option<&Port> {
        match side {
            PortSide::Input => self.inputs.get(index),
            PortSide::Output => self.outputs.get(index),
        }
    }
}

/// Describes a node to add with [`NodeGraph::add_node`](super::NodeGraph::add_node).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// NodeSpec::new("Mix")
///     .subtitle("Color")
///     .at(120.0, 80.0)
///     .input(Port::typed("A", 1))
///     .input(Port::typed("B", 1))
///     .output(Port::typed("Result", 1))
/// # }; }
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct NodeSpec {
    pub(crate) title: String,
    pub(crate) subtitle: Option<String>,
    pub(crate) pos: Point,
    pub(crate) width: f64,
    pub(crate) color: Option<Color>,
    pub(crate) inputs: Vec<Port>,
    pub(crate) outputs: Vec<Port>,
    pub(crate) lines: Vec<String>,
    pub(crate) style: NodeStyle,
}

impl NodeSpec {
    /// A node with a title and no ports, at the origin.
    pub fn new(title: impl Into<String>) -> Self {
        NodeSpec {
            title: title.into(),
            subtitle: None,
            pos: Point::ORIGIN,
            width: 180.0,
            color: None,
            inputs: Vec::new(),
            outputs: Vec::new(),
            lines: Vec::new(),
            style: NodeStyle::default(),
        }
    }

    /// Smaller text next to the title.
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// The position of the top left corner in graph coordinates.
    pub fn at(mut self, x: f64, y: f64) -> Self {
        self.pos = Point::new(x, y);
        self
    }

    /// The width in graph units (default 180); the node grows if its texts don't fit.
    pub fn width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    /// The color of the title bar.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Adds a line of text between the title bar and the ports (type, name, id, …). Lines that
    /// are too long for the node widen it.
    pub fn line(mut self, text: impl Into<String>) -> Self {
        self.lines.push(text.into());
        self
    }

    /// Border, background and text look; see [`NodeStyle`].
    pub fn style(mut self, style: NodeStyle) -> Self {
        self.style = style;
        self
    }

    /// Adds an input port (a `&str` is a port of type 0).
    pub fn input(mut self, port: impl Into<Port>) -> Self {
        self.inputs.push(port.into());
        self
    }

    /// Adds an output port.
    pub fn output(mut self, port: impl Into<Port>) -> Self {
        self.outputs.push(port.into());
        self
    }
}

// --- MARK: Selection

/// What is selected: nodes and connections.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    /// The selected nodes.
    pub nodes: Vec<NodeId>,
    /// The selected connections.
    pub connections: Vec<Connection>,
}

impl Selection {
    /// Nothing selected.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.connections.is_empty()
    }

    /// Whether `id` is selected.
    pub fn has_node(&self, id: NodeId) -> bool {
        self.nodes.contains(&id)
    }

    /// Whether `edge` is selected.
    pub fn has_connection(&self, edge: &Connection) -> bool {
        self.connections.contains(edge)
    }

    /// Just this node.
    pub fn node(id: NodeId) -> Self {
        Selection {
            nodes: vec![id],
            connections: Vec::new(),
        }
    }

    /// Just this connection.
    pub fn connection(edge: Connection) -> Self {
        Selection {
            nodes: Vec::new(),
            connections: vec![edge],
        }
    }

    /// Adds `id` if it isn't selected, else removes it.
    pub fn toggle_node(&mut self, id: NodeId) {
        match self.nodes.iter().position(|n| *n == id) {
            Some(i) => {
                self.nodes.remove(i);
            }
            None => self.nodes.push(id),
        }
    }

    /// Adds `edge` if it isn't selected, else removes it.
    pub fn toggle_connection(&mut self, edge: Connection) {
        match self.connections.iter().position(|e| *e == edge) {
            Some(i) => {
                self.connections.remove(i);
            }
            None => self.connections.push(edge),
        }
    }
}

// --- MARK: Graph

/// Why two ports can't be connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectError {
    /// A port doesn't exist.
    MissingPort,
    /// Both ports are on the same node.
    SameNode,
    /// Both are inputs or both are outputs.
    SameSide,
    /// The port types differ.
    TypeMismatch,
    /// The connection exists already.
    Duplicate,
    /// The connection would close a loop (the graph doesn't allow them).
    Cycle,
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ConnectError::MissingPort => "no such port",
            ConnectError::SameNode => "a node can't connect to itself",
            ConnectError::SameSide => "connect an output to an input",
            ConnectError::TypeMismatch => "the port types don't match",
            ConnectError::Duplicate => "already connected",
            ConnectError::Cycle => "this would make a loop",
        })
    }
}

impl std::error::Error for ConnectError {}

/// Which way a tree layout grows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArrangeDirection {
    /// Levels are columns, from left to right (default).
    #[default]
    LeftToRight,
    /// Levels are rows, from top to bottom.
    TopToBottom,
}

/// How [`NodeGraph::arrange_with`](super::NodeGraph::arrange_with) places the nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrange {
    /// Columns along the connections, nodes stacked in each (what `arrange()` does).
    Columns,
    /// A tidy tree: the sources are the roots, a node sits one level below the first node that
    /// connects to it, and a parent is centered over its children. Subtrees never overlap.
    Tree {
        /// Which way the levels run.
        direction: ArrangeDirection,
        /// Space between neighbours on one level, in graph units.
        node_gap: f64,
        /// Space between two levels, in graph units.
        level_gap: f64,
    },
}

impl Arrange {
    /// A tree growing in `direction` with the default gaps (36 between nodes, 90 between levels).
    pub fn tree(direction: ArrangeDirection) -> Self {
        Arrange::Tree {
            direction,
            node_gap: 36.0,
            level_gap: 90.0,
        }
    }
}

/// Nodes and connections. Nodes later in the list are drawn on top.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphData {
    nodes: Vec<Node>,
    connections: Vec<Connection>,
    labels: HashMap<Connection, String>,
    next_id: u64,
    /// Whether connections may form loops (default: no).
    pub allow_cycles: bool,
}

impl Default for GraphData {
    fn default() -> Self {
        GraphData {
            nodes: Vec::new(),
            connections: Vec::new(),
            labels: HashMap::new(),
            next_id: 1,
            allow_cycles: false,
        }
    }
}

impl GraphData {
    /// An empty graph.
    pub fn new() -> Self {
        Self::default()
    }

    /// The nodes, bottom to top.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The connections.
    pub fn connections(&self) -> &[Connection] {
        &self.connections
    }

    /// The node with this id.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub(crate) fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// The port a reference points to.
    pub fn port(&self, port: PortRef) -> Option<&Port> {
        self.node(port.node)?.port(port.side, port.index)
    }

    /// Where the dot of `port` sits.
    pub fn port_pos(&self, port: PortRef) -> Option<Point> {
        Some(self.node(port.node)?.port_pos(port.side, port.index))
    }

    /// Adds a node and returns its id.
    pub fn add(&mut self, spec: NodeSpec) -> NodeId {
        let id = NodeId(self.next_id);
        self.next_id += 1;
        self.nodes.push(Node {
            id,
            title: spec.title,
            subtitle: spec.subtitle,
            pos: spec.pos,
            width: spec.width,
            color: spec.color,
            inputs: spec.inputs,
            outputs: spec.outputs,
            lines: spec.lines,
            style: spec.style,
            measured: 0.0,
        });
        id
    }

    /// Removes a node and its connections. Returns whether it existed.
    pub fn remove(&mut self, id: NodeId) -> bool {
        let before = self.nodes.len();
        self.nodes.retain(|n| n.id != id);
        self.connections
            .retain(|e| e.from.node != id && e.to.node != id);
        self.prune_labels();
        self.nodes.len() != before
    }

    fn prune_labels(&mut self) {
        let connections = &self.connections;
        self.labels.retain(|e, _| connections.contains(e));
    }

    /// Replaces node `id` by `spec`, keeping its id, its place in the stacking order and every
    /// connection whose ports still exist (and still fit). Returns whether the node existed.
    pub fn replace(&mut self, id: NodeId, spec: NodeSpec) -> bool {
        let Some(node) = self.node_mut(id) else {
            return false;
        };
        node.title = spec.title;
        node.subtitle = spec.subtitle;
        node.pos = spec.pos;
        node.width = spec.width;
        node.color = spec.color;
        node.inputs = spec.inputs;
        node.outputs = spec.outputs;
        node.lines = spec.lines;
        node.style = spec.style;
        let kept: Vec<Connection> = self
            .connections
            .iter()
            .copied()
            .filter(|e| match (self.port(e.from), self.port(e.to)) {
                (Some(a), Some(b)) => a.accepts(b),
                _ => false,
            })
            .collect();
        self.connections = kept;
        self.prune_labels();
        true
    }

    /// The label of a connection.
    pub fn label_of(&self, edge: &Connection) -> Option<&str> {
        self.labels.get(edge).map(String::as_str)
    }

    /// Sets or removes the label of a connection. Returns whether the connection exists.
    pub fn set_label(&mut self, edge: &Connection, label: Option<String>) -> bool {
        if !self.connections.contains(edge) {
            return false;
        }
        match label.filter(|l| !l.is_empty()) {
            Some(l) => self.labels.insert(*edge, l),
            None => self.labels.remove(edge),
        };
        true
    }

    /// Moves a node to the front (drawn last, on top).
    pub fn raise(&mut self, id: NodeId) {
        if let Some(i) = self.nodes.iter().position(|n| n.id == id)
            && i + 1 != self.nodes.len()
        {
            let node = self.nodes.remove(i);
            self.nodes.push(node);
        }
    }

    /// The connections at `port`.
    pub fn connections_at(&self, port: PortRef) -> impl Iterator<Item = &Connection> {
        self.connections
            .iter()
            .filter(move |e| e.from == port || e.to == port)
    }

    /// Whether anything is connected to `port`.
    pub fn is_connected(&self, port: PortRef) -> bool {
        self.connections_at(port).next().is_some()
    }

    /// Checks whether `a` and `b` (in either order) can be connected. Connecting to an input that
    /// has a connection already is fine: it replaces that one.
    pub fn can_connect(&self, a: PortRef, b: PortRef) -> Result<Connection, ConnectError> {
        let (Some(pa), Some(pb)) = (self.port(a), self.port(b)) else {
            return Err(ConnectError::MissingPort);
        };
        if a.node == b.node {
            return Err(ConnectError::SameNode);
        }
        let (from, to, pf, pt) = match (a.side, b.side) {
            (PortSide::Output, PortSide::Input) => (a, b, pa, pb),
            (PortSide::Input, PortSide::Output) => (b, a, pb, pa),
            _ => return Err(ConnectError::SameSide),
        };
        if !pf.accepts(pt) {
            return Err(ConnectError::TypeMismatch);
        }
        let edge = Connection { from, to };
        if self.connections.contains(&edge) {
            return Err(ConnectError::Duplicate);
        }
        if !self.allow_cycles && self.reaches(to.node, from.node) {
            return Err(ConnectError::Cycle);
        }
        Ok(edge)
    }

    /// Whether following connections from `start` leads to `goal`.
    fn reaches(&self, start: NodeId, goal: NodeId) -> bool {
        let mut seen = vec![start];
        let mut stack = vec![start];
        while let Some(n) = stack.pop() {
            if n == goal {
                return true;
            }
            for e in self.connections.iter().filter(|e| e.from.node == n) {
                if !seen.contains(&e.to.node) {
                    seen.push(e.to.node);
                    stack.push(e.to.node);
                }
            }
        }
        false
    }

    /// Connects two ports (in either order). An input takes one connection, so an existing one
    /// is replaced, unless the input is a [`Port::multi`] port.
    pub fn connect(&mut self, a: PortRef, b: PortRef) -> Result<Connection, ConnectError> {
        let edge = self.can_connect(a, b)?;
        if !self.port(edge.to).is_some_and(|p| p.multi) {
            self.connections.retain(|e| e.to != edge.to);
            self.prune_labels();
        }
        self.connections.push(edge);
        Ok(edge)
    }

    /// Removes a connection. Returns whether it existed.
    pub fn disconnect(&mut self, edge: &Connection) -> bool {
        let before = self.connections.len();
        self.connections.retain(|e| e != edge);
        self.labels.remove(edge);
        self.connections.len() != before
    }

    /// The rectangle around all nodes, if there are any.
    pub fn bounds(&self) -> Option<Rect> {
        self.nodes.iter().map(Node::rect).reduce(|a, b| a.union(b))
    }

    /// The topmost node under `p`.
    pub fn node_at(&self, p: Point) -> Option<NodeId> {
        self.nodes
            .iter()
            .rev()
            .find(|n| n.rect().contains(p))
            .map(|n| n.id)
    }

    /// The nodes whose rectangles touch `area`.
    pub fn nodes_in(&self, area: Rect) -> Vec<NodeId> {
        self.nodes
            .iter()
            .filter(|n| {
                let r = n.rect();
                r.x0 < area.x1 && r.x1 > area.x0 && r.y0 < area.y1 && r.y1 > area.y0
            })
            .map(|n| n.id)
            .collect()
    }

    /// The port whose dot is within `slop` graph units of `p`, topmost node first.
    pub fn port_at(&self, p: Point, slop: f64) -> Option<PortRef> {
        let reach = PORT_RADIUS + slop;
        for node in self.nodes.iter().rev() {
            // Ports stick out half a dot beyond the node: look a bit past its rectangle.
            if !node.rect().inflate(reach, reach).contains(p) {
                continue;
            }
            for (side, count) in [
                (PortSide::Input, node.inputs.len()),
                (PortSide::Output, node.outputs.len()),
            ] {
                for index in 0..count {
                    let at = node.port_pos(side, index);
                    // Rows are 24 tall: a port owns its whole row's height next to the dot.
                    let dx = (p.x - at.x).abs();
                    let dy = (p.y - at.y).abs();
                    if dx <= reach && dy <= ROW_HEIGHT / 2.0 {
                        return Some(PortRef {
                            node: node.id,
                            side,
                            index,
                        });
                    }
                }
            }
        }
        None
    }

    /// The curve of a connection in graph coordinates.
    pub fn curve_of(&self, edge: &Connection) -> Option<CubicBez> {
        Some(connection_curve(
            self.port_pos(edge.from)?,
            self.port_pos(edge.to)?,
        ))
    }

    /// The connection within `tolerance` graph units of `p` that is nearest, if any.
    pub fn connection_at(&self, p: Point, tolerance: f64) -> Option<Connection> {
        let mut best: Option<(f64, Connection)> = None;
        for edge in &self.connections {
            let Some(curve) = self.curve_of(edge) else {
                continue;
            };
            let d = curve.nearest(p, 0.5).distance_sq;
            if d <= tolerance * tolerance && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, *edge));
            }
        }
        best.map(|(_, e)| e)
    }

    /// Orders the nodes in columns from left to right, so that connections point rightwards:
    /// a node sits one column right of the furthest node that feeds it.
    pub fn arrange(&mut self) {
        let n = self.nodes.len();
        if n == 0 {
            return;
        }
        let index: HashMap<NodeId, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id, i))
            .collect();
        let mut layer = vec![0usize; n];
        // Longest path from the sources; the bound keeps loops from running forever.
        for _ in 0..n {
            let mut changed = false;
            for e in &self.connections {
                if let (Some(&a), Some(&b)) = (index.get(&e.from.node), index.get(&e.to.node))
                    && layer[b] < layer[a] + 1
                    && layer[a] + 1 < n
                {
                    layer[b] = layer[a] + 1;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let columns = layer.iter().copied().max().unwrap_or(0) + 1;
        let mut column_width = vec![0.0f64; columns];
        for (i, node) in self.nodes.iter().enumerate() {
            column_width[layer[i]] = column_width[layer[i]].max(node.w());
        }
        let mut x = vec![0.0; columns];
        for c in 1..columns {
            x[c] = x[c - 1] + column_width[c - 1] + 90.0;
        }
        // Stack each column top to bottom, in the order of the nodes; center the columns on
        // the tallest one.
        let mut heights = vec![0.0f64; columns];
        for (i, node) in self.nodes.iter().enumerate() {
            heights[layer[i]] += node.h() + 36.0;
        }
        let tallest = heights.iter().copied().fold(0.0, f64::max);
        let mut y: Vec<f64> = heights.iter().map(|h| (tallest - h) / 2.0).collect();
        for (i, node) in self.nodes.iter_mut().enumerate() {
            node.pos = Point::new(x[layer[i]], y[layer[i]]);
            y[layer[i]] += node.h() + 36.0;
        }
    }

    /// Tells the nodes how wide their texts need them (what the editor measured).
    pub(crate) fn set_measured(&mut self, widths: &HashMap<NodeId, f64>) {
        for node in &mut self.nodes {
            if let Some(w) = widths.get(&node.id) {
                node.measured = *w;
            }
        }
    }

    /// Arranges the nodes with `how`; see [`Arrange`].
    pub fn arrange_with(&mut self, how: Arrange) {
        match how {
            Arrange::Columns => self.arrange(),
            Arrange::Tree {
                direction,
                node_gap,
                level_gap,
            } => self.arrange_tree(direction, node_gap, level_gap),
        }
    }

    fn arrange_tree(&mut self, direction: ArrangeDirection, node_gap: f64, level_gap: f64) {
        use std::collections::VecDeque;
        let n = self.nodes.len();
        if n == 0 {
            return;
        }
        let index: HashMap<NodeId, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id, i))
            .collect();
        let mut has_parent = vec![false; n];
        let mut targets: Vec<Vec<usize>> = vec![Vec::new(); n];
        for e in &self.connections {
            if let (Some(&a), Some(&b)) = (index.get(&e.from.node), index.get(&e.to.node)) {
                has_parent[b] = true;
                if !targets[a].contains(&b) {
                    targets[a].push(b);
                }
            }
        }
        // The spanning forest: sources first, then whatever a loop left out. Breadth first, so
        // a node sits at its shortest distance from a root.
        let mut seen = vec![false; n];
        let mut depth = vec![0usize; n];
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut roots = Vec::new();
        let mut order = Vec::new();
        let starts: Vec<usize> = (0..n).filter(|i| !has_parent[*i]).chain(0..n).collect();
        for start in starts {
            if seen[start] {
                continue;
            }
            seen[start] = true;
            roots.push(start);
            let mut queue = VecDeque::from([start]);
            while let Some(i) = queue.pop_front() {
                order.push(i);
                for &j in &targets[i] {
                    if !seen[j] {
                        seen[j] = true;
                        depth[j] = depth[i] + 1;
                        children[i].push(j);
                        queue.push_back(j);
                    }
                }
            }
        }
        // Along the levels (depth) and across them (breadth), in the node's own sizes.
        let along = |i: usize| match direction {
            ArrangeDirection::LeftToRight => self.nodes[i].w(),
            ArrangeDirection::TopToBottom => self.nodes[i].h(),
        };
        let across = |i: usize| match direction {
            ArrangeDirection::LeftToRight => self.nodes[i].h(),
            ArrangeDirection::TopToBottom => self.nodes[i].w(),
        };
        // A subtree is as wide as its children side by side, or its own node if that is wider.
        let mut extent = vec![0.0f64; n];
        for &i in order.iter().rev() {
            let kids: f64 = children[i].iter().map(|&c| extent[c]).sum::<f64>()
                + node_gap * children[i].len().saturating_sub(1) as f64;
            extent[i] = across(i).max(kids);
        }
        let levels = depth.iter().copied().max().unwrap_or(0) + 1;
        let mut thickness = vec![0.0f64; levels];
        for i in 0..n {
            thickness[depth[i]] = thickness[depth[i]].max(along(i));
        }
        let mut level_at = vec![0.0f64; levels];
        for l in 1..levels {
            level_at[l] = level_at[l - 1] + thickness[l - 1] + level_gap;
        }
        // The first slot of every subtree; a node centers over the slots of its children.
        let mut slot = vec![0.0f64; n];
        let mut cursor = 0.0;
        for &r in &roots {
            slot[r] = cursor;
            cursor += extent[r] + node_gap;
        }
        let mut place = vec![(0.0f64, 0.0f64); n];
        // Slots first (top down), then the nodes: a parent sits over the middle of its first and
        // last child, which needs the children's places.
        for &i in &order {
            let kids: f64 = children[i].iter().map(|&c| extent[c]).sum::<f64>()
                + node_gap * children[i].len().saturating_sub(1) as f64;
            let mut at = slot[i] + (extent[i] - kids) / 2.0;
            for &c in &children[i] {
                slot[c] = at;
                at += extent[c] + node_gap;
            }
        }
        let mut center = vec![0.0f64; n];
        for &i in order.iter().rev() {
            center[i] = match (children[i].first(), children[i].last()) {
                (Some(&a), Some(&z)) => {
                    let half = across(i) / 2.0;
                    ((center[a] + center[z]) / 2.0).clamp(
                        slot[i] + half,
                        (slot[i] + extent[i] - half).max(slot[i] + half),
                    )
                }
                _ => slot[i] + extent[i] / 2.0,
            };
            place[i] = (level_at[depth[i]], center[i] - across(i) / 2.0);
        }
        for (i, node) in self.nodes.iter_mut().enumerate() {
            let (d, b) = place[i];
            node.pos = match direction {
                ArrangeDirection::LeftToRight => Point::new(d, b),
                ArrangeDirection::TopToBottom => Point::new(b, d),
            };
        }
    }

    /// Copies `ids` with the connections between them, shifted by `offset`. Returns the new ids.
    pub fn duplicate(&mut self, ids: &[NodeId], offset: Vec2) -> Vec<NodeId> {
        let mut map: HashMap<NodeId, NodeId> = HashMap::new();
        let copies: Vec<Node> = ids
            .iter()
            .filter_map(|id| self.node(*id).cloned())
            .collect();
        for mut node in copies {
            let old = node.id;
            node.id = NodeId(self.next_id);
            self.next_id += 1;
            node.pos += offset;
            map.insert(old, node.id);
            self.nodes.push(node);
        }
        let new_edges: Vec<(Connection, Option<String>)> = self
            .connections
            .iter()
            .filter_map(|e| {
                let (a, b) = (map.get(&e.from.node)?, map.get(&e.to.node)?);
                Some((
                    Connection {
                        from: PortRef { node: *a, ..e.from },
                        to: PortRef { node: *b, ..e.to },
                    },
                    self.labels.get(e).cloned(),
                ))
            })
            .collect();
        for (edge, label) in new_edges {
            self.connections.push(edge);
            if let Some(label) = label {
                self.labels.insert(edge, label);
            }
        }
        ids.iter().filter_map(|id| map.get(id).copied()).collect()
    }
}

/// The curve of a connection from output position `a` to input position `b`: it leaves `a` to
/// the right and enters `b` from the left, with handles that grow with the distance.
pub fn connection_curve(a: Point, b: Point) -> CubicBez {
    let reach = ((b.x - a.x).abs() * 0.5).clamp(40.0, 220.0);
    CubicBez::new(a, a + Vec2::new(reach, 0.0), b - Vec2::new(reach, 0.0), b)
}

// --- MARK: Viewport

/// Smallest zoom.
pub const MIN_ZOOM: f64 = 0.15;
/// Largest zoom.
pub const MAX_ZOOM: f64 = 2.5;

/// Which part of the graph is on screen: where the graph origin is, and the zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// Where graph point (0, 0) is on screen.
    pub pan: Vec2,
    /// Screen pixels per graph unit.
    pub zoom: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Viewport {
            pan: Vec2::ZERO,
            zoom: 1.0,
        }
    }
}

impl Viewport {
    /// Graph to screen.
    pub fn to_screen(self, p: Point) -> Point {
        Point::new(p.x * self.zoom + self.pan.x, p.y * self.zoom + self.pan.y)
    }

    /// Screen to graph.
    pub fn to_graph(self, p: Point) -> Point {
        Point::new(
            (p.x - self.pan.x) / self.zoom,
            (p.y - self.pan.y) / self.zoom,
        )
    }

    /// A rectangle from graph to screen.
    pub fn rect_to_screen(&self, r: Rect) -> Rect {
        Rect::from_points(
            self.to_screen(r.origin()),
            self.to_screen(Point::new(r.x1, r.y1)),
        )
    }

    /// The part of the graph a screen of `size` shows.
    pub fn visible(&self, size: Size) -> Rect {
        Rect::from_points(
            self.to_graph(Point::ORIGIN),
            self.to_graph(Point::new(size.width, size.height)),
        )
    }

    /// Zooms by `factor` (within the limits), keeping the graph point under `screen` where it is.
    pub fn zoom_at(&mut self, screen: Point, factor: f64) {
        let before = self.to_graph(screen);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan = Vec2::new(
            screen.x - before.x * self.zoom,
            screen.y - before.y * self.zoom,
        );
    }

    /// The viewport that shows `area` centered in a screen of `size`, with `margin` px around.
    /// Small graphs aren't enlarged past 100 %.
    pub fn fit(area: Rect, size: Size, margin: f64) -> Viewport {
        let w = (size.width - 2.0 * margin).max(1.0);
        let h = (size.height - 2.0 * margin).max(1.0);
        let zoom = (w / area.width().max(1.0))
            .min(h / area.height().max(1.0))
            .clamp(MIN_ZOOM, 1.0);
        let center = area.center();
        Viewport {
            zoom,
            pan: Vec2::new(
                size.width / 2.0 - center.x * zoom,
                size.height / 2.0 - center.y * zoom,
            ),
        }
    }
}

/// The distance between grid dots in graph units: doubled while the dots would be crowded.
pub fn grid_step(zoom: f64) -> f64 {
    let mut step = 24.0;
    while step * zoom < 14.0 {
        step *= 2.0;
    }
    step
}

/// Snaps `v` to a multiple of `step` (`step` of 0 doesn't snap).
pub fn snap(v: f64, step: f64) -> f64 {
    if step > 0.0 {
        (v / step).round() * step
    } else {
        v
    }
}

// --- MARK: Minimap

/// How the minimap maps the graph into its rectangle on screen.
#[derive(Clone, Copy, Debug)]
pub struct Minimap {
    /// The minimap's rectangle on screen.
    pub rect: Rect,
    scale: f64,
    offset: Vec2,
}

impl Minimap {
    /// Fits `world` into `rect`, centered.
    pub fn new(rect: Rect, world: Rect) -> Self {
        let inner = rect.inset(-6.0);
        let scale =
            (inner.width() / world.width().max(1.0)).min(inner.height() / world.height().max(1.0));
        let offset = Vec2::new(
            inner.center().x - world.center().x * scale,
            inner.center().y - world.center().y * scale,
        );
        Minimap {
            rect,
            scale,
            offset,
        }
    }

    /// Graph to minimap.
    pub fn to_mini(self, p: Point) -> Point {
        Point::new(
            p.x * self.scale + self.offset.x,
            p.y * self.scale + self.offset.y,
        )
    }

    /// Minimap to graph.
    pub fn to_world(self, p: Point) -> Point {
        Point::new(
            (p.x - self.offset.x) / self.scale,
            (p.y - self.offset.y) / self.scale,
        )
    }

    /// A graph rectangle on the minimap.
    pub fn rect_to_mini(&self, r: Rect) -> Rect {
        Rect::from_points(
            self.to_mini(r.origin()),
            self.to_mini(Point::new(r.x1, r.y1)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::ParamCurve;

    fn two() -> (GraphData, NodeId, NodeId) {
        let mut g = GraphData::new();
        let a = g.add(
            NodeSpec::new("A")
                .at(0.0, 0.0)
                .output(Port::typed("out", 1))
                .output(Port::typed("n", 2)),
        );
        let b = g.add(
            NodeSpec::new("B")
                .at(300.0, 0.0)
                .input(Port::typed("in", 1))
                .input(Port::typed("m", 2))
                .output("out"),
        );
        (g, a, b)
    }

    #[test]
    fn ports_sit_on_the_sides_of_their_rows() {
        let (g, a, b) = two();
        let na = g.node(a).unwrap();
        assert_eq!(
            na.port_pos(PortSide::Output, 0),
            Point::new(180.0, 32.0 + 6.0 + 12.0)
        );
        assert_eq!(na.port_pos(PortSide::Output, 1).y, 32.0 + 6.0 + 36.0);
        assert_eq!(g.node(b).unwrap().port_pos(PortSide::Input, 0).x, 300.0);
        assert_eq!(na.h(), 32.0 + 6.0 + 48.0 + 8.0);
    }

    #[test]
    fn connecting_checks_sides_types_and_nodes() {
        let (mut g, a, b) = two();
        let edge = g
            .connect(PortRef::output(a, 0), PortRef::input(b, 0))
            .unwrap();
        assert_eq!(edge.from, PortRef::output(a, 0));
        // Either order works.
        assert_eq!(
            g.can_connect(PortRef::input(b, 1), PortRef::output(a, 1))
                .map(|e| e.to),
            Ok(PortRef::input(b, 1))
        );
        assert_eq!(
            g.can_connect(PortRef::output(a, 0), PortRef::input(b, 1)),
            Err(ConnectError::TypeMismatch)
        );
        assert_eq!(
            g.can_connect(PortRef::output(a, 0), PortRef::output(b, 0)),
            Err(ConnectError::SameSide)
        );
        assert_eq!(
            g.can_connect(PortRef::output(a, 0), PortRef::input(b, 0)),
            Err(ConnectError::Duplicate)
        );
        assert_eq!(
            g.can_connect(PortRef::output(a, 0), PortRef::input(a, 0)),
            Err(ConnectError::MissingPort)
        );
    }

    #[test]
    fn an_input_takes_one_connection() {
        let mut g = GraphData::new();
        let a = g.add(NodeSpec::new("A").output("x"));
        let b = g.add(NodeSpec::new("B").output("x"));
        let c = g.add(NodeSpec::new("C").input("x"));
        g.connect(PortRef::output(a, 0), PortRef::input(c, 0))
            .unwrap();
        g.connect(PortRef::output(b, 0), PortRef::input(c, 0))
            .unwrap();
        assert_eq!(g.connections().len(), 1);
        assert_eq!(g.connections()[0].from.node, b);
        // An output feeds any number of inputs.
        let d = g.add(NodeSpec::new("D").input("x"));
        g.connect(PortRef::output(b, 0), PortRef::input(d, 0))
            .unwrap();
        assert_eq!(g.connections().len(), 2);
    }

    #[test]
    fn loops_are_refused_unless_allowed() {
        let mut g = GraphData::new();
        let a = g.add(NodeSpec::new("A").input("i").output("o"));
        let b = g.add(NodeSpec::new("B").input("i").output("o"));
        g.connect(PortRef::output(a, 0), PortRef::input(b, 0))
            .unwrap();
        assert_eq!(
            g.can_connect(PortRef::output(b, 0), PortRef::input(a, 0)),
            Err(ConnectError::Cycle)
        );
        g.allow_cycles = true;
        assert!(
            g.connect(PortRef::output(b, 0), PortRef::input(a, 0))
                .is_ok()
        );
    }

    #[test]
    fn removing_a_node_removes_its_connections() {
        let (mut g, a, b) = two();
        g.connect(PortRef::output(a, 0), PortRef::input(b, 0))
            .unwrap();
        assert!(g.remove(a));
        assert!(g.connections().is_empty());
        assert!(!g.remove(a));
        assert_eq!(g.nodes().len(), 1);
    }

    #[test]
    fn hit_tests_find_ports_nodes_and_edges() {
        let (mut g, a, b) = two();
        let edge = g
            .connect(PortRef::output(a, 0), PortRef::input(b, 0))
            .unwrap();
        // Right on the output dot, and a few units off it.
        assert_eq!(
            g.port_at(Point::new(180.0, 50.0), 0.0),
            Some(PortRef::output(a, 0))
        );
        assert_eq!(
            g.port_at(Point::new(185.0, 52.0), 0.0),
            Some(PortRef::output(a, 0))
        );
        assert_eq!(g.port_at(Point::new(90.0, 50.0), 4.0), None);
        assert_eq!(g.node_at(Point::new(90.0, 10.0)), Some(a));
        assert_eq!(g.node_at(Point::new(500.0, 500.0)), None);
        // The curve passes through its end points, and its middle is half way.
        let mid = g.curve_of(&edge).unwrap().eval(0.5);
        assert_eq!(g.connection_at(mid, 4.0), Some(edge));
        assert_eq!(g.connection_at(Point::new(mid.x, mid.y + 60.0), 4.0), None);
    }

    #[test]
    fn nodes_on_top_win_hit_tests() {
        let mut g = GraphData::new();
        let a = g.add(NodeSpec::new("A").at(0.0, 0.0));
        let b = g.add(NodeSpec::new("B").at(10.0, 10.0));
        assert_eq!(g.node_at(Point::new(20.0, 20.0)), Some(b));
        g.raise(a);
        assert_eq!(g.node_at(Point::new(20.0, 20.0)), Some(a));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut v = Viewport::default();
        let at = Point::new(200.0, 100.0);
        let g = v.to_graph(at);
        v.zoom_at(at, 1.5);
        assert!((v.zoom - 1.5).abs() < 1e-9);
        let after = v.to_graph(at);
        assert!((after.x - g.x).abs() < 1e-9 && (after.y - g.y).abs() < 1e-9);
        v.zoom_at(at, 1e6);
        assert_eq!(v.zoom, MAX_ZOOM);
        v.zoom_at(at, 1e-9);
        assert_eq!(v.zoom, MIN_ZOOM);
    }

    #[test]
    fn fit_centers_the_area_and_does_not_enlarge_small_graphs() {
        let size = Size::new(800.0, 600.0);
        let small = Viewport::fit(Rect::new(0.0, 0.0, 100.0, 50.0), size, 40.0);
        assert_eq!(small.zoom, 1.0);
        let c = small.to_screen(Point::new(50.0, 25.0));
        assert!((c.x - 400.0).abs() < 1e-9 && (c.y - 300.0).abs() < 1e-9);
        let wide = Viewport::fit(Rect::new(0.0, 0.0, 3000.0, 100.0), size, 40.0);
        assert!((wide.zoom - 720.0 / 3000.0).abs() < 1e-9);
    }

    #[test]
    fn the_grid_thins_out_when_zoomed_away() {
        assert_eq!(grid_step(1.0), 24.0);
        assert_eq!(grid_step(0.5), 48.0);
        assert!(grid_step(0.15) * 0.15 >= 14.0);
    }

    #[test]
    fn snapping_rounds_to_the_grid() {
        assert_eq!(snap(13.0, 8.0), 16.0);
        assert_eq!(snap(11.0, 8.0), 8.0);
        assert_eq!(snap(13.3, 0.0), 13.3);
    }

    #[test]
    fn arrange_puts_consumers_right_of_their_sources() {
        let mut g = GraphData::new();
        let c = g.add(NodeSpec::new("C").input("i"));
        let b = g.add(NodeSpec::new("B").input("i").output("o"));
        let a = g.add(NodeSpec::new("A").output("o"));
        g.connect(PortRef::output(a, 0), PortRef::input(b, 0))
            .unwrap();
        g.connect(PortRef::output(b, 0), PortRef::input(c, 0))
            .unwrap();
        g.arrange();
        let x = |id| g.node(id).unwrap().pos.x;
        assert!(x(a) < x(b) && x(b) < x(c));
    }

    #[test]
    fn a_tree_arranges_without_overlaps_and_centers_parents() {
        for direction in [ArrangeDirection::LeftToRight, ArrangeDirection::TopToBottom] {
            let mut g = GraphData::new();
            // A root with 3 children, each with 0..3 children, mixed sizes.
            let root = g.add(NodeSpec::new("root").output("o"));
            let mut all = vec![root];
            let mut kids = Vec::new();
            for k in 0..3 {
                let mut spec = NodeSpec::new(format!("k{k}"))
                    .input("i")
                    .width(120.0 + 40.0 * k as f64);
                for p in 0..=k {
                    spec = spec.output(format!("o{p}"));
                }
                let id = g.add(spec);
                g.connect(PortRef::output(root, 0), PortRef::input(id, 0))
                    .unwrap();
                kids.push(id);
                all.push(id);
            }
            for (k, parent) in kids.iter().enumerate() {
                for c in 0..(3 - k) {
                    let id = g.add(NodeSpec::new(format!("c{k}{c}")).input("i"));
                    g.connect(PortRef::output(*parent, 0), PortRef::input(id, 0))
                        .unwrap();
                    all.push(id);
                }
            }
            g.arrange_with(Arrange::tree(direction));
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    let (ra, rb) = (g.node(*a).unwrap().rect(), g.node(*b).unwrap().rect());
                    assert!(
                        ra.intersect(rb).area() <= 0.0,
                        "{a:?} overlaps {b:?} ({direction:?})"
                    );
                }
            }
            // The root is centered over the middle of its children.
            let mid = |ids: &[NodeId]| {
                let first = g.node(ids[0]).unwrap().rect().center();
                let last = g.node(ids[ids.len() - 1]).unwrap().rect().center();
                first.midpoint(last)
            };
            let (r, k) = (g.node(root).unwrap().rect().center(), mid(&kids));
            match direction {
                ArrangeDirection::LeftToRight => assert!((r.y - k.y).abs() < 1e-6),
                ArrangeDirection::TopToBottom => assert!((r.x - k.x).abs() < 1e-6),
            }
            let level = |id: NodeId| match direction {
                ArrangeDirection::LeftToRight => g.node(id).unwrap().pos.x,
                ArrangeDirection::TopToBottom => g.node(id).unwrap().pos.y,
            };
            assert!(level(root) < level(kids[0]));
        }
    }

    #[test]
    fn arrange_survives_loops() {
        let mut g = GraphData::new();
        g.allow_cycles = true;
        let a = g.add(NodeSpec::new("A").input("i").output("o"));
        let b = g.add(NodeSpec::new("B").input("i").output("o"));
        g.connect(PortRef::output(a, 0), PortRef::input(b, 0))
            .unwrap();
        g.connect(PortRef::output(b, 0), PortRef::input(a, 0))
            .unwrap();
        g.arrange();
        assert_eq!(g.nodes().len(), 2);
    }

    #[test]
    fn duplicating_copies_the_connections_between_the_copies() {
        let (mut g, a, b) = two();
        g.connect(PortRef::output(a, 0), PortRef::input(b, 0))
            .unwrap();
        let copies = g.duplicate(&[a, b], Vec2::new(20.0, 20.0));
        assert_eq!(copies.len(), 2);
        assert_eq!(g.nodes().len(), 4);
        assert_eq!(g.connections().len(), 2);
        assert_eq!(g.node(copies[0]).unwrap().pos, Point::new(20.0, 20.0));
        // A copy of only one end gets no connection.
        let one = g.duplicate(&[a], Vec2::ZERO);
        assert_eq!(one.len(), 1);
        assert_eq!(g.connections().len(), 2);
    }

    #[test]
    fn the_minimap_maps_both_ways() {
        let m = Minimap::new(
            Rect::new(0.0, 0.0, 160.0, 100.0),
            Rect::new(-500.0, -200.0, 1500.0, 800.0),
        );
        let p = Point::new(123.0, 456.0);
        let back = m.to_world(m.to_mini(p));
        assert!((back.x - p.x).abs() < 1e-9 && (back.y - p.y).abs() < 1e-9);
        assert!(
            m.rect
                .inset(1.0)
                .contains(m.to_mini(Point::new(500.0, 300.0)))
        );
    }

    #[test]
    fn types_have_stable_colors() {
        assert_eq!(type_color(1), type_color(9));
        assert_ne!(type_color(1), type_color(2));
        let neutral = Color::from_rgb8(1, 2, 3);
        assert_eq!(Port::new("x").display_color(neutral), neutral);
        assert_eq!(Port::typed("x", 2).display_color(neutral), type_color(2));
    }
}
