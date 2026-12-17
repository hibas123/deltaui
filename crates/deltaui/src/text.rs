//! Text shaping: shared Parley contexts and the measured text leaf.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use crate::paint_util::BrushIndex;
use parley::fontique::{self, Blob, FallbackKey, GenericFamily, Script};
use parley::style::{FontWeight, StyleProperty};
use parley::{FontContext, FontFamily, Layout, LayoutContext};
use peniko::Color;

/// Scripts every registered font is a fallback for: `Zyyy` (common) covers symbols, arrows,
/// punctuation and emoji, `Zinh` (inherited) combining marks. The others come from the font's
/// own characters ([`covered_scripts`]).
const ALWAYS: &[[u8; 4]] = &[*b"Zyyy", *b"Zinh"];

/// The scripts a font has characters for, from its character map (in the order of their
/// ISO 15924 codes).
fn covered_scripts(data: &[u8], fonts: &[fontique::FontInfo]) -> Vec<Script> {
    use skrifa::MetadataProvider;
    use unicode_script::{Script as Uscript, UnicodeScript};
    let mut found = std::collections::BTreeSet::new();
    for info in fonts {
        let Ok(font) = skrifa::FontRef::from_index(data, info.index()) else {
            continue;
        };
        for (codepoint, _) in font.charmap().mappings() {
            let Some(c) = char::from_u32(codepoint) else {
                continue;
            };
            let script = c.script();
            if matches!(
                script,
                Uscript::Common | Uscript::Inherited | Uscript::Unknown
            ) {
                continue;
            }
            if let Ok(tag) = <[u8; 4]>::try_from(script.short_name().as_bytes()) {
                found.insert(tag);
            }
        }
    }
    found.into_iter().map(Script::from_bytes).collect()
}

/// The bytes of a font file (TTF, OTF or TTC): `include_bytes!(..)`, a `Vec<u8>` read at run
/// time (from a file, the network), an `Arc<[u8]>` or a [`peniko::Blob`]. Cheap to clone; a
/// clone is the same font, so pass clones of one `FontData` (not two copies of the bytes) to
/// [`mark_default`] and [`register_font`].
#[derive(Clone)]
pub struct FontData(Blob<u8>);

impl FontData {
    /// The bytes.
    pub fn bytes(&self) -> &[u8] {
        self.0.data()
    }

    /// The same font has the same key (its bytes' address and length).
    fn key(&self) -> (usize, usize) {
        let d = self.0.data();
        (d.as_ptr() as usize, d.len())
    }

    /// As a fontique blob.
    pub fn blob(&self) -> Blob<u8> {
        self.0.clone()
    }
}

impl std::fmt::Debug for FontData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FontData({} bytes)", self.0.len())
    }
}

impl From<&'static [u8]> for FontData {
    fn from(data: &'static [u8]) -> Self {
        Self(Blob::new(Arc::new(data)))
    }
}

impl<const N: usize> From<&'static [u8; N]> for FontData {
    fn from(data: &'static [u8; N]) -> Self {
        Self(Blob::new(Arc::new(&data[..])))
    }
}

impl From<Vec<u8>> for FontData {
    fn from(data: Vec<u8>) -> Self {
        Self(Blob::new(Arc::new(data)))
    }
}

impl From<Arc<[u8]>> for FontData {
    fn from(data: Arc<[u8]>) -> Self {
        Self(Blob::new(Arc::new(data)))
    }
}

impl From<Blob<u8>> for FontData {
    fn from(blob: Blob<u8>) -> Self {
        Self(blob)
    }
}

/// A family name that lives as long as the program: `&'static str` is returned as it is; any
/// other name is copied once (the same name gives the same `&'static str`). Family names come
/// from a small set (the fonts an app has), so this keeps [`TextStyle`] `Copy` without leaking
/// per use. The family setters (`TextView::family`, `Span::family`, …) call it themselves.
pub fn family_name(name: impl AsRef<str>) -> &'static str {
    thread_local! {
        static NAMES: RefCell<std::collections::HashSet<&'static str>> = RefCell::default();
    }
    let name = name.as_ref();
    NAMES.with(|names| {
        let mut names = names.borrow_mut();
        if let Some(known) = names.get(name) {
            return *known;
        }
        let interned: &'static str = Box::leak(name.to_owned().into_boxed_str());
        names.insert(interned);
        interned
    })
}

