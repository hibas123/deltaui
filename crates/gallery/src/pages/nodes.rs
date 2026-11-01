//! The node editor: a small shader graph to pull around.

use super::*;
use deltaui::masonry::kurbo::Point;

/// The port types of the demo; each has its own color.
const FLOAT: u32 = 1;
const COLOR: u32 = 2;
const VECTOR: u32 = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Number,
    Texture,
    Noise,
    Mix,
    Normal,
    Output,
}

const KINDS: [(Kind, &str); 6] = [
    (Kind::Number, "Number"),
    (Kind::Texture, "Texture"),
    (Kind::Noise, "Noise"),
    (Kind::Mix, "Mix"),
    (Kind::Normal, "Normal map"),
    (Kind::Output, "Output"),
];

fn spec(kind: Kind, at: Point) -> NodeSpec {
    let node = |title: &str, group: &str| NodeSpec::new(title).subtitle(group).at(at.x, at.y);
    match kind {
        Kind::Number => node("Number", "Input").output(Port::typed("Value", FLOAT)),
        Kind::Texture => node("Image texture", "Input")
            .output(Port::typed("Color", COLOR))
            .output(Port::typed("Alpha", FLOAT)),
        Kind::Noise => node("Noise", "Texture")
            .input(Port::typed("Scale", FLOAT))
            .output(Port::typed("Value", FLOAT))
            .output(Port::typed("Color", COLOR)),
        Kind::Mix => node("Mix", "Color")
            .input(Port::typed("A", COLOR))
            .input(Port::typed("B", COLOR))
            .input(Port::typed("Factor", FLOAT))
            .output(Port::typed("Result", COLOR)),
        Kind::Normal => node("Normal map", "Vector")
            .color(hex(0x4fb38a))
            .input(Port::typed("Strength", FLOAT))
            .input(Port::typed("Color", COLOR))
            .output(Port::typed("Normal", VECTOR)),
        Kind::Output => node("Material output", "Output")
            .color(hex(0xe05d6f))
            .input(Port::typed("Surface", COLOR))
            .input(Port::typed("Alpha", FLOAT))
            .input(Port::typed("Normal", VECTOR)),
    }
}

/// The graph the page starts with.
fn demo_graph() -> NodeGraph {
    let graph = NodeGraph::new();
    let scale = graph.add_node(spec(Kind::Number, Point::new(0.0, 40.0)));
    let noise = graph.add_node(spec(Kind::Noise, Point::new(250.0, 20.0)));
    let texture = graph.add_node(spec(Kind::Texture, Point::new(250.0, 230.0)));
    let mix = graph.add_node(spec(Kind::Mix, Point::new(520.0, 90.0)));
    let normal = graph.add_node(spec(Kind::Normal, Point::new(520.0, 330.0)));
    let out = graph.add_node(spec(Kind::Output, Point::new(800.0, 170.0)));
    let links = [
        (PortRef::output(scale, 0), PortRef::input(noise, 0)),
        (PortRef::output(noise, 1), PortRef::input(mix, 0)),
        (PortRef::output(texture, 0), PortRef::input(mix, 1)),
        (PortRef::output(noise, 0), PortRef::input(mix, 2)),
        (PortRef::output(texture, 1), PortRef::input(normal, 0)),
        (PortRef::output(texture, 0), PortRef::input(normal, 1)),
        (PortRef::output(mix, 0), PortRef::input(out, 0)),
        (PortRef::output(texture, 1), PortRef::input(out, 1)),
        (PortRef::output(normal, 0), PortRef::input(out, 2)),
    ];
    for (from, to) in links {
        graph.connect(from, to).unwrap();
    }
    graph.clear_history();
    graph
}

pub fn nodes() -> impl View {
    let graph = demo_graph();
    // Where the last right click (or long press) happened: new nodes go there.
    let place = signal(Point::new(40.0, 40.0));
    let status = signal(String::from(
        "Drag from a port to connect; right click to add a node.",
    ));

    let add = move |kind: Kind| {
        let at = place.get_untracked();
        graph.checkpoint();
        let id = graph.add_node(spec(kind, at));
        graph.set_selection(deltaui::Selection::node(id));
    };
    let add_menu = move || {
        KINDS.iter().fold(menu(), |m, (kind, name)| {
            let kind = *kind;
            m.item(*name, move || add(kind))
        })
    };

    let editor = node_editor(graph)
        .height(if compact() { 420.0 } else { 560.0 })
        .snap(8.0)
        .placeholder("Right click to add a node")
        .description("Shader graph")
        .on_context(move |e| place.set(e.position))
        .on_connection_dropped(move |drop| {
            // Pulling a connection into the void: the node you add lands where it was let go.
            place.set(drop.position);
            status
                .set("Dropped a connection on the canvas: right click to add a node there.".into());
        })
        .on_connect(move |c| {
            status.set(format!(
                "Connected node {} to node {}",
                c.from.node.0, c.to.node.0
            ));
        })
        .on_activate(move |id| {
            let title = graph.node(id).map(|n| n.title).unwrap_or_default();
            status.set(format!("Opened “{title}”"));
        })
        .context_menu(move || {
            menu()
                .submenu("Add node", add_menu)
                .separator()
                .item(menu_item("Select all"), move || graph.select_all())
                .item(menu_item("Duplicate"), move || {
                    graph.checkpoint();
                    graph.duplicate_selection();
                })
                .item(menu_item("Delete"), move || {
                    graph.checkpoint();
                    graph.delete_selection();
                })
                .separator()
                .item(menu_item("Arrange"), move || {
                    graph.checkpoint();
                    graph.arrange();
                })
        });

    let toolbar = wrap((
        menu_button("Add node", add_menu),
        button("Arrange").on_click(move || {
            graph.checkpoint();
            graph.arrange();
        }),
        button("Undo")
            .on_click(move || graph.undo())
            .disabled(move || !graph.can_undo()),
        button("Redo")
            .on_click(move || graph.redo())
            .disabled(move || !graph.can_redo()),
        button("Delete")
            .on_click(move || {
                graph.checkpoint();
                graph.delete_selection();
            })
            .disabled(move || graph.selection().is_empty()),
    ))
    .gap(8.0);

    let summary = text(move || {
        let sel = graph.selection();
        format!(
            "{} nodes · {} connections · {} selected",
            graph.node_count(),
            graph.connections().len(),
            sel.nodes.len() + sel.connections.len()
        )
    })
    .font_small()
    .style(|s| s.color(theme().text_muted));

    let content = column((
        toolbar,
        editor,
        summary,
        text(move || status.get())
            .font_small()
            .wrap()
            .style(|s| s.color(theme().text_muted)),
        text(
            "Wheel or pinch zooms, a drag on the canvas selects, Space or the middle button pans. \
             Delete, Ctrl+Z, Ctrl+D, Ctrl+A and the arrow keys work on the selection; F frames it.",
        )
        .font_small()
        .wrap()
        .style(|s| s.color(theme().text_muted)),
    ))
    .style(|s| s.gap(10.0).fill_width());
    page(
        "Node editor",
        "A canvas of nodes with typed ports: connect, move, select, zoom, undo. Ports only connect when their colors match.",
        content,
    )
}
