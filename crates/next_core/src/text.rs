use std::sync::Arc;

use masonry::core::BrushIndex;
use masonry::parley::fontique::Blob;
use masonry::parley::style::StyleProperty;
use masonry::parley::{FontContext, FontFamily, Layout, LayoutContext};
use masonry::peniko::Color;

/// Shared Parley contexts.
pub struct Fonts {
    fcx: FontContext,
    lcx: LayoutContext<BrushIndex>,
    family: Option<&'static str>,
}

impl Fonts {
    pub fn new(font: Option<&'static [u8]>, family: Option<&'static str>) -> Self {
        let mut fcx = FontContext::new();
        if let Some(data) = font {
            fcx.collection.register_fonts(Blob::new(Arc::new(data)), None);
        }
        Self { fcx, lcx: LayoutContext::new(), family }
    }

    fn shape(&mut self, text: &str, size: f32) -> Layout<BrushIndex> {
        let mut b = self.lcx.ranged_builder(&mut self.fcx, text, 1.0, true);
        b.push_default(StyleProperty::FontSize(size));
        b.push_default(StyleProperty::Brush(BrushIndex(0)));
        if let Some(f) = self.family {
            b.push_default(FontFamily::named(f));
        }
        b.build(text)
    }
}

/// A run of text in one style; the leaf's measure context.
pub struct TextLeaf {
    pub text: String,
    pub size: f32,
    pub color: Color,
    pub wrap: bool,
    layout: Option<Layout<BrushIndex>>,
    broken_at: Option<Option<f32>>,
    last: Option<(Option<f32>, (f32, f32))>,
}

impl TextLeaf {
    pub fn new(text: String, size: f32, color: Color, wrap: bool) -> Self {
        Self { text, size, color, wrap, layout: None, broken_at: None, last: None }
    }

    /// Drops the shaped layout (text or size changed).
    pub fn invalidate(&mut self) {
        self.layout = None;
        self.broken_at = None;
        self.last = None;
    }

    /// Size for a maximum width. Shapes once; line breaking is redone only for a new width.
    pub fn measure(&mut self, fonts: &mut Fonts, max_width: Option<f32>) -> (f32, f32) {
        let max_width = if self.wrap { max_width } else { None };
        if let Some((w, r)) = self.last {
            if w == max_width {
                return r;
            }
        }
        let layout = self.layout.get_or_insert_with(|| fonts.shape(&self.text, self.size));
        layout.break_all_lines(max_width);
        self.broken_at = Some(max_width);
        let r = (layout.full_width().ceil(), layout.height().ceil());
        self.last = Some((max_width, r));
        r
    }

    /// The layout, broken for painting at `width`.
    pub fn layout_for(&mut self, fonts: &mut Fonts, width: f32) -> &Layout<BrushIndex> {
        let want = if self.wrap { Some(width) } else { None };
        let layout = self.layout.get_or_insert_with(|| fonts.shape(&self.text, self.size));
        if self.broken_at != Some(want) {
            layout.break_all_lines(want);
            self.broken_at = Some(want);
        }
        layout
    }
}