/// Shared Parley contexts.
pub struct Fonts {
    pub(crate) fcx: FontContext,
    pub(crate) lcx: LayoutContext<BrushIndex>,
    registered: Vec<FontData>,
    monospace: Vec<(usize, usize)>,
    /// Fonts that were marked to be the default (sans-serif / system UI) font.
    default: Vec<(usize, usize)>,
    /// The families each registered font brought, so registering it again adds nothing.
    families_of: std::collections::HashMap<(usize, usize), Vec<fontique::FamilyId>>,
    /// Fonts that are registered when text first asks for one of their families.
    lazy: Vec<LazyFont>,
}

/// A font that is only loaded and parsed when text first asks for one of its families.
struct LazyFont {
    families: Vec<String>,
    load: Box<dyn FnOnce() -> FontData>,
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
pub fn mark_monospace(data: impl Into<FontData>) {
    let key = data.into().key();
    with_fonts(|f| {
        if !f.monospace.contains(&key) {
            f.monospace.push(key);
        }
    });
}

/// Marks `data` as the default font: when registered it also becomes the first family of the
/// generic `sans-serif` and `system-ui`, which is what text without a family (buttons, labels,
/// inputs and their placeholders) uses.
pub fn mark_default(data: impl Into<FontData>) {
    let key = data.into().key();
    with_fonts(|f| {
        if !f.default.contains(&key) {
            f.default.push(key);
        }
    });
}

/// Makes the registered family `name` the default font of text without a family, replacing
/// what was before (also at runtime: all text is shaped again). Does nothing if no registered
/// or installed font has that family. Fonts are not registered again, so switching back and
/// forth does not grow the font collection.
pub fn set_default_family(name: &str) {
    ensure_family(name);
    if with_fonts(|f| f.set_generic(&[GenericFamily::SansSerif, GenericFamily::SystemUi], name)) {
        crate::tree::with_tree(|t| t.reshape_all());
    }
}

/// Like [`set_default_family`] for the generic `monospace` (`.mono()` text, code, the terminal).
pub fn set_monospace_family(name: &str) {
    ensure_family(name);
    if with_fonts(|f| f.set_generic(&[GenericFamily::Monospace], name)) {
        crate::tree::with_tree(|t| t.reshape_all());
    }
}

/// Registers a font and adds its families to the fallback chains, so text in any font can use
/// it for glyphs it lacks.
pub fn register_font(data: impl Into<FontData>) {
    let data = data.into();
    with_fonts(|f| f.register(data));
    crate::tree::with_tree(|t| t.reshape_all());
}

static SYMBOLS: &[u8] = include_bytes!("../assets/fonts/Symbols-Subset.ttf");
static SYMBOLS2: &[u8] = include_bytes!("../assets/fonts/Symbols2-Subset.ttf");

/// The symbols that the bundled Roboto lacks (arrows `← → ↑ ↓ ↔`, triangles `▲ ▼ ◀ ▶ ▸ ▾`, `✓ ✗ ✕`,
/// `● ○ ■ □ ★ ♥`, `⌘ ⇧ ⌥ ⏎`), as two small fonts (5 KB in all, Noto, OFL) registered as glyph
/// fallbacks. They are registered on every platform by themselves, after the system's fonts, so
/// these symbols show even where no installed font has them; calling this again does nothing.
pub fn register_symbol_fonts() {
    register_font(SYMBOLS);
    register_font(SYMBOLS2);
}

/// Registers a font that is loaded and parsed only when text first asks for one of `families`
/// (by name: `.family(..)`, a rich text span, [`set_default_family`], [`set_monospace_family`]).
/// `load` returns the font's bytes and runs at most once, on the UI thread, right before that
/// text is shaped. Registering fonts costs time on the UI thread (they are parsed), so an app
/// with several font sets starts faster by registering only the active one eagerly.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// register_font_lazy(&["Orbitron"], || std::fs::read("fonts/Orbitron.ttf").unwrap_or_default());
/// # }; }
/// ```
///
/// Until it is loaded, the font isn't used as a fallback for glyphs other fonts lack either; call
/// [`register_font`] for fonts that must be.
pub fn register_font_lazy<F: Into<FontData>>(
    families: &[&str],
    load: impl FnOnce() -> F + 'static,
) {
    let families = families.iter().map(|f| (*f).to_owned()).collect();
    with_fonts(|f| {
        f.lazy.push(LazyFont {
            families,
            load: Box::new(move || load().into()),
        })
    });
}

/// Loads the lazy font with the family `name`, if there is one (before text in that family is
/// shaped).
pub(crate) fn ensure_family(name: &str) {
    with_fonts(|f| f.ensure_family(name));
}

/// Every font registered so far (also used for text inside SVGs).
pub fn registered_fonts() -> Vec<FontData> {
    with_fonts(|f| f.registered.clone())
}

impl Fonts {
    fn new() -> Self {
        #[cfg(target_os = "android")]
        crate::android::mark("fonts: scan begin");
        let fcx = FontContext::new();
        #[cfg(target_os = "android")]
        crate::android::mark("fonts: scan end");
        #[allow(unused_mut)]
        let mut fonts = Self {
            fcx,
            lcx: LayoutContext::new(),
            registered: Vec::new(),
            monospace: Vec::new(),
            default: Vec::new(),
            families_of: Default::default(),
            lazy: Vec::new(),
        };
        // The font library takes "monospace" from Android's font list, where it is a name with
        // no files it reads: without this, monospaced text comes out in the proportional font.
        // This is the file that list means.
        #[cfg(target_os = "android")]
        fonts.set_generic(&[GenericFamily::Monospace], "Droid Sans Mono");
        // The last fallback for symbols (CON-05): the system's fonts come first. (The web host
        // registers them itself, after its bundled text font.)
        #[cfg(not(target_arch = "wasm32"))]
        {
            fonts.register(SYMBOLS.into());
            fonts.register(SYMBOLS2.into());
        }
        #[cfg(target_os = "android")]
        fonts.symbols_for_latin();
        fonts
    }

