//! Selecting text with a finger: a long press (or double tap) selects a word, two handles move
//! the ends of the selection, and a toolbar above it cuts, copies, pastes and selects all.
//!
//! The text area (Masonry) reports where the ends of the selection are
//! ([`TextAction::TouchSelection`]); this module shows the handles and the toolbar in layers
//! above the app and sends what they do back to the text area.

use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui_reactive::{Owner, Signal, effect, spawn_local, untrack};
use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, EventCtx, LayoutCtx, MeasureCtx, NewWidget, PaintCtx, PointerEvent,
    PropertiesMut, PropertiesRef, RegisterCtx, Update, UpdateCtx, Widget, WidgetId,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, BezPath, Circle, Point, Rect, Size, Vec2};
use masonry::layout::{LenReq, Length};
use masonry::widgets::{HandleEnd, TextAction, TextArea, TouchSelection};

use crate::bridge::{self, queue_edit};
use crate::theme::theme;
use crate::view::{AnyView, Element, View, ViewExt};
use crate::widgets::overlay::{FloatingLayer, LayerGroup, LayerRoot, Placement, Side, layer_view};
use crate::widgets::{
    InteractAction, InteractFlags, InteractState, InteractWidget, container, text, wrap,
};

/// Width and height of a handle, and the radius of its drop.
const HANDLE_W: f64 = 30.0;
const HANDLE_H: f64 = 36.0;
const HANDLE_R: f64 = 10.0;

// --- MARK: Handle widget

/// What a [`SelectionHandle`] reports while it's dragged (positions in window coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HandleDrag {
    /// The finger went down on the handle.
    Down(Point),
    /// The finger moved.
    Move(Point),
    /// The finger lifted.
    Up,
}

/// A drop shape under one end of the selection that can be dragged (touch text selection).
pub struct SelectionHandle;

impl Widget for SelectionHandle {
    type Action = HandleDrag;

    fn preserves_focus(&self) -> bool {
        true
    }

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        let window_point = |ctx: &EventCtx<'_>, p: masonry::dpi::PhysicalPosition<f64>| {
            ctx.window_transform() * ctx.local_position(p)
        };
        match event {
            PointerEvent::Down(e) => {
                ctx.capture_pointer();
                ctx.submit_action::<HandleDrag>(HandleDrag::Down(window_point(
                    ctx,
                    e.state.position,
                )));
                ctx.set_handled();
            }
            PointerEvent::Move(e) if ctx.is_active() => {
                ctx.submit_action::<HandleDrag>(HandleDrag::Move(window_point(
                    ctx,
                    e.current.position,
                )));
                ctx.set_handled();
            }
            PointerEvent::Up(_) | PointerEvent::Cancel(_) => {
                ctx.submit_action::<HandleDrag>(HandleDrag::Up);
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        if matches!(event, Update::WidgetAdded) {
            ctx.request_paint_only();
        }
    }

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn property_changed(&mut self, _: &mut UpdateCtx<'_>, _: TypeId) {}

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        _: LenReq,
        _: Option<Length>,
    ) -> Length {
        match axis {
            Axis::Horizontal => Length::const_px(HANDLE_W),
            Axis::Vertical => Length::const_px(HANDLE_H),
        }
    }

    fn layout(&mut self, _: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, _: Size) {}

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        let color = theme().accent;
        let center_x = ctx.content_box().width() / 2.0;
        let circle = Circle::new(Point::new(center_x, 6.0 + HANDLE_R), HANDLE_R);
        // The tip points at the selection's end.
        let mut tip = BezPath::new();
        tip.move_to(Point::new(center_x, 0.0));
        tip.line_to(Point::new(center_x - HANDLE_R * 0.8, 6.0 + HANDLE_R * 0.4));
        tip.line_to(Point::new(center_x + HANDLE_R * 0.8, 6.0 + HANDLE_R * 0.4));
        tip.close_path();
        painter.fill(tip, color).draw();
        painter.fill(circle, color).draw();
    }

    fn accessibility_role(&self) -> Role {
        Role::Slider
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[])
    }
}

