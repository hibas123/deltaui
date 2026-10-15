//! Wrapping your own Masonry widget as a reactive view.
//!
//! The widget paints a color swatch and reports clicks; the view binds its color to a
//! closure (reactive) and routes the click action to a handler.
//!
//! `cargo run -p nativegui --example custom_widget`

use std::any::TypeId;

use nativegui::Element;
use nativegui::custom::{LazyId, bind_widget, on_typed_action};
use nativegui::masonry::accesskit::{Node, Role};
use nativegui::masonry::core::{
    AccessCtx, ChildrenIds, EventCtx, LayoutCtx, MeasureCtx, NewWidget, PaintCtx, PointerEvent,
    PropertiesMut, PropertiesRef, RegisterCtx, UpdateCtx, Widget, WidgetMut,
};
use nativegui::masonry::imaging::Painter;
use nativegui::masonry::kurbo::{Axis, Size};
use nativegui::masonry::layout::{LenReq, Length};
use nativegui::prelude::*;

// --- The Masonry widget ---

struct Swatch {
    color: Color,
}

/// The widget's action: it was clicked.
#[derive(Debug)]
struct SwatchClicked;

impl Swatch {
    fn set_color(this: &mut WidgetMut<'_, Self>, color: Color) {
        this.widget.color = color;
        this.ctx.request_paint_only();
    }
}

impl Widget for Swatch {
    type Action = SwatchClicked;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        match event {
            PointerEvent::Down(_) => ctx.capture_pointer(),
            PointerEvent::Up(_) if ctx.is_active() && ctx.is_hovered() => {
                ctx.submit_action::<SwatchClicked>(SwatchClicked)
            }
            _ => {}
        }
    }

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn property_changed(&mut self, _: &mut UpdateCtx<'_>, _: TypeId) {}

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        _: Axis,
        _: LenReq,
        _: Option<Length>,
    ) -> Length {
        Length::const_px(64.0)
    }

    fn layout(&mut self, _: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, _: Size) {}

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        painter
            .fill(ctx.content_box().to_rounded_rect(10.0), self.color)
            .draw();
    }

    fn accessibility_role(&self) -> Role {
        Role::Button
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[])
    }
}

// --- The view ---

/// A swatch whose color follows `color` (a reactive closure) and calls `on_click`.
fn swatch(color: impl Fn() -> Color + 'static, mut on_click: impl FnMut() + 'static) -> Element {
    let id = LazyId::new();
    // The first value initializes the widget; later values are applied as widget edits.
    let initial = bind_widget::<Swatch, _>(&id, color, Swatch::set_color);
    let widget = NewWidget::new(Swatch { color: initial });
    id.set(widget.id());
    on_typed_action::<SwatchClicked>(widget.id(), move |_| on_click());
    Element::new(widget)
}

fn app() -> impl View {
    const COLORS: [u32; 4] = [0x3b82f6, 0x10b981, 0xf59e0b, 0xef4444];
    let index = signal(0usize);
    column((
        swatch(
            move || hex(COLORS[index.get()]),
            move || index.update(|i| *i = (*i + 1) % COLORS.len()),
        ),
        text(move || {
            format!(
                "Click the swatch (color {} of {})",
                index.get() + 1,
                COLORS.len()
            )
        }),
    ))
    .style(|s| s.padding(20.0).gap(10.0))
}

fn main() {
    App::new("Custom widget")
        .size(360.0, 200.0)
        .run(app)
        .unwrap();
}