    /// A symbol on its own (an arrow, a check mark) is looked up as Latin text. On Android
    /// the only fallback of Latin text is the default font, which lacks most of them, and
    /// nothing else is asked: so the fonts with symbols go behind it.
    #[cfg(target_os = "android")]
    fn symbols_for_latin(&mut self) {
        let bundled: Vec<_> = [SYMBOLS, SYMBOLS2]
            .iter()
            .filter_map(|b| self.families_of.get(&(b.as_ptr() as usize, b.len())))
            .flatten()
            .copied()
            .collect();
        let collection = &mut self.fcx.collection;
        // The phone's own symbols come as two files of one family, of which only one would be
        // looked at: the larger one gets a name of its own.
        let system = std::fs::read("/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf")
            .map(|data| {
                collection.register_fonts(
                    Blob::new(Arc::new(data)),
                    Some(fontique::FontInfoOverride {
                        family_name: Some("deltaui system symbols"),
                        ..Default::default()
                    }),
                )
            })
            .unwrap_or_default();
        let mut families: Vec<_> = collection
            .generic_families(GenericFamily::SansSerif)
            .collect();
        families.extend(bundled);
        families.extend(system.into_iter().map(|(family, _)| family));
        collection.set_fallbacks(
            FallbackKey::new(Script::from_bytes(*b"Latn"), None),
            families.into_iter(),
        );
    }

    /// Registers the lazy font that brings the family `name`, if there is one and it wasn't
    /// loaded yet. Returns whether it did.
    fn ensure_family(&mut self, name: &str) -> bool {
        let Some(at) = self
            .lazy
            .iter()
            .position(|l| l.families.iter().any(|f| f == name))
        else {
            return false;
        };
        let font = self.lazy.remove(at);
        let data = (font.load)();
        self.register(data);
        true
    }

    /// Puts the family `name` first in the lists of `generics`; whether there is such a family.
    fn set_generic(&mut self, generics: &[GenericFamily], name: &str) -> bool {
        let Some(id) = self.fcx.collection.family_id(name) else {
            return false;
        };
        for generic in generics {
            let rest: Vec<_> = self
                .fcx
                .collection
                .generic_families(*generic)
                .filter(|f| *f != id)
                .collect();
            self.fcx
                .collection
                .set_generic_families(*generic, std::iter::once(id).chain(rest));
        }
        forget_shared_layouts();
        // What was resolved before is stale now.
        self.fcx
            .collection
            .register_fonts(Blob::new(Arc::new(Vec::<u8>::new())), None);
        true
    }

