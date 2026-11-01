//! Glue between the reactive graph and Masonry's widget tree.
//!
//! Effects never touch the widget tree directly. They queue *widget ops*, which the app
//! driver applies to the [`RenderRoot`] after each event. Widget actions are routed to
//! handlers registered per [`WidgetId`].

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use anymore::AnyDebug;
use deltaui_reactive::{Effect, Owner, batch, on_cleanup};
use masonry::app::RenderRoot;
use masonry::core::{
    DefaultProperties, FromDynWidget, NewWidget, PropertyStack, PropertyStackId, Widget, WidgetId,
    WidgetMut, WidgetRef,
};
use masonry::kurbo::Point;

/// A mutation of a single widget.
pub type WidgetEdit<'a> = Box<dyn FnOnce(WidgetMut<'_, dyn Widget>) + 'a>;
type TreeEdit = Box<dyn FnOnce(&mut dyn WidgetTree)>;

enum Op {
    Widget(WidgetId, WidgetEdit<'static>),
    Tree(TreeEdit),
}
type ActionHandler = Rc<RefCell<dyn FnMut(&dyn AnyDebug)>>;
type TreeActionHandler = Rc<RefCell<dyn FnMut(&dyn AnyDebug, &mut dyn WidgetTree)>>;

thread_local! {
    static OPS: RefCell<Vec<Op>> = const { RefCell::new(Vec::new()) };
    static HANDLERS: RefCell<HashMap<WidgetId, Vec<ActionHandler>>> = RefCell::new(HashMap::new());
    /// Root ids of overlay layers added through [`WidgetTree::add_layer`].
    static LAYERS: RefCell<Vec<WidgetId>> = const { RefCell::new(Vec::new()) };
    static TREE_HANDLERS: RefCell<HashMap<WidgetId, TreeActionHandler>> = RefCell::new(HashMap::new());
}

/// The widget trees of an app: one [`RenderRoot`] per window (see [`MultiTree`]).
///
/// Widget edits are routed to the tree that contains the widget; property stacks and
/// default properties apply to every window.
pub trait WidgetTree {
    fn has_widget(&mut self, id: WidgetId) -> bool;
    fn widget(&mut self, id: WidgetId) -> Option<WidgetRef<'_, dyn Widget>>;
    fn edit_widget(&mut self, id: WidgetId, f: WidgetEdit<'_>);
    /// Like `edit_widget`, but the tree is only brought up to date by [`flush`](Self::flush).
    fn edit_widget_deferred(&mut self, id: WidgetId, f: WidgetEdit<'_>);
    /// Runs the passes (layout, …) for the deferred edits.
    fn flush(&mut self);
    /// Adds, replaces and removes property stacks with a single pass over the tree.
    fn update_property_stacks(
        &mut self,
        added: Vec<(PropertyStackId, PropertyStack)>,
        removed: Vec<PropertyStackId>,
    );
    /// Replaces the default properties and the given stacks with a single pass over the tree.
    fn replace_theme_properties(
        &mut self,
        defaults: Arc<DefaultProperties>,
        stacks: Vec<(PropertyStackId, PropertyStack)>,
    );
    /// Adds an overlay layer to the window containing `near` (or the first window).
    fn add_layer(&mut self, near: Option<WidgetId>, root: NewWidget<dyn Widget>, pos: Point);
    fn remove_layer(&mut self, root: WidgetId);
    fn reposition_layer(&mut self, root: WidgetId, pos: Point);
    /// Moves keyboard focus to `id` (in its window). Returns false if it can't be focused.
    fn focus(&mut self, id: WidgetId) -> bool;
    /// The focused widget of the window containing `near`.
    fn focused(&mut self, near: WidgetId) -> Option<WidgetId>;
}

impl WidgetTree for RenderRoot {
    fn has_widget(&mut self, id: WidgetId) -> bool {
        RenderRoot::has_widget(self, id)
    }

    fn widget(&mut self, id: WidgetId) -> Option<WidgetRef<'_, dyn Widget>> {
        RenderRoot::get_widget(self, id)
    }

    fn edit_widget(&mut self, id: WidgetId, f: WidgetEdit<'_>) {
        RenderRoot::edit_widget(self, id, f);
    }

    fn edit_widget_deferred(&mut self, id: WidgetId, f: WidgetEdit<'_>) {
        RenderRoot::edit_widget_deferred(self, id, f);
    }

    fn flush(&mut self) {
        RenderRoot::run_pending_passes(self);
    }

    fn update_property_stacks(
        &mut self,
        added: Vec<(PropertyStackId, PropertyStack)>,
        removed: Vec<PropertyStackId>,
    ) {
        RenderRoot::update_property_stacks(self, added, removed);
    }

    fn replace_theme_properties(
        &mut self,
        defaults: Arc<DefaultProperties>,
        stacks: Vec<(PropertyStackId, PropertyStack)>,
    ) {
        RenderRoot::replace_theme_properties(self, defaults, stacks);
    }

    fn add_layer(&mut self, _near: Option<WidgetId>, root: NewWidget<dyn Widget>, pos: Point) {
        LAYERS.with(|l| l.borrow_mut().push(root.id()));
        RenderRoot::add_layer(self, root, pos);
    }

    fn remove_layer(&mut self, root: WidgetId) {
        LAYERS.with(|l| l.borrow_mut().retain(|id| *id != root));
        if RenderRoot::has_widget(self, root) {
            RenderRoot::remove_layer(self, root);
        }
    }

    fn reposition_layer(&mut self, root: WidgetId, pos: Point) {
        if RenderRoot::has_widget(self, root) {
            RenderRoot::reposition_layer(self, root, pos);
        }
    }

    fn focus(&mut self, id: WidgetId) -> bool {
        // The widget itself if it takes focus, else the first descendant that does (e.g. a
        // text input's inner text area).
        fn first_focusable(widget: masonry::core::WidgetRef<'_, dyn Widget>) -> Option<WidgetId> {
            let ctx = widget.ctx();
            if ctx.is_stashed() || ctx.is_disabled() {
                return None;
            }
            if ctx.accepts_focus() {
                return Some(widget.id());
            }
            widget.children().into_iter().find_map(first_focusable)
        }
        let target = RenderRoot::get_widget(self, id).and_then(first_focusable);
        target.is_some_and(|target| self.focus_on(Some(target)))
    }

    fn focused(&mut self, _near: WidgetId) -> Option<WidgetId> {
        self.focused_widget()
    }
}

/// Access to the render roots of all open windows.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub trait RootSet {
    fn len(&self) -> usize;
    fn root(&mut self, index: usize) -> &mut RenderRoot;
}

impl RootSet for Vec<&mut RenderRoot> {
    fn len(&self) -> usize {
        Vec::len(self)
    }

