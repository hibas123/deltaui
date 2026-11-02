//! The node editor from code: viewport control, replacing nodes, labels, fan-in, styles.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use next_core::masonry::kurbo::Point;
use next_core::prelude::*;
use next_core::testing::Harness;
use next_core::{
    BorderStyle, LINE_HEIGHT, NodeEditorView, NodeStyle, PortSide, ROW_HEIGHT, Selection,
};

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

struct Rig {
    h: Harness,
    graph: NodeGraph,
    clicks: Rc<RefCell<Vec<NodeId>>>,
    activations: Rc<RefCell<Vec<NodeId>>>,
}

type Built = (NodeGraph, NodeId, NodeId);

/// A at (40, 40), B at (400, 300); the view is at 100 % without pan, so graph coordinates are
/// window coordinates.
fn rig(build: impl Fn(NodeGraph) -> NodeEditorView + 'static) -> (Rig, NodeId, NodeId) {
    let clicks = Rc::new(RefCell::new(Vec::new()));
    let activations = Rc::new(RefCell::new(Vec::new()));
    let slot: Rc<Cell<Option<Built>>> = Rc::new(Cell::new(None));
    let s = slot.clone();
    let (c, a2) = (clicks.clone(), activations.clone());
    let h = Harness::with_size(800, 520, move || {
        let graph = NodeGraph::new();
        let a = graph.add_node(
            NodeSpec::new("A")
                .at(40.0, 40.0)
                .output(Port::typed("out", 1))
                .output(Port::typed("other", 1)),
        );
        let b = graph.add_node(
            NodeSpec::new("B")
                .at(400.0, 300.0)
                .input(Port::typed("in", 1).multi())
                .input(Port::typed("single", 1)),
        );
        s.set(Some((graph, a, b)));
        let (c, a2) = (c.clone(), a2.clone());
        build(graph)
            .on_click(move |id| c.borrow_mut().push(id))
            .on_activate(move |id| a2.borrow_mut().push(id))
    });
    let (graph, a, b) = slot.take().unwrap();
    (
        Rig {
            h,
            graph,
            clicks,
            activations,
        },
        a,
        b,
    )
}

fn plain(graph: NodeGraph) -> NodeEditorView {
    node_editor(graph).fit_initially(false).height(520.0)
}

/// Where the middle of node `id` is in the window, from the viewport the editor reports.
fn center_of(r: &Rig, id: NodeId) -> Point {
    let node = r.graph.node(id).unwrap();
    let vp = r.graph.viewport();
    let size = r.graph.node_size(id).unwrap();
    let mid = Point::new(
        node.pos.x + size.width / 2.0,
        node.pos.y + size.height / 2.0,
    );
    Point::new(mid.x * vp.zoom + vp.pan.x, mid.y * vp.zoom + vp.pan.y)
}

#[test]
fn the_viewport_is_readable_and_fit_shows_every_node() {
    let (mut r, a, b) = rig(plain);
    assert_eq!(r.graph.viewport().zoom, 1.0);
    r.graph.fit();
    r.h.pump();
    let vp = r.graph.viewport();
    for id in [a, b] {
        let rect = r.graph.node(id).unwrap().rect();
        let (x0, y0) = (rect.x0 * vp.zoom + vp.pan.x, rect.y0 * vp.zoom + vp.pan.y);
        let (x1, y1) = (rect.x1 * vp.zoom + vp.pan.x, rect.y1 * vp.zoom + vp.pan.y);
        assert!(
            x0 >= 0.0 && y0 >= 0.0 && x1 <= 800.0 && y1 <= 520.0,
            "{id:?} is off screen"
        );
    }
}

#[test]
fn center_on_puts_the_node_in_the_middle_and_keeps_the_zoom() {
    let (mut r, _, b) = rig(plain);
    r.graph.set_zoom(1.5);
    r.h.pump();
    assert!((r.graph.viewport().zoom - 1.5).abs() < 1e-9);
    r.graph.center_on(b);
    r.h.pump();
    assert!((r.graph.viewport().zoom - 1.5).abs() < 1e-9);
    let c = center_of(&r, b);
    assert!(
        (c.x - 400.0).abs() < 1.0 && (c.y - 260.0).abs() < 1.0,
        "{c:?}"
    );
    r.graph.zoom_by(2.0);
    r.h.pump();
    assert!(
        (r.graph.viewport().zoom - 2.5).abs() < 1e-9,
        "clamped to the maximum"
    );
}

