//! Text shaping: shared Parley contexts and the measured text leaf.

use std::cell::RefCell;
use std::sync::Arc;

use masonry::core::BrushIndex;
use masonry::parley::fontique::{Blob, FallbackKey, GenericFamily, Script};
use masonry::parley::style::{FontWeight, StyleProperty};
use masonry::parley::{FontContext, FontFamily, Layout, LayoutContext};
use masonry::peniko::Color;

/// Scripts for which registered fonts are added to the fallback chain. `Zyyy` (common)
/// covers symbols, arrows, punctuation and emoji.
const SCRIPTS: &[[u8; 4]] = &[
    *b"Zyyy", *b"Zinh", *b"Latn", *b"Grek", *b"Cyrl", *b"Arab", *b"Hebr", *b"Deva", *b"Thai",
    *b"Hani", *b"Hira", *b"Kana", *b"Hang",
];

/// Shared Parley contexts.
pub struct Fonts {
    pub(crate) fcx: FontContext,
    pub(crate) lcx: LayoutContext<BrushIndex>,
    registered: Vec<&'static [u8]>,
    monospace: Vec<usize>,
}

thread_local! {
    static FONTS: RefCell<Fonts> = RefCell::new(Fonts::new());
}

/// Runs `f` with the shared font and layout contexts.
pub fn with_fonts<R>(f: impl FnOnce(&mut Fonts) -> R) -> R {
    FONTS.with(|fonts| f(&mut fonts.borrow_mut()))
}

/// Marks `data` as the monospace font: when registered it also becomes the first family
/// of the generic `monospace`.
pub fn mark_monospace(data: &'static [u8]) {
    with_fonts(|f| {
        let key = data.as_ptr() as usize;
        if !f.monospace.contains(&key) {
            f.monospace.push(key);
        }
    });
}

/// Registers a font and adds its families to the fallback chains, so text in any font can use
/// it for glyphs it lacks.
pub fn register_font(data: &'static [u8]) {
    with_fonts(|f| f.register(data));
    crate::tree::with_tree(|t| t.reshape_all());
}

/// Every font registered so far (also used for text inside SVGs).
pub fn registered_fonts() -> Vec<&'static [u8]> {
    with_fonts(|f| f.registered.clone())
}

impl Fonts {
    fn new() -> Self {
        Self {
            fcx: FontContext::new(),
            lcx: LayoutContext::new(),
            registered: Vec::new(),
            monospace: Vec::new(),
        }
    }

    fn register(&mut self, data: &'static [u8]) {
        if !self.registered.iter().any(|d| std::ptr::eq(*d, data)) {
            self.registered.push(data);
        }
        let families: Vec<_> = self
            .fcx
            .collection
            .register_fonts(Blob::new(Arc::new(data)), None)
            .into_iter()
            .map(|(family, _)| family)
            .collect();
        if self.monospace.contains(&(data.as_ptr() as usize)) {
            let rest: Vec<_> = self
                .fcx
                .collection
                .generic_families(GenericFamily::Monospace)
                .filter(|f| !families.contains(f))
                .collect();
            self.fcx.collection.set_generic_families(
                GenericFamily::Monospace,
                families.iter().copied().chain(rest),
            );
        }
        for script in SCRIPTS {
            self.fcx.collection.append_fallbacks(
                FallbackKey::new(Script::from_bytes(*script), None),
                families.iter().copied(),
            );
        }
        // Registering an empty blob makes the context forget what it resolved before the
        // fallbacks existed.
        self.fcx.collection.register_fonts(Blob::new(Arc::new(Vec::<u8>::new())), None);
    }
}

/// How a text leaf looks apart from its color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: f32,
    pub italic: bool,
    pub mono: bool,
    pub family: Option<&'static str>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self { size: 15.0, weight: 400.0, italic: false, mono: false, family: None }
    }
}

impl TextStyle {
    /// Pushes this style as the defaults of a Parley builder.
    pub fn apply<'a, B: DefaultStyle<'a>>(&self, b: &mut B) {
        b.set(StyleProperty::FontSize(self.size));
        b.set(StyleProperty::Brush(BrushIndex(0)));
        if self.weight != 400.0 {
            b.set(StyleProperty::FontWeight(FontWeight::new(self.weight)));
        }
        if self.italic {
            b.set(StyleProperty::FontStyle(masonry::parley::style::FontStyle::Italic));
        }
        if self.mono {
            b.set(StyleProperty::FontFamily(GenericFamily::Monospace.into()));
        } else if let Some(f) = self.family {
            b.set(StyleProperty::FontFamily(FontFamily::named(f)));
        }
    }
}

/// Something that takes default style properties.
pub trait DefaultStyle<'a> {
    fn set(&mut self, p: StyleProperty<'static, BrushIndex>);
}

