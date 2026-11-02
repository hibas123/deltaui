//! A section with a clickable header that shows or hides its content.

use std::any::TypeId;

use deltaui_reactive::Signal;
use masonry::accesskit::{Action, Node, Role};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, AccessEvent, ChildrenIds, CursorIcon, EventCtx, LayoutCtx, MeasureCtx, NewWidget,
    PaintCtx, PointerButtonEvent, PointerEvent, PropertiesMut, PropertiesRef, QueryCtx,
    RegisterCtx, TextEvent, Update, UpdateCtx, Widget, WidgetMut, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, BezPath, Cap, Join, Point, Rect, Size, Stroke};
use masonry::layout::{LayoutSize, LenDef, LenReq, Length, SizeDef};
use masonry::properties::{BorderColor, ContentColor};
use masonry::widgets::Label;

use crate::bridge::{self, LazyId, bind_widget};
use crate::view::{Element, IntoText, TextSource, View};

const CHEVRON: f64 = 16.0;
const HEADER_PAD_Y: f64 = 4.0;
const LABEL_GAP: f64 = 6.0;
const BODY_GAP: f64 = 6.0;

/// Emitted when the user toggles the section.
#[derive(Debug)]
pub struct CollapsibleToggled(pub bool);

/// The widget behind [`collapsible`]. The whole header row (chevron and title) toggles it.
pub struct CollapsibleWidget {
    title: WidgetPod<Label>,
    body: WidgetPod<dyn Widget>,
    open: bool,
    header_height: f64,
}

impl CollapsibleWidget {
    fn new(title: NewWidget<Label>, body: NewWidget<dyn Widget>, open: bool) -> Self {
        Self {
            title: title.to_pod(),
            body: body.to_pod(),
            open,
            header_height: 0.0,
        }
    }

    /// Opens or closes the section.
    pub fn set_open(this: &mut WidgetMut<'_, Self>, open: bool) {
        if this.widget.open != open {
            this.widget.open = open;
            this.ctx.request_layout();
            this.ctx.request_accessibility_update();
        }
    }

    fn toggle(&mut self, ctx: &mut EventCtx<'_>) {
        self.open = !self.open;
        ctx.request_layout();
        ctx.request_accessibility_update();
        ctx.submit_action::<CollapsibleToggled>(CollapsibleToggled(self.open));
    }
}

