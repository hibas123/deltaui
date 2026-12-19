//! Screen reader support: the node tree as an AccessKit tree, and the actions a screen reader
//! sends back. The hosts (AccessKit's adapters on the desktop and Android, an ARIA mirror on
//! the web) call [`tree_update`] when a screen reader is active and [`do_action`] for its requests.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as AkId, Rect as AkRect, Role, TextPosition,
    TextSelection, Toggled, TreeId, TreeInfo as AkTree, TreeUpdate,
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
    (id != WINDOW && id.0 & RUN_BIT == 0).then(|| NodeId::from(id.0))
}

/// Marks the ids of text runs (a field's lines), which aren't nodes of the tree. Node ids keep
/// their slot in the low 32 bits and a small version above, so the top bit is free.
const RUN_BIT: u64 = 1 << 63;

/// The id of line `line` of the field `id`.
fn run_id(id: NodeId, line: usize) -> AkId {
    AkId(RUN_BIT | ((u64::from(id) & 0xFFFF_FFFF) << 24) | line as u64)
}

/// What a screen reader sees of a text field beyond its value: the caret and the selection, and
/// how to move them. Offsets are bytes into `text`, the text as shown (bullets for a password).
pub(crate) struct TextAccess {
    pub text: Box<dyn Fn() -> String>,
    pub selection: Box<dyn Fn() -> (usize, usize)>,
    pub select: Box<dyn Fn(usize, usize)>,
}

thread_local! {
    static TEXT_ACCESS: RefCell<HashMap<NodeId, Rc<TextAccess>>> = RefCell::default();
}

/// Gives the field `id` a caret and selection for screen readers, until the current owner is
/// disposed.
pub(crate) fn register_text_access(id: NodeId, access: TextAccess) {
    TEXT_ACCESS.with_borrow_mut(|m| m.insert(id, Rc::new(access)));
    deltaui_reactive::on_cleanup(move || {
        let _ = TEXT_ACCESS.try_with(|m| m.borrow_mut().remove(&id));
    });
}

fn text_access(id: NodeId) -> Option<Rc<TextAccess>> {
    TEXT_ACCESS.with_borrow(|m| m.get(&id).cloned())
}

/// The lines of `text` (each with its line break) as text runs under the field, and where the
/// byte offset `at` is among them.
fn text_runs(id: NodeId, text: &str, bounds: AkRect, out: &mut Vec<(AkId, Node)>) -> Vec<AkId> {
    let mut ids = Vec::new();
    for (i, line) in text
        .split_inclusive('\n')
        .chain(text.is_empty().then_some(""))
        .enumerate()
    {
        let mut run = Node::new(Role::TextRun);
        run.set_value(line);
        run.set_character_lengths(line.chars().map(|c| c.len_utf8() as u8).collect::<Vec<_>>());
        run.set_bounds(bounds);
        if i > 0 {
            run.set_previous_on_line(run_id(id, i - 1));
        }
        let ak = run_id(id, i);
        out.push((ak, run));
        ids.push(ak);
    }
    ids
}

/// The text position of byte offset `at` in `text` (split into runs as by [`text_runs`]).
fn position_of(id: NodeId, text: &str, at: usize) -> TextPosition {
    let mut start = 0;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let end = start + line.len();
        // The end of a line that ends in a break is the start of the next one.
        let last = i + 1 == lines.len();
        if at < end || (last && at <= end) {
            let chars = line[..(at - start).min(line.len())].chars().count();
            return TextPosition {
                node: run_id(id, i),
                character_index: chars,
            };
        }
        start = end;
    }
    TextPosition {
        node: run_id(id, lines.len().saturating_sub(1)),
        character_index: lines.last().map_or(0, |l| l.chars().count()),
    }
}

