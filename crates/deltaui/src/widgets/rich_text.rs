//! Links, rich text (mixed styles in one paragraph) and simple Markdown.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! let intro = rich_text([
//!     span("Read the "),
//!     span("docs").link_url("https://docs.rs"),
//!     span(" or press "),
//!     span("Ctrl+K").code(),
//!     span(" — ").color(theme().text_muted),
//!     span("it's quick").bold().italic(),
//! ]);
//!
//! let privacy = link("Privacy policy", || open_url("https://example.com/privacy"));
//!
//! let notes = markdown("# Notes\n\nSome **bold** text, `code` and a [link](https://example.com).\n\n- one\n- two");
//! # }; }
//! ```

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use crate::paint_util::{BrushIndex, render_text};
use accesskit::Role;
use kurbo::{Affine, Point, Rect};
use parley::style::{FontStyle, FontWeight, GenericFamily, StyleProperty};
use parley::{Affinity, Cluster, Layout, Selection};
use peniko::{Brush, Color};

use crate::text::{Fonts, with_fonts};
use crate::theme::{theme, theme_peek};
use crate::tree::*;
use crate::view::{Element, IntoText, View, ViewExt};
use crate::widgets::controls::custom_leaf;
use crate::widgets::{InteractAction, InteractFlags, InteractState, column, interact, row, text};
use taffy::NodeId;

/// Opens `url` in the default browser (desktop), through an intent (Android) or in a new tab
/// (web).
pub fn open_url(url: &str) {
    #[cfg(feature = "testing")]
    if OPENED_URLS
        .with_borrow_mut(|u| u.as_mut().map(|u| u.push(url.to_string())))
        .is_some()
    {
        return;
    }
    #[cfg(target_os = "android")]
    if !crate::android::open_url(url) {
        tracing::warn!("couldn't open {url}");
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    if let Err(e) = open::that_detached(url) {
        tracing::warn!("couldn't open {url}: {e}");
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let _ = window.open_with_url_and_target(url, "_blank");
    }
}

#[cfg(feature = "testing")]
thread_local! {
    /// The URLs [`open_url`] was asked for, when the test harness keeps them in the app.
    static OPENED_URLS: std::cell::RefCell<Option<Vec<String>>> =
        const { std::cell::RefCell::new(None) };
}

/// Keeps [`open_url`] from opening anything from now on; the URLs are recorded (the harness).
#[cfg(feature = "testing")]
pub(crate) fn capture_urls() {
    OPENED_URLS.with_borrow_mut(|u| {
        u.get_or_insert_with(Vec::new);
    });
}

/// The URLs [`open_url`] was asked for since [`capture_urls`].
#[cfg(feature = "testing")]
pub(crate) fn opened_urls() -> Vec<String> {
    OPENED_URLS.with_borrow(|u| u.clone().unwrap_or_default())
}

// --- MARK: Spans

/// A piece of [`rich_text`] with its style.
#[derive(Clone)]
pub struct Span {
    text: String,
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    code: bool,
    family: Option<&'static str>,
    letter_spacing: f32,
    features: Option<&'static str>,
    color: Option<Color>,
    size: Option<f32>,
    link: Option<Rc<dyn Fn()>>,
}

/// A span of [`rich_text`].
pub fn span(text: impl Into<String>) -> Span {
    Span {
        text: text.into(),
        bold: false,
        italic: false,
        underline: false,
        strikethrough: false,
        code: false,
        family: None,
        letter_spacing: 0.0,
        features: None,
        color: None,
        size: None,
        link: None,
    }
}

impl Span {
    /// Bold.
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    /// Italic.
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// Underlined.
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    /// Struck through.
    pub fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }

    /// Inline code: the generic monospace family, i.e. the system's monospace font. Where there
    /// is none (the web, a headless test) the text stays proportional: register a monospace font
    /// with `App::monospace_font` (or `Harness::register_monospace_font`) to get one everywhere.
    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }

    /// A font family by name, see [`TextView::family`](crate::widgets::TextView::family).
    pub fn family(mut self, family: impl AsRef<str>) -> Self {
        let family = crate::text::family_name(family);
        self.family = Some(family);
        self
    }

    /// Extra space after every glyph, in logical px.
    pub fn letter_spacing(mut self, px: f32) -> Self {
        self.letter_spacing = px;
        self
    }

    /// OpenType features in CSS syntax, see [`TextView::features`](crate::widgets::TextView::features).
    pub fn features(mut self, features: &'static str) -> Self {
        self.features = Some(features);
        self
    }

    /// A color (default: the text color).
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// A font size in logical pixels.
    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }

    /// A link: accent colored, underlined, runs `f` when clicked.
    pub fn link(mut self, f: impl FnMut() + 'static) -> Self {
        self.link = Some(crate::util::shared0(f));
        self
    }

    /// A link that opens `url` (see [`open_url`]).
    pub fn link_url(self, url: impl Into<String>) -> Self {
        let url = url.into();
        self.link(move || open_url(&url))
    }
}

impl<S: Into<String>> From<S> for Span {
    fn from(text: S) -> Self {
        span(text)
    }
}

// --- MARK: Rich text

/// What a rich text leaf shapes and draws.
struct RichState {
    text: String,
    spans: Vec<(Range<usize>, Span)>,
    /// Custom colors, by brush index − 2 (0 is the text color, 1 the link color).
    colors: Vec<Color>,
    /// Multiplies the theme's text size (headings are larger).
    scale: f32,
    layout: Layout<BrushIndex>,
    built_for: Option<(Option<f32>, f32)>,
    pressed_link: Option<usize>,
}

