//! Overlays: modal dialogs and popovers, rendered in their own layer above the app.

use std::any::TypeId;
use std::cell::Cell;
use std::rc::Rc;

use masonry::accesskit::{Node, Role};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, ChildrenIds, EventCtx, Layer, LayoutCtx, MeasureCtx, NewWidget, PaintCtx,
    PointerButtonEvent, PointerEvent, PropertiesMut, PropertiesRef, PropertySet, RegisterCtx,
    TextEvent, UpdateCtx, Widget, WidgetId, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Rect, Size};
use masonry::layout::{Dim, LayoutSize, LenReq, Length, SizeDef};
use masonry::properties::{Background, Dimensions};
use nativegui_reactive::{Effect, Owner, Signal, untrack};

use crate::bridge;
use crate::view::{Element, View};
use crate::widgets::empty;

/// Emitted by overlay widgets when the user dismisses them (click outside, Escape).
#[derive(Debug)]
pub struct Dismissed;

// --- MARK: Backdrop widget

/// Fills the window, dims it and centers its child. Clicking the backdrop itself (not the
/// child) or pressing Escape emits [`Dismissed`].
struct Backdrop {
    child: WidgetPod<dyn Widget>,
}

impl Widget for Backdrop {
    type Action = Dismissed;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        if let PointerEvent::Down(_) = event
            && ctx.target() == ctx.widget_id()
        {
            ctx.submit_action::<Dismissed>(Dismissed);
            ctx.set_handled();
        }
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        if let TextEvent::Keyboard(key) = event
            && key.state == KeyState::Down
            && key.key == Key::Named(NamedKey::Escape)
        {
            ctx.submit_action::<Dismissed>(Dismissed);
            ctx.set_handled();
        }
    }

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.child);
    }

    fn property_changed(&mut self, _: &mut UpdateCtx<'_>, _: TypeId) {}

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let context_size = LayoutSize::maybe(axis.cross(), cross_length);
        ctx.compute_length(
            &mut self.child,
            len_req.into(),
            context_size,
            axis,
            cross_length,
        )
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        // Content-sized, but never larger than the window.
        let preferred = ctx.compute_size(&mut self.child, SizeDef::MAX, size.into());
        let child_size = if preferred.width > size.width || preferred.height > size.height {
            ctx.compute_size(&mut self.child, SizeDef::fit(size), size.into())
        } else {
            preferred
        };
        ctx.run_layout(&mut self.child, child_size);
        let origin = ((size - child_size).to_vec2() * 0.5).to_point();
        ctx.place_child(&mut self.child, origin);
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accessibility_role(&self) -> Role {
        Role::Dialog
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        node.set_modal();
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.child.id()])
    }
}

// --- MARK: Popover widget

/// A floating panel; a pointer press outside of it (and outside its anchor) emits [`Dismissed`].
struct PopoverLayer {
    child: WidgetPod<dyn Widget>,
    /// Window-space rect of the anchor; presses there are left to the anchor itself.
    anchor: Rect,
}

impl Widget for PopoverLayer {
    type Action = Dismissed;

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        if let TextEvent::Keyboard(key) = event
            && key.state == KeyState::Down
            && key.key == Key::Named(NamedKey::Escape)
        {
            ctx.submit_action::<Dismissed>(Dismissed);
            ctx.set_handled();
        }
    }

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.child);
    }

    fn property_changed(&mut self, _: &mut UpdateCtx<'_>, _: TypeId) {}

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let context_size = LayoutSize::maybe(axis.cross(), cross_length);
        ctx.compute_length(
            &mut self.child,
            len_req.into(),
            context_size,
            axis,
            cross_length,
        )
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        ctx.run_layout(&mut self.child, size);
        ctx.place_child(&mut self.child, Point::ORIGIN);
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accessibility_role(&self) -> Role {
        Role::Dialog
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.child.id()])
    }

    fn as_layer(&mut self) -> Option<&mut dyn Layer> {
        Some(self)
    }
}

impl Layer for PopoverLayer {
    fn capture_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        if let PointerEvent::Down(PointerButtonEvent { state, .. }) = event {
            // Both in logical window coordinates (the anchor rect is logical too).
            let local = ctx.local_position(state.position);
            let window_pos = ctx.window_transform() * local;
            if !ctx.border_box().contains(local) && !self.anchor.contains(window_pos) {
                ctx.submit_action::<Dismissed>(Dismissed);
            }
        }
    }
}

// --- MARK: Views