    fn root(&mut self, index: usize) -> &mut RenderRoot {
        self[index]
    }
}

/// A [`WidgetTree`] spanning several windows.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct MultiTree<S>(pub S);

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
impl<S: RootSet> MultiTree<S> {
    fn find(&mut self, id: WidgetId) -> Option<usize> {
        (0..self.0.len()).find(|&i| self.0.root(i).has_widget(id))
    }
}

impl<S: RootSet> WidgetTree for MultiTree<S> {
    fn has_widget(&mut self, id: WidgetId) -> bool {
        self.find(id).is_some()
    }

    fn widget(&mut self, id: WidgetId) -> Option<WidgetRef<'_, dyn Widget>> {
        let index = self.find(id)?;
        self.0.root(index).get_widget(id)
    }

    fn edit_widget(&mut self, id: WidgetId, f: WidgetEdit<'_>) {
        if let Some(index) = self.find(id) {
            self.0.root(index).edit_widget(id, f);
        }
    }

    fn edit_widget_deferred(&mut self, id: WidgetId, f: WidgetEdit<'_>) {
        if let Some(index) = self.find(id) {
            self.0.root(index).edit_widget_deferred(id, f);
        }
    }

    fn flush(&mut self) {
        for i in 0..self.0.len() {
            self.0.root(i).run_pending_passes();
        }
    }

    fn update_property_stacks(
        &mut self,
        added: Vec<(PropertyStackId, PropertyStack)>,
        removed: Vec<PropertyStackId>,
    ) {
        for i in 0..self.0.len() {
            self.0
                .root(i)
                .update_property_stacks(added.clone(), removed.clone());
        }
    }

    fn replace_theme_properties(
        &mut self,
        defaults: Arc<DefaultProperties>,
        stacks: Vec<(PropertyStackId, PropertyStack)>,
    ) {
        for i in 0..self.0.len() {
            self.0
                .root(i)
                .replace_theme_properties(defaults.clone(), stacks.clone());
        }
    }

