use kurbo::RoundedRectRadii;
use crate::layout::Length;


/// The radius of each of a widget's box corners.
// PATCH (deltaui): one radius per corner (was a single `radius`), for asymmetric corners.
#[expect(missing_docs, reason = "field names are self-descriptive")]
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct CornerRadius {
    pub top_left: Length,
    pub top_right: Length,
    pub bottom_right: Length,
    pub bottom_left: Length,
}

impl CornerRadius {
    #[allow(dead_code)]
    pub(crate) fn static_default() -> &'static Self {
        static DEFAULT: CornerRadius = CornerRadius::all(Length::ZERO);
        &DEFAULT
    }
}

impl CornerRadius {
    /// Creates new `CornerRadius` with the same value on every corner.
    pub const fn all(radius: Length) -> Self {
        Self::new(radius, radius, radius, radius)
    }

    /// Creates new `CornerRadius` from the radii of the corners, clockwise from the top left.
    pub const fn new(
        top_left: Length,
        top_right: Length,
        bottom_right: Length,
        bottom_left: Length,
    ) -> Self {
        Self {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }

    /// The largest radius of the four corners.
    pub const fn max(&self) -> Length {
        self.top_left
            .max(self.top_right)
            .max(self.bottom_right)
            .max(self.bottom_left)
    }

    /// The radii as kurbo's, in logical pixels, each reduced by `inset` (at least 0).
    pub fn radii_inset(&self, inset: Length) -> RoundedRectRadii {
        RoundedRectRadii::new(
            self.top_left.saturating_sub(inset).get(),
            self.top_right.saturating_sub(inset).get(),
            self.bottom_right.saturating_sub(inset).get(),
            self.bottom_left.saturating_sub(inset).get(),
        )
    }
}
