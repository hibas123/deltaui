//! Links, rich text (mixed styles in one paragraph) and simple Markdown.
//!
//! ```ignore
//! rich_text([
//!     span("Read the "),
//!     span("docs").link_url("https://docs.rs"),
//!     span(" or press "),
//!     span("Ctrl+K").code(),
//!     span(" — ").color(theme().text_muted),
//!     span("it's quick").bold().italic(),
//! ])
//!
//! link("Privacy policy", || open_url("https://example.com/privacy"))
//!
//! markdown("# Notes\n\nSome **bold** text, `code` and a [link](https://example.com).\n\n- one\n- two")
//! ```

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use crate::paint_util::{BrushIndex, render_text};
use accesskit::Role;
use kurbo::{Affine, Point};
use parley::style::{FontStyle, FontWeight, GenericFamily, StyleProperty};
use parley::{Cluster, Layout};
use peniko::{Brush, Color};

use crate::text::{Fonts, with_fonts};
use crate::theme::{theme, theme_peek};
use crate::tree::*;
use crate::view::{Element, View, ViewExt};
use crate::widgets::controls::custom_leaf;
use crate::widgets::{InteractAction, InteractFlags, InteractState, column, interact, row, text};

/// Opens `url` in the default browser (desktop) or a new tab (web).
pub fn open_url(url: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(e) = open::that_detached(url) {
        tracing::warn!("couldn't open {url}: {e}");
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let _ = window.open_with_url_and_target(url, "_blank");
    }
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
    pub fn family(mut self, family: &'static str) -> Self {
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
    pub fn link(mut self, f: impl Fn() + 'static) -> Self {
        self.link = Some(Rc::new(f));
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
/// ```ignore
/// ui! {
///     rich_text([span("Press "), span("Ctrl+S").code(), span(" to "), span("save").bold(), span(".")])
/// }
/// ```
pub fn rich_text(spans: impl IntoIterator<Item = impl Into<Span>>) -> Element {
    rich_text_sized(spans, 1.0)
}

fn rich_text_sized(spans: impl IntoIterator<Item = impl Into<Span>>, scale: f32) -> Element {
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
            render_text(p, Affine::IDENTITY, &s.layout, &brushes, true);
        },
    );
    with_tree(|t| {
        t.set_tag(id, "rich_text");
        t.set_role(id, Role::Label);
        t.set_label(id, Some(plain));
        if has_links {
            let h = t.handlers_mut(id);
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

// --- MARK: Link

/// A link: accent colored, underlined text that runs `on_click` (click, Enter, Space).
/// Use [`open_url`] to open a web page.
///
/// ```ignore
/// ui! {
///     link("Documentation", move || open_url("https://example.com/docs"))
/// }
/// ```
pub fn link(label: impl Into<String>, on_click: impl Fn() + 'static) -> Element {
    let content = rich_text([span(label).underline()]);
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
                .focused(|s| s.border_color(theme().focus))
        })
        .build()
}

// --- MARK: Markdown

/// Renders simple Markdown: headings, paragraphs, **bold**, *italic*, `code`, links,
/// lists, block quotes, code blocks and rules. Links open in the browser.
///
/// ```ignore
/// ui! {
///     markdown("# Title\n\nSome **bold** text and a [link](https://example.com).")
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// markdown("# Title\n\nSome **bold** text and a [link](https://example.com).")
/// ```
pub fn markdown(source: &str) -> Element {
    use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

    enum Block {
        Paragraph(Vec<Span>),
        Heading(HeadingLevel, Vec<Span>),
        Item(usize, Option<u64>, Vec<Span>),
        Quote(Vec<Span>),
        Code(String),
        Rule,
    }

    let mut blocks = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let (mut bold, mut italic, mut strike) = (0, 0, 0);
    let mut link: Option<String> = None;
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut item_number: Option<u64> = None;
    let mut heading = None;
    let mut quote = 0;
    let mut code_block: Option<String> = None;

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

    for event in Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH) {
        match event {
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
            Event::Start(Tag::CodeBlock(_)) => code_block = Some(String::new()),
            Event::End(TagEnd::CodeBlock) => {
                if let Some(code) = code_block.take() {
                    blocks.push(Block::Code(code.trim_end().to_string()));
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
                Some(code) => code.push_str(&text),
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
            Block::Paragraph(spans) => rich_text(spans).into_any(),
            Block::Heading(level, spans) => {
                let size = match level {
                    HeadingLevel::H1 => 26.0 / 15.0,
                    HeadingLevel::H2 => 21.0 / 15.0,
                    HeadingLevel::H3 => 18.0 / 15.0,
                    _ => 16.0 / 15.0,
                };
                rich_text_sized(spans.into_iter().map(Span::bold), size)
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
                rich_text(spans).flex_equal(1.0),
            ))
            .align(crate::widgets::Align::Start)
            // `fill_width`: the text next to the bullet is `flex(1)` and only wraps in a bounded row.
            .style(move |s| {
                s.gap(8.0)
                    .padding_each(0.0, 0.0, 0.0, depth as f64 * 16.0)
                    .fill_width()
            })
            .into_any(),
            Block::Quote(spans) => crate::widgets::container(rich_text(spans))
                .style(|s| {
                    let t = theme();
                    s.padding_each(4.0, 0.0, 4.0, 12.0)
                        .color(t.text_muted)
                        .border(0.0, t.border)
                })
                .into_any(),
            Block::Code(code) => crate::widgets::container(rich_text([span(code).code()]))
                .style(|s| {
                    let t = theme();
                    s.padding(10.0).rounded().background(t.control).fill_width()
                })
                .into_any(),
            Block::Rule => crate::widgets::divider().into_any(),
        })
        .collect();
    column(views).style(|s| s.gap(8.0).fill_width()).build()
}
