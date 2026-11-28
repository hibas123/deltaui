//! Drag and drop inside the app, with typed payloads.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # #[derive(Clone)] struct Item { id: u32, title: String }
//! # type ItemId = u32;
//! # fn row_view(item: Item) -> impl View { text(item.title) }
//! # fn trash_view() -> impl View { text("Trash") }
//! # fn main() { let _ = {
//! # let item = Item { id: 1, title: "Notes".into() };
//! # let delete = |id: ItemId| {};
//! // Source: what is dragged, and (optionally) what follows the pointer.
//! let (id, title) = (item.id, item.title.clone());
//! let source = row_view(item)
//!     .draggable(move || id)
//!     .drag_preview(move || text(title.clone()));
//!
//! // Target: accepts payloads of one type; `over` tells whether a drag hovers it.
//! let over = signal(false);
//! let target = trash_view()
//!     .drop_target(move |id: ItemId| delete(id))
//!     .drag_over(over)
//!     .style(move |s| s.when(over.get(), |s| s.background(theme().danger)));
//! # }; }
//! ```

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui_reactive::{Owner, Signal, batch, on_cleanup, spawn_detached};
use kurbo::{Point, Vec2};
use taffy::NodeId;

use crate::tree::{WinId, with_tree};
use crate::view::{AnyView, Element, View, ViewExt};
use crate::widgets::{DragEvent, DragPhase};

/// Where the preview sits relative to the pointer.
const PREVIEW_OFFSET: Vec2 = Vec2::new(12.0, 12.0);

type Payload = Rc<dyn Any>;
type DropHandler = Rc<dyn Fn(&dyn Any)>;

struct ActiveDrag {
    /// Tells one drag from the next.
    id: u64,
    /// The view it started on.
    source: NodeId,
    payload: Payload,
    type_id: TypeId,
    win: Option<WinId>,
    preview: Option<(Owner, NodeId)>,
}

struct Target {
    node: NodeId,
    type_id: TypeId,
    on_drop: DropHandler,
    over: Signal<bool>,
}

thread_local! {
    static DRAG: RefCell<Option<ActiveDrag>> = const { RefCell::new(None) };
    static TARGETS: RefCell<Vec<Rc<Target>>> = const { RefCell::new(Vec::new()) };
    static DRAGGING: RefCell<Option<Signal<bool>>> = const { RefCell::new(None) };
    static NEXT_DRAG: Cell<u64> = const { Cell::new(0) };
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

/// What is being dragged inside the app, if it is a `T`. Reactive. With it, drop zones can
/// show only for drags they can take, and know what is coming.
pub fn dragged<T: Clone + 'static>() -> Option<T> {
    if !is_dragging() {
        return None;
    }
    DRAG.with(|d| d.borrow().as_ref()?.payload.downcast_ref::<T>().cloned())
}

/// The view the active drag started on. It keeps the pointer while it is hidden, as when
/// the drag makes another tab show.
pub(crate) fn source() -> Option<NodeId> {
    DRAG.with(|d| d.borrow().as_ref().map(|d| d.source))
}

/// The id of the active drag, if it started on `node`.
fn started_on(node: NodeId) -> Option<u64> {
    DRAG.with(|d| {
        let d = d.borrow();
        d.as_ref().filter(|d| d.source == node).map(|d| d.id)
    })
}