    fn add_layer(&mut self, near: Option<WidgetId>, root: NewWidget<dyn Widget>, pos: Point) {
        let index = near.and_then(|id| self.find(id)).unwrap_or(0);
        if index < self.0.len() {
            WidgetTree::add_layer(self.0.root(index), None, root, pos);
        }
    }

    fn remove_layer(&mut self, root: WidgetId) {
        if let Some(index) = self.find(root) {
            WidgetTree::remove_layer(self.0.root(index), root);
        } else {
            LAYERS.with(|l| l.borrow_mut().retain(|id| *id != root));
        }
    }

    fn reposition_layer(&mut self, root: WidgetId, pos: Point) {
        if let Some(index) = self.find(root) {
            WidgetTree::reposition_layer(self.0.root(index), root, pos);
        }
    }

    fn focus(&mut self, id: WidgetId) -> bool {
        self.find(id)
            .is_some_and(|index| WidgetTree::focus(self.0.root(index), id))
    }

    fn focused(&mut self, near: WidgetId) -> Option<WidgetId> {
        let index = self.find(near)?;
        self.0.root(index).focused_widget()
    }
}

/// Runs `f` once the widget `id` exists: also when it's only about to be inserted by
/// operations queued after this one (e.g. by `dynamic`).
pub(crate) fn queue_when_exists(id: WidgetId, f: impl FnOnce(&mut dyn WidgetTree) + 'static) {
    type TreeOp = Box<dyn FnOnce(&mut dyn WidgetTree)>;
    fn attempt(id: WidgetId, tries: u8, f: TreeOp) {
        queue_tree_op(move |tree| {
            if tree.has_widget(id) {
                f(tree);
            } else if tries > 0 {
                attempt(id, tries - 1, f);
            }
        });
    }
    attempt(id, 3, Box::new(f));
}

/// Moves keyboard focus to the widget `id` (or the first focusable widget inside it).
pub(crate) fn queue_focus(id: WidgetId) {
    queue_when_exists(id, move |tree| {
        tree.focus(id);
    });
}

/// Root ids of the overlay layers currently shown (bottom to top).
#[cfg_attr(not(feature = "testing"), allow(dead_code))]
pub fn overlay_layers() -> Vec<WidgetId> {
    LAYERS.with(|l| l.borrow().clone())
}

