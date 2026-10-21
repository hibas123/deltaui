// SPDX-License-Identifier: Apache-2.0

use crate::core::{Property, UsesProperty, Widget};
use crate::layout::Length;
use crate::peniko::color::{AlphaColor, Srgb};

// Every widget can have corner marks.
impl<W: Widget> UsesProperty<CornerMarks> for W {}

/// PATCH (deltaui): bracket marks at the top left and bottom right corners of a widget's box,
/// like the corner decorations of Cybercore's cards and modals: an "L" of `thickness` whose
/// arms are `length` long, painted over the border. They take no space. Invisible with the
/// default values.
#[expect(missing_docs, reason = "field names are self-descriptive")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerMarks {
    pub length: Length,
    pub thickness: Length,
    pub color: AlphaColor<Srgb>,
}

impl Property for CornerMarks {
    fn static_default() -> &'static Self {
        static DEFAULT: CornerMarks = CornerMarks {
            length: Length::ZERO,
            thickness: Length::ZERO,
            color: AlphaColor::TRANSPARENT,
        };
        &DEFAULT
    }
}

impl Default for CornerMarks {
    fn default() -> Self {
        *Self::static_default()
    }
}

impl CornerMarks {
    /// Marks with arms of `length` and a line width of `thickness`.
    pub const fn new(length: Length, thickness: Length, color: AlphaColor<Srgb>) -> Self {
        Self {
            length,
            thickness,
            color,
        }
    }

    /// Whether anything is drawn.
    pub fn is_visible(&self) -> bool {
        self.length.get() > 0.0 && self.thickness.get() > 0.0 && self.color.components[3] != 0.0
    }
}