impl RichState {
    fn new(spans: Vec<Span>, scale: f32) -> Self {
        let mut text = String::new();
        let mut ranges = Vec::new();
        let mut colors = Vec::new();
        for span in spans {
            let start = text.len();
            text.push_str(&span.text);
            if let Some(color) = span.color
                && !colors.contains(&color)
            {
                colors.push(color);
            }
            ranges.push((start..text.len(), span));
        }
        Self {
            text,
            spans: ranges,
            colors,
            scale,
            layout: Layout::new(),
            built_for: None,
            pressed_link: None,
        }
    }

    fn build(&mut self, max_advance: Option<f32>) {
        let size = theme_peek(|t| t.font_size) * self.scale;
        if self.built_for == Some((max_advance, size)) {
            return;
        }
        let Self {
            text,
            spans,
            colors,
            layout,
            ..
        } = self;
        let text: &str = text.as_str();
        for (_, span) in spans.iter() {
            if let (Some(family), false) = (span.family, span.code) {
                crate::text::ensure_family(family);
            }
        }
        with_fonts(|f| {
            let Fonts { fcx, lcx, .. } = f;
            let mut builder = lcx.ranged_builder(fcx, text, 1.0, true);
            builder.push_default(StyleProperty::FontSize(size));
            builder.push_default(StyleProperty::LineHeight(
                parley::style::LineHeight::FontSizeRelative(1.35),
            ));
            builder.push_default(StyleProperty::from(GenericFamily::SystemUi));
            builder.push_default(StyleProperty::Brush(BrushIndex(0)));
            for (range, span) in spans.iter() {
                let range = range.clone();
                if span.bold {
                    builder.push(StyleProperty::FontWeight(FontWeight::BOLD), range.clone());
                }
                if span.italic {
                    builder.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
                }
                if span.underline || span.link.is_some() {
                    builder.push(StyleProperty::Underline(true), range.clone());
                }
                if span.strikethrough {
                    builder.push(StyleProperty::Strikethrough(true), range.clone());
                }
                if span.code {
                    builder.push(StyleProperty::from(GenericFamily::Monospace), range.clone());
                }
                if let (Some(family), false) = (span.family, span.code) {
                    builder.push(
                        StyleProperty::FontFamily(parley::FontFamily::named(family)),
                        range.clone(),
                    );
                }
                if span.letter_spacing != 0.0 {
                    builder.push(
                        StyleProperty::LetterSpacing(span.letter_spacing),
                        range.clone(),
                    );
                }
                if let Some(features) = span.features {
                    builder.push(
                        StyleProperty::FontFeatures(parley::FontFeatures::Source(features.into())),
                        range.clone(),
                    );
                }
                if let Some(size) = span.size {
                    builder.push(StyleProperty::FontSize(size), range.clone());
                }
                let brush = match (span.color, &span.link) {
                    (Some(color), _) => 2 + colors.iter().position(|c| *c == color).unwrap_or(0),
                    (None, Some(_)) => 1,
                    (None, None) => 0,
                };
                if brush != 0 {
                    builder.push(StyleProperty::Brush(BrushIndex(brush)), range);
                }
            }
            builder.build_into(layout, text);
        });
        self.layout.break_all_lines(max_advance);
        self.built_for = Some((max_advance, size));
    }

    /// The link (span index) at `pos` (local coordinates).
    fn link_at(&self, pos: Point) -> Option<usize> {
        if pos.x < 0.0 || pos.y < 0.0 || pos.y > self.layout.height() as f64 {
            return None;
        }
        let (cluster, _) = Cluster::from_point(&self.layout, pos.x as f32, pos.y as f32)?;
        let byte = cluster.text_range().start;
        self.spans
            .iter()
            .position(|(range, span)| span.link.is_some() && range.contains(&byte))
    }
}

/// Text with mixed styles in one wrapping paragraph; see [`span`]. Links are clickable
/// (for keyboard-reachable links use [`link`]).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     rich_text([span("Press "), span("Ctrl+S").code(), span(" to "), span("save").bold(), span(".")])
/// }
/// # }; }
/// ```
pub fn rich_text(spans: impl IntoIterator<Item = impl Into<Span>>) -> RichTextView {
    RichTextView {
        spans: spans.into_iter().map(Into::into).collect(),
        group: None,
        mods: Default::default(),
    }
}

/// Rich text; see [`rich_text`].
pub struct RichTextView {
    spans: Vec<Span>,
    group: Option<SelectionGroup>,
    mods: crate::view::Mods,
}

impl RichTextView {
    /// Makes the text selectable and copyable, together with the other members of `group`.
    pub fn selectable(mut self, group: &SelectionGroup) -> Self {
        self.group = Some(group.clone());
        self
    }
}