/// Queues a mutation of the widget `id`. Skipped if the widget no longer exists.
pub fn queue_edit<W: Widget + FromDynWidget + ?Sized>(
    id: WidgetId,
    f: impl FnOnce(WidgetMut<'_, W>) + 'static,
) {
    let op: WidgetEdit<'static> = Box::new(move |mut widget| f(widget.downcast::<W>()));
    OPS.with(|ops| ops.borrow_mut().push(Op::Widget(id, op)));
}

/// Queues an operation on the whole tree (property stacks, default properties, …).
pub fn queue_tree_op(f: impl FnOnce(&mut dyn WidgetTree) + 'static) {
    OPS.with(|ops| ops.borrow_mut().push(Op::Tree(Box::new(f))));
}

/// Applies all queued widget ops.
pub fn apply_ops(tree: &mut dyn WidgetTree) {
    loop {
        let ops = OPS.with(|ops| std::mem::take(&mut *ops.borrow_mut()));
        if ops.is_empty() {
            break;
        }
        // Edits are applied one after the other and the tree is brought up to date once at the
        // end: updating after each edit meant a layout pass per edit. A widget created by an
        // earlier edit is only known after the passes ran, so flush when one is missing.
        // A widget edited twice without a pass in between would see children the first edit added
        // as unregistered (and fail to remove them), so it flushes before the second edit.
        let mut dirty = false;
        let mut edited: Vec<WidgetId> = Vec::new();
        for op in ops {
            match op {
                Op::Widget(id, f) => {
                    if dirty && (!tree.has_widget(id) || edited.contains(&id)) {
                        tree.flush();
                        dirty = false;
                        edited.clear();
                    }
                    if tree.has_widget(id) {
                        tree.edit_widget_deferred(id, f);
                        edited.push(id);
                        dirty = true;
                    }
                }
                Op::Tree(f) => {
                    if dirty {
                        tree.flush();
                        dirty = false;
                        edited.clear();
                    }
                    f(tree);
                }
            }
        }
        if dirty {
            tree.flush();
        }
    }
}

pub fn has_pending_ops() -> bool {
    OPS.with(|ops| !ops.borrow().is_empty())
}

/// Registers a handler for actions emitted by widget `id`.
/// It is removed when the current owner is disposed.
pub fn on_action(id: WidgetId, mut handler: impl FnMut(&dyn AnyDebug) + 'static) {
    // Handlers run inside their component's owner, so `use_context` works in them and
    // anything they create is cleaned up with the component.
    let owner = Owner::current();
    let handler: ActionHandler = Rc::new(RefCell::new(move |action: &dyn AnyDebug| match owner {
        Some(owner) if !owner.is_disposed() => owner.with(|| handler(action)),
        _ => handler(action),
    }));
    let registered = handler.clone();
    HANDLERS.with(|h| h.borrow_mut().entry(id).or_default().push(handler));
    on_cleanup(move || {
        HANDLERS.with(|h| {
            let mut handlers = h.borrow_mut();
            if let Some(list) = handlers.get_mut(&id) {
                list.retain(|h| !Rc::ptr_eq(h, &registered));
                if list.is_empty() {
                    handlers.remove(&id);
                }
            }
        });
    });
}

/// Typed convenience wrapper around [`on_action`].
pub fn on_typed_action<A: AnyDebug>(id: WidgetId, mut handler: impl FnMut(&A) + 'static) {
    on_action(id, move |action| {
        if let Some(action) = action.downcast_ref::<A>() {
            handler(action);
        }
    });
}

/// Registers a handler that gets direct access to the widget tree. Needed for widgets
/// whose protocol requires an immediate answer (e.g. `VirtualScroll`). One per widget.
pub fn on_action_with_tree(
    id: WidgetId,
    handler: impl FnMut(&dyn AnyDebug, &mut dyn WidgetTree) + 'static,
) {
    let handler: TreeActionHandler = Rc::new(RefCell::new(handler));
    TREE_HANDLERS.with(|h| h.borrow_mut().insert(id, handler));
    on_cleanup(move || {
        TREE_HANDLERS.with(|h| h.borrow_mut().remove(&id));
    });
}

/// Routes a widget action to its handlers. Signal writes inside handlers are batched.
pub fn dispatch_action(id: WidgetId, action: &dyn AnyDebug, tree: &mut dyn WidgetTree) {
    let handlers = HANDLERS.with(|h| h.borrow().get(&id).cloned());
    let tree_handler = TREE_HANDLERS.with(|h| h.borrow().get(&id).cloned());
    batch(|| {
        for handler in handlers.into_iter().flatten() {
            (handler.borrow_mut())(action);
        }
        if let Some(handler) = tree_handler {
            // Pending ops must land first: the handler expects an up-to-date tree.
            apply_ops(tree);
            (handler.borrow_mut())(action, tree);
        }
    });
}

/// Runs `compute` in an effect. The first value is returned (to initialize the widget),
/// every later value is passed to `update` (which usually queues a widget op).
pub fn bind<T: 'static>(compute: impl Fn() -> T + 'static, update: impl Fn(T) + 'static) -> T {
    let initial = Rc::new(Cell::new(None));
    let slot = initial.clone();
    let mut first = true;
    Effect::new(move || {
        let value = compute();
        if first {
            first = false;
            slot.set(Some(value));
        } else {
            update(value);
        }
    });
    initial
        .take()
        .expect("effect runs synchronously on creation")
}

/// A widget id that is known only after the widget was created, but is needed by
/// reactive updates set up before that.
#[derive(Clone, Default)]
pub struct LazyId(Rc<Cell<Option<WidgetId>>>);

impl LazyId {
    /// An id that isn't known yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the widget's id once it exists.
    pub fn set(&self, id: WidgetId) {
        self.0.set(Some(id));
    }

    /// The id, if already set.
    pub fn get(&self) -> Option<WidgetId> {
        self.0.get()
    }
}

/// [`bind`] + [`queue_edit`]: computes a value reactively; later values are applied to
/// widget `id` (once known) with `apply`.
pub fn bind_widget<W, T>(
    id: &LazyId,
    compute: impl Fn() -> T + 'static,
    apply: impl Fn(&mut WidgetMut<'_, W>, T) + 'static,
) -> T
where
    W: Widget + FromDynWidget + ?Sized,
    T: 'static,
{
    let id = id.clone();
    let apply = Rc::new(apply);
    bind(compute, move |value| {
        if let Some(id) = id.get() {
            let apply = apply.clone();
            queue_edit::<W>(id, move |mut w| apply(&mut w, value));
        }
    })
}