    fn register(&mut self, data: FontData) {
        forget_shared_layouts();
        let key = data.key();
        if !self.registered.iter().any(|d| d.key() == key) {
            self.registered.push(data.clone());
        }
        let known = self.families_of.contains_key(&key);
        let mut scripts = Vec::new();
        let families: Vec<_> = match self.families_of.get(&key) {
            Some(known) => known.clone(),
            None => {
                let registered = self.fcx.collection.register_fonts(data.blob(), None);
                let infos: Vec<_> = registered
                    .iter()
                    .flat_map(|(_, fonts)| fonts.iter().cloned())
                    .collect();
                scripts = covered_scripts(data.bytes(), &infos);
                let new: Vec<_> = registered.into_iter().map(|(family, _)| family).collect();
                self.families_of.insert(key, new.clone());
                new
            }
        };
        if self.default.contains(&key) {
            for generic in [GenericFamily::SansSerif, GenericFamily::SystemUi] {
                let rest: Vec<_> = self
                    .fcx
                    .collection
                    .generic_families(generic)
                    .filter(|f| !families.contains(f))
                    .collect();
                self.fcx
                    .collection
                    .set_generic_families(generic, families.iter().copied().chain(rest));
            }
        }
        if self.monospace.contains(&key) {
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
        if known {
            self.fcx
                .collection
                .register_fonts(Blob::new(Arc::new(Vec::<u8>::new())), None);
            return;
        }
        let always = ALWAYS.iter().map(|s| Script::from_bytes(*s));
        // A font the app adds comes before the system's fonts (the app chose it); the bundled
        // symbol fonts are the last resort and stay behind them.
        let bundled = [SYMBOLS, SYMBOLS2]
            .iter()
            .any(|b| (b.as_ptr() as usize, b.len()) == key);
        for script in always.chain(scripts) {
            let key = FallbackKey::new(script, None);
            if bundled {
                self.fcx
                    .collection
                    .append_fallbacks(key, families.iter().copied());
            } else {
                let rest: Vec<_> = self
                    .fcx
                    .collection
                    .fallback_families(key)
                    .filter(|f| !families.contains(f))
                    .collect();
                self.fcx
                    .collection
                    .set_fallbacks(key, families.iter().copied().chain(rest));
            }
        }
        // Registering an empty blob makes the context forget what it resolved before the
        // fallbacks existed.
        self.fcx
            .collection
            .register_fonts(Blob::new(Arc::new(Vec::<u8>::new())), None);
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
    /// Extra space after every glyph (px).
    pub letter_spacing: f32,
    /// A multiple of the font size; `None`: the font's own line height.
    pub line_height: Option<f32>,
    /// OpenType features in CSS syntax, e.g. `"tnum, zero"`.
    pub features: Option<&'static str>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 15.0,
            weight: 400.0,
            italic: false,
            mono: false,
            family: None,
            letter_spacing: 0.0,
            line_height: None,
            features: None,
        }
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
            b.set(StyleProperty::FontStyle(parley::style::FontStyle::Italic));
        }
        if self.mono {
            b.set(StyleProperty::FontFamily(GenericFamily::Monospace.into()));
        } else if let Some(f) = self.family {
            b.set(StyleProperty::FontFamily(FontFamily::named(f)));
        }
        if self.letter_spacing != 0.0 {
            b.set(StyleProperty::LetterSpacing(self.letter_spacing));
        }
        if let Some(h) = self.line_height {
            b.set(StyleProperty::LineHeight(
                parley::LineHeight::FontSizeRelative(h),
            ));
        }
        if let Some(features) = self.features {
            b.set(StyleProperty::FontFeatures(parley::FontFeatures::Source(
                features.into(),
            )));
        }
    }
}

/// Something that takes default style properties.
pub trait DefaultStyle<'a> {
    fn set(&mut self, p: StyleProperty<'static, BrushIndex>);
}

impl<'a, 'b> DefaultStyle<'b> for parley::RangedBuilder<'a, BrushIndex> {
    fn set(&mut self, p: StyleProperty<'static, BrushIndex>) {
        self.push_default(p);
    }
}

/// Shapes `text` in one style.
pub fn shape(text: &str, style: &TextStyle, scale: f32) -> Layout<BrushIndex> {
    shape_with(text, style, scale, false)
}

/// Shapes text that is broken into lines: with `anywhere`, a word wider than the line is
/// broken inside (CSS `overflow-wrap: anywhere`) instead of running over the box.
fn shape_with(text: &str, style: &TextStyle, scale: f32, anywhere: bool) -> Layout<BrushIndex> {
    if let Some(family) = style.family {
        ensure_family(family);
    }
    with_fonts(|f| {
        let Fonts { fcx, lcx, .. } = f;
        let mut b = lcx.ranged_builder(fcx, text, scale, true);
        style.apply(&mut b);
        if anywhere {
            b.push_default(StyleProperty::OverflowWrap(
                parley::style::OverflowWrap::Anywhere,
            ));
        }
        b.build(text)
    })
}

