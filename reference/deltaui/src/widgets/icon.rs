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

/// An icon: one of the built-in shapes or an SVG ([`Icon::svg`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Icon {
    /// ✓
    Check,
    /// ›
    ChevronRight,
    /// ‹
    ChevronLeft,
    /// ⌄
    ChevronDown,
    /// ⌃
    ChevronUp,
    /// ×
    Close,
    /// A small dot (radio menu entries).
    Dot,
    /// Six dots: a drag handle.
    Grip,
    /// An eye (show password).
    Eye,
    /// A crossed-out eye (hide password).
    EyeOff,
    /// A magnifying glass (search).
    Search,
    /// Nothing (keeps the space).
    None,
    /// An SVG icon; `currentColor` and black take the text color.
    Svg(crate::widgets::SvgSource),
}

impl Icon {
    /// An SVG icon, e.g. `Icon::svg(include_str!("icons/save.svg"))`.
    pub fn svg(source: impl Into<crate::widgets::SvgSource>) -> Self {
        Icon::Svg(source.into())
    }

    /// The icon in a 16×16 box, as (path, filled).
    fn path(&self) -> (BezPath, bool) {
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
            Icon::ChevronLeft => {
                p.move_to((10.0, 3.5));
                p.line_to((5.5, 8.0));
                p.line_to((10.0, 12.5));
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
            Icon::Eye | Icon::EyeOff => {
                p.move_to((1.5, 8.0));
                p.quad_to((8.0, 1.0), (14.5, 8.0));
                p.quad_to((8.0, 15.0), (1.5, 8.0));
                p.close_path();
                p.extend(masonry::kurbo::Shape::path_elements(
                    &masonry::kurbo::Circle::new((8.0, 8.0), 2.3),
                    0.1,
                ));
                if self == &Icon::EyeOff {
                    p.move_to((2.5, 2.5));
                    p.line_to((13.5, 13.5));
                }
                false
            }
            Icon::Search => {
                p.extend(masonry::kurbo::Shape::path_elements(
                    &masonry::kurbo::Circle::new((7.0, 7.0), 4.5),
                    0.1,
                ));
                p.move_to((10.5, 10.5));
                p.line_to((13.5, 13.5));
                false
            }
            Icon::Grip => {
                for (x, y) in [
                    (6.0, 4.0),
                    (10.0, 4.0),
                    (6.0, 8.0),
                    (10.0, 8.0),
                    (6.0, 12.0),
                    (10.0, 12.0),
                ] {
                    p.extend(masonry::kurbo::Shape::path_elements(
                        &masonry::kurbo::Circle::new((x, y), 1.1),
                        0.1,
                    ));
                }
                true
            }
            Icon::Dot => {
                let circle = masonry::kurbo::Circle::new((8.0, 8.0), 3.0);
                p = masonry::kurbo::Shape::to_path(&circle, 0.1);
                true
            }
            Icon::None | Icon::Svg(_) => false,
        };
        (p, filled)
    }
}

impl From<crate::widgets::SvgSource> for Icon {
    fn from(source: crate::widgets::SvgSource) -> Self {
        Icon::Svg(source)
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
        let color = props
            .get_inherited::<ContentColor>(ctx.property_cache())
            .color;
        if let Icon::Svg(source) = &self.icon {
            let scale = ctx.scale_factor();
            let rect = ctx.content_box();
            crate::widgets::svg::paint_svg(
                painter,
                source,
                rect,
                color,
                crate::widgets::svg::ColorMode::Icon,
                scale,
            );
            return;
        }
        let (path, filled) = self.icon.path();
        if path.elements().is_empty() {
            return;
        }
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
///
/// ```ignore
/// ui! {
///     icon(Icon::Search)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// icon(Icon::Search)
/// ```
pub fn icon(icon: Icon) -> Element {
    icon_sized(icon, 16.0)
}

/// An icon of `size` logical px.
///
/// ```ignore
/// ui! {
///     icon_sized(Icon::Search, 24.0)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// icon_sized(Icon::Search, 24.0)
/// ```
pub fn icon_sized(icon: Icon, size: f64) -> Element {
    Element::new(NewWidget::new(IconWidget { icon, size }))
}

/// A 16 px SVG icon in the current text color (`currentColor` and black parts take it;
/// other colors stay). For SVGs in their own colors and sizes, use [`svg`](crate::svg).
///
/// ```ignore
/// ui! {
///     button {
///         row { svg_icon(include_str!("icons/save.svg")), text("Save") }
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// button(row((svg_icon(include_str!("icons/save.svg")), text("Save"))))
/// ```
pub fn svg_icon(source: impl Into<crate::widgets::SvgSource>) -> Element {
    icon(Icon::svg(source))
}

/// An icon that follows `f`.
///
/// ```ignore
/// ui! {
///     icon_dynamic(move || if shown.get() { Icon::Eye } else { Icon::EyeOff })
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// icon_dynamic(move || if shown.get() { Icon::Eye } else { Icon::EyeOff })
/// ```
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
