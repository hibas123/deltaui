//! Glue between the reactive graph and Masonry's widget tree.
//!
//! Effects never touch the widget tree directly. They queue *widget ops*, which the app
//! driver applies to the [`RenderRoot`] after each event. Widget actions are routed to
//! handlers registered per [`WidgetId`].

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use masonry::app::RenderRoot;
use masonry::core::{FromDynWidget, Widget, WidgetId, WidgetMut};
use anymore::AnyDebug;
use nativegui_reactive::{Effect, batch, on_cleanup};

type WidgetOp = (WidgetId, Box<dyn FnOnce(WidgetMut<'_, dyn Widget>)>);
type ActionHandler = Rc<RefCell<dyn FnMut(&dyn AnyDebug)>>;

thread_local! {
    static OPS: RefCell<Vec<WidgetOp>> = const { RefCell::new(Vec::new()) };
    static HANDLERS: RefCell<HashMap<WidgetId, Vec<ActionHandler>>> = RefCell::new(HashMap::new());
}

/// Something that holds a widget tree: Masonry's [`RenderRoot`], or a test harness.
pub trait WidgetTree {
    fn has_widget(&self, id: WidgetId) -> bool;
    fn edit_widget(&mut self, id: WidgetId, f: Box<dyn FnOnce(WidgetMut<'_, dyn Widget>) + '_>);
}

impl WidgetTree for RenderRoot {
    fn has_widget(&self, id: WidgetId) -> bool {
        RenderRoot::has_widget(self, id)
    }

    fn edit_widget(&mut self, id: WidgetId, f: Box<dyn FnOnce(WidgetMut<'_, dyn Widget>) + '_>) {
        RenderRoot::edit_widget(self, id, f);
    }
}

/// Queues a mutation of the widget `id`. Skipped if the widget no longer exists.
pub fn queue_edit<W: Widget + FromDynWidget + ?Sized>(
    id: WidgetId,
    f: impl FnOnce(WidgetMut<'_, W>) + 'static,
) {
    let op: Box<dyn FnOnce(WidgetMut<'_, dyn Widget>)> =
        Box::new(move |mut widget| f(widget.downcast::<W>()));
    OPS.with(|ops| ops.borrow_mut().push((id, op)));
}

/// Applies all queued widget ops.
pub fn apply_ops(tree: &mut impl WidgetTree) {
    loop {
        let ops = OPS.with(|ops| std::mem::take(&mut *ops.borrow_mut()));
        if ops.is_empty() {
            break;
        }
        for (id, op) in ops {
            if tree.has_widget(id) {
                tree.edit_widget(id, op);
            }
        }
    }
}

pub fn has_pending_ops() -> bool {
    OPS.with(|ops| !ops.borrow().is_empty())
}

/// Registers a handler for actions emitted by widget `id`.
/// It is removed when the current owner is disposed.
pub fn on_action(id: WidgetId, handler: impl FnMut(&dyn AnyDebug) + 'static) {
    let handler: ActionHandler = Rc::new(RefCell::new(handler));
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

/// Routes a widget action to its handlers. Signal writes inside handlers are batched.
pub fn dispatch_action(id: WidgetId, action: &dyn AnyDebug) {
    let handlers = HANDLERS.with(|h| h.borrow().get(&id).cloned());
    if let Some(handlers) = handlers {
        batch(|| {
            for handler in handlers {
                (handler.borrow_mut())(action);
            }
        });
    }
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
    initial.take().expect("effect runs synchronously on creation")
}
