//! A look into the reactive graph, for devtools (feature `devtools`).
//!
//! [`snapshot`] lists every owner, signal, memo and effect alive on this thread: where it was
//! created, what it reads and who reads it, how often it ran, and, for nodes given a name with
//! [`Signal::named`](crate::Signal::named) or [`Memo::named`](crate::Memo::named) (and the fields
//! of a `#[derive(Store)]` type), its value. Without the feature, `named` costs nothing and
//! there is nothing to look at.
//!
//! ```
//! # use deltaui_reactive::*;
//! let count = signal(3).named("count");
//! let doubled = memo(move || count.get() * 2).named("doubled");
//! let _ = doubled.get();
//! let graph = inspect::snapshot();
//! let node = graph.iter().find(|n| n.name.as_deref() == Some("doubled")).unwrap();
//! assert_eq!(node.kind, inspect::NodeKind::Memo);
//! assert_eq!(node.value.as_deref(), Some("6"));
//! assert_eq!(node.sources.len(), 1);
//! ```

use std::any::Any;
use std::panic::Location;
use std::rc::Rc;

use slotmap::Key;

use crate::runtime::{Kind, NodeId, with_runtime};

/// Shows a node's value: gets the node's stored value (`RefCell<T>` for a signal,
/// `RefCell<Option<T>>` for a memo).
pub(crate) type Show = Rc<dyn Fn(&dyn Any) -> Option<String>>;

/// What the devtools know about a node besides the graph itself.
#[derive(Default)]
pub(crate) struct Info {
    pub(crate) origin: Option<&'static Location<'static>>,
    pub(crate) name: Option<Rc<str>>,
    pub(crate) show: Option<Show>,
    pub(crate) runs: u64,
    /// The node and everything it owns are left out of [`snapshot`] (the inspector's own UI).
    pub(crate) hidden: bool,
}

/// What kind of node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    /// A scope: a component, a list item, a root.
    Owner,
    /// A [`Signal`](crate::Signal).
    Signal,
    /// A [`Memo`](crate::Memo).
    Memo,
    /// An [`Effect`](crate::Effect).
    Effect,
}

/// One node of the reactive graph, as [`snapshot`] saw it.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphNode {
    /// Stable while the node lives; not reused for another node.
    pub id: u64,
    /// Owner, signal, memo or effect.
    pub kind: NodeKind,
    /// The name given with `named` (or `Type.field` for a store's field).
    pub name: Option<String>,
    /// Where it was created.
    pub origin: Option<&'static Location<'static>>,
    /// The owner it belongs to.
    pub parent: Option<u64>,
    /// What it owns, in order of creation.
    pub children: Vec<u64>,
    /// What a memo or effect read in its last run.
    pub sources: Vec<u64>,
    /// The memos and effects that read it.
    pub subscribers: Vec<u64>,
    /// How often a memo or effect ran (since the feature counts).
    pub runs: u64,
    /// Waits to run again: a source changed since its last run.
    pub stale: bool,
    /// The value of a named signal or memo (`Debug`); `None` without a name or before a memo's
    /// first run.
    pub value: Option<String>,
}

/// An id as the snapshot shows it.
pub(crate) fn id_of(id: NodeId) -> u64 {
    id.data().as_ffi()
}

/// Every node alive on this thread, parents before their children, without the hidden ones.
pub fn snapshot() -> Vec<GraphNode> {
    // Values are shown after the graph is let go: `Debug` is user code.
    let (mut nodes, shows) = with_runtime(|rt| rt.devtools_snapshot());
    for (i, show, value) in shows {
        nodes[i].value = crate::owner::untrack(|| show(&*value));
    }
    nodes
}

/// Leaves `owner` and everything it owns out of [`snapshot`] (a devtools window doesn't show
/// itself). Their reads still show as subscribers of what they read, unless the reader is
/// hidden too, which it is when it was created inside `owner`.
pub fn hide(owner: &crate::Owner) {
    with_runtime(|rt| rt.devtools_hide(owner.id()));
}

/// Whether `id` (from a snapshot) is an owner that [`hide`] left out, or inside one.
pub fn is_hidden(id: u64) -> bool {
    with_runtime(|rt| rt.devtools_is_hidden(NodeId::from(slotmap::KeyData::from_ffi(id))))
}

pub(crate) fn kind_of(kind: Kind) -> NodeKind {
    match kind {
        Kind::Owner => NodeKind::Owner,
        Kind::Signal => NodeKind::Signal,
        Kind::Memo => NodeKind::Memo,
        Kind::Effect => NodeKind::Effect,
    }
}
