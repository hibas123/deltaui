//! Screen reader support: the node tree as an AccessKit tree, and the actions a screen reader
//! sends back. The hosts (winit's adapter on the desktop and Android, an ARIA mirror on the
//! web) call [`tree_update`] when a screen reader is active and [`do_action`] for its requests.

use std::cell::RefCell;
use std::collections::HashMap;

use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as AkId, Rect as AkRect, Role, Toggled, TreeId,
    TreeInfo as AkTree, TreeUpdate,
};
use kurbo::Vec2;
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

/// Where a node's parent puts it: its origin in the window (scroll offsets applied) and, for
/// rounding, where the parent sits unrounded (see `Tree::rounded_at`).
#[derive(Clone, Copy)]
struct Place {
    origin: Vec2,
    at: (f32, f32),
}

fn build(
    t: &Tree,
    id: NodeId,
    place: Place,
    scale: f64,
    out: &mut Vec<(AkId, Node)>,
    parent_named: bool,
) -> Option<AkId> {
    let n = t.node(id);
    if !n.shown {
        return None;
    }
    // The bounds come down the tree with the walk, not from a walk up to the root per node.
    let l = t.rounded_at(id, place.at);
    let r = kurbo::Rect::from_origin_size(
        (
            place.origin.x + f64::from(l.location.x),
            place.origin.y + f64::from(l.location.y),
        ),
        (f64::from(l.size.width), f64::from(l.size.height)),
    );
    let below = Place {
        origin: Vec2::new(r.x0 - n.scroll.0, r.y0 - n.scroll.1),
        at: t.unrounded_below(place.at, id),
    };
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
        if let Some(k) = build(t, *c, below, scale, out, parent_named || named) {
            children.push(k);
        }
    }
    node.set_children(children);
    let ak = ak_id(id);
    out.push((ak, node));
    Some(ak)
}

thread_local! {
    /// What was sent last for each window, to send only what changed since.
    static SENT: RefCell<HashMap<WinId, HashMap<AkId, Node>>> = RefCell::default();
}

/// The accessibility tree of a window (the layers above the app are children of the window
/// next to its root), as an update to what was sent before: only the nodes that changed
/// (PERF-08). `full`, and the first update of a window, send all of it, as a screen reader that
/// just started needs.
pub(crate) fn tree_update(t: &Tree, win: WinId, title: &str, full: bool) -> TreeUpdate {
    let w = t.win(win);
    let scale = w.scale;
    let mut nodes = Vec::new();
    let mut top = Vec::new();
    let roots = std::iter::once((w.root, Vec2::ZERO)).chain(
        w.layers
            .iter()
            .map(|l| (l.root, Vec2::new(f64::from(l.pos.0), f64::from(l.pos.1)))),
    );
    for (root, origin) in roots {
        let place = Place {
            origin,
            at: (0.0, 0.0),
        };
        if let Some(k) = build(t, root, place, scale, &mut nodes, false) {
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
    SENT.with_borrow_mut(|sent| {
        let full = full || !sent.contains_key(&win);
        let last = sent.entry(win).or_default();
        let mut now = HashMap::with_capacity(nodes.len());
        let mut changed = Vec::new();
        for (id, node) in nodes {
            if full || last.get(&id) != Some(&node) {
                changed.push((id, node.clone()));
            }
            now.insert(id, node);
        }
        // The focus is a node that is part of the tree (a hidden one falls back to the window).
        let focus = w
            .focused
            .map(ak_id)
            .filter(|f| now.contains_key(f))
            .unwrap_or(WINDOW);
        *last = now;
        TreeUpdate {
            nodes: changed,
            tree: full.then(|| AkTree::new(WINDOW)),
            tree_id: TreeId::ROOT,
            focus,
        }
    })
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