impl crate::view::Widget for RichTextView {
    fn build_node(self) -> Element {
        rich_text_in(self.group.as_ref(), self.spans, 1.0)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget RichTextView);

fn rich_text_in(
    group: Option<&SelectionGroup>,
    spans: impl IntoIterator<Item = impl Into<Span>>,
    scale: f32,
) -> Element {
    let spans: Vec<Span> = spans.into_iter().map(Into::into).collect();
    let plain: Rc<str> = spans
        .iter()
        .map(|s| s.text.as_str())
        .collect::<String>()
        .into();
    let links: Vec<Option<Rc<dyn Fn()>>> = spans.iter().map(|s| s.link.clone()).collect();
    let has_links = links.iter().any(Option::is_some);
    let state = Rc::new(RefCell::new(RichState::new(spans, scale)));
    let (measure_state, draw_state) = (state.clone(), state.clone());
    // The slot this leaf takes in its selection group (filled in once the node exists).
    let slot: Rc<Cell<Option<usize>>> = Rc::default();
    let (draw_group, draw_slot) = (group.cloned(), slot.clone());
    let id = custom_leaf(
        Some(Rc::new(move |max_w| {
            let mut s = measure_state.borrow_mut();
            s.build(max_w);
            (s.layout.full_width().ceil(), s.layout.height().ceil())
        })),
        true,
        move |p, size, st| {
            let mut s = draw_state.borrow_mut();
            s.build(Some(size.width as f32));
            let t = theme_peek(|t| t.clone());
            let mut brushes: Vec<Brush> = vec![st.color.into(), t.accent.into()];
            brushes.extend(s.colors.iter().map(|c| Brush::Solid(*c)));
            if let (Some(g), Some(i)) = (&draw_group, draw_slot.get())
                && let Some(range) = g.range_in(i)
            {
                let from = Selection::from_byte_index(&s.layout, range.start, Affinity::Downstream);
                let to = Selection::from_byte_index(&s.layout, range.end, Affinity::Upstream);
                for (r, _) in from.extend(to.focus()).geometry(&s.layout) {
                    p.fill(Rect::new(r.x0, r.y0, r.x1, r.y1), t.accent.with_alpha(0.35))
                        .draw();
                }
            }
            render_text(p, Affine::IDENTITY, &s.layout, &brushes, true);
        },
    );
    if let Some(g) = group {
        slot.set(Some(g.register(id, state.clone(), plain.len())));
        g.attach(id, slot.get().unwrap_or(0), state.clone(), links.clone());
    }
    with_tree(|t| {
        t.set_tag(id, "rich_text");
        t.set_role(id, Role::Label);
        t.set_label(id, Some(plain));
        if has_links && group.is_none() {
            let mut h = t.handlers_mut(id);
            h.pointer = Some(Rc::new(move |e: &Ptr| {
                let pos = Point::new(e.x, e.y);
                match e.phase {
                    Phase::Down => {
                        let mut s = state.borrow_mut();
                        s.pressed_link = s.link_at(pos);
                        s.pressed_link.is_some()
                    }
                    Phase::Up => {
                        let hit = {
                            let mut s = state.borrow_mut();
                            s.pressed_link.take().filter(|i| s.link_at(pos) == Some(*i))
                        };
                        if let Some(i) = hit
                            && let Some(Some(f)) = links.get(i)
                        {
                            f();
                        }
                        hit.is_some()
                    }
                    _ => false,
                }
            }));
        }
    });
    Element::new(id)
}

// --- MARK: Selection

/// A place in a group: (leaf index, byte offset in that leaf's text).
type Pos = (usize, usize);

const MULTI_CLICK: Duration = Duration::from_millis(450);
const LONG_PRESS: Duration = Duration::from_millis(500);

struct GroupLeaf {
    node: NodeId,
    state: Rc<RefCell<RichState>>,
    /// Length of the text in bytes (the state is borrowed while drawing, so it is kept here).
    len: usize,
}

struct GroupInner {
    leaves: RefCell<Vec<GroupLeaf>>,
    /// The selection: where it was started and where it ends, either may come first.
    sel: Cell<Option<(Pos, Pos)>>,
    /// While a handle is dragged: the end that stays.
    fixed: Cell<Option<Pos>>,
    dragging: Cell<bool>,
    clicks: Cell<Option<(deltaui_reactive::Instant, Point, u8)>>,
    press_seq: Cell<u64>,
    press_at: Cell<Option<(f64, f64)>>,
    /// Where a mouse press started, to tell a click on a link from the start of a selection.
    down_at: Cell<(f64, f64)>,
    touch_mode: Cell<bool>,
    focus_seq: Cell<u64>,
    touch: RefCell<
        Option<(
            crate::widgets::touch_selection::TouchUi,
            deltaui_reactive::Owner,
        )>,
    >,
}

/// Text blocks that are selected together: a drag runs from one block into the next, and the
/// copied text spans all of them. Build every [`selectable_rich_text`] and
/// [`selectable_markdown`] that belongs together (the paragraphs and code blocks of one chat
/// message) with the same group. Select with a drag or a double or triple click, or with a long
/// press and the handles on a touch screen; Ctrl+C copies, Ctrl+A selects everything.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let group = SelectionGroup::new();
/// column((selectable_markdown(&group, "# Title\n\nSome **text**."), selectable_rich_text(&group, [span("more")])))
/// # }; }
/// ```
#[derive(Clone)]
pub struct SelectionGroup(Rc<GroupInner>);

impl Default for SelectionGroup {
    fn default() -> Self {
        Self::new()
    }
}

impl SelectionGroup {
    pub fn new() -> Self {
        Self(Rc::new(GroupInner {
            leaves: RefCell::new(Vec::new()),
            sel: Cell::new(None),
            fixed: Cell::new(None),
            dragging: Cell::new(false),
            clicks: Cell::new(None),
            press_seq: Cell::new(0),
            press_at: Cell::new(None),
            down_at: Cell::new((0.0, 0.0)),
            touch_mode: Cell::new(false),
            focus_seq: Cell::new(0),
            touch: RefCell::new(None),
        }))
    }

    fn register(&self, node: NodeId, state: Rc<RefCell<RichState>>, len: usize) -> usize {
        let mut leaves = self.0.leaves.borrow_mut();
        leaves.push(GroupLeaf { node, state, len });
        leaves.len() - 1
    }

