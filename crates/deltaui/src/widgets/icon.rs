//! Small vector icons drawn in the current text color, so they work with every font
//! (bundled web fonts often lack symbols like ✓ or ▾).

use std::cell::RefCell;
use std::rc::Rc;

use accesskit::Role;
use imaging::Painter;
use kurbo::{Affine, BezPath, Cap, Join, Rect, Stroke};

use crate::tree::*;
use crate::view::{Element, bind};
use taffy::NodeId;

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
                p.extend(kurbo::Shape::path_elements(
                    &kurbo::Circle::new((8.0, 8.0), 2.3),
                    0.1,
                ));
                if self == &Icon::EyeOff {
                    p.move_to((2.5, 2.5));
                    p.line_to((13.5, 13.5));
                }
                false
            }
            Icon::Search => {
                p.extend(kurbo::Shape::path_elements(
                    &kurbo::Circle::new((7.0, 7.0), 4.5),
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
                    p.extend(kurbo::Shape::path_elements(
                        &kurbo::Circle::new((x, y), 1.1),
                        0.1,
                    ));
                }
                true
            }
            Icon::Dot => {
                let circle = kurbo::Circle::new((8.0, 8.0), 3.0);
                p = kurbo::Shape::to_path(&circle, 0.1);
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

fn draw_icon(painter: &mut Painter<'_>, icon: &Icon, size: kurbo::Size, state: PaintState) {
    let color = state.color;
    let content = Rect::from_origin_size((0.0, 0.0), size);
    if let Icon::Svg(source) = icon {
        crate::widgets::svg::paint_svg(
            painter,
            source,
            content,
            color,
            crate::widgets::svg::ColorMode::Icon,
            state.scale,
        );
        return;
    }
    let (path, filled) = icon.path();
    if path.elements().is_empty() {
        return;
    }
    let scale = content.width().min(content.height()) / 16.0;
    let offset = content.center().to_vec2() - kurbo::Vec2::new(8.0, 8.0) * scale;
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

fn icon_node(icon: Icon, size: f64) -> (NodeId, Rc<RefCell<Icon>>) {
    let shared = Rc::new(RefCell::new(icon));
    let s = shared.clone();
    let id = with_tree(|t| {
        let id = t.new_custom(Custom {
            measure: Some(Rc::new(move |_| (size as f32, size as f32))),
            draw: Some(Rc::new(move |p, sz, state| {
                draw_icon(p, &s.borrow(), sz, state)
            })),
            inherit: false,
        });
        t.set_role(id, Role::Image);
        t.set_tag(id, "icon");
        id
    });
    (id, shared)
}

/// What [`icon`] shows: an [`Icon`], or a closure returning one (the icon follows it).
pub trait IntoIcon {
    #[doc(hidden)]
    fn into_icon(self) -> IconSource;
}

#[doc(hidden)]
pub enum IconSource {
    Static(Icon),
    Dynamic(Box<dyn Fn() -> Icon>),
}

impl IntoIcon for Icon {
    fn into_icon(self) -> IconSource {
        IconSource::Static(self)
    }
}

impl<F: Fn() -> Icon + 'static> IntoIcon for F {
    fn into_icon(self) -> IconSource {
        IconSource::Dynamic(Box::new(self))
    }
}

/// An icon in the current text color, 16 px unless [`size`](IconView::size) says otherwise.
/// It follows a closure: `icon(move || if shown.get() { Icon::Eye } else { Icon::EyeOff })`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     icon(Icon::Search, size: 24.0)
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// icon(Icon::Search).size(24.0)
/// # }; }
/// ```
pub fn icon(icon: impl IntoIcon) -> IconView {
    IconView {
        source: icon.into_icon(),
        size: 16.0,
        mods: Default::default(),
    }
}

/// An icon; see [`icon`].
pub struct IconView {
    source: IconSource,
    size: f64,
    mods: crate::view::Mods,
}

impl IconView {
    /// The size in logical pixels (default 16).
    pub fn size(mut self, size: f64) -> Self {
        self.size = size;
        self
    }
}

impl crate::view::Widget for IconView {
    fn build_node(self) -> Element {
        let size = self.size;
        let f = match self.source {
            IconSource::Static(icon) => return Element::new(icon_node(icon, size).0),
            IconSource::Dynamic(f) => f,
        };
        let cell: Rc<RefCell<Option<Rc<RefCell<Icon>>>>> = Rc::default();
        let node: Rc<std::cell::Cell<Option<NodeId>>> = Rc::default();
        let (c2, n2) = (cell.clone(), node.clone());
        let initial = bind(f, move |icon| {
            if let (Some(shared), Some(id)) = (c2.borrow().as_ref(), n2.get())
                && *shared.borrow() != icon
            {
                *shared.borrow_mut() = icon;
                with_tree(|t| {
                    if t.exists(id) {
                        t.invalidate(id)
                    }
                });
            }
        });
        let (id, shared) = icon_node(initial, size);
        *cell.borrow_mut() = Some(shared);
        node.set(Some(id));
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget IconView);

/// An icon of `size` logical px.
#[deprecated(since = "0.1.0", note = "use `icon(i).size(size)`")]
pub fn icon_sized(icon: Icon, size: f64) -> IconView {
    self::icon(icon).size(size)
}

/// A 16 px SVG icon in the current text color (`currentColor` and black parts take it;
/// other colors stay). For SVGs in their own colors and sizes, use [`svg`](crate::svg).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # const SAVE: &str = "<svg/>";
/// # fn main() { let _ = {
/// ui! {
///     button {
///         row { svg_icon(SAVE), text("Save") }
///     }
/// }
/// # }; }
/// ```
pub fn svg_icon(source: impl Into<crate::widgets::SvgSource>) -> IconView {
    icon(Icon::svg(source))
}

/// An icon that follows `f`.
#[deprecated(since = "0.1.0", note = "use `icon(f)`: it takes a closure too")]
pub fn icon_dynamic(f: impl Fn() -> Icon + 'static) -> IconView {
    icon(f)
}