// --- MARK: Controller

/// What the touch selection UI can do to the field it belongs to. An operation that is `None`
/// isn't offered (a password can't be copied, static text can't be pasted into).
#[derive(Clone)]
pub(crate) struct Ops {
    /// Starts dragging the given end of the selection.
    pub begin_drag: Rc<dyn Fn(HandleEnd)>,
    /// Moves the dragged end to a window position.
    pub drag: Rc<dyn Fn(Point)>,
    /// Shows or hides the toolbar (a tap on the caret's handle).
    pub toggle_menu: Rc<dyn Fn()>,
    pub select_all: Rc<dyn Fn()>,
    pub copy: Option<Rc<dyn Fn()>>,
    pub cut: Option<Rc<dyn Fn()>>,
    pub paste: Option<Rc<dyn Fn(String)>>,
}

/// The touch selection UI of an editable Masonry text area.
pub(crate) fn attach(area: WidgetId) {
    let selection = text_area_selection(area);
    attach_ops(
        selection,
        Ops {
            begin_drag: Rc::new(move |end| {
                queue_edit::<TextArea<true>>(area, move |mut a| {
                    TextArea::touch_begin_handle_drag(&mut a, end)
                })
            }),
            drag: Rc::new(move |point| {
                queue_edit::<TextArea<true>>(area, move |mut a| {
                    TextArea::touch_drag_handle(&mut a, point)
                })
            }),
            toggle_menu: Rc::new(move || {
                queue_edit::<TextArea<true>>(area, |mut a| TextArea::touch_toggle_menu(&mut a))
            }),
            select_all: Rc::new(move || {
                queue_edit::<TextArea<true>>(area, |mut a| TextArea::touch_select_all(&mut a))
            }),
            copy: Some(Rc::new(move || {
                queue_edit::<TextArea<true>>(area, |mut a| {
                    TextArea::touch_copy(&mut a);
                    TextArea::touch_dismiss(&mut a);
                })
            })),
            cut: Some(Rc::new(move || {
                queue_edit::<TextArea<true>>(area, |mut a| TextArea::touch_cut(&mut a))
            })),
            paste: Some(Rc::new(move |text| {
                queue_edit::<TextArea<true>>(area, move |mut a| {
                    TextArea::touch_paste(&mut a, &text)
                })
            })),
        },
    );
}

/// The touch selection UI of a read-only (selectable) Masonry text area: copy and select all.
pub(crate) fn attach_read_only(area: WidgetId) {
    let selection = text_area_selection(area);
    attach_ops(
        selection,
        Ops {
            begin_drag: Rc::new(move |end| {
                queue_edit::<TextArea<false>>(area, move |mut a| {
                    TextArea::touch_begin_handle_drag(&mut a, end)
                })
            }),
            drag: Rc::new(move |point| {
                queue_edit::<TextArea<false>>(area, move |mut a| {
                    TextArea::touch_drag_handle(&mut a, point)
                })
            }),
            toggle_menu: Rc::new(move || {
                queue_edit::<TextArea<false>>(area, |mut a| TextArea::touch_toggle_menu(&mut a))
            }),
            select_all: Rc::new(move || {
                queue_edit::<TextArea<false>>(area, |mut a| TextArea::touch_select_all(&mut a))
            }),
            copy: Some(Rc::new(move || {
                queue_edit::<TextArea<false>>(area, |mut a| {
                    TextArea::touch_copy(&mut a);
                    TextArea::touch_dismiss(&mut a);
                })
            })),
            cut: None,
            paste: None,
        },
    );
}

/// The state of the touch selection UI as the text area `area` reports it.
fn text_area_selection(area: WidgetId) -> Signal<Option<TouchSelection>> {
    let selection: Signal<Option<TouchSelection>> = Signal::new(None);
    bridge::on_typed_action::<TextAction>(area, move |action| {
        if let TextAction::TouchSelection(state) = action {
            selection.set_if_changed(state.clone());
        }
    });
    selection
}