/// What of a [`TextStyle`] shaping depends on, as a hashable key.
type StyleKey = (
    [u32; 3],
    bool,
    bool,
    Option<&'static str>,
    Option<u32>,
    Option<&'static str>,
);

fn style_key(s: &TextStyle) -> StyleKey {
    (
        [
            s.size.to_bits(),
            s.weight.to_bits(),
            s.letter_spacing.to_bits(),
        ],
        s.italic,
        s.mono,
        s.family,
        s.line_height.map(f32::to_bits),
        s.features,
    )
}

/// Laid out text that is not wrapped, aligned or cut, shared by every leaf showing the same text
/// in the same style (a page of "OK" buttons, a column of "Edit" links): shaped once and kept
/// while a leaf holds it (PERF-10).
#[derive(Default)]
struct SharedLayouts {
    map: HashMap<(Box<str>, StyleKey), Weak<Layout<BrushIndex>>>,
    /// The size at which entries whose layout is gone are dropped.
    prune_at: usize,
}

thread_local! {
    static SHARED: RefCell<SharedLayouts> = RefCell::default();
}

/// The shared single-line layout of `text` in `style`, shaped and broken if no leaf has it yet.
fn shared_layout(text: &str, style: &TextStyle) -> Rc<Layout<BrushIndex>> {
    let key = (Box::<str>::from(text), style_key(style));
    if let Some(layout) = SHARED.with(|s| s.borrow().map.get(&key).and_then(Weak::upgrade)) {
        return layout;
    }
    let mut layout = shape(text, style, 1.0);
    layout.break_all_lines(None);
    let layout = Rc::new(layout);
    SHARED.with(|s| {
        let mut s = s.borrow_mut();
        if s.map.len() >= s.prune_at {
            s.map.retain(|_, l| l.strong_count() > 0);
            s.prune_at = (s.map.len() * 2).max(256);
        }
        s.map.insert(key, Rc::downgrade(&layout));
    });
    layout
}

/// Fonts changed: layouts shaped before are stale.
fn forget_shared_layouts() {
    SHARED.with(|s| s.borrow_mut().map.clear());
}

/// How the lines of a text sit in its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum TextAlign {
    /// Left in left-to-right text, right in right-to-left text.
    #[default]
    Start,
    /// Centered.
    Center,
    /// Right in left-to-right text, left in right-to-left text.
    End,
    /// Lines stretched to the width of the box, except the last one.
    Justify,
}

impl TextAlign {
    fn parley(self) -> parley::layout::Alignment {
        use parley::layout::Alignment;
        match self {
            TextAlign::Start => Alignment::Start,
            TextAlign::Center => Alignment::Center,
            TextAlign::End => Alignment::End,
            TextAlign::Justify => Alignment::Justify,
        }
    }
}

/// What a text leaf does with text wider than its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Overflow {
    /// One line that keeps the width of its text: in a row the label does not shrink below it
    /// (the row is pushed wider), and in a box of fixed width the text runs over the box (and is
    /// cut by whoever clips). The only mode where text can leave its box.
    Grow,
    /// One line, cut at the box.
    Clip,
    /// One line, with an ellipsis where it is cut. The default of [`text`](crate::text()).
    #[default]
    Ellipsis,
    /// Wraps onto several lines at the width of the box. A word wider than the box is broken
    /// inside, so wrapped text always fits the width it gets.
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
    /// Where the lines sit in the box.
    pub align: TextAlign,
    /// For wrapping text: at most this many lines, the last one ending in "…" if there is more.
    pub max_lines: Option<u32>,
    // Boxed, like `cut`: most leaves have none of the two (280 bytes each).
    layout: Option<Box<Layout<BrushIndex>>>,
    /// The layout shared with other leaves, for text that is not wrapped and starts at the left.
    shared: Option<Rc<Layout<BrushIndex>>>,
    broken_at: Option<Option<f32>>,
    /// Width of the longest word of wrapping text (what it needs at least).
    min_content: Option<f32>,
    last: Option<(Option<f32>, (f32, f32))>,
    /// The layout of the text cut for an ellipsis, with the width it was cut for.
    cut: Option<Box<(u32, Layout<BrushIndex>)>>,
}

impl TextLeaf {
    pub fn new(text: String, style: TextStyle, color: Option<Color>, overflow: Overflow) -> Self {
        Self {
            text,
            style,
            color,
            overflow,
            rule: None,
            align: TextAlign::Start,
            max_lines: None,
            layout: None,
            shared: None,
            broken_at: None,
            min_content: None,
            last: None,
            cut: None,
        }
    }