/// The byte offset of a text position (the inverse of [`position_of`]).
fn offset_of(id: NodeId, text: &str, pos: &TextPosition) -> Option<usize> {
    let mut start = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        if run_id(id, i) == pos.node {
            let within = line
                .char_indices()
                .nth(pos.character_index)
                .map_or(line.len(), |(b, _)| b);
            return Some(start + within);
        }
        start += line.len();
    }
    (text.is_empty() && pos.node == run_id(id, 0)).then_some(0)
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
    at: (f64, f64),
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
    // A number input's field takes the name given to the whole widget (its group).
    let (label, labelled_by) = match (n.role, n.parent) {
        (Some(Role::SpinButton), Some(p))
            if n.label.is_none()
                && n.labelled_by.is_none()
                && t.node(p).role == Some(Role::Group) =>
        {
            (t.node(p).label.clone(), t.node(p).labelled_by)
        }
        _ => (n.label.clone(), n.labelled_by),
    };
    let name = match (&label, named) {
        (Some(l), _) => Some(l.to_string()),
        (None, _) if labelled_by.is_some_and(|l| t.exists(l)) => {
            let mut parts = Vec::new();
            texts_below(t, labelled_by.unwrap(), &mut parts);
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
    let mut runs = Vec::new();
    if let Some(access) = text_access(id) {
        let text = (access.text)();
        let (anchor, focus) = (access.selection)();
        runs = text_runs(id, &text, node.bounds().unwrap_or_default(), out);
        node.set_value(text.clone());
        node.set_text_selection(TextSelection {
            anchor: position_of(id, &text, anchor),
            focus: position_of(id, &text, focus),
        });
        node.add_action(Action::SetTextSelection);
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
    if let Some(num) = a.numeric.as_deref() {
        node.set_numeric_value(num.value);
        if let Some(v) = num.min {
            node.set_min_numeric_value(v);
        }
        if let Some(v) = num.max {
            node.set_max_numeric_value(v);
        }
        if let Some(v) = num.step {
            node.set_numeric_value_step(v);
        }
        if n.h().set_number.is_some() {
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
            node.add_action(Action::SetValue);
        }
    }
    if let Some(live) = a.live {
        node.set_live(live);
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
    let mut children = runs;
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

/// What a screen reader gets for the node `id`: its role, name, value, state and actions (the
/// node as it would be sent, without its position). `None` when it is hidden, decoration, or
/// text that is part of its parent's name. For inspectors and tests.
pub fn accessibility_node(id: NodeId) -> Option<Node> {
    with_tree(|t| {
        if !t.exists(id) {
            return None;
        }
        let mut out = Vec::new();
        let place = Place {
            origin: Vec2::ZERO,
            at: (0.0, 0.0),
        };
        let ak = build(t, id, place, 1.0, &mut out, false)?;
        out.into_iter().find(|(i, _)| *i == ak).map(|(_, mut n)| {
            n.clear_bounds();
            n
        })
    })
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
        Action::Increment | Action::Decrement => {
            let (set, num) = with_tree(|t| {
                let n = t.node(id);
                (n.h().set_number.clone(), n.a11y.numeric.as_deref().copied())
            });
            if let (Some(set), Some(num)) = (set, num) {
                let step = num.step.unwrap_or_else(|| match (num.min, num.max) {
                    (Some(lo), Some(hi)) if hi > lo => (hi - lo) / 20.0,
                    _ => 1.0,
                });
                let sign = if req.action == Action::Increment {
                    1.0
                } else {
                    -1.0
                };
                set(num.value + sign * step);
            }
        }
        Action::SetTextSelection => {
            if let (Some(access), Some(ActionData::SetTextSelection(sel))) =
                (text_access(id), &req.data)
            {
                let text = (access.text)();
                if let (Some(a), Some(f)) = (
                    offset_of(id, &text, &sel.anchor),
                    offset_of(id, &text, &sel.focus),
                ) {
                    (access.select)(a, f);
                }
            }
        }
        Action::SetValue if matches!(req.data, Some(ActionData::NumericValue(_))) => {
            let set = with_tree(|t| t.node(id).h().set_number.clone());
            if let (Some(set), Some(ActionData::NumericValue(v))) = (set, &req.data) {
                set(*v);
            }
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