/// Shows the handles and the toolbar whenever `selection` says so, and sends what they do to
/// the field through `ops`.
pub(crate) fn attach_ops(selection: Signal<Option<TouchSelection>>, ops: Ops) {
    let group: LayerGroup = Rc::default();
    // The layers' root ids, to move them when the selection moves.
    let roots: Rc<RefCell<[Option<WidgetId>; 4]>> = Rc::default();

    // Which layers are shown: the start handle for a selection, the end handle (also the
    // caret's) whenever the UI is, and the toolbar where `menu` says (its buttons differ for a
    // selection and a caret).
    let open_start = Signal::new(false);
    let open_end = Signal::new(false);
    let open_range = Signal::new(false);
    let open_caret = Signal::new(false);
    effect(move || {
        let state = selection.get();
        let on = |f: &dyn Fn(&TouchSelection) -> bool| state.as_ref().is_some_and(f);
        open_start.set_if_changed(on(&|s| !s.collapsed));
        open_end.set_if_changed(state.is_some());
        open_range.set_if_changed(on(&|s| !s.collapsed && s.menu));
        open_caret.set_if_changed(on(&|s| s.collapsed && s.menu));
    });

    // Where the layers go: the handles at the ends, the toolbar above the selection.
    let anchors = move |s: &TouchSelection| {
        let point = |p: Point| Rect::from_points(p, p);
        let toolbar = Rect::new(
            s.start.x.min(s.end.x),
            s.start.y - s.line_height,
            s.start.x.max(s.end.x),
            // Below the handles when there's no room above.
            s.end.y + HANDLE_H,
        );
        [point(s.start), point(s.end), toolbar, toolbar]
    };
    {
        let roots = roots.clone();
        effect(move || {
            let Some(state) = selection.get() else {
                return;
            };
            let anchors = anchors(&state);
            for (slot, anchor) in roots.borrow().iter().zip(anchors) {
                if let Some(id) = *slot {
                    queue_edit::<FloatingLayer>(id, move |mut layer| {
                        FloatingLayer::set_anchor(&mut layer, anchor)
                    });
                }
            }
        });
    }

    // A layer with `content`, at slot `slot` of `roots`, placed at the current anchor.
    let layer = {
        let roots = roots.clone();
        let group = group.clone();
        move |open: Signal<bool>, slot: usize, side: Side, content: Rc<dyn Fn() -> Element>| {
            let (roots, group) = (roots.clone(), group.clone());
            let on_remove = roots.clone();
            deltaui_reactive::on_cleanup(move || on_remove.borrow_mut()[slot] = None);
            layer_view(
                open,
                move |element, _tree| {
                    let state = untrack(|| selection.get())?;
                    let anchor = anchors(&state)[slot];
                    let mut placement = Placement::new(anchor, side);
                    placement.center = true;
                    placement.gap = if side == Side::Above { 10.0 } else { 0.0 };
                    let layer = FloatingLayer::new(element.widget, placement)
                        .persistent()
                        .group(group.clone());
                    let root = layer.into_root();
                    roots.borrow_mut()[slot] = Some(root.id());
                    Some(LayerRoot::new(root))
                },
                content,
            )
        }
    };

    let handle_ops = ops.clone();
    let handle = move |end: HandleEnd| -> Rc<dyn Fn() -> Element> {
        let ops_handle = handle_ops.clone();
        Rc::new(move || {
            let ops_handle = ops_handle.clone();
            let widget = NewWidget::new(SelectionHandle);
            let id = widget.id();
            let grab = Rc::new(Cell::new(Vec2::ZERO));
            // Where the finger went down: a press that stays there is a tap.
            let pressed_at: Rc<Cell<Option<Point>>> = Rc::default();
            let moved = Rc::new(Cell::new(false));
            bridge::on_typed_action::<HandleDrag>(id, move |drag| match *drag {
                HandleDrag::Down(at) => {
                    pressed_at.set(Some(at));
                    moved.set(false);
                    if let Some(s) = untrack(|| selection.get()) {
                        let tip = if end == HandleEnd::Start {
                            s.start
                        } else {
                            s.end
                        };
                        grab.set(at - tip);
                    }
                    (ops_handle.begin_drag)(end);
                }
                HandleDrag::Move(at) => {
                    if pressed_at.get().is_some_and(|p| (at - p).hypot() > 8.0) {
                        moved.set(true);
                    }
                    let line = untrack(|| selection.get()).map_or(20.0, |s| s.line_height);
                    // The finger is below the handle: the selection follows the line above it.
                    let target = at - grab.get() - Vec2::new(0.0, line * 0.5);
                    (ops_handle.drag)(target);
                }
                HandleDrag::Up => {
                    // Tapping the caret's handle shows or hides the toolbar.
                    let caret = untrack(|| selection.get()).is_some_and(|s| s.collapsed);
                    if caret && !moved.get() {
                        (ops_handle.toggle_menu)();
                    }
                }
            });
            Element::new(widget.erased())
        })
    };

    let _ = layer(open_start, 0, Side::Below, handle(HandleEnd::Start));
    let _ = layer(open_end, 1, Side::Below, handle(HandleEnd::End));
    let _ = layer(open_range, 2, Side::Above, {
        let ops = ops.clone();
        Rc::new(move || toolbar(&ops, true))
    });
    let _ = layer(open_caret, 3, Side::Above, {
        let ops = ops.clone();
        Rc::new(move || toolbar(&ops, false))
    });
}

