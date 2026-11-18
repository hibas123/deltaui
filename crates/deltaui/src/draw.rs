//! Drawing for [`canvas`](crate::canvas): deltaui's own painter over the drawing crate below it.
//!
//! The painter takes shapes from [`kurbo`] (rectangles, rounded rectangles,
//! circles, ellipses, lines, curves, paths) and brushes from [`peniko`] (a
//! [`Color`], a gradient, an image). Fills and strokes are builders that end in
//! `.draw()`:
//!
//! ```no_run
//! # use deltaui::prelude::*;
//! # use deltaui::kurbo::{Circle, Line, Rect, Stroke};
//! # fn main() { let _ =
//! canvas(|p, size| {
//!     p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), theme().control);
//!     p.fill(Circle::new((40.0, 40.0), 20.0), theme().accent).draw();
//!     p.stroke(Line::new((0.0, 80.0), (size.width, 80.0)), &Stroke::new(1.0), theme().border)
//!         .draw();
//!     p.text("Hello", (12.0, 100.0), 14.0, theme().text);
//!     p.with_opacity(0.5, |p| {
//!         p.with_transform(deltaui::kurbo::Affine::rotate(0.2), |p| {
//!             p.fill_rect(Rect::new(60.0, 0.0, 100.0, 40.0), theme().accent);
//!         });
//!     });
//! })
//! # ; }
//! ```
//!
//! The types of the drawing crate (`imaging`) don't appear here, so it can change below without
//! breaking a canvas. [`low_level::paint_sink`](crate::low_level::paint_sink) reaches it for what
//! the painter doesn't offer.

use imaging::{PaintShape, PaintSink};
use kurbo::{Affine, BezPath, Point, Rect, RoundedRect, Size, Stroke};
use peniko::{BrushRef, Color, ImageBrushRef};

use crate::text::{TextStyle, shape};

/// Draws into a canvas. Everything drawn goes through the current transform (see
/// [`with_transform`](Self::with_transform)), in logical pixels from the canvas's top left.
pub struct Painter<'a> {
    sink: &'a mut dyn PaintSink,
    xf: Affine,
}

impl<'a> Painter<'a> {
    pub(crate) fn new(sink: &'a mut dyn PaintSink) -> Self {
        Self {
            sink,
            xf: Affine::IDENTITY,
        }
    }