type LayerSlot = Rc<Cell<Option<WidgetId>>>;

fn remove_layer(slot: &LayerSlot) {
    let slot = slot.clone();
    bridge::queue_tree_op(move |tree| {
        if let Some(id) = slot.take() {
            tree.remove_layer(id);
        }
    });
}

/// Shared logic: show `content` in a layer while `open` is true. `make_root` wraps the
/// content into the layer's root widget and picks its position (it may inspect the tree).
fn layer_view(
    open: Signal<bool>,
    make_root: impl Fn(Element, &mut dyn bridge::WidgetTree) -> Option<(NewWidget<dyn Widget>, Point)>
    + 'static,
    content: Rc<dyn Fn() -> Element>,
) -> Element {
    let parent = Owner::current();
    // Overlays open in the window of the component that created them.
    let window_root = crate::window::current_window_root();
    let current: Rc<Cell<Option<(Owner, LayerSlot)>>> = Rc::default();
    let make_root = Rc::new(make_root);
    let on_close = current.clone();
    nativegui_reactive::on_cleanup(move || {
        if let Some((owner, slot)) = on_close.take() {
            owner.dispose();
            remove_layer(&slot);
        }
    });
    Effect::new(move || {
        let is_open = open.get();
        untrack(|| {
            if let Some((owner, slot)) = current.take() {
                owner.dispose();
                remove_layer(&slot);
            }
            if !is_open {
                return;
            }
            let owner = match parent {
                Some(p) if !p.is_disposed() => p.with(Owner::new),
                _ => Owner::new_root(),
            };
            let element = owner.with(|| content());
            let slot: LayerSlot = Rc::default();
            let (make_root, op_slot) = (make_root.clone(), slot.clone());
            let element = Cell::new(Some(element));
            let window_root = window_root.clone();
            bridge::queue_tree_op(move |tree| {
                if owner.is_disposed() {
                    return;
                }
                let Some(element) = element.take() else {
                    return;
                };
                let Some((root, pos)) = make_root(element, tree) else {
                    return;
                };
                let id = root.id();
                owner.with(|| {
                    bridge::on_typed_action::<Dismissed>(id, move |_| open.set(false));
                });
                op_slot.set(Some(id));
                tree.add_layer(window_root.as_ref().and_then(|w| w.get()), root, pos);
            });
            current.set(Some((owner, slot)));
        });
    });
    empty()
}

/// A modal dialog shown above the app while `open` is true. Clicking outside of it or
/// pressing Escape closes it (sets `open` to false).
///
/// ```ignore
/// modal(show_dialog, move || card((text("Delete?"), button("Yes").on_click(...))))
/// ```
pub fn modal<V: View>(open: Signal<bool>, content: impl Fn() -> V + 'static) -> Element {
    layer_view(
        open,
        |element, _tree| {
            let theme_dim = if crate::theme::theme_with(|t| t.is_dark) {
                0.55
            } else {
                0.35
            };
            let backdrop = NewWidget::new(Backdrop {
                child: element.widget.to_pod(),
            })
            .with_props(
                PropertySet::new()
                    .with(Background::Color(
                        masonry::peniko::Color::BLACK.with_alpha(theme_dim),
                    ))
                    .with(Dimensions::new(Dim::Stretch, Dim::Stretch)),
            );
            Some((backdrop.erased(), Point::ORIGIN))
        },
        Rc::new(move || content().build()),
    )
}

/// A floating panel anchored below `anchor` while `open` is true. Clicking elsewhere or
/// pressing Escape closes it.
///
/// ```ignore
/// let open = signal(false);
/// let menu = button("Menu").on_click(move || open.update(|o| *o = !*o)).build();
/// let anchor = menu.id();
/// column((menu, popover(open, anchor, || column((button("Copy"), button("Paste"))))))
/// ```
pub fn popover<V: View>(
    open: Signal<bool>,
    anchor: WidgetId,
    content: impl Fn() -> V + 'static,
) -> Element {
    layer_view(
        open,
        move |element, tree| {
            let anchor_rect = {
                let widget = tree.widget(anchor)?;
                widget
                    .ctx()
                    .window_transform()
                    .transform_rect_bbox(widget.ctx().border_box())
            };
            let layer = NewWidget::new(PopoverLayer {
                child: element.widget.to_pod(),
                anchor: anchor_rect,
            });
            Some((
                layer.erased(),
                Point::new(anchor_rect.x0, anchor_rect.y1 + 4.0),
            ))
        },
        Rc::new(move || content().build()),
    )
}