/// The drop target under `pos` that accepts `type_id` (the innermost, if they nest).
fn target_at(pos: Point, type_id: TypeId) -> Option<Rc<Target>> {
    let targets: Vec<Rc<Target>> = TARGETS.with(|t| t.borrow().clone());
    with_tree(|t| {
        targets
            .into_iter()
            .filter(|x| x.type_id == type_id)
            .filter_map(|x| {
                if !t.exists(x.node) || !t.visible(x.node) || t.is_disabled(x.node) {
                    return None;
                }
                let rect = t.rect_of(x.node);
                rect.contains(pos).then(|| (rect.area(), x))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, x)| x)
    })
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

fn start(
    source: NodeId,
    win: Option<WinId>,
    payload: Payload,
    type_id: TypeId,
    preview: Option<Rc<dyn Fn() -> AnyView>>,
    at: Point,
) {
    let preview = preview.and_then(|make| {
        let win = win?;
        let owner = Owner::new_root();
        let element = owner.with(|| make().build());
        let p = at + PREVIEW_OFFSET;
        with_tree(|t| t.add_layer(win, element.id, (p.x as f32, p.y as f32)));
        Some((owner, element.id))
    });
    let id = NEXT_DRAG.with(|n| n.replace(n.get() + 1));
    DRAG.with(|d| {
        *d.borrow_mut() = Some(ActiveDrag {
            id,
            source,
            payload,
            type_id,
            win,
            preview,
        })
    });
    dragging_signal().set(true);
}

fn moved(at: Point) {
    let Some((type_id, preview)) = DRAG.with(|d| {
        let d = d.borrow();
        let d = d.as_ref()?;
        Some((d.type_id, d.preview.as_ref().map(|(_, n)| *n)))
    }) else {
        return;
    };
    if let Some(node) = preview {
        let p = at + PREVIEW_OFFSET;
        with_tree(|t| {
            if t.exists(node) {
                t.move_layer(node, (p.x as f32, p.y as f32));
            }
        });
    }
    let hovered = target_at(at, type_id);
    set_hovered(hovered.as_ref());
}

fn finish(at: Option<Point>) {
    let Some(drag) = DRAG.with(|d| d.borrow_mut().take()) else {
        return;
    };
    if let Some((owner, node)) = &drag.preview {
        with_tree(|t| {
            if t.exists(*node) {
                t.remove_layer(*node);
            }
        });
        owner.dispose();
    }
    let _ = drag.win;
    // The target is found while everything still stands, and effects of the drag's end wait
    // for the drop: a drop zone that is only there during a drag gets it.
    let target = at.and_then(|at| target_at(at, drag.type_id));
    set_hovered(None);
    batch(|| {
        dragging_signal().set(false);
        if let Some(target) = target {
            (target.on_drop)(&*drag.payload);
        }
    });
}

// --- MARK: Views

/// A view that can be dragged; see [`ViewExt::draggable`].
pub struct Draggable<V, T> {
    inner: V,
    payload: Rc<dyn Fn() -> T>,
    preview: Option<Rc<dyn Fn() -> AnyView>>,
    mods: crate::view::Mods,
}

impl<V, T> Draggable<V, T> {
    /// What follows the pointer while dragging (default: nothing).
    pub fn drag_preview<P: View>(mut self, preview: impl Fn() -> P + 'static) -> Self {
        self.preview = Some(Rc::new(move || preview().into_any()));
        self
    }
}

impl<V: View, T: 'static> crate::view::Widget for Draggable<V, T> {
    fn build_node(self) -> Element {
        let (payload, preview) = (self.payload, self.preview);
        let win = crate::window::current_win_lazy();
        let node = Rc::new(Cell::new(None));
        let own = node.clone();
        let element = crate::widgets::Gestures::new(self.inner)
            .drag_through()
            .on_drag(move |d: DragEvent| match d.phase {
                DragPhase::Start => {
                    if let Some(source) = own.get() {
                        start(
                            source,
                            win(),
                            Rc::new(payload()),
                            TypeId::of::<T>(),
                            preview.clone(),
                            d.window_position,
                        );
                    }
                }
                DragPhase::Move => moved(d.window_position),
                DragPhase::End => finish(Some(d.window_position)),
                DragPhase::Cancel => finish(None),
            })
            .build();
        let source = element.id;
        node.set(Some(source));
        // A source that goes away in the middle of its drag gets no release: the drag ends
        // with it.
        on_cleanup(move || {
            if let Some(id) = started_on(source) {
                // Afterwards, as views may be in the middle of changing.
                spawn_detached(async move {
                    if started_on(source) == Some(id) {
                        finish(None);
                    }
                });
            }
        });
        element
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[V: View, T: 'static] Draggable<V, T>);

/// A view that accepts dropped payloads of type `T`; see [`ViewExt::drop_target`].
pub struct DropTarget<V, T> {
    inner: V,
    on_drop: Rc<dyn Fn(T)>,
    over: Option<Signal<bool>>,
    mods: crate::view::Mods,
}

impl<V, T> DropTarget<V, T> {
    /// Keeps `over` set to `true` while a matching drag hovers this target.
    pub fn drag_over(mut self, over: Signal<bool>) -> Self {
        self.over = Some(over);
        self
    }
}

impl<V: View, T: Clone + 'static> crate::view::Widget for DropTarget<V, T> {
    fn build_node(self) -> Element {
        let element = self.inner.build();
        let on_drop = self.on_drop;
        let target = Rc::new(Target {
            node: element.id,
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

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[V: View, T: Clone + 'static] DropTarget<V, T>);

pub(crate) fn draggable<V, T>(inner: V, payload: impl Fn() -> T + 'static) -> Draggable<V, T> {
    Draggable {
        mods: Default::default(),
        inner,
        payload: Rc::new(payload),
        preview: None,
    }
}

pub(crate) fn drop_target<V, T: 'static>(
    inner: V,
    on_drop: impl FnMut(T) + 'static,
) -> DropTarget<V, T> {
    let on_drop = crate::util::shared1(on_drop);
    DropTarget {
        mods: Default::default(),
        inner,
        on_drop,
        over: None,
    }
}
