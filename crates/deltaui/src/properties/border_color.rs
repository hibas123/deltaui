use peniko::BrushRef;
use peniko::color::{AlphaColor, Srgb};

/// The color of a widget's border.
#[expect(missing_docs, reason = "field names are self-descriptive")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderColor {
    pub color: AlphaColor<Srgb>,
}

// ---

impl BorderColor {
    pub(crate) fn static_default() -> &'static Self {
        static DEFAULT: BorderColor = BorderColor {
            color: AlphaColor::TRANSPARENT,
        };
        &DEFAULT
    }
}

impl Default for BorderColor {
    fn default() -> Self {
        *Self::static_default()
    }
}

impl<'a> From<&'a BorderColor> for BrushRef<'a> {
    fn from(color: &'a BorderColor) -> Self {
        Self::Solid(color.color)
    }
}

impl BorderColor {
    /// Creates new `BorderColor` with given value.
    pub const fn new(color: AlphaColor<Srgb>) -> Self {
        Self { color }
    }

    /// Returns `false` if the color can be safely treated as non-existent.
    ///
    /// May have false positives.
    pub const fn is_visible(&self) -> bool {
        let alpha = self.color.components[3];
        alpha != 0.0
    }
}
