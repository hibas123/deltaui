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

use std::any::TypeId;
use std::ops::Range;
use std::rc::Rc;

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, BrushIndex, ChildrenIds, CursorIcon, EventCtx, LayoutCtx, MeasureCtx, NewWidget,
    PaintCtx, PointerButtonEvent, PointerEvent, PropertiesMut, PropertiesRef, QueryCtx,
    RegisterCtx, Update, UpdateCtx, Widget, render_text,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Axis, Point, Size};
use masonry::layout::{LenReq, Length};
use masonry::parley::style::{FontStyle, FontWeight, GenericFamily, StyleProperty};
use masonry::parley::{Cluster, Layout};
use masonry::peniko::Color;
use masonry::properties::{ContentColor, TextSize};

use crate::bridge;
use crate::theme::theme;
use crate::view::{Element, View, ViewExt};
use crate::widgets::{
    InteractAction, InteractFlags, InteractState, InteractWidget, column, row, text,
};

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

// --- MARK: Rich text widget

/// Emitted by [`RichTextWidget`]: the link span at this index was clicked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinkClicked(pub usize);

/// The widget behind [`rich_text`].
pub struct RichTextWidget {
    text: String,
    spans: Vec<(Range<usize>, Span)>,
    /// Custom colors, by brush index − 2 (0 is the text color, 1 the link color).
    colors: Vec<Color>,
    /// Multiplies the theme's text size (headings are larger).
    scale: f32,
    /// The text size the layout was built with.
    size: f32,
    layout: Layout<BrushIndex>,
    built_for: Option<Option<f32>>,
    pressed_link: Option<usize>,
}

impl RichTextWidget {
    /// The text without styles.
    pub fn text(&self) -> &str {
        &self.text
    }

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
            size: masonry::theme::TEXT_SIZE_NORMAL * scale,
            layout: Layout::new(),
            built_for: None,
            pressed_link: None,
        }
    }

    /// Follows the theme's text size.
    fn sync_size(&mut self, base: f32) {
        let size = base * self.scale;
        if self.size != size {
            self.size = size;
            self.built_for = None;
        }
    }

    fn build(
        &mut self,
        ctx_contexts: (
            &mut masonry::parley::FontContext,
            &mut masonry::parley::LayoutContext<BrushIndex>,
        ),
        max_advance: Option<f32>,
    ) {
        if self.built_for == Some(max_advance) {
            return;
        }
        let (font_ctx, layout_ctx) = ctx_contexts;
        let mut builder = layout_ctx.ranged_builder(font_ctx, &self.text, 1.0, true);
        builder.push_default(StyleProperty::FontSize(self.size));
        builder.push_default(StyleProperty::LineHeight(
            masonry::parley::style::LineHeight::FontSizeRelative(1.35),
        ));
        builder.push_default(StyleProperty::from(GenericFamily::SystemUi));
        builder.push_default(StyleProperty::Brush(BrushIndex(0)));
        for (range, span) in &self.spans {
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
            if let Some(size) = span.size {
                builder.push(StyleProperty::FontSize(size), range.clone());
            }
            let brush = match (span.color, &span.link) {
                (Some(color), _) => 2 + self.colors.iter().position(|c| *c == color).unwrap_or(0),
                (None, Some(_)) => 1,
                (None, None) => 0,
            };
            if brush != 0 {
                builder.push(StyleProperty::Brush(BrushIndex(brush)), range);
            }
        }
        builder.build_into(&mut self.layout, &self.text);
        self.layout.break_all_lines(max_advance);
        self.built_for = Some(max_advance);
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

impl Widget for RichTextWidget {
    type Action = LinkClicked;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        match event {
            PointerEvent::Down(PointerButtonEvent { state, .. }) => {
                let pos = ctx.local_position(state.position);
                self.pressed_link = self.link_at(pos);
                if self.pressed_link.is_some() {
                    ctx.capture_pointer();
                }
            }
            PointerEvent::Up(PointerButtonEvent { state, .. }) => {
                let pos = ctx.local_position(state.position);
                if let Some(index) = self.pressed_link.take()
                    && self.link_at(pos) == Some(index)
                {
                    ctx.submit_action::<LinkClicked>(LinkClicked(index));
                }
            }
            _ => {}
        }
    }

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        // A font was registered: the text is shaped again with it.
        if matches!(event, Update::FontsChanged) {
            self.built_for = None;
            ctx.request_layout();
        }
    }

    fn property_changed(&mut self, ctx: &mut UpdateCtx<'_>, property_type: TypeId) {
        if property_type == TypeId::of::<ContentColor>() {
            ctx.request_paint_only();
        }
        if property_type == TypeId::of::<TextSize>() {
            ctx.request_layout();
        }
    }

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        props: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let max_advance = match axis {
            Axis::Horizontal => match len_req {
                LenReq::MinContent => Some(Length::ZERO),
                LenReq::MaxContent => None,
                LenReq::FitContent(space) => Some(space),
            },
            Axis::Vertical => cross_length,
        }
        .map(|l| l.get() as f32);
        self.sync_size(props.get::<TextSize>(ctx.property_cache()).0);
        self.build(ctx.text_contexts(), max_advance);
        Length::px(match axis {
            Axis::Horizontal => self.layout.width() as f64,
            Axis::Vertical => self.layout.height() as f64,
        })
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, props: &PropertiesRef<'_>, size: Size) {
        self.sync_size(props.get::<TextSize>(ctx.property_cache()).0);
        self.build(ctx.text_contexts(), Some(size.width as f32));
        if let Some(line) = self.layout.get(0) {
            let first = line.metrics().baseline as f64;
            let last = self
                .layout
                .get(self.layout.len() - 1)
                .map_or(first, |l| l.metrics().baseline as f64);
            ctx.set_baselines(first, last);
        }
    }

    fn paint(
        &mut self,
        ctx: &mut PaintCtx<'_>,
        props: &PropertiesRef<'_>,
        painter: &mut Painter<'_>,
    ) {
        let text_color = props
            .get_inherited::<ContentColor>(ctx.property_cache())
            .color;
        let mut brushes = vec![text_color.into(), theme().accent.into()];
        brushes.extend(self.colors.iter().map(|c| (*c).into()));
        render_text(painter, Affine::IDENTITY, &self.layout, &brushes, true);
    }

    fn get_cursor(&self, ctx: &QueryCtx<'_>, pos: Point) -> CursorIcon {
        if self.link_at(ctx.to_local(pos)).is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::Label
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        node.set_value(self.text.clone());
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[])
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
///
/// Without the macro:
///
/// ```ignore
/// rich_text([span("Press "), span("Ctrl+S").code(), span(" to "), span("save").bold(), span(".")])
/// ```
pub fn rich_text(spans: impl IntoIterator<Item = impl Into<Span>>) -> Element {
    rich_text_sized(spans, 1.0)
}