// --- MARK: Toolbar

/// A toolbar button. It doesn't take focus, so the text field keeps it.
fn item(label: String, on_activate: impl Fn() + 'static) -> AnyView {
    let content = container(text(label))
        .style(|s| s.padding_xy(crate::space(14.0), crate::space(10.0)))
        .build();
    let widget = NewWidget::new(InteractWidget::new(
        content.widget,
        Role::Button,
        InteractFlags {
            activate: true,
            keep_focus: true,
            ..InteractFlags::default()
        },
        InteractState::default(),
    ));
    bridge::on_typed_action::<InteractAction>(widget.id(), move |action| {
        if matches!(action, InteractAction::Activate(_)) {
            on_activate();
        }
    });
    Element::new(widget).into_any()
}

/// The buttons over the selection (`range`) or the caret, as far as `ops` allows.
fn toolbar(ops: &Ops, range: bool) -> Element {
    use crate::i18n::ui;
    let mut items: Vec<AnyView> = Vec::new();
    if range {
        if let Some(cut) = ops.cut.clone() {
            items.push(item(ui("cut").get(), move || cut()));
        }
        if let Some(copy) = ops.copy.clone() {
            items.push(item(ui("copy").get(), move || copy()));
        }
    }
    if let Some(paste) = ops.paste.clone() {
        items.push(item(ui("paste").get(), move || {
            // Reading the clipboard is asynchronous (the web); the owner outlives this toolbar.
            let paste = paste.clone();
            Owner::new_root().with(|| {
                spawn_local(async move {
                    if let Some(text) = crate::clipboard::read_text().await {
                        paste(text);
                    }
                });
            });
        }));
    }
    let select_all = ops.select_all.clone();
    items.push(item(ui("select_all").get(), move || select_all()));
    // Wraps onto a second line when the buttons don't fit next to each other.
    container(wrap(items).gap(0.0))
        .style(|s| {
            let t = theme();
            s.background(t.surface)
                .border(1.0, t.border)
                .radius(t.radius)
                .shadow(
                    0.0,
                    2.0,
                    10.0,
                    masonry::peniko::Color::BLACK.with_alpha(0.3),
                )
                .color(t.text)
        })
        .build()
}
