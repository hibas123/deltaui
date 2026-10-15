//! Small vector icons drawn in the current text color, so they work with every font
//! (bundled web fonts often lack symbols like ✓ or ▾).

use std::any::TypeId;

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, LayoutCtx, MeasureCtx, NewWidget, PaintCtx, PropertiesRef, RegisterCtx,
    UpdateCtx, Widget, WidgetMut,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Axis, BezPath, Cap, Join, Size, Stroke};
use masonry::layout::{LenReq, Length};
use masonry::properties::ContentColor;

use crate::view::Element;

/// The available icons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// ✓
    Check,
    /// ›
    ChevronRight,
    /// ⌄
    ChevronDown,
    /// ⌃
    ChevronUp,
    /// ×
    Close,
    /// A small dot (radio menu entries).
    Dot,
    /// Nothing (keeps the space).
    None,
}

impl Icon {
    /// The icon in a 16×16 box, as (path, filled).
    fn path(self) -> (BezPath, bool) {
        let mut p = BezPath::new();
        let filled = match self {
            Icon::Check => {
                p.move_to((3.5, 8.5));
                p.line_to((6.5, 11.5));
                p.line_to((12.5, 4.5));
                false
            }
            Icon::ChevronRight => {
                p.move_to((6.0, 3.5));
                p.line_to((10.5, 8.0));
                p.line_to((6.0, 12.5));
                false
            }
            Icon::ChevronDown => {
                p.move_to((3.5, 6.0));
                p.line_to((8.0, 10.5));
                p.line_to((12.5, 6.0));
                false
            }
            Icon::ChevronUp => {
                p.move_to((3.5, 10.0));
                p.line_to((8.0, 5.5));
                p.line_to((12.5, 10.0));
                false
            }
            Icon::Close => {
                p.move_to((4.0, 4.0));
                p.line_to((12.0, 12.0));
                p.move_to((12.0, 4.0));
                p.line_to((4.0, 12.0));
                false
            }
            Icon::Dot => {
                let circle = masonry::kurbo::Circle::new((8.0, 8.0), 3.0);
                p = masonry::kurbo::Shape::to_path(&circle, 0.1);
                true
            }
            Icon::None => false,
        };
        (p, filled)
    }
}

/// The widget behind [`icon`].
pub struct IconWidget {
    icon: Icon,
    size: f64,
}

impl IconWidget {
    /// Changes the icon.
    pub fn set_icon(this: &mut WidgetMut<'_, Self>, icon: Icon) {
        if this.widget.icon != icon {
            this.widget.icon = icon;
            this.ctx.request_paint_only();
        }
    }
}

impl Widget for IconWidget {
    type Action = ();

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn property_changed(&mut self, ctx: &mut UpdateCtx<'_>, property_type: TypeId) {
        if property_type == TypeId::of::<ContentColor>() {
            ctx.request_paint_only();
        }
    }

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        _: Axis,
        _: LenReq,
        _: Option<Length>,
    ) -> Length {
        Length::px(self.size)
    }

    fn layout(&mut self, _: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, _: Size) {}

    fn paint(
        &mut self,
        ctx: &mut PaintCtx<'_>,
        props: &PropertiesRef<'_>,
        painter: &mut Painter<'_>,
    ) {
        let (path, filled) = self.icon.path();
        if path.elements().is_empty() {
            return;
        }
        let color = props.get::<ContentColor>(ctx.property_cache()).color;
        let content = ctx.content_box();
        let scale = content.width().min(content.height()) / 16.0;
        let offset = content.center().to_vec2() - masonry::kurbo::Vec2::new(8.0, 8.0) * scale;
        let transform = Affine::translate(offset) * Affine::scale(scale);
        let path = transform * path;
        if filled {
            painter.fill(&path, color).draw();
        } else {
            let stroke = Stroke::new(1.6 * scale)
                .with_caps(Cap::Round)
                .with_join(Join::Round);
            painter.stroke(&path, &stroke, color).draw();
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::Image
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        // Decorative: the surrounding widget says what it means.
        node.set_hidden();
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[])
    }
}

/// A 16 px icon in the current text color.
pub fn icon(icon: Icon) -> Element {
    icon_sized(icon, 16.0)
}

/// An icon of `size` logical px.
pub fn icon_sized(icon: Icon, size: f64) -> Element {
    Element::new(NewWidget::new(IconWidget { icon, size }))
}

/// An icon that follows `f`.
pub fn icon_dynamic(f: impl Fn() -> Icon + 'static) -> Element {
    let id = crate::bridge::LazyId::new();
    let initial = crate::bridge::bind_widget::<IconWidget, _>(&id, f, IconWidget::set_icon);
    let widget = NewWidget::new(IconWidget {
        icon: initial,
        size: 16.0,
    });
    id.set(widget.id());
    Element::new(widget)
}