#[test]
fn commands_given_before_the_first_layout_apply_after_it() {
    let slot: Rc<Cell<Option<NodeGraph>>> = Rc::new(Cell::new(None));
    let s = slot.clone();
    let mut h = Harness::with_size(800, 520, move || {
        let graph = NodeGraph::new();
        let a = graph.add_node(NodeSpec::new("A").at(2000.0, 2000.0));
        graph.center_on(a);
        s.set(Some(graph));
        node_editor(graph).fit_initially(false).height(520.0)
    });
    let graph = slot.take().unwrap();
    h.pump();
    let vp = graph.viewport();
    assert!(vp.pan.x < -1000.0, "the view moved to the node: {vp:?}");
}

#[test]
fn resizing_keeps_the_graph_point_in_the_middle() {
    let (mut r, a, _) = rig(plain);
    r.graph.center_on(a);
    r.h.pump();
    let before = center_of(&r, a);
    r.h.resize(500, 520);
    let after = center_of(&r, a);
    assert!((before.x - 400.0).abs() < 1.0, "{before:?}");
    assert!(
        (after.x - 250.0).abs() < 1.0,
        "was {before:?}, is {after:?}"
    );
}

#[test]
fn replacing_a_node_keeps_its_id_selection_and_fitting_connections() {
    let (r, a, b) = rig(plain);
    r.graph
        .connect(PortRef::output(a, 0), PortRef::input(b, 0))
        .unwrap();
    r.graph
        .connect(PortRef::output(a, 1), PortRef::input(b, 1))
        .unwrap();
    r.graph.set_selection(Selection::node(b));
    // B loses its second input and gets a new title.
    assert!(r.graph.update_node(b, |spec| {
        *spec = NodeSpec::new("B2")
            .at(400.0, 300.0)
            .input(Port::typed("in", 1).multi());
    }));
    let node = r.graph.node(b).unwrap();
    assert_eq!(node.title, "B2");
    assert_eq!(r.graph.selection(), Selection::node(b));
    assert_eq!(r.graph.connections().len(), 1);
    assert_eq!(r.graph.connections()[0].to, PortRef::input(b, 0));
    assert!(!r.graph.replace_node(NodeId(999), NodeSpec::new("x")));
}

#[test]
fn an_input_can_take_several_connections_when_it_is_multi() {
    let (r, a, b) = rig(plain);
    r.graph
        .connect(PortRef::output(a, 0), PortRef::input(b, 0))
        .unwrap();
    r.graph
        .connect(PortRef::output(a, 1), PortRef::input(b, 0))
        .unwrap();
    assert_eq!(r.graph.connections().len(), 2);
    // The plain input still replaces.
    r.graph
        .connect(PortRef::output(a, 0), PortRef::input(b, 1))
        .unwrap();
    r.graph
        .connect(PortRef::output(a, 1), PortRef::input(b, 1))
        .unwrap();
    assert_eq!(r.graph.connections().len(), 3);
}

#[test]
fn connections_carry_labels_that_follow_their_connection() {
    let (mut r, a, b) = rig(plain);
    let edge = r
        .graph
        .connect_labeled(PortRef::output(a, 0), PortRef::input(b, 0), "module@1.0")
        .unwrap();
    assert_eq!(
        r.graph.connection_label(&edge).as_deref(),
        Some("module@1.0")
    );
    r.h.pump();
    snapshot(&mut r.h, "node_editor_labels");
    r.graph.set_connection_label(&edge, Some("renamed".into()));
    assert_eq!(r.graph.connection_label(&edge).as_deref(), Some("renamed"));
    r.graph.remove_node(a);
    assert_eq!(r.graph.connection_label(&edge), None);
}