    fn painter(&mut self) -> imaging::Painter<'_> {
        imaging::Painter::new(&mut *self.sink)
    }

    /// The transform everything is drawn with now.
    pub fn transform(&self) -> Affine {
        self.xf
    }

    /// Fills `shape` with `brush` (a color, a gradient, an image brush). Configure it, then
    /// call `.draw()`.
    #[must_use = "a fill is drawn by `.draw()`"]
    pub fn fill<'b>(
        &'b mut self,
        shape: impl Shape<'b>,
        brush: impl Into<BrushRef<'b>>,
    ) -> Fill<'b> {
        Fill {
            xf: self.xf,
            sink: &mut *self.sink,
            shape: shape.geometry(),
            brush: brush.into(),
            even_odd: false,
            brush_xf: None,
            local: Affine::IDENTITY,
        }
    }

    /// Fills a rectangle.
    pub fn fill_rect<'b>(&mut self, rect: Rect, brush: impl Into<BrushRef<'b>>) {
        let xf = self.xf;
        let brush = brush.into();
        if xf == Affine::IDENTITY {
            self.painter().fill_rect(rect, brush);
        } else {
            self.painter().fill(rect, brush).transform(xf).draw();
        }
    }

    /// Strokes the outline of `shape` (`Stroke::new(width)`, with joins, caps and dashes from
    /// kurbo). Configure it, then call `.draw()`.
    #[must_use = "a stroke is drawn by `.draw()`"]
    pub fn stroke<'b>(
        &'b mut self,
        shape: impl Shape<'b>,
        stroke: &'b Stroke,
        brush: impl Into<BrushRef<'b>>,
    ) -> StrokeDraw<'b> {
        StrokeDraw {
            xf: self.xf,
            sink: &mut *self.sink,
            shape: shape.geometry(),
            stroke,
            brush: brush.into(),
            brush_xf: None,
            local: Affine::IDENTITY,
        }
    }

    /// Draws an image (`peniko::ImageBrush`, or its `ImageData`) at its natural size, placed by
    /// `transform` (`Affine::translate((x, y))`, with a scale to draw it bigger or smaller).
    pub fn image<'b>(&'b mut self, image: impl Into<ImageBrushRef<'b>>, transform: Affine) {
        let image = image.into();
        let rect = Rect::new(
            0.0,
            0.0,
            image.image.width as f64,
            image.image.height as f64,
        );
        self.fill(rect, image).transform(transform).draw();
    }

    /// A blurred rectangle with rounded corners: a soft shadow or glow. `blur` is the blur
    /// radius, as in `Style::shadow`.
    pub fn shadow(&mut self, rect: Rect, corner_radius: f64, blur: f64, color: Color) {
        let xf = self.xf;
        self.painter()
            .blurred_rounded_rect(imaging::BlurredRoundedRect {
                transform: xf,
                rect,
                color,
                radius: corner_radius,
                std_dev: (blur / 2.0).max(0.0),
                composite: Default::default(),
            });
    }

    /// Draws one line of text in the default font with its top left corner at `at`; returns the
    /// size it took. [`text_size`] measures without drawing.
    pub fn text(&mut self, text: &str, at: impl Into<Point>, size: f32, color: Color) -> Size {
        let layout = text_layout(text, size);
        let at = at.into();
        let xf = self.xf * Affine::translate(at.to_vec2());
        // Hinted only where the glyphs stay upright and unscaled.
        let [a, b, c, d, ..] = self.xf.as_coeffs();
        let hint = a == 1.0 && d == 1.0 && b == 0.0 && c == 0.0;
        crate::paint_util::render_text(
            &mut self.painter(),
            xf,
            &layout,
            &[peniko::Brush::Solid(color)],
            hint,
        );
        Size::new(layout.full_width() as f64, layout.height() as f64)
    }

    /// Draws what `f` draws only inside `shape`.
    pub fn with_clip<'b>(&mut self, shape: impl Shape<'b>, f: impl FnOnce(&mut Painter<'_>)) {
        let xf = self.xf;
        self.painter()
            .push_fill_clip_transformed(shape.geometry(), xf);
        f(self);
        self.painter().pop_clip();
    }

    /// Draws what `f` draws as one layer with `opacity` (0 to 1): overlapping parts don't add
    /// up as they would with translucent colors.
    pub fn with_opacity(&mut self, opacity: f32, f: impl FnOnce(&mut Painter<'_>)) {
        self.painter()
            .push_group(
                imaging::GroupRef::new().with_composite(imaging::Composite::new(
                    Default::default(),
                    opacity.clamp(0.0, 1.0),
                )),
            );
        f(self);
        self.painter().pop_group();
    }

    /// Draws what `f` draws moved, scaled or rotated by `transform` (after the current one).
    pub fn with_transform(&mut self, transform: Affine, f: impl FnOnce(&mut Painter<'_>)) {
        let saved = self.xf;
        self.xf = saved * transform;
        f(self);
        self.xf = saved;
    }

    /// The sink below, for [`low_level::paint_sink`](crate::low_level::paint_sink).
    pub(crate) fn sink(&mut self) -> &mut dyn PaintSink {
        &mut *self.sink
    }
}

/// The size of one line of `text` at `size` px, as [`Painter::text`] draws it.
pub fn text_size(text: &str, size: f32) -> Size {
    let layout = text_layout(text, size);
    Size::new(layout.full_width() as f64, layout.height() as f64)
}

fn text_layout(text: &str, size: f32) -> parley::Layout<crate::paint_util::BrushIndex> {
    let mut layout = shape(
        text,
        &TextStyle {
            size,
            ..Default::default()
        },
        1.0,
    );
    layout.break_all_lines(None);
    layout
}

/// A fill being configured; `.draw()` draws it.
#[must_use = "a fill is drawn by `.draw()`"]
pub struct Fill<'b> {
    sink: &'b mut (dyn PaintSink + 'b),
    shape: imaging::GeometryRef<'b>,
    brush: BrushRef<'b>,
    even_odd: bool,
    brush_xf: Option<Affine>,
    xf: Affine,
    local: Affine,
}

