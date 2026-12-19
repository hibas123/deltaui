//! The node editor: dragging, connecting, selecting, deleting, undo and the keyboard.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui::kurbo::Point;
use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::ui_events::keyboard::Modifiers;
use deltaui::ui_events::keyboard::NamedKey;

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

type Built = (NodeGraph, NodeId, NodeId, NodeId);

struct Scene {
    h: Harness,
    graph: NodeGraph,
    a: NodeId,
    b: NodeId,
    c: NodeId,
    drops: Rc<RefCell<Vec<ConnectionDrop>>>,
    contexts: Rc<RefCell<Vec<ContextEvent>>>,
}

/// Three nodes at known places with the view at 100 % and no pan, so graph coordinates are
/// window coordinates:
///   A "Number" at (40, 40): output "value" (type 1) at (220, 90).
///   B "Add" at (360, 60): inputs "A" (type 1) at (360, 110), "B" (type 1) at (360, 134);
///     output "sum" (type 1) at (540, 110).
///   C "Preview" at (360, 260): input "text" (type 2) at (360, 310).
fn scene(read_only: bool) -> Scene {
    let drops = Rc::new(RefCell::new(Vec::new()));
    let contexts = Rc::new(RefCell::new(Vec::new()));
    let slot: Rc<Cell<Option<Built>>> = Rc::new(Cell::new(None));
    let (d, c, s) = (drops.clone(), contexts.clone(), slot.clone());
    let h = Harness::with_size(800, 520, move || {
        let graph = NodeGraph::new();
        let a = graph.add_node(
            NodeSpec::new("Number")
                .subtitle("Input")
                .at(40.0, 40.0)
                .output(Port::typed("value", 1)),
        );
        let b = graph.add_node(
            NodeSpec::new("Add")
                .at(360.0, 60.0)
                .input(Port::typed("A", 1))
                .input(Port::typed("B", 1))
                .output(Port::typed("sum", 1)),
        );
        let c2 = graph.add_node(
            NodeSpec::new("Preview")
                .at(360.0, 260.0)
                .input(Port::typed("text", 2)),
        );
        s.set(Some((graph, a, b, c2)));
        let mut editor = node_editor(graph)
            .fit_initially(false)
            .height(520.0)
            .on_connection_dropped(move |e| d.borrow_mut().push(e))
            .on_context(move |e| c.borrow_mut().push(e));
        if read_only {
            editor = editor.read_only();
        }
        editor
    });
    let (graph, a, b, c) = slot.take().unwrap();
    Scene {
        h,
        graph,
        a,
        b,
        c,
        drops,
        contexts,
    }
}

fn pos(s: &Scene, id: NodeId) -> Point {
    s.graph.node(id).unwrap().pos
}

fn click(h: &mut Harness, at: (f64, f64)) {
    h.mouse_move(at);
    h.mouse_down();
    h.mouse_up();
    h.pump();
}

#[test]
fn it_draws_nodes_ports_and_connections() {
    let mut s = scene(false);
    s.h.pump();
    s.graph
        .connect(PortRef::output(s.a, 0), PortRef::input(s.b, 0))
        .unwrap();
    s.h.pump();
    snapshot(&mut s.h, "node_editor_basic");
}

#[test]
fn partially_visible_nodes_cannot_paint_outside_the_editor() {
    let graph = NodeGraph::new();
    let mut h = Harness::with_size(384, 264, move || {
        container(node_editor(graph).fit_initially(false).height(200.0))
            .style(|s| s.padding(32.0).background(Color::WHITE))
    });
    h.pump_settled();
    let before = h.render();

    // Both nodes intersect the viewport, so neither can be culled.
    for (x, y) in [(-90.0, -20.0), (230.0, 180.0)] {
        graph.add_node(NodeSpec::new("Overflow").at(x, y));
    }
    h.pump_settled();
    let after = h.render();
    assert_ne!(before.get_pixel(60, 40), after.get_pixel(60, 40));
    assert_ne!(before.get_pixel(300, 220), after.get_pixel(300, 220));
    for (x, y, pixel) in after.enumerate_pixels() {
        if !(32..352).contains(&x) || !(32..232).contains(&y) {
            assert_eq!(pixel, before.get_pixel(x, y), "overflow at ({x}, {y})");
        }
    }
}