    /// Drops the shaped layout (text or style changed).
    pub fn invalidate(&mut self) {
        self.layout = None;
        self.shared = None;
        self.broken_at = None;
        self.min_content = None;
        self.last = None;
        self.cut = None;
    }

    fn wraps(&self) -> bool {
        self.overflow == Overflow::Wrap
    }

    /// Whether the layout is the same for every width (not wrapped, not aligned), so leaves can
    /// share it.
    fn shareable(&self) -> bool {
        !self.wraps() && self.align == TextAlign::Start
    }

    fn shared(&mut self) -> &Layout<BrushIndex> {
        let (text, style) = (&self.text, &self.style);
        self.shared
            .get_or_insert_with(|| shared_layout(text, style))
    }

    fn shaped(&mut self) -> &mut Layout<BrushIndex> {
        let (text, style, wraps) = (&self.text, self.style, self.overflow == Overflow::Wrap);
        self.layout
            .get_or_insert_with(|| Box::new(shape_with(text, &style, 1.0, wraps)))
    }

    /// The size the leaf was laid out with, if that does not depend on the width (it does not
    /// wrap). `None` before the first layout, after a change and for wrapping text.
    pub fn fixed_size(&self) -> Option<(f32, f32)> {
        self.last.filter(|_| !self.wraps()).map(|(_, size)| size)
    }

    /// Size for a maximum width. Shapes once; line breaking is redone only for a new width.
    pub fn measure(&mut self, max_width: Option<f32>) -> (f32, f32) {
        let max_width = if self.wraps() { max_width } else { None };
        if max_width == Some(0.0) {
            // The probe for the least width the text needs: its longest word. (The layout
            // below breaks inside words that are too long, which would say one letter.)
            let (text, style) = (&self.text, &self.style);
            let w = *self.min_content.get_or_insert_with(|| {
                let mut l = shape(text, style, 1.0);
                l.break_all_lines(Some(0.0));
                l.full_width().ceil()
            });
            let (_, h) = self.measure(Some(w.max(1.0)));
            return (w, h);
        }
        if let Some((w, r)) = self.last
            && w == max_width
        {
            return r;
        }
        if self.shareable() {
            let layout = self.shared();
            let r = (layout.full_width().ceil(), layout.height().ceil());
            self.last = Some((max_width, r));
            return r;
        }
        let max_lines = self.max_lines.filter(|_| self.wraps());
        let layout = self.shaped();
        layout.break_all_lines(max_width);
        let height = match max_lines {
            Some(n) if layout.len() > n as usize => layout
                .get(n.max(1) as usize - 1)
                .map_or(layout.height(), |line| line.metrics().block_max_coord),
            _ => layout.height(),
        };
        let r = (layout.full_width().ceil(), height.ceil());
        self.broken_at = Some(max_width);
        self.last = Some((max_width, r));
        r
    }

    /// The layout, broken for painting at `width`. With an ellipsis, the layout of the text
    /// cut to fit.
    pub fn layout_for(&mut self, width: f32) -> &Layout<BrushIndex> {
        let align = self.align;
        // Alignment is applied by line breaking, relative to the width broken for. Text that
        // does not wrap is broken for the box width, or its own if that is wider (it then
        // overflows as it did, start aligned).
        let breaks_for = |natural: f32| {
            if align == TextAlign::Start {
                None
            } else {
                Some(width.max(natural))
            }
        };
        if self.overflow == Overflow::Ellipsis {
            let natural = self.measure(None).0;
            if natural > width + 0.5 {
                let key = width.round() as u32;
                if !matches!(self.cut.as_deref(), Some((w, _)) if *w == key) {
                    let text = fit_ellipsis(&self.text, &self.style, width);
                    let mut layout = shape(&text, &self.style, 1.0);
                    layout.set_alignment(align.parley(), Default::default());
                    layout.break_all_lines(breaks_for(0.0));
                    self.cut = Some(Box::new((key, layout)));
                }
                return &self.cut.as_ref().unwrap().1;
            }
        }
        if self.shareable() {
            return self.shared();
        }
        let want = if self.wraps() {
            Some(width)
        } else {
            breaks_for(self.measure(None).0)
        };
        let _layout = self.shaped();
        let layout = self.layout.as_mut().unwrap();
        let realign = layout.alignment() != Some(align.parley());
        if realign {
            layout.set_alignment(align.parley(), Default::default());
        }
        if realign || self.broken_at != Some(want) {
            layout.break_all_lines(want);
            self.broken_at = Some(want);
        }
        if let Some(n) = self
            .max_lines
            .filter(|_| self.wraps())
            .map(|n| n.max(1) as usize)
        {
            let layout = self.layout.as_ref().unwrap();
            if layout.len() > n {
                // The lines before the last one as they are, the last one cut with "…".
                let key = width.round() as u32;
                if !matches!(self.cut.as_deref(), Some((w, _)) if *w == key) {
                    let start = layout.get(n - 1).map_or(0, |l| l.text_range().start);
                    let rest = fit_ellipsis(&self.text[start..], &self.style, width);
                    let text = format!("{}{rest}", &self.text[..start]);
                    let mut cut = shape_with(&text, &self.style, 1.0, true);
                    cut.set_alignment(align.parley(), Default::default());
                    cut.break_all_lines(Some(width));
                    self.cut = Some(Box::new((key, cut)));
                }
                return &self.cut.as_ref().unwrap().1;
            }
        }
        self.layout.as_ref().unwrap()
    }