    /// The selection with the earlier end first, `None` when nothing is selected.
    fn bounds(&self) -> Option<(Pos, Pos)> {
        let (a, b) = self.0.sel.get()?;
        (a != b).then(|| (a.min(b), a.max(b)))
    }

    /// The selected bytes of leaf `i`.
    fn range_in(&self, i: usize) -> Option<Range<usize>> {
        let (a, b) = self.bounds()?;
        if i < a.0 || i > b.0 {
            return None;
        }
        let len = self.0.leaves.try_borrow().ok()?.get(i)?.len;
        let range = (if i == a.0 { a.1 } else { 0 })..(if i == b.0 { b.1 } else { len });
        (range.start < range.end).then_some(range)
    }

    fn redraw(&self) {
        let leaves = self.0.leaves.borrow();
        with_tree(|t| {
            for l in leaves.iter() {
                if t.exists(l.node) {
                    t.invalidate(l.node);
                }
            }
        });
    }

    fn clear(&self) {
        self.0.dragging.set(false);
        self.0.touch_mode.set(false);
        if self.0.sel.take().is_some() {
            self.redraw();
        }
        self.refresh_touch();
    }

    fn set(&self, sel: Option<(Pos, Pos)>) {
        self.0.sel.set(sel);
        self.redraw();
        self.refresh_touch();
    }

    /// The leaf under a window position (the nearest one above or below a gap) and the byte
    /// of its text there. `word` returns the word's range instead of the position.
    fn locate(&self, wx: f64, wy: f64, word: bool) -> Option<(Pos, Pos)> {
        let leaves = self.0.leaves.borrow();
        let mut best: Option<(usize, f64, Rect)> = None;
        with_tree(|t| {
            for (i, l) in leaves.iter().enumerate() {
                if !t.exists(l.node) {
                    continue;
                }
                let r = t.rect_of(l.node);
                let dy = if wy < r.y0 {
                    r.y0 - wy
                } else if wy > r.y1 {
                    wy - r.y1
                } else {
                    0.0
                };
                if best.is_none_or(|b| dy < b.1) {
                    best = Some((i, dy, r));
                }
            }
        });
        let (i, _, r) = best?;
        let state = leaves[i].state.try_borrow().ok()?;
        let height = state.layout.height();
        if height <= 0.0 {
            return Some(((i, 0), (i, 0)));
        }
        let x = (wx - r.x0).max(0.0) as f32;
        let y = ((wy - r.y0) as f32).clamp(0.0, (height - 1.0).max(0.0));
        if word {
            let range = Selection::word_from_point(&state.layout, x, y).text_range();
            Some(((i, range.start), (i, range.end)))
        } else {
            let at = Selection::from_point(&state.layout, x, y).focus().index();
            Some(((i, at), (i, at)))
        }
    }

    fn selected_text(&self) -> Option<String> {
        let (a, b) = self.bounds()?;
        let leaves = self.0.leaves.borrow();
        let mut out = String::new();
        for i in a.0..=b.0 {
            let range = self.range_in(i)?;
            let state = leaves.get(i)?.state.try_borrow().ok()?;
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(state.text.get(range)?);
        }
        Some(out)
    }

    fn select_all(&self) {
        let last = {
            let leaves = self.0.leaves.borrow();
            leaves.last().map(|l| (leaves.len() - 1, l.len))
        };
        if let Some(last) = last {
            self.set(Some(((0, 0), last)));
        }
    }

    fn copy(&self) {
        if let Some(text) = self.selected_text() {
            crate::clipboard::write_text(text);
        }
    }

    /// Where the ends of the selection are on screen, for the touch handles.
    fn geo(&self) -> Option<crate::widgets::touch_selection::Geo> {
        if !self.0.touch_mode.get() {
            return None;
        }
        let (a, b) = self.bounds()?;
        let leaves = self.0.leaves.borrow();
        let end_point = |i: usize, last: bool| -> Option<Point> {
            let range = self.range_in(i)?;
            let l = leaves.get(i)?;
            let state = l.state.try_borrow().ok()?;
            let from = Selection::from_byte_index(&state.layout, range.start, Affinity::Downstream);
            let to = Selection::from_byte_index(&state.layout, range.end, Affinity::Upstream);
            let rects = from.extend(to.focus()).geometry(&state.layout);
            let r = if last {
                rects.last()?.0
            } else {
                rects.first()?.0
            };
            let o = with_tree(|t| t.exists(l.node).then(|| t.rect_of(l.node)))?;
            Some(if last {
                Point::new(o.x0 + r.x1, o.y0 + r.y1)
            } else {
                Point::new(o.x0 + r.x0, o.y0 + r.y1)
            })
        };
        let line_height = theme_peek(|t| t.font_size) as f64 * 1.35;
        Some(crate::widgets::touch_selection::Geo {
            start: end_point(a.0, false)?,
            end: end_point(b.0, true)?,
            line_height,
            collapsed: false,
        })
    }

    fn refresh_touch(&self) {
        let geo = self.geo();
        if let Some((ui, _)) = self.0.touch.borrow().as_ref() {
            ui.set(geo);
        }
    }

