//! The reactive graph.
//!
//! All nodes (signals, memos, effects, owners) live in a thread-local arena and are
//! addressed by generational [`NodeId`]s, which is what makes the public handles `Copy`.
//!
//! Change propagation follows the push-pull "coloring" algorithm (as used by Reactively
//! and Leptos): writing a signal marks direct subscribers `Dirty` and everything further
//! downstream `Check`. Memos and effects are then brought up to date lazily, re-running
//! only if one of their sources actually changed.
//!
//! Rule of thumb for this module: never hold a borrow of `nodes` while calling user code
//! (computations, cleanups, drops of user values).

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use indexmap::IndexSet;
use rustc_hash::FxBuildHasher;
use slotmap::{SlotMap, new_key_type};

/// Ordered set with O(1) insert, lookup and (swap-)removal: dependency lists can get
/// large (e.g. thousands of effects reading the theme signal).
type NodeSet = IndexSet<NodeId, FxBuildHasher>;

new_key_type! {
    pub(crate) struct NodeId;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum State {
    Clean,
    Check,
    Dirty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Owner,
    Signal,
    Memo,
    Effect,
}

pub(crate) trait Computation {
    /// Runs the computation. Returns `true` if the node's value changed.
    fn run(&mut self) -> bool;
}

pub(crate) struct Node {
    kind: Kind,
    state: State,
    /// Typed value storage. Signals hold `RefCell<T>`, memos hold `RefCell<Option<T>>`.
    value: Option<Rc<dyn Any>>,
    /// What only memos and effects have, boxed so a signal or owner stays small (PERF-09).
    computed: Option<Box<Computed>>,
    subscribers: NodeSet,
    parent: Option<NodeId>,
    /// Created with the first child: most nodes (signals, leaf effects) never have one.
    children: Option<Box<NodeSet>>,
    cleanups: Vec<Box<dyn FnOnce()>>,
    /// A handful at most per owner: a list is smaller than a map and as fast.
    contexts: Vec<(TypeId, Rc<dyn Any>)>,
}

pub(crate) struct Computed {
    computation: Rc<RefCell<dyn Computation>>,
    sources: NodeSet,
    /// Where an effect was created (for the debug warning about effects that write what they read).
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    origin: Option<&'static std::panic::Location<'static>>,
    /// The warning about `origin` was printed (debug builds only).
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    warned: bool,
}

impl Node {
    fn new(kind: Kind, parent: Option<NodeId>) -> Self {
        Self {
            kind,
            state: State::Clean,
            value: None,
            computed: None,
            subscribers: NodeSet::default(),
            parent,
            children: None,
            cleanups: Vec::new(),
            contexts: Vec::new(),
        }
    }

    fn sources(&self) -> Option<&NodeSet> {
        self.computed.as_ref().map(|c| &c.sources)
    }
}

pub(crate) struct Runtime {
    nodes: RefCell<SlotMap<NodeId, Node>>,
    /// The node currently tracking reads.
    observer: Cell<Option<NodeId>>,
    /// The node that owns newly created nodes.
    owner: Cell<Option<NodeId>>,
    batch_depth: Cell<u32>,
    flushing: Cell<bool>,
    /// Computations currently executing; writes made meanwhile are flushed after the last returns.
    running: Cell<u32>,
    pending_effects: RefCell<Vec<NodeId>>,
    /// How often effects and memos ran, for [`stats`](crate::stats).
    effect_runs: Cell<u64>,
    memo_runs: Cell<u64>,
    /// The work list of `mark`, kept between writes so marking allocates nothing.
    mark_stack: RefCell<Vec<(NodeId, State)>>,
    /// Names, origins and run counts for the devtools.
    #[cfg(feature = "devtools")]
    info: RefCell<slotmap::SecondaryMap<NodeId, crate::inspect::Info>>,
}

thread_local! {
    static RUNTIME: Runtime = Runtime {
        nodes: RefCell::new(SlotMap::with_key()),
        observer: Cell::new(None),
        owner: Cell::new(None),
        batch_depth: Cell::new(0),
        flushing: Cell::new(false),
        running: Cell::new(0),
        pending_effects: RefCell::new(Vec::new()),
        effect_runs: Cell::new(0),
        memo_runs: Cell::new(0),
        mark_stack: RefCell::new(Vec::new()),
        #[cfg(feature = "devtools")]
        info: RefCell::new(slotmap::SecondaryMap::new()),
    };
}

pub(crate) fn with_runtime<R>(f: impl FnOnce(&Runtime) -> R) -> R {
    RUNTIME.with(f)
}

impl Runtime {
    // --- MARK: Creation

    /// `origin`: where the user created it (for the devtools).
    pub(crate) fn create_node(
        &self,
        kind: Kind,
        value: Option<Rc<dyn Any>>,
        origin: Option<&'static std::panic::Location<'static>>,
    ) -> NodeId {
        let parent = self.owner.get();
        let mut nodes = self.nodes.borrow_mut();
        let mut node = Node::new(kind, parent);
        node.value = value;
        let id = nodes.insert(node);
        if let Some(parent) = parent.and_then(|p| nodes.get_mut(p)) {
            parent.children.get_or_insert_default().insert(id);
        }
        #[cfg(feature = "devtools")]
        self.info.borrow_mut().insert(
            id,
            crate::inspect::Info {
                origin,
                ..Default::default()
            },
        );
        #[cfg(not(feature = "devtools"))]
        let _ = origin;
        id
    }

    /// Creates a memo or effect node and runs it once.
    pub(crate) fn create_computed(
        &self,
        kind: Kind,
        value: Option<Rc<dyn Any>>,
        computation: Rc<RefCell<dyn Computation>>,
        origin: Option<&'static std::panic::Location<'static>>,
    ) -> NodeId {
        let id = self.create_node(kind, value, origin);
        {
            let mut nodes = self.nodes.borrow_mut();
            let node = &mut nodes[id];
            node.computed = Some(Box::new(Computed {
                computation,
                sources: NodeSet::default(),
                origin,
                warned: false,
            }));
            node.state = State::Dirty;
        }
        self.update_if_necessary(id);
        id
    }

    pub(crate) fn exists(&self, id: NodeId) -> bool {
        self.nodes.borrow().contains_key(id)
    }

    pub(crate) fn value(&self, id: NodeId) -> Option<Rc<dyn Any>> {
        self.nodes.borrow().get(id).and_then(|n| n.value.clone())
    }

    // --- MARK: Tracking

    pub(crate) fn owner(&self) -> Option<NodeId> {
        self.owner.get()
    }

    /// Records that the current observer depends on `source`.
    pub(crate) fn track(&self, source: NodeId) {
        let Some(observer) = self.observer.get() else {
            return;
        };
        if observer == source {
            return;
        }
        let mut nodes = self.nodes.borrow_mut();
        if !nodes.contains_key(source) {
            return;
        }
        let Some(obs) = nodes.get_mut(observer).and_then(|o| o.computed.as_mut()) else {
            return;
        };
        if obs.sources.insert(source) {
            nodes[source].subscribers.insert(observer);
        }
    }

    pub(crate) fn with_observer<R>(&self, observer: Option<NodeId>, f: impl FnOnce() -> R) -> R {
        let prev = self.observer.replace(observer);
        let _guard = RestoreOnDrop(&self.observer, prev);
        f()
    }

    pub(crate) fn with_owner<R>(&self, owner: Option<NodeId>, f: impl FnOnce() -> R) -> R {
        let prev = self.owner.replace(owner);
        let _guard = RestoreOnDrop(&self.owner, prev);
        f()
    }

    // --- MARK: Propagation

    /// Called after a signal's value was written.
    pub(crate) fn mark_changed(&self, id: NodeId) {
        {
            let mut nodes = self.nodes.borrow_mut();
            let Some(node) = nodes.get(id) else {
                return;
            };
            let mut stack = self.mark_stack.take();
            // Reversed: the first subscriber is marked (with what depends on it) first.
            stack.extend(node.subscribers.iter().rev().map(|&s| (s, State::Dirty)));
            self.mark(&mut nodes, &mut stack);
            *self.mark_stack.borrow_mut() = stack;
        }
        self.flush_if_idle();
    }

    /// Marks what is on `stack`, and `Check` what depends on it, until `stack` is empty.
    fn mark(&self, nodes: &mut SlotMap<NodeId, Node>, stack: &mut Vec<(NodeId, State)>) {
        while let Some((id, state)) = stack.pop() {
            let Some(node) = nodes.get_mut(id) else {
                continue;
            };
            if node.state >= state {
                continue;
            }
            let was_clean = node.state == State::Clean;
            node.state = state;
            if was_clean {
                if node.kind == Kind::Effect {
                    self.pending_effects.borrow_mut().push(id);
                }
                stack.extend(node.subscribers.iter().map(|&s| (s, State::Check)));
            }
        }
    }

    /// Brings a memo or effect up to date, re-running it only if a source changed.
    pub(crate) fn update_if_necessary(&self, id: NodeId) {
        let Some(state) = self.state(id) else {
            return;
        };
        if state == State::Clean {
            return;
        }
        if state == State::Check {
            // By index: bringing a source up to date doesn't change this node's sources (only
            // its own run does, and the loop ends before that).
            for i in 0.. {
                let Some(source) = self
                    .nodes
                    .borrow()
                    .get(id)
                    .and_then(|n| n.sources()?.get_index(i).copied())
                else {
                    break;
                };
                self.update_if_necessary(source);
                if self.state(id) == Some(State::Dirty) {
                    break;
                }
            }
        }
        if self.state(id) == Some(State::Dirty) {
            self.run(id);
        } else if let Some(node) = self.nodes.borrow_mut().get_mut(id) {
            node.state = State::Clean;
        }
    }

    fn state(&self, id: NodeId) -> Option<State> {
        self.nodes.borrow().get(id).map(|n| n.state)
    }

    fn run(&self, id: NodeId) {
        let Some((kind, computation)) = self
            .nodes
            .borrow()
            .get(id)
            .and_then(|n| Some((n.kind, n.computed.as_ref()?.computation.clone())))
        else {
            return;
        };
        let runs = if kind == Kind::Effect {
            &self.effect_runs
        } else {
            &self.memo_runs
        };
        runs.set(runs.get() + 1);
        #[cfg(feature = "devtools")]
        if let Some(info) = self.info.borrow_mut().get_mut(id) {
            info.runs += 1;
        }
        // Everything owned by the previous run is dropped before re-running (Solid semantics).
        self.clean(id);
        // Marked clean *before* running, so writes during the run can mark it dirty again.
        if let Some(node) = self.nodes.borrow_mut().get_mut(id) {
            node.state = State::Clean;
        } else {
            // A cleanup can dispose its own scope.
            return;
        }
        self.running.set(self.running.get() + 1);
        let changed = {
            let _guard = RunningGuard(&self.running);
            self.with_owner(Some(id), || {
                self.with_observer(Some(id), || computation.borrow_mut().run())
            })
        };
        #[cfg(debug_assertions)]
        if let Some(node) = self.nodes.borrow_mut().get_mut(id)
            && node.kind == Kind::Effect
            && node.state != State::Clean
            && let Some(computed) = node.computed.as_mut()
            && !computed.warned
        {
            computed.warned = true;
            if let Some(at) = computed.origin {
                eprintln!(
                    "deltaui_reactive: the effect created at {at} wrote a signal it also reads, so it runs again. \
                     To mirror one signal into another, derive it with `memo(|| ..)` instead."
                );
            }
        }
        {
            let mut nodes = self.nodes.borrow_mut();
            let Some(node) = nodes.get(id) else {
                return;
            };
            if changed && node.kind == Kind::Memo {
                for i in 0..node.subscribers.len() {
                    let sub = nodes[id].subscribers[i];
                    if let Some(sub) = nodes.get_mut(sub) {
                        sub.state = State::Dirty;
                    }
                }
            }
        }
        // An effect that wrote a signal it reads is queued again: run it now that it has returned.
        self.flush_if_idle();
    }

    // --- MARK: Batching

    pub(crate) fn batch<R>(&self, f: impl FnOnce() -> R) -> R {
        self.batch_depth.set(self.batch_depth.get() + 1);
        let result = {
            let _guard = BatchGuard(&self.batch_depth);
            f()
        };
        self.flush_if_idle();
        result
    }

    fn flush_if_idle(&self) {
        if self.batch_depth.get() > 0 || self.flushing.get() || self.running.get() > 0 {
            return;
        }
        self.flushing.set(true);
        let _guard = RestoreOnDrop(&self.flushing, false);
        let mut effects = Vec::new();
        loop {
            std::mem::swap(&mut effects, &mut *self.pending_effects.borrow_mut());
            if effects.is_empty() {
                break;
            }
            for effect in effects.drain(..) {
                self.update_if_necessary(effect);
            }
        }
        // The emptied list goes back, with its room, for the next writes.
        let mut pending = self.pending_effects.borrow_mut();
        if pending.is_empty() && pending.capacity() < effects.capacity() {
            *pending = effects;
        }
    }

    // --- MARK: Ownership

    pub(crate) fn on_cleanup(&self, f: Box<dyn FnOnce()>) {
        let owner = self.owner.get();
        let mut nodes = self.nodes.borrow_mut();
        match owner.and_then(|o| nodes.get_mut(o)) {
            Some(node) => node.cleanups.push(f),
            // No owner: the cleanup would never run. Drop it silently, like Solid does in
            // production builds.
            None => drop(nodes),
        }
    }

    /// Disposes children, runs cleanups and unsubscribes from sources, but keeps the node.
    /// The source set is emptied in place, so the next run tracks into the room it has.
    fn clean(&self, id: NodeId) {
        let (children, cleanups) = {
            let mut nodes = self.nodes.borrow_mut();
            let Some(node) = nodes.get_mut(id) else {
                return;
            };
            (
                std::mem::take(&mut node.children),
                std::mem::take(&mut node.cleanups),
            )
        };
        // Stop child effects first. Keep this scope's own signal values available
        // to its cleanups, including StoredValue and pending resource counters.
        let mut values = Vec::new();
        if let Some(mut children) = children {
            for &child in children.iter().rev() {
                if !cleanups.is_empty()
                    && self
                        .nodes
                        .borrow()
                        .get(child)
                        .is_some_and(|n| n.kind == Kind::Signal)
                {
                    values.push(child);
                } else {
                    self.dispose(child);
                }
            }
            children.clear();
            if let Some(node) = self.nodes.borrow_mut().get_mut(id)
                && node.children.is_none()
            {
                node.children = Some(children);
            }
        }
        self.with_observer(None, || {
            for cleanup in cleanups.into_iter().rev() {
                cleanup();
            }
        });
        for value in values {
            self.dispose(value);
        }
        let mut nodes = self.nodes.borrow_mut();
        let Some(node) = nodes.get_mut(id) else {
            return;
        };
        let Some(computed) = node.computed.as_mut() else {
            return;
        };
        let mut sources = std::mem::take(&mut computed.sources);
        for source in sources.drain(..) {
            if let Some(source) = nodes.get_mut(source) {
                source.subscribers.swap_remove(&id);
            }
        }
        if let Some(computed) = nodes[id].computed.as_mut() {
            computed.sources = sources;
        }
    }

    pub(crate) fn dispose(&self, id: NodeId) {
        if !self.exists(id) {
            return;
        }
        self.clean(id);
        let removed = {
            let mut nodes = self.nodes.borrow_mut();
            let Some(node) = nodes.remove(id) else {
                return;
            };
            if let Some(parent) = node.parent.and_then(|p| nodes.get_mut(p))
                && let Some(children) = parent.children.as_mut()
            {
                children.swap_remove(&id);
            }
            for &sub in &node.subscribers {
                if let Some(computed) = nodes.get_mut(sub).and_then(|s| s.computed.as_mut()) {
                    computed.sources.swap_remove(&id);
                }
            }
            node
        };
        #[cfg(feature = "devtools")]
        self.info.borrow_mut().remove(id);
        // User values are dropped without the arena borrowed.
        drop(removed);
    }

    // --- MARK: Context

    pub(crate) fn provide_context(&self, value: Rc<dyn Any>, type_id: TypeId) -> bool {
        let mut nodes = self.nodes.borrow_mut();
        let Some(node) = self.owner.get().and_then(|id| nodes.get_mut(id)) else {
            return false;
        };
        if let Some((_, slot)) = node.contexts.iter_mut().find(|(t, _)| *t == type_id) {
            let old = std::mem::replace(slot, value);
            drop(nodes);
            drop(old);
        } else {
            node.contexts.push((type_id, value));
        }
        true
    }

    pub(crate) fn use_context<T: Clone + 'static>(&self) -> Option<T> {
        let nodes = self.nodes.borrow();
        let mut current = self.owner.get();
        while let Some(id) = current {
            let node = nodes.get(id)?;
            if let Some((_, value)) = node.contexts.iter().find(|(t, _)| *t == TypeId::of::<T>()) {
                // Clone may itself access the reactive graph.
                let value = Rc::clone(value);
                drop(nodes);
                return value.downcast_ref::<T>().cloned();
            }
            current = node.parent;
        }
        None
    }

    // --- MARK: Devtools

    /// Names a node and, with `show`, makes its value visible to the devtools.
    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_name(&self, id: NodeId, name: &str, show: Option<crate::inspect::Show>) {
        if let Some(info) = self.info.borrow_mut().get_mut(id) {
            info.name = Some(name.into());
            info.show = show;
        }
    }

    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_hide(&self, id: NodeId) {
        if let Some(info) = self.info.borrow_mut().get_mut(id) {
            info.hidden = true;
        }
    }

    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_is_hidden(&self, id: NodeId) -> bool {
        let nodes = self.nodes.borrow();
        let info = self.info.borrow();
        let mut cur = Some(id);
        while let Some(i) = cur {
            if info.get(i).is_some_and(|n| n.hidden) {
                return true;
            }
            cur = nodes.get(i).and_then(|n| n.parent);
        }
        false
    }

    /// The graph without values, and for each named node: its index, how to show it and the
    /// stored value (shown by the caller with nothing borrowed).
    #[cfg(feature = "devtools")]
    #[allow(clippy::type_complexity)]
    pub(crate) fn devtools_snapshot(
        &self,
    ) -> (
        Vec<crate::inspect::GraphNode>,
        Vec<(usize, crate::inspect::Show, Rc<dyn Any>)>,
    ) {
        use crate::inspect::{GraphNode, id_of, kind_of};
        let nodes = self.nodes.borrow();
        let info = self.info.borrow();
        // Hidden: a node marked hidden or anything below one. Roots first, then down the tree,
        // so parents come before their children.
        let hidden = |id: NodeId| {
            let mut cur = Some(id);
            while let Some(i) = cur {
                if info.get(i).is_some_and(|n| n.hidden) {
                    return true;
                }
                cur = nodes.get(i).and_then(|n| n.parent);
            }
            false
        };
        let mut out = Vec::new();
        let mut shows = Vec::new();
        let mut stack: Vec<NodeId> = nodes
            .iter()
            .filter(|(_, n)| n.parent.is_none_or(|p| !nodes.contains_key(p)))
            .map(|(id, _)| id)
            .collect();
        stack.reverse();
        while let Some(id) = stack.pop() {
            let Some(node) = nodes.get(id) else { continue };
            if hidden(id) {
                continue;
            }
            let children: Vec<NodeId> = node
                .children
                .as_deref()
                .map(|c| c.iter().copied().filter(|&c| !hidden(c)).collect())
                .unwrap_or_default();
            let i = info.get(id);
            if let Some(i) = i
                && let (Some(show), Some(value)) = (&i.show, &node.value)
            {
                shows.push((out.len(), show.clone(), value.clone()));
            }
            out.push(GraphNode {
                id: id_of(id),
                kind: kind_of(node.kind),
                name: i.and_then(|i| i.name.as_deref().map(str::to_owned)),
                origin: i.and_then(|i| i.origin),
                parent: node.parent.map(id_of),
                children: children.iter().map(|&c| id_of(c)).collect(),
                sources: node
                    .sources()
                    .map(|s| s.iter().map(|&s| id_of(s)).collect())
                    .unwrap_or_default(),
                subscribers: node
                    .subscribers
                    .iter()
                    .copied()
                    .filter(|&s| !hidden(s))
                    .map(id_of)
                    .collect(),
                runs: i.map_or(0, |i| i.runs),
                stale: node.state != State::Clean,
                value: None,
            });
            stack.extend(children.into_iter().rev());
        }
        (out, shows)
    }

    pub(crate) fn node_count(&self) -> usize {
        self.nodes.borrow().len()
    }

    pub(crate) fn stats(&self) -> Stats {
        Stats {
            effect_runs: self.effect_runs.get(),
            memo_runs: self.memo_runs.get(),
            nodes: self.node_count(),
        }
    }
}

/// Counters of the reactive graph on this thread, for debugging tools (deltaui's debug overlay).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// How often an effect ran since the thread started, the first runs included.
    pub effect_runs: u64,
    /// How often a memo computed its value.
    pub memo_runs: u64,
    /// Signals, memos, effects and owners alive now.
    pub nodes: usize,
}

/// The counters of the reactive graph on this thread.
pub fn stats() -> Stats {
    with_runtime(|rt| rt.stats())
}

struct RunningGuard<'a>(&'a Cell<u32>);

impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

struct RestoreOnDrop<'a, T: Copy>(&'a Cell<T>, T);

impl<T: Copy> Drop for RestoreOnDrop<'_, T> {
    fn drop(&mut self) {
        self.0.set(self.1);
    }
}

struct BatchGuard<'a>(&'a Cell<u32>);

impl Drop for BatchGuard<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}