#[test]
fn dragging_a_node_moves_it_and_selects_it() {
    let mut s = scene(false);
    s.h.pump();
    s.h.drag((100.0, 50.0), (160.0, 90.0), 6);
    s.h.pump();
    assert_eq!(pos(&s, s.a), Point::new(100.0, 80.0));
    assert_eq!(s.graph.selection().nodes, vec![s.a]);
    // One undo step puts it back.
    assert!(s.graph.can_undo());
    s.graph.undo();
    s.h.pump();
    assert_eq!(pos(&s, s.a), Point::new(40.0, 40.0));
}

#[test]
fn a_read_only_editor_selects_but_does_not_move() {
    let mut s = scene(true);
    s.h.pump();
    s.h.drag((100.0, 50.0), (160.0, 90.0), 6);
    s.h.pump();
    assert_eq!(pos(&s, s.a), Point::new(40.0, 40.0));
    assert_eq!(s.graph.selection().nodes, vec![s.a]);
}

#[test]
fn dragging_from_an_output_to_an_input_connects() {
    let mut s = scene(false);
    s.h.pump();
    s.h.drag((220.0, 90.0), (360.0, 134.0), 8);
    s.h.pump();
    let found = s.graph.connections();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].from, PortRef::output(s.a, 0));
    assert_eq!(found[0].to, PortRef::input(s.b, 1));
    snapshot(&mut s.h, "node_editor_connected");
}

#[test]
fn ports_of_different_types_do_not_connect() {
    let mut s = scene(false);
    s.h.pump();
    s.h.drag((220.0, 90.0), (360.0, 310.0), 8);
    s.h.pump();
    assert!(s.graph.connections().is_empty());
    // The drag ended on a port that refuses it, not on empty canvas: it still counts as a drop
    // where it was let go.
    assert_eq!(s.drops.borrow().len(), 1);
}

#[test]
fn letting_go_on_empty_canvas_reports_the_drop() {
    let mut s = scene(false);
    s.h.pump();
    s.h.drag((220.0, 90.0), (300.0, 400.0), 8);
    s.h.pump();
    let drops = s.drops.borrow();
    assert_eq!(drops.len(), 1);
    assert_eq!(drops[0].from, PortRef::output(s.a, 0));
    assert!((drops[0].position.x - 300.0).abs() < 1.0 && (drops[0].position.y - 400.0).abs() < 1.0);
}

#[test]
fn pulling_a_connected_input_moves_the_connection() {
    let mut s = scene(false);
    s.graph
        .connect(PortRef::output(s.a, 0), PortRef::input(s.b, 0))
        .unwrap();
    s.h.pump();
    // Pick the connection up at B's first input and drop it on the second.
    s.h.drag((360.0, 110.0), (360.0, 134.0), 6);
    s.h.pump();
    let found = s.graph.connections();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].to, PortRef::input(s.b, 1));
}

#[test]
fn dropping_a_picked_up_connection_on_empty_canvas_removes_it() {
    let mut s = scene(false);
    s.graph
        .connect(PortRef::output(s.a, 0), PortRef::input(s.b, 0))
        .unwrap();
    s.h.pump();
    s.h.drag((360.0, 110.0), (250.0, 450.0), 8);
    s.h.pump();
    assert!(s.graph.connections().is_empty());
    assert_eq!(s.drops.borrow().len(), 1);
    s.graph.undo();
    assert_eq!(s.graph.connections().len(), 1);
}

#[test]
fn dragging_a_box_selects_the_nodes_it_touches() {
    let mut s = scene(false);
    s.h.pump();
    s.h.drag((20.0, 20.0), (400.0, 150.0), 8);
    s.h.pump();
    let selected = s.graph.selection().nodes;
    assert!(selected.contains(&s.a) && selected.contains(&s.b) && !selected.contains(&s.c));
    snapshot(&mut s.h, "node_editor_selection");
    // A click on the canvas clears it.
    click(&mut s.h, (700.0, 200.0));
    assert!(s.graph.selection().is_empty());
}

#[test]
fn delete_removes_the_selection_with_its_connections_and_undo_brings_it_back() {
    let mut s = scene(false);
    s.graph
        .connect(PortRef::output(s.a, 0), PortRef::input(s.b, 0))
        .unwrap();
    s.h.pump();
    click(&mut s.h, (100.0, 50.0));
    s.h.press_key(NamedKey::Delete);
    assert_eq!(s.graph.node_count(), 2);
    assert!(s.graph.connections().is_empty());
    s.h.press_char("z", Modifiers::CONTROL);
    assert_eq!(s.graph.node_count(), 3);
    assert_eq!(s.graph.connections().len(), 1);
    s.h.press_char("z", Modifiers::CONTROL | Modifiers::SHIFT);
    assert_eq!(s.graph.node_count(), 2);
}