    /// The handles and the toolbar, created when a finger first selects something.
    fn touch_ui(&self) -> crate::widgets::touch_selection::TouchUi {
        use crate::widgets::touch_selection::{End, Ops, attach};
        if let Some((ui, _)) = self.0.touch.borrow().as_ref() {
            return *ui;
        }
        let (g_begin, g_drag, g_all, g_copy) =
            (self.clone(), self.clone(), self.clone(), self.clone());
        let owner = deltaui_reactive::Owner::new_root();
        let ui = owner.with(|| {
            attach(Ops {
                begin_drag: Rc::new(move |end| {
                    g_begin.0.fixed.set(
                        g_begin
                            .bounds()
                            .map(|(a, b)| if end == End::Start { b } else { a }),
                    );
                }),
                drag: Rc::new(move |p: Point| {
                    let Some(fixed) = g_drag.0.fixed.get() else {
                        return;
                    };
                    if let Some((at, _)) = g_drag.locate(p.x, p.y, false) {
                        g_drag.set(Some((fixed, at)));
                    }
                }),
                select_all: Rc::new(move || {
                    g_all.select_all();
                }),
                copy: Some(Rc::new(move || {
                    g_copy.copy();
                    g_copy.0.touch_mode.set(false);
                    g_copy.refresh_touch();
                })),
                cut: None,
                paste: None,
            })
        });
        *self.0.touch.borrow_mut() = Some((ui, owner));
        ui
    }

