// PATCH (deltaui): the default text size as a property, so a theme can set it for all labels and
// text areas and change it at runtime. A size set explicitly with `StyleProperty::FontSize`
// wins over it.

use std::any::TypeId;

use crate::core::{Property, UpdateCtx};
use crate::theme;

/// The size of the text of a widget in logical pixels, unless the widget sets its own
/// [`FontSize`](crate::parley::StyleProperty::FontSize).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSize(pub f32);

impl Property for TextSize {
    fn static_default() -> &'static Self {
        static DEFAULT: TextSize = TextSize(theme::TEXT_SIZE_NORMAL);
        &DEFAULT
    }
}

impl Default for TextSize {
    fn default() -> Self {
        *Self::static_default()
    }
}

impl TextSize {
    /// Helper function to be called in [`Widget::property_changed`](crate::core::Widget::property_changed).
    pub fn prop_changed(ctx: &mut UpdateCtx<'_>, property_type: TypeId) {
        if property_type != TypeId::of::<Self>() {
            return;
        }
        ctx.request_layout();
    }
}