#[test]
fn styles_and_lines_make_nodes_taller_and_draw() {
    let (mut r, a, b) = rig(plain);
    let before = r.graph.node(a).unwrap().h();
    r.graph.update_node(a, |s| {
        *s = NodeSpec::new("Superseded")
            .at(40.0, 40.0)
            .line("Type: disk image")
            .line("#a1b2c3")
            .output(Port::typed("out", 1))
            .style(
                NodeStyle::new()
                    .border_style(BorderStyle::Dashed)
                    .dim(true)
                    .ring(Color::from_rgb8(0xe0, 0xa0, 0x30)),
            );
    });
    r.graph.update_node(b, |s| {
        *s = NodeSpec::new("B")
            .at(400.0, 300.0)
            .input(Port::typed("in", 1).multi())
            .style(
                NodeStyle::new()
                    .border_style(BorderStyle::Double)
                    .border_width(2.0)
                    .background(Color::from_rgb8(0x2a, 0x2a, 0x3a)),
            );
    });
    // Two lines of body text, one port row less.
    let after = r.graph.node(a).unwrap().h();
    assert!((after - (before + 2.0 * LINE_HEIGHT - ROW_HEIGHT)).abs() < 1e-9);
    r.h.pump();
    snapshot(&mut r.h, "node_editor_styles");
}

#[test]
fn node_size_reports_what_the_texts_need() {
    let (mut r, a, _) = rig(plain);
    r.graph.set_title(
        a,
        "A very long node title that will not fit in the default width",
    );
    r.h.pump();
    let size = r.graph.node_size(a).unwrap();
    assert!(size.width > 180.0, "{size:?}");
}

#[test]
fn clicks_are_reported_even_on_a_selected_node_and_double_clicks_activate() {
    let (mut r, a, _) = rig(plain);
    r.graph.set_selection(Selection::node(a));
    r.h.click_at((100.0, 60.0));
    r.h.click_at((100.0, 60.0));
    assert_eq!(*r.clicks.borrow(), vec![a, a]);
    r.h.double_click_at((100.0, 60.0));
    assert_eq!(r.activations.borrow().len(), 1);
}

#[test]
fn select_nodes_only_ignores_connections() {
    let (mut r, a, b) = rig(|g| plain(g).select_nodes_only());
    r.graph
        .connect(PortRef::output(a, 0), PortRef::input(b, 0))
        .unwrap();
    r.h.pump();
    // The curve passes between the nodes, around its middle.
    let pa = r.graph.node(a).unwrap().port_pos(PortSide::Output, 0);
    let pb = r.graph.node(b).unwrap().port_pos(PortSide::Input, 0);
    r.h.click_at(((pa.x + pb.x) / 2.0, (pa.y + pb.y) / 2.0));
    assert!(r.graph.selection().is_empty());
}

fn all_visible(r: &Rig) -> bool {
    let vp = r.graph.viewport();
    r.graph.nodes().iter().all(|n| {
        let rect = n.rect();
        rect.x0 * vp.zoom + vp.pan.x >= 0.0
            && rect.y0 * vp.zoom + vp.pan.y >= 0.0
            && rect.x1 * vp.zoom + vp.pan.x <= 800.0
            && rect.y1 * vp.zoom + vp.pan.y <= 520.0
    })
}

#[test]
fn auto_fit_follows_the_graph_until_the_user_moves_the_view() {
    let (mut r, _, _) = rig(|g| plain(g).auto_fit(true));
    r.h.pump();
    assert!(all_visible(&r));
    r.graph.add_node(NodeSpec::new("far").at(2500.0, 1800.0));
    r.h.pump();
    assert!(all_visible(&r), "new nodes are brought into view");
    // The user pans: the view stays where they put it.
    r.h.mouse_move((400.0, 200.0));
    r.h.scroll_wheel(30.0, 0.0);
    let moved = r.graph.viewport();
    r.graph
        .add_node(NodeSpec::new("farther").at(-300.0, -200.0));
    r.h.pump();
    assert_eq!(r.graph.viewport(), moved);
    // `fit()` hands the view back to the editor.
    r.graph.fit();
    r.h.pump();
    assert!(all_visible(&r));
    r.graph.add_node(NodeSpec::new("again").at(3000.0, 2000.0));
    r.h.pump();
    assert!(all_visible(&r));
}

#[test]
fn a_long_label_stays_in_the_gap_and_is_cut() {
    let (mut r, a, b) = rig(plain);
    r.graph
        .connect_labeled(
            PortRef::output(a, 0),
            PortRef::input(b, 0),
            "fgraph.module.partition-mbr@1.0.0 and then some more text",
        )
        .unwrap();
    r.h.pump();
    snapshot(&mut r.h, "node_editor_long_label");
}