    /// Makes the leaf `node` (slot `slot`) take part in the selection.
    fn attach(
        &self,
        node: NodeId,
        slot: usize,
        state: Rc<RefCell<RichState>>,
        links: Vec<Option<Rc<dyn Fn()>>>,
    ) {
        let g = self.clone();
        let pointer: PointerFn = {
            let g = g.clone();
            Rc::new(move |e: &Ptr| {
                match e.phase {
                    Phase::Down if e.button == 0 => {
                        let now = deltaui_reactive::Instant::now();
                        let pos = Point::new(e.wx, e.wy);
                        let count = match g.0.clicks.get() {
                            Some((t, p, n))
                                if now.duration_since(t) < MULTI_CLICK
                                    && (pos - p).hypot() < 6.0 =>
                            {
                                n % 3 + 1
                            }
                            _ => 1,
                        };
                        g.0.clicks.set(Some((now, pos, count)));
                        g.0.down_at.set((e.wx, e.wy));
                        let link = state.borrow().link_at(Point::new(e.x, e.y));
                        state.borrow_mut().pressed_link = link;
                        g.0.press_seq.set(g.0.press_seq.get() + 1);
                        g.0.press_at.set(e.touch.then_some((e.wx, e.wy)));
                        g.0.dragging.set(!e.touch);
                        if e.touch {
                            // A touch selects after a long press or a double tap.
                            g.0.touch_mode.set(count == 2);
                            if count != 2 {
                                g.clear();
                            }
                            let seq = g.0.press_seq.get();
                            let (g2, at) = (g.clone(), (e.wx, e.wy));
                            deltaui_reactive::timeout(LONG_PRESS, move || {
                                if g2.0.press_seq.get() != seq || g2.0.press_at.get().is_none() {
                                    return;
                                }
                                if let Some(range) = g2.locate(at.0, at.1, true) {
                                    let ui = g2.touch_ui();
                                    g2.0.touch_mode.set(true);
                                    g2.set(Some(range));
                                    ui.show_menu(true);
                                }
                            });
                            if count == 2
                                && let Some(range) = g.locate(e.wx, e.wy, true)
                            {
                                let ui = g.touch_ui();
                                g.set(Some(range));
                                ui.show_menu(true);
                            }
                        } else {
                            match count {
                                2 => {
                                    if let Some(range) = g.locate(e.wx, e.wy, true) {
                                        g.set(Some(range));
                                    }
                                }
                                3 => {
                                    let len = g.0.leaves.borrow().get(slot).map_or(0, |l| l.len);
                                    g.set(Some(((slot, 0), (slot, len))));
                                }
                                _ if e.shift && g.0.sel.get().is_some() => {
                                    if let (Some((anchor, _)), Some((at, _))) =
                                        (g.0.sel.get(), g.locate(e.wx, e.wy, false))
                                    {
                                        g.set(Some((anchor, at)));
                                    }
                                }
                                _ => {
                                    if let Some((at, _)) = g.locate(e.wx, e.wy, false) {
                                        g.set(Some((at, at)));
                                    }
                                }
                            }
                        }
                        true
                    }
                    Phase::Move => {
                        let (dx, dy) = (e.wx - g.0.down_at.get().0, e.wy - g.0.down_at.get().1);
                        if g.0
                            .press_at
                            .get()
                            .is_some_and(|p| (p.0 - e.wx).hypot(p.1 - e.wy) > 8.0)
                        {
                            // A finger that moves scrolls: it is not pressing and holding.
                            g.0.press_at.set(None);
                        }
                        if g.0.dragging.get() {
                            if dx.hypot(dy) > 4.0 {
                                state.borrow_mut().pressed_link = None;
                            }
                            if let (Some((anchor, _)), Some((at, _))) =
                                (g.0.sel.get(), g.locate(e.wx, e.wy, false))
                            {
                                g.set(Some((anchor, at)));
                            }
                            return true;
                        }
                        false
                    }
                    Phase::Up | Phase::Cancel => {
                        g.0.dragging.set(false);
                        g.0.press_at.set(None);
                        let hit = {
                            let mut s = state.borrow_mut();
                            let pressed = s.pressed_link.take();
                            if e.phase == Phase::Up {
                                pressed.filter(|i| s.link_at(Point::new(e.x, e.y)) == Some(*i))
                            } else {
                                None
                            }
                        };
                        if let Some(i) = hit
                            && let Some(Some(f)) = links.get(i)
                        {
                            f();
                        }
                        // A click that selected nothing leaves nothing selected.
                        if g.bounds().is_none() {
                            g.0.sel.set(None);
                        }
                        true
                    }
                    _ => false,
                }
            })
        };
        let key: KeyFn = {
            let g = g.clone();
            Rc::new(move |ev| {
                use ui_events::keyboard::{Key, KeyState};
                if ev.state != KeyState::Down {
                    return false;
                }
                let action = if cfg!(target_os = "macos") {
                    ev.modifiers.meta()
                } else {
                    ev.modifiers.ctrl()
                };
                match &ev.key {
                    Key::Character(c) if action && c.eq_ignore_ascii_case("c") => {
                        g.copy();
                        true
                    }
                    Key::Character(c) if action && c.eq_ignore_ascii_case("a") => {
                        g.select_all();
                        true
                    }
                    _ => false,
                }
            })
        };
        // The selection goes when the focus leaves the group, not when it moves to another block.
        let focus: Rc<dyn Fn(bool)> = {
            let g = g.clone();
            Rc::new(move |on: bool| {
                g.0.focus_seq.set(g.0.focus_seq.get() + 1);
                if !on {
                    let seq = g.0.focus_seq.get();
                    let g = g.clone();
                    deltaui_reactive::timeout(Duration::from_millis(0), move || {
                        if g.0.focus_seq.get() == seq && !g.0.dragging.get() {
                            g.clear();
                        }
                    });
                }
            })
        };
        with_tree(|t| {
            t.set_focusable(node, true);
            t.set_touch_scroll_through(node, true);
            t.set_cursor(node, Cursor::Text);
            let mut h = t.handlers_mut(node);
            h.pointer = Some(pointer);
            h.key = Some(key);
            h.focus = Some(focus);
        });
    }
}

/// Like [`rich_text`], but the text can be selected and copied; see [`SelectionGroup`].
#[deprecated(since = "0.1.0", note = "use `rich_text(spans).selectable(group)`")]
pub fn selectable_rich_text(
    group: &SelectionGroup,
    spans: impl IntoIterator<Item = impl Into<Span>>,
) -> RichTextView {
    rich_text(spans).selectable(group)
}

/// Like [`markdown`], but the text can be selected and copied; see [`SelectionGroup`].
#[deprecated(since = "0.1.0", note = "use `markdown(source).selectable(group)`")]
pub fn selectable_markdown(group: &SelectionGroup, source: impl IntoText) -> Markdown {
    markdown(source).selectable(group)
}

// --- MARK: Link

crate::view::element_view!(
    /// What [`link`] returns.
    LinkView
);

/// A link: accent colored, underlined text that runs `on_click` (click, Enter, Space).
/// Use [`open_url`] to open a web page.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     link("Documentation", move || open_url("https://example.com/docs"))
/// }
/// # }; }
/// ```
pub fn link(label: impl IntoText + 'static, on_click: impl FnMut() + 'static) -> LinkView {
    LinkView::new(move || {
        let on_click = crate::util::shared0(on_click);
        let content = match label.into_text() {
            crate::view::TextSource::Static(label) => {
                rich_text([span(label.to_string()).underline()]).build()
            }
            crate::view::TextSource::Dynamic(f) => {
                crate::control::dynamic(f, |label: String| rich_text([span(label).underline()]))
                    .build()
            }
        };
        let element = interact(
            content,
            Role::Link,
            InteractFlags {
                focusable: true,
                activate: true,
                ..InteractFlags::default()
            },
            InteractState::default(),
            move |action| {
                if let InteractAction::Activate(_) = action {
                    on_click();
                }
            },
        );
        with_tree(|t| t.set_cursor(element.id, Cursor::Pointer));
        element
            .style(|s| {
                // The text color is inherited by the label, so links follow the theme.
                s.radius(3.0)
                    .color(theme().accent)
                    .border(crate::theme::border_width(), Color::TRANSPARENT)
                    .when_focused(|s| s.border_color(theme().focus))
            })
            .build()
    })
}

// --- MARK: Markdown

/// Renders simple Markdown: headings, paragraphs, **bold**, *italic*, `code`, links,
/// lists, block quotes, code blocks, rules and tables (GitHub's pipe tables, with their column
/// alignment; a table wider than the space scrolls sideways). Links open in the browser.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     markdown("# Title\n\nSome **bold** text and a [link](https://example.com).")
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// markdown("# Title\n\nSome **bold** text and a [link](https://example.com).")
/// # }; }
/// ```
///
/// Code blocks are drawn as plain code, or highlighted with the `highlight` feature. Draw them
/// yourself (a copy button, a picture for an SVG) with [`Markdown::code_block`]. A fence that is
/// not closed yet, as in a streaming answer, runs to the end of the text and is a code block.
///
/// The source can change: `markdown(move || answer.get())` renders again when it does (a
/// streaming answer).
pub fn markdown(source: impl IntoText) -> Markdown {
    Markdown {
        mods: Default::default(),
        source: source.into_text(),
        group: None,
        code: None,
    }
}

/// How a code block is drawn: gets the language of the fence (empty if none) and the code.
type CodeBlockFn = Rc<dyn Fn(&str, &str) -> crate::view::AnyView>;

/// Markdown; see [`markdown`].
pub struct Markdown {
    source: crate::view::TextSource,
    group: Option<SelectionGroup>,
    code: Option<CodeBlockFn>,
    mods: crate::view::Mods,
}

impl Markdown {
    /// Makes the text selectable and copyable, together with the other members of `group`.
    pub fn selectable(mut self, group: &SelectionGroup) -> Self {
        self.group = Some(group.clone());
        self
    }

