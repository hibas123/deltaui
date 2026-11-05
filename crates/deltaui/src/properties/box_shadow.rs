use crate::layout::Length;
use imaging::{BlurredRoundedRect, Composite, Painter};
use kurbo::{Affine, BezPath, Insets, Point, Rect, RoundedRect, Shape as _};
use peniko::color::{AlphaColor, Srgb};

// TODO - This is a first implementation of box shadows. A full version would need
// to address the following points:
// - Inset shadows: CSS shadows can be either drop shadows (behind element) or inset
// shadows (inside element). We should implement both and add an `inset` attribute.
// - Spread radius: CSS shadow can change size without changing the blur level using
// a "spread radius" value. We should implement it and add a `spread_radius` value.
// - Corner radius: Right now take our widget's corner radii, and average them to draw a shadow with a single corner radius. Ideally we'd like to match individual values.

/// The drop shadow of a widget.
///
/// Will be invisible if default values are kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShadow {
    /// The shadow's color.
    pub color: AlphaColor<Srgb>,

    /// The offset from the widget to the shadow. A value of zero means the shadow will be exactly be aligned with its widget.
    pub offset: Point,

    /// The distance between the shadow's "inner edge" and the closest fully-transparent point.
    ///
    /// A value of zero means the shadow's edge will be sharp.
    pub blur_radius: Length,
}

impl BoxShadow {
    pub(crate) fn static_default() -> &'static Self {
        static DEFAULT: BoxShadow = BoxShadow {
            color: AlphaColor::TRANSPARENT,
            offset: Point::ZERO,
            blur_radius: Length::ZERO,
        };
        &DEFAULT
    }
}

impl Default for BoxShadow {
    fn default() -> Self {
        *Self::static_default()
    }
}

/// PATCH (deltaui): whether the renderer draws blurred rounded rectangles. Renderers that don't
/// (Vello Hybrid fails the whole frame on one) get a stack of rounded rectangles that follows
/// the same falloff.
static BLUR_SUPPORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// PATCH (deltaui): tells box shadows whether the renderer can draw a blurred rounded rectangle.
pub fn set_blurred_shapes_supported(supported: bool) {
    BLUR_SUPPORTED.store(supported, std::sync::atomic::Ordering::Relaxed);
}

/// PATCH (deltaui): whether the renderer draws blurred shapes and filter groups.
pub(crate) fn blurred_shapes_supported() -> bool {
    BLUR_SUPPORTED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The complementary error function (Abramowitz & Stegun 7.1.26, error below 1.5e-7).
fn erfc(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let y = poly * (-x * x).exp();
    if x >= 0.0 { y } else { 2.0 - y }
}

impl BoxShadow {
    /// Creates a new shadow with the given color and offset.
    pub fn new(color: AlphaColor<Srgb>, offset: impl Into<Point>) -> Self {
        Self {
            color,
            offset: offset.into(),
            blur_radius: Length::ZERO,
        }
    }

    /// Builder method to change the shadow's blur radius.
    pub const fn blur(self, blur_radius: Length) -> Self {
        Self {
            blur_radius,
            ..self
        }
    }

    /// Returns `false` if the shadow can be safely treated as non-existent.
    ///
    /// May have false positives.
    pub const fn is_visible(&self) -> bool {
        let alpha = self.color.components[3];
        alpha != 0.0
    }

    /// Helper function to paint the shadow through imaging's [`Painter`].
    pub fn paint(&self, painter: &mut Painter<'_>, transform: Affine, rect: RoundedRect) {
        if !self.is_visible() {
            return;
        }

        let transform = transform.pre_translate(self.offset.to_vec2());
        let blur_radius = self.blur_radius.get();

        let radius = (rect.radii().bottom_left
            + rect.radii().bottom_right
            + rect.radii().top_left
            + rect.radii().top_right)
            / 4.;

        let std_dev = blur_radius;

        let kernel_size = 2.5 * std_dev;
        let carve_out_rect = rect - self.offset.to_vec2();
        let big_rect = rect.rect().inflate(kernel_size, kernel_size);
        let clip_shape = BezPath::from_iter(
            big_rect
                .path_elements(0.1)
                .chain(carve_out_rect.to_path(0.1).reverse_subpaths()),
        );

        let supported = BLUR_SUPPORTED.load(std::sync::atomic::Ordering::Relaxed);
        painter.with_fill_clip_transformed(clip_shape, transform, |painter| {
            if !supported {
                // PATCH (deltaui): rounded rectangles of growing size, each adding the opacity
                // the Gaussian edge profile needs in its band. Outermost first.
                let sigma = blur_radius.max(0.5);
                let reach = 2.5 * sigma;
                // Enough layers that the steps stay about a pixel and a half wide.
                let layers = ((2.0 * reach / 1.5) as usize).clamp(16, 64);
                let base_alpha = self.color.components[3] as f64;
                let mut covered = 0.0f64;
                for i in 0..layers {
                    let outer = reach - 2.0 * reach * i as f64 / layers as f64;
                    let middle = reach - 2.0 * reach * (i as f64 + 0.5) / layers as f64;
                    // Opacity wanted in this band: 0.5 * erfc(distance / (sigma * sqrt 2)).
                    let wanted =
                        base_alpha * 0.5 * erfc(middle / (sigma * std::f64::consts::SQRT_2));
                    let layer_alpha = if covered < 1.0 {
                        ((wanted - covered) / (1.0 - covered)).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    // Renderers store 8 bits per channel, and Vello Hybrid panics on a
                    // fill that rounds to no opacity: leave faint layers to the next one.
                    if layer_alpha < 2.0 / 255.0 {
                        continue;
                    }
                    covered += (1.0 - covered) * layer_alpha;
                    let grown: Rect = rect.rect().inflate(outer, outer);
                    let shape = RoundedRect::from_rect(grown, (radius + outer).max(0.0));
                    painter
                        .fill(shape, self.color.with_alpha(layer_alpha as f32))
                        .transform(transform)
                        .draw();
                }
                return;
            }
            painter.blurred_rounded_rect(BlurredRoundedRect {
                transform,
                rect: rect.rect(),
                color: self.color,
                radius,
                std_dev: blur_radius,
                composite: Composite::default(),
            });
        });
    }

    /// Helper function that returns how much a given shadow expands the paint rect.
    ///
    /// The returned [`Insets`] are guaranteed to be non-negative.
    pub fn get_insets(&self) -> Insets {
        let blur_radius = self.blur_radius.get();
        Insets {
            x0: (blur_radius - self.offset.x).max(0.),
            y0: (blur_radius - self.offset.y).max(0.),
            x1: (blur_radius + self.offset.x).max(0.),
            y1: (blur_radius + self.offset.y).max(0.),
        }
    }
}
