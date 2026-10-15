//! Drag and drop inside the app, with typed payloads.
//!
//! ```ignore
//! // Source: what is dragged, and (optionally) what follows the pointer.
//! row_view(item).draggable(move || item.id).drag_preview(move || text(item.title.clone()))
//!
//! // Target: accepts payloads of one type; `over` tells whether a drag hovers it.
//! let over = signal(false);
//! trash_view()
//!     .drop_target(move |id: ItemId| delete(id))
//!     .drag_over(over)
//!     .style(move |s| s.when(over.get(), |s| s.background(theme().danger)))
//! ```

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::rc::Rc;

use masonry::core::{NewWidget, WidgetId};
use masonry::kurbo::{Point, Vec2};
use nativegui_reactive::{Owner, Signal, batch, on_cleanup};

use crate::bridge::{self, LazyId, WidgetTree};
use crate::view::{AnyView, Element, View, ViewExt};
use crate::widgets::{DragEvent, DragPhase};

/// Where the preview sits relative to the pointer.
const PREVIEW_OFFSET: Vec2 = Vec2::new(12.0, 12.0);

type Payload = Rc<dyn Any>;
type DropHandler = Rc<dyn Fn(&dyn Any)>;

struct ActiveDrag {
    payload: Payload,
    type_id: TypeId,
    preview: Option<(Owner, Rc<std::cell::Cell<Option<WidgetId>>>)>,
    window_root: Option<LazyId>,
}

struct Target {
    id: LazyId,
    type_id: TypeId,
    on_drop: DropHandler,
    over: Signal<bool>,
}

thread_local! {
    static DRAG: RefCell<Option<ActiveDrag>> = const { RefCell::new(None) };
    static TARGETS: RefCell<Vec<Rc<Target>>> = const { RefCell::new(Vec::new()) };
    static DRAGGING: RefCell<Option<Signal<bool>>> = const { RefCell::new(None) };
}

fn dragging_signal() -> Signal<bool> {
    DRAGGING.with(|d| {
        *d.borrow_mut()
            .get_or_insert_with(|| Owner::new_root().with(|| Signal::new(false)))
    })
}

/// `true` while an in-app drag is in progress (e.g. to reveal drop zones).
pub fn is_dragging() -> bool {
    dragging_signal().get()
}

/// The drop target under `pos` that accepts `type_id` (the innermost, if they nest).
fn target_at(tree: &mut dyn WidgetTree, pos: Point, type_id: TypeId) -> Option<Rc<Target>> {
    let targets: Vec<Rc<Target>> = TARGETS.with(|t| t.borrow().clone());
    targets
        .into_iter()
        .filter(|t| t.type_id == type_id)
        .filter_map(|t| {
            let widget = tree.widget(t.id.get()?)?;
            if widget.ctx().is_stashed() || widget.ctx().is_disabled() {
                return None;
            }
            let rect = widget
                .ctx()
                .window_transform()
                .transform_rect_bbox(widget.ctx().border_box());
            rect.contains(pos).then(|| (rect.area(), t))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, t)| t)
}

fn set_hovered(hovered: Option<&Rc<Target>>) {
    let targets: Vec<Rc<Target>> = TARGETS.with(|t| t.borrow().clone());
    batch(|| {
        for t in targets {
            let over = hovered.is_some_and(|h| Rc::ptr_eq(h, &t));
            if t.over.try_with_untracked(|o| *o) == Some(!over) {
                t.over.set(over);
            }
        }
    });
}

fn start(payload: Payload, type_id: TypeId, preview: Option<Rc<dyn Fn() -> AnyView>>, at: Point) {
    let window_root = crate::window::current_window_root();
    let preview = preview.map(|make| {
        let owner = Owner::new_root();
        let element = owner.with(|| make().build());
        let slot = Rc::new(std::cell::Cell::new(None));
        let (slot_op, near) = (slot.clone(), window_root.clone());
        let element = std::cell::Cell::new(Some(element));
        bridge::queue_tree_op(move |tree| {
            let Some(element) = element.take() else {
                return;
            };
            let widget: NewWidget<_> = element.widget;
            slot_op.set(Some(widget.id()));
            tree.add_layer(
                near.as_ref().and_then(|l| l.get()),
                widget,
                at + PREVIEW_OFFSET,
            );
        });
        (owner, slot)
    });
    DRAG.with(|d| {
        *d.borrow_mut() = Some(ActiveDrag {
            payload,
            type_id,
            preview,
            window_root,
        })
    });
    dragging_signal().set(true);
}