    /// Draws every code block with `draw(language, code)` instead of the default block. The
    /// language is the first word of the fence (`rust` for ```` ```rust ````), empty for an
    /// indented block or a fence without one.
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
    /// # use deltaui::prelude::*;
    /// # use deltaui::*;
    /// # fn my_block(lang: String, code: String) -> impl View { text(code) }
    /// # fn main() { let _ = {
    /// # let answer = String::from("```rust\nfn main() {}\n```");
    /// markdown(&answer).code_block(|lang, code| my_block(lang.to_owned(), code.to_owned()))
    /// # }; }
    /// ```
    pub fn code_block<V: View>(mut self, draw: impl Fn(&str, &str) -> V + 'static) -> Self {
        self.code = Some(Rc::new(move |lang, code| draw(lang, code).into_any()));
        self
    }
}

impl crate::view::Widget for Markdown {
    fn build_node(self) -> Element {
        match self.source {
            crate::view::TextSource::Static(source) => {
                markdown_in(self.group.as_ref(), &source, self.code)
            }
            crate::view::TextSource::Dynamic(f) => {
                let (group, code) = (self.group, self.code);
                crate::control::dynamic(f, move |source: String| {
                    markdown_in(group.as_ref(), &source, code.clone())
                })
                .build()
            }
        }
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget Markdown);

fn markdown_in(
    group: Option<&SelectionGroup>,
    source: &str,
    code_hook: Option<CodeBlockFn>,
) -> Element {
    use pulldown_cmark::{
        Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
    };

    enum Block {
        Paragraph(Vec<Span>),
        Heading(HeadingLevel, Vec<Span>),
        Item(usize, Option<u64>, Vec<Span>),
        Quote(Vec<Span>),
        Code(String, String),
        Rule,
        /// Column alignments, then the rows (the head first), each a list of cells.
        Table(Vec<Alignment>, Vec<Vec<Vec<Span>>>),
    }

    let mut blocks = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let (mut bold, mut italic, mut strike) = (0, 0, 0);
    let mut link: Option<String> = None;
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut item_number: Option<u64> = None;
    let mut heading = None;
    let mut quote = 0;
    let mut code_block: Option<(String, String)> = None;
    // The table being read: alignments and the rows so far.
    let mut table: Option<(Vec<Alignment>, Vec<Vec<Vec<Span>>>)> = None;

    let styled = |text: &str, bold: i32, italic: i32, strike: i32, link: &Option<String>| {
        let mut s = span(text);
        if bold > 0 {
            s = s.bold();
        }
        if italic > 0 {
            s = s.italic();
        }
        if strike > 0 {
            s = s.strikethrough();
        }
        if let Some(url) = link {
            s = s.link_url(url.clone());
        }
        s
    };

    let flush = |spans: &mut Vec<Span>,
                 blocks: &mut Vec<Block>,
                 heading: Option<HeadingLevel>,
                 lists: &[Option<u64>],
                 number: Option<u64>,
                 quote: i32| {
        if spans.is_empty() {
            return;
        }
        let taken = std::mem::take(spans);
        blocks.push(match (heading, lists.is_empty(), quote > 0) {
            (Some(level), _, _) => Block::Heading(level, taken),
            (None, false, _) => Block::Item(lists.len(), number, taken),
            (None, true, true) => Block::Quote(taken),
            (None, true, false) => Block::Paragraph(taken),
        });
    };

    for event in Parser::new_ext(
        source,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES,
    ) {
        match event {
            Event::Start(Tag::Table(alignments)) => table = Some((alignments, Vec::new())),
            Event::End(TagEnd::Table) => {
                if let Some((alignments, rows)) = table.take() {
                    blocks.push(Block::Table(alignments, rows));
                }
            }
            // The head holds its cells directly, a body row in a `TableRow`.
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some((_, rows)) = &mut table {
                    rows.push(Vec::new());
                }
            }
            Event::End(TagEnd::TableCell) => {
                if let Some(row) = table.as_mut().and_then(|(_, rows)| rows.last_mut()) {
                    row.push(std::mem::take(&mut spans));
                }
            }
            Event::Start(Tag::Heading { level, .. }) => heading = Some(level),
            Event::End(TagEnd::Heading(_)) => {
                flush(&mut spans, &mut blocks, heading, &lists, item_number, quote);
                heading = None;
            }
            Event::End(TagEnd::Paragraph) => {
                flush(&mut spans, &mut blocks, heading, &lists, item_number, quote)
            }
            Event::Start(Tag::List(start)) => {
                flush(&mut spans, &mut blocks, heading, &lists, item_number, quote);
                lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                flush(&mut spans, &mut blocks, heading, &lists, item_number, quote);
                item_number = match lists.last_mut() {
                    Some(Some(n)) => {
                        let current = *n;
                        *n += 1;
                        Some(current)
                    }
                    _ => None,
                };
            }
            Event::End(TagEnd::Item) => {
                flush(&mut spans, &mut blocks, heading, &lists, item_number, quote)
            }
            Event::Start(Tag::BlockQuote(_)) => quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote -= 1,
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split(|c: char| c.is_whitespace() || c == ',')
                        .next()
                        .unwrap_or("")
                        .to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                code_block = Some((lang, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((lang, code)) = code_block.take() {
                    blocks.push(Block::Code(lang, code.trim_end().to_string()));
                }
            }
            Event::Start(Tag::Strong) => bold += 1,
            Event::End(TagEnd::Strong) => bold -= 1,
            Event::Start(Tag::Emphasis) => italic += 1,
            Event::End(TagEnd::Emphasis) => italic -= 1,
            Event::Start(Tag::Strikethrough) => strike += 1,
            Event::End(TagEnd::Strikethrough) => strike -= 1,
            Event::Start(Tag::Link { dest_url, .. }) => link = Some(dest_url.to_string()),
            Event::End(TagEnd::Link) => link = None,
            Event::Text(text) => match &mut code_block {
                Some((_, code)) => code.push_str(&text),
                None => spans.push(styled(&text, bold, italic, strike, &link)),
            },
            Event::Code(code) => spans.push(styled(&code, bold, italic, strike, &link).code()),
            Event::SoftBreak => spans.push(span(" ")),
            Event::HardBreak => spans.push(span("\n")),
            Event::Rule => blocks.push(Block::Rule),
            _ => {}
        }
    }
    flush(&mut spans, &mut blocks, heading, &lists, item_number, quote);

    let views: Vec<crate::view::AnyView> = blocks
        .into_iter()
        .map(|block| match block {
            Block::Paragraph(spans) => rich_text_in(group, spans, 1.0).into_any(),
            Block::Heading(level, spans) => {
                let size = match level {
                    HeadingLevel::H1 => 26.0 / 15.0,
                    HeadingLevel::H2 => 21.0 / 15.0,
                    HeadingLevel::H3 => 18.0 / 15.0,
                    _ => 16.0 / 15.0,
                };
                rich_text_in(group, spans.into_iter().map(Span::bold), size)
                    .style(|s| s.padding_each(6.0, 0.0, 0.0, 0.0))
                    .into_any()
            }
            Block::Item(depth, number, spans) => row((
                text(match number {
                    Some(n) => format!("{n}."),
                    None => "•".to_string(),
                })
                .style(|s| s.color(theme().text_muted)),
                // `flex_equal`: starts from a zero basis. With `flex` the basis is the text's full
                // width and a flex item does not shrink, so a long list item never wrapped.
                rich_text_in(group, spans, 1.0).flex_equal(1.0),
            ))
            .align(crate::widgets::Align::Start)
            // `fill_width`: the text next to the bullet is `flex(1)` and only wraps in a bounded row.
            .style(move |s| s.gap(8.0).padding_each(0.0, 0.0, 0.0, depth as f64 * 16.0))
            .into_any(),
            Block::Quote(spans) => crate::widgets::container(rich_text_in(group, spans, 1.0))
                .style(|s| {
                    let t = theme();
                    s.padding_each(4.0, 0.0, 4.0, 12.0)
                        .color(t.text_muted)
                        .border(0.0, t.border)
                })
                .into_any(),
            Block::Code(lang, code) => match &code_hook {
                Some(draw) => draw(&lang, &code),
                None => default_code_block(group, &lang, &code).into_any(),
            },
            Block::Rule => crate::widgets::divider().into_any(),
            Block::Table(alignments, rows) => markdown_table(group, &alignments, rows),
        })
        .collect();
    column(views).style(|s| s.gap(8.0)).build()
}

/// A Markdown table: columns as wide as their content, the head row bold on the control color,
/// lines between the cells (the grid's 1 px gaps over the border color), the column alignment
/// of the delimiter row. It scrolls sideways when it is wider than the space.
fn markdown_table(
    group: Option<&SelectionGroup>,
    alignments: &[pulldown_cmark::Alignment],
    rows: Vec<Vec<Vec<Span>>>,
) -> crate::view::AnyView {
    use crate::UnitPoint;
    use pulldown_cmark::Alignment;
    let columns = rows
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(0)
        .max(alignments.len());
    let mut grid = crate::widgets::grid(
        vec![crate::widgets::Track::Auto; columns],
        vec![crate::widgets::Track::Auto; rows.len()],
    );
    for (r, row) in rows.into_iter().enumerate() {
        let head = r == 0;
        let mut cells = row.into_iter();
        // A short row gets empty cells, so the lines stay whole.
        for c in 0..columns {
            let spans = cells.next().unwrap_or_default();
            let spans: Vec<Span> = if head {
                spans.into_iter().map(Span::bold).collect()
            } else {
                spans
            };
            let align = match alignments.get(c) {
                Some(Alignment::Center) => UnitPoint::CENTER,
                Some(Alignment::Right) => UnitPoint::RIGHT,
                _ => UnitPoint::LEFT,
            };
            // A `zstack` places its child by `align_self` across, too (a container is a column).
            let cell = crate::widgets::zstack(rich_text_in(group, spans, 1.0).align_self(align))
                .style(move |s| {
                    let t = theme();
                    s.padding_each(6.0, 10.0, 6.0, 10.0).background(if head {
                        t.control
                    } else {
                        t.background
                    })
                });
            grid = grid.cell(c as u16, r as u16, cell);
        }
    }
    let table = grid.style(|s| {
        let t = theme();
        s.gap(1.0)
            .background(t.border)
            .border(1.0, t.border)
            .rounded_small()
    });
    // `max_height`: as tall as the table, instead of taking the column's free height.
    crate::widgets::scroll(crate::widgets::container(table).clip())
        .horizontal()
        .max_height(1.0e6)
        .into_any()
}

/// The code block of [`markdown`] when the app draws none: a box with the code, highlighted
/// when the `highlight` feature knows the language.
fn default_code_block(group: Option<&SelectionGroup>, lang: &str, code: &str) -> Element {
    #[cfg(feature = "highlight")]
    let spans = crate::highlight::spans(lang, code);
    #[cfg(not(feature = "highlight"))]
    let spans: Option<Vec<Span>> = {
        let _ = lang;
        None
    };
    let spans = spans.unwrap_or_else(|| vec![span(code.to_owned()).code()]);
    crate::widgets::container(rich_text_in(group, spans, 1.0))
        .style(|s| {
            let t = theme();
            s.padding(10.0).rounded().background(t.control)
        })
        .build()
}
