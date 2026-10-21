// SPDX-License-Identifier: Apache-2.0

use crate::core::{Property, UsesProperty, Widget};
use crate::layout::Length;
use crate::peniko::color::{AlphaColor, Srgb};

// Every widget can have an accent bar.
impl<W: Widget> UsesProperty<AccentBar> for W {}

/// PATCH (deltaui): a bar along the left edge of a widget's box, drawn over its border and
/// following the rounding of its left corners (CSS `border-left: 3px solid`, but only painted:
/// it takes no space, so pair it with padding). Invisible with the default values.
#[expect(missing_docs, reason = "field names are self-descriptive")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccentBar {
    pub width: Length,
    pub color: AlphaColor<Srgb>,
}

impl Property for AccentBar {
    fn static_default() -> &'static Self {
        static DEFAULT: AccentBar = AccentBar {
            width: Length::ZERO,
            color: AlphaColor::TRANSPARENT,
        };
        &DEFAULT
    }
}

impl Default for AccentBar {
    fn default() -> Self {
        *Self::static_default()
    }
}

impl AccentBar {
    /// A bar of `width` in `color`.
    pub const fn new(width: Length, color: AlphaColor<Srgb>) -> Self {
        Self { width, color }
    }

    /// Whether anything is drawn.
    pub fn is_visible(&self) -> bool {
        self.width.get() > 0.0 && self.color.components[3] != 0.0
    }
}