impl<'a, 'b> DefaultStyle<'b> for masonry::parley::RangedBuilder<'a, BrushIndex> {
    fn set(&mut self, p: StyleProperty<'static, BrushIndex>) {
        self.push_default(p);
    }
}

/// Shapes `text` in one style.
pub fn shape(text: &str, style: &TextStyle, scale: f32) -> Layout<BrushIndex> {
    with_fonts(|f| {
        let Fonts { fcx, lcx, .. } = f;
        let mut b = lcx.ranged_builder(fcx, text, scale, true);
        style.apply(&mut b);
        b.build(text)
    })
}

/// What a text leaf does with text wider than its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Overflow {
    /// Runs over (and is cut by whoever clips).
    #[default]
    Visible,
    /// One line, cut at the box.
    Clip,
    /// One line, with an ellipsis where it is cut.
    Ellipsis,
    /// Wraps onto several lines.
    Wrap,
}

/// A run of text in one style; the leaf's measure context.
pub struct TextLeaf {
    pub text: String,
    pub style: TextStyle,
    /// `None` inherits the closest ancestor's text color.
    pub color: Option<Color>,
    pub overflow: Overflow,
    /// Derives the size from the theme (so it follows theme changes).
    pub rule: Option<fn(&crate::Theme) -> f32>,
    layout: Option<Layout<BrushIndex>>,
    broken_at: Option<Option<f32>>,
    last: Option<(Option<f32>, (f32, f32))>,
    /// The layout of the text cut for an ellipsis, with the width it was cut for.
    cut: Option<(u32, Layout<BrushIndex>)>,
}

impl TextLeaf {
    pub fn new(text: String, style: TextStyle, color: Option<Color>, overflow: Overflow) -> Self {
        Self { text, style, color, overflow, rule: None, layout: None, broken_at: None, last: None, cut: None }
    }

    /// Drops the shaped layout (text or style changed).
    pub fn invalidate(&mut self) {
        self.layout = None;
        self.broken_at = None;
        self.last = None;
        self.cut = None;
    }

    fn wraps(&self) -> bool {
        self.overflow == Overflow::Wrap
    }

    fn shaped(&mut self) -> &mut Layout<BrushIndex> {
        let (text, style) = (&self.text, self.style);
        self.layout.get_or_insert_with(|| shape(text, &style, 1.0))
    }

    /// Size for a maximum width. Shapes once; line breaking is redone only for a new width.
    pub fn measure(&mut self, max_width: Option<f32>) -> (f32, f32) {
        let max_width = if self.wraps() { max_width } else { None };
        if let Some((w, r)) = self.last {
            if w == max_width {
                return r;
            }
        }
        let layout = self.shaped();
        layout.break_all_lines(max_width);
        let r = (layout.full_width().ceil(), layout.height().ceil());
        self.broken_at = Some(max_width);
        self.last = Some((max_width, r));
        r
    }

    /// The layout, broken for painting at `width`. With an ellipsis, the layout of the text
    /// cut to fit.
    pub fn layout_for(&mut self, width: f32) -> &Layout<BrushIndex> {
        if self.overflow == Overflow::Ellipsis {
            let natural = self.measure(None).0;
            if natural > width + 0.5 {
                let key = width.round() as u32;
                if !matches!(&self.cut, Some((w, _)) if *w == key) {
                    let text = self.fit_ellipsis(width);
                    let mut layout = shape(&text, &self.style, 1.0);
                    layout.break_all_lines(None);
                    self.cut = Some((key, layout));
                }
                return &self.cut.as_ref().unwrap().1;
            }
        }
        let want = if self.wraps() { Some(width) } else { None };
        let layout = self.shaped();
        if self.broken_at != Some(want) {
            let layout = self.layout.as_mut().unwrap();
            layout.break_all_lines(want);
            self.broken_at = Some(want);
        }
        self.layout.as_ref().unwrap()
    }

    /// Whether the text is cut with an ellipsis at `width`.
    pub fn is_cut(&mut self, width: f32) -> bool {
        self.overflow == Overflow::Ellipsis && self.measure(None).0 > width + 0.5
    }

    /// The longest prefix that fits `width` together with "…".
    fn fit_ellipsis(&self, width: f32) -> String {
        let chars: Vec<(usize, char)> = self.text.char_indices().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        let fits = |n: usize| {
            let end = chars.get(n).map(|c| c.0).unwrap_or(self.text.len());
            let candidate = format!("{}…", self.text[..end].trim_end());
            let mut l = shape(&candidate, &self.style, 1.0);
            l.break_all_lines(None);
            l.full_width() <= width
        };
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let end = chars.get(lo).map(|c| c.0).unwrap_or(self.text.len());
        format!("{}…", self.text[..end].trim_end())
    }
}