#[test]
fn clicking_a_connection_selects_it_and_delete_removes_it() {
    let mut s = scene(false);
    s.graph
        .connect(PortRef::output(s.a, 0), PortRef::input(s.b, 0))
        .unwrap();
    s.h.pump();
    // Half way along the curve (it runs from (220, 90) to (360, 110)).
    let edge = s.graph.connections()[0];
    let mid = s.graph.with(|g| g.curve_of(&edge).unwrap());
    let p = deltaui::kurbo::ParamCurve::eval(&mid, 0.5);
    click(&mut s.h, (p.x, p.y));
    assert_eq!(s.graph.selection().connections, vec![edge]);
    snapshot(&mut s.h, "node_editor_connection_selected");
    s.h.press_key(NamedKey::Delete);
    assert!(s.graph.connections().is_empty());
    assert_eq!(s.graph.node_count(), 3);
}

#[test]
fn the_keyboard_moves_selects_and_duplicates() {
    let mut s = scene(false);
    s.h.pump();
    click(&mut s.h, (100.0, 50.0));
    s.h.press_key(NamedKey::ArrowRight);
    s.h.press_key_with(NamedKey::ArrowDown, Modifiers::SHIFT);
    assert_eq!(pos(&s, s.a), Point::new(50.0, 90.0));
    s.h.press_char("a", Modifiers::CONTROL);
    assert_eq!(s.graph.selection().nodes.len(), 3);
    s.h.press_char("d", Modifiers::CONTROL);
    assert_eq!(s.graph.node_count(), 6);
    assert_eq!(s.graph.selection().nodes.len(), 3);
    s.h.press_key(NamedKey::Escape);
    assert!(s.graph.selection().is_empty());
}

#[test]
fn a_right_click_asks_for_a_menu_on_what_it_hits() {
    let mut s = scene(false);
    s.h.pump();
    s.h.mouse_move((500.0, 450.0));
    s.h.right_click_at((500.0, 450.0));
    s.h.right_click_at((100.0, 50.0));
    let events = s.contexts.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].target, ContextTarget::Canvas);
    assert!((events[0].position.x - 500.0).abs() < 1.0);
    assert_eq!(events[1].target, ContextTarget::Node(s.a));
}

#[test]
fn ctrl_scroll_zooms_and_plain_scroll_pans() {
    let mut s = scene(false);
    s.h.pump();
    // Zoom out around the top left corner: A shrinks towards it and leaves (100, 50).
    s.h.mouse_move((0.0, 0.0));
    s.h.scroll_wheel_with(0.0, -600.0, Modifiers::CONTROL);
    s.h.pump();
    s.h.drag((100.0, 50.0), (160.0, 90.0), 6);
    s.h.pump();
    assert_eq!(
        pos(&s, s.a),
        Point::new(40.0, 40.0),
        "the drag missed the node"
    );
    snapshot(&mut s.h, "node_editor_zoomed_out");

    // A touchpad's two-finger scroll moves the view: A, 200 px lower than before, is hit
    // 200 px lower.
    let mut s = scene(false);
    s.h.pump();
    s.h.mouse_move((600.0, 300.0));
    s.h.scroll_wheel(0.0, 200.0);
    s.h.pump();
    s.h.drag((100.0, 50.0), (160.0, 90.0), 6);
    s.h.pump();
    assert_eq!(
        pos(&s, s.a),
        Point::new(40.0, 40.0),
        "the node was not there any more"
    );
    s.h.drag((100.0, 250.0), (160.0, 290.0), 6);
    s.h.pump();
    assert_eq!(pos(&s, s.a), Point::new(100.0, 80.0));
}

#[test]
fn an_empty_editor_shows_its_placeholder() {
    let mut h = Harness::with_size(480, 300, || {
        node_editor(NodeGraph::new())
            .placeholder("Right click to add a node")
            .height(300.0)
    });
    h.pump();
    snapshot(&mut h, "node_editor_empty");
}

#[test]
fn it_follows_the_cybercore_shape() {
    set_theme(Theme::cybercore());
    let mut s = scene(false);
    s.h.pump();
    s.graph
        .connect(PortRef::output(s.a, 0), PortRef::input(s.b, 0))
        .unwrap();
    click(&mut s.h, (100.0, 50.0));
    snapshot(&mut s.h, "node_editor_cybercore");
    set_theme(Theme::dark());
}