impl<'b> Fill<'b> {
    /// Moves, scales or rotates the shape (after the painter's transform).
    pub fn transform(mut self, transform: Affine) -> Self {
        self.local = transform;
        self
    }

    /// Fills by the even-odd rule (holes where paths overlap) instead of non-zero.
    pub fn even_odd(mut self) -> Self {
        self.even_odd = true;
        self
    }

    /// Moves, scales or rotates the brush (a gradient or an image) against the shape.
    pub fn brush_transform(mut self, transform: Affine) -> Self {
        self.brush_xf = Some(transform);
        self
    }

    /// Draws it.
    pub fn draw(self) {
        let rule = if self.even_odd {
            peniko::Fill::EvenOdd
        } else {
            peniko::Fill::NonZero
        };
        imaging::Painter::new(self.sink)
            .fill(self.shape, self.brush)
            .fill_rule(rule)
            .brush_transform(self.brush_xf)
            .transform(self.xf * self.local)
            .draw();
    }
}

/// A stroke being configured; `.draw()` draws it.
#[must_use = "a stroke is drawn by `.draw()`"]
pub struct StrokeDraw<'b> {
    sink: &'b mut (dyn PaintSink + 'b),
    shape: imaging::GeometryRef<'b>,
    stroke: &'b Stroke,
    brush: BrushRef<'b>,
    brush_xf: Option<Affine>,
    xf: Affine,
    local: Affine,
}

impl<'b> StrokeDraw<'b> {
    /// Moves, scales or rotates the shape (after the painter's transform; the line width
    /// scales with it).
    pub fn transform(mut self, transform: Affine) -> Self {
        self.local = transform;
        self
    }

    /// Moves, scales or rotates the brush (a gradient or an image) against the shape.
    pub fn brush_transform(mut self, transform: Affine) -> Self {
        self.brush_xf = Some(transform);
        self
    }

    /// Draws it.
    pub fn draw(self) {
        imaging::Painter::new(self.sink)
            .stroke(self.shape, self.stroke, self.brush)
            .brush_transform(self.brush_xf)
            .transform(self.xf * self.local)
            .draw();
    }
}

mod sealed {
    pub trait Sealed {}
}

/// A shape the [`Painter`] fills, strokes or clips to: kurbo's `Rect`, `RoundedRect`, `BezPath`,
/// `Circle`, `Ellipse`, `Line`, `Arc`, `QuadBez` and `CubicBez`, owned or borrowed.
pub trait Shape<'a>: sealed::Sealed {
    #[doc(hidden)]
    fn geometry(self) -> imaging::GeometryRef<'a>;
}

macro_rules! shapes {
    ($($ty:ty),* $(,)?) => {
        $(
            impl sealed::Sealed for $ty {}
            impl<'a> Shape<'a> for $ty {
                fn geometry(self) -> imaging::GeometryRef<'a> {
                    PaintShape::into_geometry_ref(self)
                }
            }
            impl sealed::Sealed for &$ty {}
            impl<'a> Shape<'a> for &'a $ty {
                fn geometry(self) -> imaging::GeometryRef<'a> {
                    PaintShape::into_geometry_ref(self)
                }
            }
        )*
    };
}

shapes!(
    Rect,
    RoundedRect,
    BezPath,
    kurbo::Circle,
    kurbo::Ellipse,
    kurbo::Line,
    kurbo::Arc,
    kurbo::QuadBez,
    kurbo::CubicBez,
);