    /// Whether the text is cut with an ellipsis at `width`.
    pub fn is_cut(&mut self, width: f32) -> bool {
        match (self.overflow, self.max_lines) {
            (Overflow::Ellipsis, _) => self.measure(None).0 > width + 0.5,
            (Overflow::Wrap, Some(n)) => {
                let layout = self.shaped();
                layout.break_all_lines(Some(width));
                let cut = layout.len() > n.max(1) as usize;
                self.broken_at = Some(Some(width));
                self.last = None;
                cut
            }
            _ => false,
        }
    }

    #[cfg(test)]
    fn fit_ellipsis(&self, width: f32) -> String {
        fit_ellipsis(&self.text, &self.style, width)
    }
}

/// The longest prefix of `text` that fits `width` on one line together with "…". It ends at a
/// grapheme cluster boundary, so an emoji sequence or a letter with combining marks is never
/// cut in half.
fn fit_ellipsis(text: &str, style: &TextStyle, width: f32) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let chars: Vec<(usize, &str)> = text.grapheme_indices(true).collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    let fits = |n: usize| {
        let end = chars.get(n).map(|c| c.0).unwrap_or(text.len());
        let candidate = format!("{}…", text[..end].trim_end());
        let mut l = shape(&candidate, style, 1.0);
        l.break_all_lines(None);
        l.full_width() <= width
    };
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let end = chars.get(lo).map(|c| c.0).unwrap_or(text.len());
    format!("{}…", text[..end].trim_end())
}

#[cfg(test)]
mod ellipsis_tests {
    use super::*;

    /// MIS-12: the ellipsis never cuts a grapheme cluster (an emoji with a skin tone, a family
    /// emoji, a letter with a combining accent) in half.
    #[test]
    fn the_ellipsis_ends_at_a_cluster_boundary() {
        let clusters = ["👍🏽", "👨‍👩‍👧", "e\u{301}", "a"];
        let text: String = clusters.iter().copied().cycle().take(40).collect();
        let leaf = TextLeaf::new(text.clone(), TextStyle::default(), None, Overflow::Ellipsis);
        let full = leaf.clone_measure_width();
        for step in 1..20 {
            let cut = leaf.fit_ellipsis(full * step as f32 / 20.0);
            let prefix = cut.strip_suffix('…').expect("ends with …");
            assert!(text.starts_with(prefix));
            let mut rest = prefix;
            while !rest.is_empty() {
                let c = clusters
                    .iter()
                    .find(|c| rest.starts_with(**c))
                    .unwrap_or_else(|| panic!("{cut:?} cuts a cluster"));
                rest = &rest[c.len()..];
            }
        }
    }

    impl TextLeaf {
        fn clone_measure_width(&self) -> f32 {
            let mut l = shape(&self.text, &self.style, 1.0);
            l.break_all_lines(None);
            l.full_width()
        }
    }
}

#[cfg(test)]
mod symbol_tests {
    use super::*;