fn rich_text_sized(spans: impl IntoIterator<Item = impl Into<Span>>, scale: f32) -> Element {
    let spans: Vec<Span> = spans.into_iter().map(Into::into).collect();
    let links: Vec<Option<Rc<dyn Fn()>>> = spans.iter().map(|s| s.link.clone()).collect();
    let widget = NewWidget::new(RichTextWidget::new(spans, scale));
    if links.iter().any(Option::is_some) {
        bridge::on_typed_action::<LinkClicked>(widget.id(), move |LinkClicked(index)| {
            if let Some(Some(link)) = links.get(*index) {
                link();
            }
        });
    }
    Element::new(widget)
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
///
/// Without the macro:
///
/// ```ignore
/// link("Documentation", move || open_url("https://example.com/docs"))
/// ```
pub fn link(label: impl Into<String>, on_click: impl Fn() + 'static) -> Element {
    let content = rich_text([span(label).underline()]);
    let widget = NewWidget::new(InteractWidget::new(
        content.widget,
        Role::Link,
        InteractFlags {
            focusable: true,
            activate: true,
            ..InteractFlags::default()
        },
        InteractState::default(),
    ));
    bridge::on_typed_action::<InteractAction>(widget.id(), move |action| {
        if let InteractAction::Activate(_) = action {
            on_click();
        }
    });
    Element::new(widget)
        .style(|s| {
            // The text color is inherited by the label, so links follow the theme.
            s.radius(3.0)
                .color(theme().accent)
                .border(
                    crate::theme::border_width(),
                    masonry::peniko::Color::TRANSPARENT,
                )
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
                rich_text(spans).flex(1.0),
            ))
            .align(crate::Align::Start)
            .style(move |s| s.gap(8.0).padding_each(0.0, 0.0, 0.0, depth as f64 * 16.0))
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