impl Widget for CollapsibleWidget {
    type Action = CollapsibleToggled;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        let in_header = |ctx: &EventCtx<'_>, state: &masonry::core::PointerState| {
            ctx.local_position(state.position).y < self.header_height
        };
        match event {
            PointerEvent::Down(PointerButtonEvent { state, .. }) if in_header(ctx, state) => {
                ctx.capture_pointer();
                ctx.request_focus();
                ctx.set_handled();
            }
            PointerEvent::Up(PointerButtonEvent { state, .. }) if ctx.is_active() => {
                if in_header(ctx, state) && ctx.is_hovered() {
                    self.toggle(ctx);
                }
                ctx.set_handled();
            }
            _ => {}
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
            && ctx.is_focus_target()
            && (key.key == Key::Named(NamedKey::Enter) || key.key == Key::Character(" ".into()))
        {
            self.toggle(ctx);
            ctx.set_handled();
        }
    }

    fn on_access_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &AccessEvent,
    ) {
        if event.action == Action::Click {
            self.toggle(ctx);
        }
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        if matches!(
            event,
            Update::HoveredChanged(_) | Update::FocusChanged(_) | Update::ActiveChanged(_)
        ) {
            ctx.request_paint_only();
        }
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.title);
        ctx.register_child(&mut self.body);
    }

    fn property_changed(&mut self, ctx: &mut UpdateCtx<'_>, property_type: TypeId) {
        if property_type == TypeId::of::<ContentColor>()
            || property_type == TypeId::of::<BorderColor>()
        {
            ctx.request_paint_only();
        }
    }

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let indent = Length::px(CHEVRON + LABEL_GAP);
        let space: LenDef = len_req.into();
        let cross = axis.cross();
        let title_cross = match cross {
            Axis::Horizontal => cross_length.map(|c| c.saturating_sub(indent)),
            Axis::Vertical => None,
        };
        let title_space = match axis {
            Axis::Horizontal => space.reduce(indent),
            Axis::Vertical => space,
        };
        let title = ctx.compute_length(
            &mut self.title,
            title_space,
            LayoutSize::maybe(cross, cross_length),
            axis,
            title_cross,
        );
        let header = match axis {
            Axis::Horizontal => title.saturating_add(indent),
            Axis::Vertical => title
                .max(Length::px(CHEVRON))
                .saturating_add(Length::px(2.0 * HEADER_PAD_Y)),
        };
        if !self.open {
            return header;
        }
        let body_cross = match cross {
            Axis::Horizontal => cross_length,
            Axis::Vertical => None,
        };
        let body_space = match axis {
            Axis::Horizontal => space,
            Axis::Vertical => space.reduce(header.saturating_add(Length::px(BODY_GAP))),
        };
        let body = ctx.compute_length(
            &mut self.body,
            body_space,
            LayoutSize::maybe(cross, body_cross),
            axis,
            body_cross,
        );
        match axis {
            Axis::Horizontal => header.max(body),
            Axis::Vertical => header
                .saturating_add(Length::px(BODY_GAP))
                .saturating_add(body),
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        let indent = CHEVRON + LABEL_GAP;
        let title_def = SizeDef::new(
            LenDef::FitContent(Length::px((size.width - indent).max(0.0))),
            LenDef::FitContent(Length::px(size.height)),
        );
        let title_size = ctx.compute_size(&mut self.title, title_def, size.into());
        ctx.run_layout(&mut self.title, title_size);
        self.header_height = title_size.height.max(CHEVRON) + 2.0 * HEADER_PAD_Y;
        let title_y = (self.header_height - title_size.height) / 2.0;
        ctx.place_child(&mut self.title, Point::new(indent, title_y));

        ctx.set_stashed(&mut self.body, !self.open);
        if self.open {
            let top = self.header_height + BODY_GAP;
            let space = Size::new(size.width, (size.height - top).max(0.0));
            let body_size = ctx.compute_size(&mut self.body, SizeDef::fit(space), space.into());
            ctx.run_layout(&mut self.body, body_size);
            ctx.place_child(&mut self.body, Point::new(0.0, top));
        }
        ctx.derive_baselines(&self.title);
    }

    fn paint(
        &mut self,
        ctx: &mut PaintCtx<'_>,
        props: &PropertiesRef<'_>,
        painter: &mut Painter<'_>,
    ) {
        let cache = ctx.property_cache();
        let color = props.get::<ContentColor>(cache).color;
        let focus = props.get::<BorderColor>(cache).color;

        // Chevron: ">" when closed, "v" when open.
        let c = Point::new(CHEVRON / 2.0, self.header_height / 2.0);
        let mut path = BezPath::new();
        if self.open {
            path.move_to((c.x - 4.0, c.y - 2.0));
            path.line_to((c.x, c.y + 2.5));
            path.line_to((c.x + 4.0, c.y - 2.0));
        } else {
            path.move_to((c.x - 2.0, c.y - 4.0));
            path.line_to((c.x + 2.5, c.y));
            path.line_to((c.x - 2.0, c.y + 4.0));
        }
        let stroke = Stroke::new(1.6)
            .with_caps(Cap::Round)
            .with_join(Join::Round);
        painter.stroke(path, &stroke, color).draw();

        if ctx.is_focus_target() {
            let header = Rect::new(
                -3.0,
                0.0,
                ctx.border_box().width() + 3.0,
                self.header_height,
            )
            .to_rounded_rect(4.0);
            painter.stroke(header, &Stroke::new(1.5), focus).draw();
        }
    }

    fn get_cursor(&self, _: &QueryCtx<'_>, pos: Point) -> CursorIcon {
        if pos.y < self.header_height {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::Button
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        node.set_expanded(self.open);
        node.add_action(Action::Click);
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.title.id(), self.body.id()])
    }
}

// --- MARK: View

/// A titled section the user can expand and collapse by clicking its header. It starts
/// open; use [`CollapsibleView::collapsed`] or bind it with [`CollapsibleView::open`].
///
/// ```ignore
/// ui! {
///     collapsible("Advanced", open: open) {
///         column { checkbox(verbose, "Verbose output"), checkbox(dry_run, "Dry run") }
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// collapsible("Advanced", column((checkbox(verbose, "Verbose output"), checkbox(dry_run, "Dry run"))))
///     .open(open)
/// ```
pub fn collapsible(title: impl IntoText, child: impl crate::view::IntoChild) -> CollapsibleView {
    CollapsibleView {
        title: title.into_text(),
        initially_open: true,
        open: None,
        child: child.into_child().build(),
    }
}

/// A collapsible section; see [`collapsible`].
pub struct CollapsibleView {
    title: TextSource,
    initially_open: bool,
    open: Option<Signal<bool>>,
    child: Element,
}

impl CollapsibleView {
    /// Starts collapsed (ignored when bound with [`open`](Self::open)).
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.initially_open = !collapsed;
        self
    }

    /// Binds the open state two-way to `open`.
    pub fn open(mut self, open: Signal<bool>) -> Self {
        self.open = Some(open);
        self
    }
}

impl View for CollapsibleView {
    fn build(self) -> Element {
        let id = LazyId::new();
        let title_id = LazyId::new();
        let title = self.title.bind({
            let title_id = title_id.clone();
            move |text| {
                if let Some(id) = title_id.get() {
                    bridge::queue_edit::<Label>(id, move |mut l| Label::set_text(&mut l, text));
                }
            }
        });
        let title = NewWidget::new(Label::new(title));
        title_id.set(title.id());
        let open = match self.open {
            Some(signal) => bind_widget::<CollapsibleWidget, _>(
                &id,
                move || signal.get(),
                CollapsibleWidget::set_open,
            ),
            None => self.initially_open,
        };
        let widget = NewWidget::new(CollapsibleWidget::new(title, self.child.widget, open));
        id.set(widget.id());
        if let Some(signal) = self.open {
            bridge::on_typed_action::<CollapsibleToggled>(widget.id(), move |t| {
                signal.set_if_changed(t.0)
            });
        }
        Element::new(widget)
    }
}