    /// CON-05: arrows and triangles have glyphs (not the empty box) whatever fonts are installed.
    #[test]
    fn symbols_have_glyphs() {
        let symbols = "◀ ▶ ▸ ▾ ← → ↑ ↓ ✓ ✕ ● ★ ⌘ ⏎";
        let mut layout = shape(symbols, &TextStyle::default(), 1.0);
        layout.break_all_lines(None);
        let mut glyphs = 0;
        for line in layout.lines() {
            for item in line.items() {
                if let parley::PositionedLayoutItem::GlyphRun(run) = item {
                    for g in run.glyphs() {
                        glyphs += 1;
                        assert_ne!(g.id, 0, "a symbol in {symbols:?} has no glyph");
                    }
                }
            }
        }
        assert!(glyphs >= 14);
        let registered = registered_fonts();
        assert!(registered.iter().any(|f| std::ptr::eq(f.bytes(), SYMBOLS)));
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;
    use parley::fontique::{Collection, CollectionOptions, SourceCache};

    static GEORGIAN: &[u8] = include_bytes!("../tests/fonts/NotoSansGeorgian-Subset.ttf");
    static LATIN: &[u8] = include_bytes!("../assets/fonts/Roboto-Regular.ttf");

    /// MIS-13: a registered font is a fallback for every script it covers, not a fixed list.
    /// Without system fonts (the web), Georgian text finds the Georgian font the app brought.
    #[test]
    fn a_registered_font_is_the_fallback_for_the_scripts_it_covers() {
        let mut fonts = Fonts {
            fcx: FontContext {
                collection: Collection::new(CollectionOptions {
                    system_fonts: false,
                    ..Default::default()
                }),
                source_cache: SourceCache::default(),
            },
            lcx: LayoutContext::new(),
            registered: Vec::new(),
            monospace: Vec::new(),
            default: Vec::new(),
            families_of: Default::default(),
            lazy: Vec::new(),
        };
        let latin = FontData::from(LATIN);
        fonts.default.push(latin.key());
        fonts.register(latin);
        fonts.register(GEORGIAN.into());

        let text = "Tbilisi თბილისი";
        let mut b = fonts.lcx.ranged_builder(&mut fonts.fcx, text, 1.0, true);
        TextStyle::default().apply(&mut b);
        let mut layout = b.build(text);
        layout.break_all_lines(None);
        let mut georgian_glyphs = 0;
        for line in layout.lines() {
            for item in line.items() {
                if let parley::PositionedLayoutItem::GlyphRun(run) = item {
                    let font = run.run().font().data.data();
                    for g in run.glyphs() {
                        assert_ne!(g.id, 0, "a character has no glyph");
                        if std::ptr::eq(font, GEORGIAN) {
                            georgian_glyphs += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(
            georgian_glyphs, 7,
            "the Georgian word is drawn with the Georgian font"
        );
    }
}

#[cfg(test)]
mod shared_layout_tests {
    use super::*;

    fn leaf(text: &str, overflow: Overflow) -> TextLeaf {
        TextLeaf::new(text.into(), TextStyle::default(), None, overflow)
    }

    /// PERF-10: leaves with the same single-line text and style share one shaped layout.
    #[test]
    fn equal_labels_share_one_layout() {
        let (mut a, mut b) = (leaf("OK", Overflow::Clip), leaf("OK", Overflow::Clip));
        assert_eq!(a.measure(None), b.measure(None));
        let (pa, pb) = (a.shared.clone().unwrap(), b.shared.clone().unwrap());
        assert!(Rc::ptr_eq(&pa, &pb));
        assert!(std::ptr::eq(a.layout_for(100.0), b.layout_for(80.0)));

        let mut bold = leaf("OK", Overflow::Clip);
        bold.style.weight = 700.0;
        bold.measure(None);
        assert!(
            !Rc::ptr_eq(&pa, bold.shared.as_ref().unwrap()),
            "another style"
        );

        // Wrapped or aligned text breaks its lines for its own width: not shared.
        let mut wrapped = leaf("OK", Overflow::Wrap);
        wrapped.measure(Some(50.0));
        assert!(wrapped.shared.is_none() && wrapped.layout.is_some());
        let mut centered = leaf("OK", Overflow::Clip);
        centered.align = TextAlign::Center;
        centered.layout_for(100.0);
        assert!(centered.shared.is_none());

        // A text change lets go of the shared layout.
        a.text = "Cancel".into();
        a.invalidate();
        a.measure(None);
        assert!(!Rc::ptr_eq(&pb, a.shared.as_ref().unwrap()));
    }

    /// New fonts make the shapes from before stale: a leaf made after gets a new layout.
    #[test]
    fn registering_a_font_forgets_shared_layouts() {
        let mut a = leaf("shared?", Overflow::Clip);
        a.measure(None);
        forget_shared_layouts();
        let mut b = leaf("shared?", Overflow::Clip);
        b.measure(None);
        assert!(!Rc::ptr_eq(
            a.shared.as_ref().unwrap(),
            b.shared.as_ref().unwrap()
        ));
    }
}
