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
use std::collections::HashMap;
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
    computation: Option<Rc<RefCell<dyn Computation>>>,
    sources: NodeSet,
    subscribers: NodeSet,
    parent: Option<NodeId>,
    children: NodeSet,
    cleanups: Vec<Box<dyn FnOnce()>>,
    contexts: HashMap<TypeId, Box<dyn Any>>,
    /// Where an effect was created (for the debug warning about effects that write what they read).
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
            computation: None,
            sources: NodeSet::default(),
            subscribers: NodeSet::default(),
            origin: None,
            warned: false,
            parent,
            children: NodeSet::default(),
            cleanups: Vec::new(),
            contexts: HashMap::new(),
        }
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
    };
}

pub(crate) fn with_runtime<R>(f: impl FnOnce(&Runtime) -> R) -> R {
    RUNTIME.with(f)
}

impl Runtime {
    // --- MARK: Creation

    pub(crate) fn create_node(&self, kind: Kind, value: Option<Rc<dyn Any>>) -> NodeId {
        let parent = self.owner.get();
        let mut nodes = self.nodes.borrow_mut();
        let mut node = Node::new(kind, parent);
        node.value = value;
        let id = nodes.insert(node);
        if let Some(parent) = parent.and_then(|p| nodes.get_mut(p)) {
            parent.children.insert(id);
        }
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
        let id = self.create_node(kind, value);
        {
            let mut nodes = self.nodes.borrow_mut();
            let node = &mut nodes[id];
            node.origin = origin;
            node.computation = Some(computation);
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
        let Some(obs) = nodes.get_mut(observer) else {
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
        let subscribers: Vec<NodeId> = match self.nodes.borrow().get(id) {
            Some(node) => node.subscribers.iter().copied().collect(),
            None => return,
        };
        for sub in subscribers {
            self.mark(sub, State::Dirty);
        }
        self.flush_if_idle();
    }

    fn mark(&self, id: NodeId, state: State) {
        let mut stack = vec![(id, state)];
        let mut nodes = self.nodes.borrow_mut();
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
        let (state, sources) = match self.nodes.borrow().get(id) {
            Some(node) if node.state == State::Check => {
                (State::Check, node.sources.iter().copied().collect())
            }
            Some(node) => (node.state, Vec::new()),
            None => return,
        };
        if state == State::Clean {
            return;
        }
        if state == State::Check {
            for source in sources {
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
        let Some(computation) = self
            .nodes
            .borrow()
            .get(id)
            .and_then(|n| n.computation.clone())
        else {
            return;
        };
        // Everything owned by the previous run is dropped before re-running (Solid semantics).
        self.clean(id);
        // Marked clean *before* running, so writes during the run can mark it dirty again.
        if let Some(node) = self.nodes.borrow_mut().get_mut(id) {
            node.state = State::Clean;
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
            && !node.warned
        {
            node.warned = true;
            if let Some(at) = node.origin {
                eprintln!(
                    "deltaui_reactive: the effect created at {at} wrote a signal it also reads, so it runs again. \
                     To mirror one signal into another, derive it with `memo(|| ..)` instead."
                );
            }
        }
        let subscribers = {
            let nodes = self.nodes.borrow();
            let Some(node) = nodes.get(id) else {
                return;
            };
            if changed && node.kind == Kind::Memo {
                node.subscribers.iter().copied().collect()
            } else {
                Vec::new()
            }
        };
        let mut nodes = self.nodes.borrow_mut();
        for sub in subscribers {
            if let Some(sub) = nodes.get_mut(sub) {
                sub.state = State::Dirty;
            }
        }
        drop(nodes);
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
        loop {
            let effects = std::mem::take(&mut *self.pending_effects.borrow_mut());
            if effects.is_empty() {
                break;
            }
            for effect in effects {
                self.update_if_necessary(effect);
            }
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
    fn clean(&self, id: NodeId) {
        let (children, cleanups, sources) = {
            let mut nodes = self.nodes.borrow_mut();
            let Some(node) = nodes.get_mut(id) else {
                return;
            };
            (
                std::mem::take(&mut node.children),
                std::mem::take(&mut node.cleanups),
                std::mem::take(&mut node.sources),
            )
        };
        // Children are disposed in reverse creation order, then our own cleanups run.
        for child in children.into_iter().rev() {
            self.dispose(child);
        }
        self.with_observer(None, || {
            for cleanup in cleanups.into_iter().rev() {
                cleanup();
            }
        });
        let mut nodes = self.nodes.borrow_mut();
        for source in sources {
            if let Some(source) = nodes.get_mut(source) {
                source.subscribers.swap_remove(&id);
            }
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
            if let Some(parent) = node.parent.and_then(|p| nodes.get_mut(p)) {
                parent.children.swap_remove(&id);
            }
            for &sub in &node.subscribers {
                if let Some(sub) = nodes.get_mut(sub) {
                    sub.sources.swap_remove(&id);
                }
            }
            node
        };
        // User values are dropped without the arena borrowed.
        drop(removed);
    }

    // --- MARK: Context

    pub(crate) fn provide_context(&self, value: Box<dyn Any>, type_id: TypeId) {
        let owner = self
            .owner
            .get()
            .expect("provide_context must be called inside an owner (component, root, effect)");
        if let Some(node) = self.nodes.borrow_mut().get_mut(owner) {
            node.contexts.insert(type_id, value);
        }
    }

    pub(crate) fn use_context<T: Clone + 'static>(&self) -> Option<T> {
        let nodes = self.nodes.borrow();
        let mut current = self.owner.get();
        while let Some(id) = current {
            let node = nodes.get(id)?;
            if let Some(value) = node.contexts.get(&TypeId::of::<T>()) {
                return value.downcast_ref::<T>().cloned();
            }
            current = node.parent;
        }
        None
    }

    #[cfg(test)]
    pub(crate) fn node_count(&self) -> usize {
        self.nodes.borrow().len()
    }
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
