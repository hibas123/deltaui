//! Screen reader support: the node tree as an AccessKit tree, and the actions a screen reader
//! sends back. The hosts (winit's adapter on the desktop and Android, an ARIA mirror on the
//! web) call [`tree_update`] when a screen reader is active and [`do_action`] for its requests.

use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as AkId, Rect as AkRect, Role, Toggled,
    Tree as AkTree, TreeId, TreeUpdate,
};
use taffy::NodeId;

use crate::tree::*;

/// The id of the window's own node (the root of the AccessKit tree).
const WINDOW: AkId = AkId(u64::MAX);

fn ak_id(id: NodeId) -> AkId {
    AkId(u64::from(id))
}

fn node_of(id: AkId) -> Option<NodeId> {
    (id != WINDOW).then(|| NodeId::from(id.0))
}

/// Roles whose name is the text inside them.
fn named_from_content(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::Link
            | Role::Tab
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::CheckBox
            | Role::RadioButton
            | Role::Switch
            | Role::ListBoxOption
            | Role::TreeItem
            | Role::Heading
            | Role::Cell
            | Role::ColumnHeader
            | Role::RowHeader
    )
}

fn texts_below(t: &Tree, id: NodeId, out: &mut Vec<String>) {
    let n = t.node(id);
    if !n.shown {
        return;
    }
    if t.is_text(id) {
        let s = t.text_of(id);
        if !s.is_empty() {
            out.push(s);
        }
        return;
    }
    for c in &n.children {
        texts_below(t, *c, out);
    }
}

fn build(
    t: &Tree,
    id: NodeId,
    scale: f64,
    out: &mut Vec<(AkId, Node)>,
    parent_named: bool,
) -> Option<AkId> {
    let n = t.node(id);
    if !n.shown {
        return None;
    }
    let is_text = t.is_text(id);
    // Text inside a node that takes its name from it is not repeated.
    if is_text && parent_named {
        return None;
    }
    // Decoration: an icon without a name, an empty text.
    if (n.role == Some(Role::Image) && n.label.is_none() && n.labelled_by.is_none())
        || (is_text && t.text_of(id).is_empty())
    {
        return None;
    }
    let role = n.role.unwrap_or(if is_text {
        Role::Label
    } else {
        Role::GenericContainer
    });
    let mut node = Node::new(role);
    let r = t.rect_of(id);
    node.set_bounds(AkRect::new(
        r.x0 * scale,
        r.y0 * scale,
        r.x1 * scale,
        r.y1 * scale,
    ));
    if is_text {
        node.set_value(t.text_of(id));
    }
    let named = n.role.is_some_and(named_from_content);
    let name = match (&n.label, named) {
        (Some(l), _) => Some(l.to_string()),
        (None, _) if n.labelled_by.is_some_and(|l| t.exists(l)) => {
            let mut parts = Vec::new();
            texts_below(t, n.labelled_by.unwrap(), &mut parts);
            (!parts.is_empty()).then(|| parts.join(" "))
        }
        (None, true) => {
            let mut parts = Vec::new();
            texts_below(t, id, &mut parts);
            (!parts.is_empty()).then(|| parts.join(" "))
        }
        _ => None,
    };
    if !is_text && let Some(name) = name {
        node.set_label(name);
    }
    if let Some(v) = t.value_of(id) {
        node.set_value(v);
    }
    if t.is_disabled(id) {
        node.set_disabled();
    }
    let a = &n.a11y;
    if let Some(c) = a.checked {
        node.set_toggled(if c { Toggled::True } else { Toggled::False });
    }
    if let Some(s) = a.selected {
        node.set_selected(s);
    }
    if let Some(e) = a.expanded {
        node.set_expanded(e);
    }
    if let Some(l) = a.level {
        node.set_level(l);
    }
    if a.has_popup {
        node.set_has_popup(accesskit::HasPopup::Menu);
    }
    if let Some(d) = &a.description {
        node.set_description(d.clone());
    }
    if n.h().click.is_some() {
        node.add_action(Action::Click);
    }
    if n.focusable {
        node.add_action(Action::Focus);
    }
    if t.is_scroll_area(id) {
        node.add_action(Action::ScrollDown);
        node.add_action(Action::ScrollUp);
    }
    if n.h().text.is_some() {
        node.add_action(Action::SetValue);
    }
    let mut children = Vec::new();
    for c in &n.children {
        if let Some(k) = build(t, *c, scale, out, parent_named || named) {
            children.push(k);
        }
    }
    node.set_children(children);
    let ak = ak_id(id);
    out.push((ak, node));
    Some(ak)
}

/// The whole accessibility tree of a window (the layers above the app are children of the
/// window next to its root).
pub(crate) fn tree_update(t: &Tree, win: WinId, title: &str) -> TreeUpdate {
    let w = t.win(win);
    let scale = w.scale;
    let mut nodes = Vec::new();
    let mut top = Vec::new();
    for root in std::iter::once(w.root).chain(w.layers.iter().map(|l| l.root)) {
        if let Some(k) = build(t, root, scale, &mut nodes, false) {
            top.push(k);
        }
    }
    let mut window = Node::new(Role::Window);
    if !title.is_empty() {
        window.set_label(title.to_string());
    }
    window.set_children(top);
    window.set_bounds(AkRect::new(
        0.0,
        0.0,
        f64::from(w.size.0) * scale,
        f64::from(w.size.1) * scale,
    ));
    nodes.push((WINDOW, window));
    // The focus is a node that is part of the tree (a hidden one falls back to the window).
    let focus = w
        .focused
        .map(ak_id)
        .filter(|f| nodes.iter().any(|(id, _)| id == f))
        .unwrap_or(WINDOW);
    TreeUpdate {
        nodes,
        tree: Some(AkTree::new(WINDOW)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

/// Carries out what a screen reader asked for.
pub(crate) fn do_action(win: WinId, req: &ActionRequest) {
    let Some(id) = node_of(req.target_node) else {
        return;
    };
    if !with_tree(|t| t.window_alive(win) && t.exists(id)) {
        return;
    }
    match req.action {
        Action::Click => {
            let h = with_tree(|t| t.node(id).h().click.clone());
            if let Some(h) = h {
                h();
            }
        }
        Action::Focus => {
            crate::input::focus(id);
        }
        Action::ScrollIntoView => with_tree(|t| t.reveal(id)),
        Action::ScrollDown | Action::ScrollUp => {
            let dy = if req.action == Action::ScrollDown {
                200.0
            } else {
                -200.0
            };
            with_tree(|t| {
                let (x, y) = t.node(id).scroll;
                t.scroll_to(id, x, y + dy);
            });
        }
        Action::SetValue => {
            if let Some(ActionData::Value(v)) = &req.data {
                crate::input::focus(id);
                // A value replaces the text; other nodes that take text get it inserted.
                if !crate::input::replace_text(id, v) {
                    crate::input::commit_text(win, v);
                }
            }
        }
        _ => {}
    }
    with_tree(|t| t.mark_window_dirty(win));
}