fn moved(at: Point) {
    let Some((type_id, preview)) = DRAG.with(|d| {
        let d = d.borrow();
        let d = d.as_ref()?;
        Some((d.type_id, d.preview.as_ref().map(|(_, slot)| slot.clone())))
    }) else {
        return;
    };
    bridge::queue_tree_op(move |tree| {
        if let Some(id) = preview.and_then(|slot| slot.get()) {
            tree.reposition_layer(id, at + PREVIEW_OFFSET);
        }
        let hovered = target_at(tree, at, type_id);
        set_hovered(hovered.as_ref());
    });
}

fn finish(at: Option<Point>) {
    let Some(drag) = DRAG.with(|d| d.borrow_mut().take()) else {
        return;
    };
    dragging_signal().set(false);
    let _ = &drag.window_root;
    bridge::queue_tree_op(move |tree| {
        if let Some((owner, slot)) = &drag.preview {
            if let Some(id) = slot.get() {
                tree.remove_layer(id);
            }
            owner.dispose();
        }
        let target = at.and_then(|at| target_at(tree, at, drag.type_id));
        set_hovered(None);
        if let Some(target) = target {
            batch(|| (target.on_drop)(&*drag.payload));
        }
    });
}

// --- MARK: Views

/// A view that can be dragged; see [`ViewExt::draggable`].
pub struct Draggable<V, T> {
    inner: V,
    payload: Rc<dyn Fn() -> T>,
    preview: Option<Rc<dyn Fn() -> AnyView>>,
}

impl<V, T> Draggable<V, T> {
    /// What follows the pointer while dragging (default: nothing).
    pub fn drag_preview<P: View>(mut self, preview: impl Fn() -> P + 'static) -> Self {
        self.preview = Some(Rc::new(move || preview().into_any()));
        self
    }
}

impl<V: View, T: 'static> View for Draggable<V, T> {
    fn build(self) -> Element {
        let (payload, preview) = (self.payload, self.preview);
        crate::widgets::Gestures::new(self.inner)
            .drag_through()
            .on_drag(move |d: DragEvent| match d.phase {
                DragPhase::Start => start(
                    Rc::new(payload()),
                    TypeId::of::<T>(),
                    preview.clone(),
                    d.window_position,
                ),
                DragPhase::Move => moved(d.window_position),
                DragPhase::End => finish(Some(d.window_position)),
                DragPhase::Cancel => finish(None),
            })
            .build()
    }
}

/// A view that accepts dropped payloads of type `T`; see [`ViewExt::drop_target`].
pub struct DropTarget<V, T> {
    inner: V,
    on_drop: Rc<dyn Fn(T)>,
    over: Option<Signal<bool>>,
}

impl<V, T> DropTarget<V, T> {
    /// Keeps `over` set to `true` while a matching drag hovers this target.
    pub fn drag_over(mut self, over: Signal<bool>) -> Self {
        self.over = Some(over);
        self
    }
}

impl<V: View, T: Clone + 'static> View for DropTarget<V, T> {
    fn build(self) -> Element {
        let element = self.inner.build();
        let id = LazyId::new();
        id.set(element.id());
        let on_drop = self.on_drop;
        let target = Rc::new(Target {
            id,
            type_id: TypeId::of::<T>(),
            on_drop: Rc::new(move |payload: &dyn Any| {
                if let Some(value) = payload.downcast_ref::<T>() {
                    on_drop(value.clone());
                }
            }),
            over: self.over.unwrap_or_else(|| Signal::new(false)),
        });
        TARGETS.with(|t| t.borrow_mut().push(target.clone()));
        on_cleanup(move || TARGETS.with(|t| t.borrow_mut().retain(|x| !Rc::ptr_eq(x, &target))));
        element
    }
}

pub(crate) fn draggable<V, T>(inner: V, payload: impl Fn() -> T + 'static) -> Draggable<V, T> {
    Draggable {
        inner,
        payload: Rc::new(payload),
        preview: None,
    }
}

pub(crate) fn drop_target<V, T>(inner: V, on_drop: impl Fn(T) + 'static) -> DropTarget<V, T> {
    DropTarget {
        inner,
        on_drop: Rc::new(on_drop),
        over: None,
    }
}
