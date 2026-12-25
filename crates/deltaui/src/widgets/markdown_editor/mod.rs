//! A Markdown editor with live preview (feature `markdown-editor`).
//!
//! The value is always the plain Markdown text. Headings, emphasis, lists, tasks, quotes, code,
//! links, `[[wiki links]]` and `#tags` are drawn formatted, and the markup shows in the line with
//! the caret only. The rows of a table are drawn as a grid whose cells are edited in place.
//!
//! It is a text area ([`text_area`](crate::text_area)) whose paragraphs get a look each: hidden
//! markup stays in the layout with next to no width, so positions in the text and on the screen
//! are the same as in any other field.

mod blocks;
mod edits;
mod grid;
pub(crate) mod syntax;
mod table;
mod view;

use std::ops::Range;
use std::rc::Rc;

use parley::{AlignmentOptions, Cursor, IndentOptions, Layout, RangedBuilder, StyleProperty};

use crate::paint_util::BrushIndex;
pub use blocks::MarkdownBlock;
pub(crate) use blocks::{Block, Blocks, Source, Views};
pub(crate) use grid::{Cell, Grid, lay_out};
pub(crate) use syntax::picture;
use syntax::{LineState, read_line, read_row};
pub(crate) use table::{RowKind, escape};
pub use table::{TableAlign, TableCommand};
pub(crate) use view::{Attached, EditorExt, Ops, draw_decorations};
pub use view::{
    Completion, CompletionRequest, MarkdownCommand, MarkdownEditorView, MarkdownHandle,
    markdown_editor,
};

/// What a link in a [`markdown_editor`] points to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// `[[target]]` or, embedded, `![[target]]`. The target is as written, without the shown
    /// text: `Note`, `Folder/Note#Heading`.
    Wiki {
        /// The part before a `|`.
        target: String,
        /// Whether it is an embed (`![[…]]`).
        embed: bool,
    },
    /// The address of `[text](address)`, or one that stands in the text.
    Url(String),
    /// `#tag`, without the `#`.
    Tag(String),
}

/// The colors text can have, as indices into the brushes it is painted with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TextBrush {
    #[default]
    Text,
    Muted,
    Accent,
    #[cfg(feature = "highlight")]
    Success,
    #[cfg(feature = "highlight")]
    Warning,
    /// Not painted: something is drawn in its place.
    None,
}

impl TextBrush {
    /// The brushes for a theme, in the order of the indices.
    pub(crate) fn all(t: &crate::theme::Theme, text: peniko::Color) -> Vec<peniko::Brush> {
        let brushes = [
            (Self::Text, text),
            (Self::Muted, t.text_muted),
            (Self::Accent, t.accent),
            #[cfg(feature = "highlight")]
            (Self::Success, t.success),
            #[cfg(feature = "highlight")]
            (Self::Warning, t.warning),
            (Self::None, peniko::Color::TRANSPARENT),
        ];
        debug_assert!(brushes.iter().enumerate().all(|(i, b)| b.0 as usize == i));
        brushes.map(|(_, c)| peniko::Brush::Solid(c)).into()
    }
}

/// How a piece of a line looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SpanStyle {
    /// Relative to the editor's font size.
    pub scale: f32,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub mono: bool,
    /// Takes no room and isn't painted.
    pub hidden: bool,
    pub brush: TextBrush,
}

impl Default for SpanStyle {
    fn default() -> Self {
        Self {
            scale: 1.0,
            bold: false,
            italic: false,
            strike: false,
            mono: false,
            hidden: false,
            brush: TextBrush::Text,
        }
    }
}

/// Something drawn behind or over a line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Decor {
    /// A code block's (or the front matter's) background.
    Block,
    /// The bars of a quote, by depth.
    Quote(usize),
    Rule,
    Bullet(Range<usize>),
    /// A task's box, and whether it is ticked.
    Check(Range<usize>, bool),
    /// The background of `code`, ==marked text== and `#tags`.
    Code(Range<usize>),
    Mark(Range<usize>),
    Tag(Range<usize>),
    /// The cells of a table's row, and whether it is the head.
    Cells(bool),
}

impl Decor {
    pub(crate) fn range(&self) -> Option<&Range<usize>> {
        match self {
            Self::Block | Self::Quote(_) | Self::Rule | Self::Cells(_) => None,
            Self::Bullet(r) | Self::Check(r, _) | Self::Code(r) | Self::Mark(r) | Self::Tag(r) => {
                Some(r)
            }
        }
    }
}

/// How a paragraph looks. Without spans it is plain text.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ParaStyle {
    pub spans: Vec<(Range<usize>, SpanStyle)>,
    pub decor: Vec<Decor>,
    pub links: Vec<(Range<usize>, LinkTarget)>,
    /// Pixels to the left and right.
    pub inset: f32,
    /// Room above, relative to the font size.
    pub before: f32,
    /// Wrapped lines start where this byte is (the text of a list item).
    pub hang: Option<usize>,
    /// A line of code inside a fenced block.
    pub code: bool,
    /// A line of a table.
    pub row: Option<Row>,
}

/// A line of a table.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub kind: RowKind,
    /// Takes no room (the delimiter row).
    pub hidden: bool,
    /// The text of each cell.
    pub cells: Vec<Range<usize>>,
}

/// Turns a [`Doc`](super::text_doc::Doc) into Markdown.
#[derive(Default)]
pub(crate) struct Styler {
    /// The paragraph with the caret shows its markup.
    pub at_caret: bool,
    /// All of them do (no live preview).
    pub everywhere: bool,
    /// The app has views for blocks.
    pub blocks: bool,
}

/// The look of a paragraph and what it was read from.
#[derive(Default)]
pub(crate) struct Look {
    pub style: ParaStyle,
    /// `style.before` in pixels.
    pub before: f32,
    /// The state before and after this line and whether it was active, when it was read last.
    read: Option<(LineState, LineState, bool)>,
    /// Its text or state changed: a code block it is in is highlighted again.
    #[cfg(feature = "highlight")]
    fresh: bool,
}

/// Where a line is while it is read.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    /// It shows its markup.
    pub active: bool,
    /// The caret in it.
    pub caret: Option<usize>,
    /// What it is in a table.
    pub row: Option<RowKind>,
}

/// Follows the lines of a text to find its tables.
#[derive(Default)]
pub(crate) struct Tables(Option<RowKind>);

impl Tables {
    /// What `line` is, whose state before it is `state`. `next` is the line after it.
    pub(crate) fn line(
        &mut self,
        line: &str,
        next: Option<&str>,
        state: &LineState,
    ) -> Option<RowKind> {
        let text = matches!(state, LineState::Start | LineState::Text);
        self.0 = match self.0 {
            Some(RowKind::Head) => Some(RowKind::Delimiter),
            Some(_) if text && table::is_row(line) => Some(RowKind::Body),
            _ if text && next.is_some_and(|n| table::starts(line, n)) => Some(RowKind::Head),
            _ => None,
        };
        self.0
    }
}

/// The columns' alignment, from a table's delimiter row.
pub(crate) fn alignment(line: &str) -> Vec<TableAlign> {
    table::delimiter(line).unwrap_or_default()
}

/// The line of a layout the cursor is in.
pub(crate) fn line_of(layout: &Layout<BrushIndex>, c: Cursor) -> usize {
    let g = c.geometry(layout, 1.0);
    let mid = ((g.y0 + g.y1) / 2.0) as f32;
    layout
        .lines()
        .position(|l| mid < l.metrics().block_max_coord)
        .unwrap_or(layout.len().saturating_sub(1))
}

/// The height of the middle of a line.
pub(crate) fn line_middle(layout: &Layout<BrushIndex>, line: usize) -> f32 {
    layout.get(line).map_or(0.0, |l| {
        let m = l.metrics();
        (m.block_min_coord + m.block_max_coord) / 2.0
    })
}

impl Look {
    pub(crate) fn active(&self) -> bool {
        self.read.as_ref().is_some_and(|r| r.2)
    }

    /// The language of the code block this line opens.
    pub(crate) fn opens_code(&self) -> Option<Rc<str>> {
        match &self.read.as_ref()? {
            (LineState::Start | LineState::Text, LineState::Fence { lang, .. }, _) => {
                Some(lang.clone())
            }
            _ => None,
        }
    }

    /// Whether this line closes a code block.
    pub(crate) fn closes_code(&self) -> bool {
        matches!(
            self.read,
            Some((LineState::Fence { .. }, LineState::Text, _))
        )
    }

    /// Whether it is ordinary text: no code, front matter or row of a table.
    pub(crate) fn is_text(&self) -> bool {
        matches!(
            self.read,
            Some((LineState::Start | LineState::Text, LineState::Text, _))
        ) && self.style.row.is_none()
    }

    /// Reads the line if it isn't up to date; returns the state for the next one. `shape` is
    /// whether its text changed, and is set if its look did.
    pub(crate) fn read(
        &mut self,
        text: &str,
        state: LineState,
        place: Place,
        base_size: f32,
        shape: &mut bool,
    ) -> LineState {
        let Place { active, caret, row } = place;
        if !*shape
            && self.style.row.as_ref().map(|r| r.kind) == row
            // The caret shows the spaces before it.
            && !(row.is_some() && active)
            && let Some((before, after, was)) = &self.read
            && *before == state
            && *was == active
        {
            return after.clone();
        }
        let (style, next) = match row {
            Some(kind) => (
                read_row(text, kind, active.then_some(caret.unwrap_or(0))),
                LineState::Text,
            ),
            None => read_line(text, &state, active),
        };
        self.before = style.before * base_size;
        // Highlighted code differs from what was just read, and gets its colors back after this.
        if style != self.style {
            self.style = style;
            *shape = true;
        }
        #[cfg(feature = "highlight")]
        {
            self.fresh = true;
        }
        self.read = Some((state, next.clone(), active));
        next
    }

    /// Styles the part `of` the line, which the layout is of.
    pub(crate) fn push_styles(
        &self,
        base_size: f32,
        of: Range<usize>,
        b: &mut RangedBuilder<'_, BrushIndex>,
    ) {
        for (r, s) in &self.style.spans {
            let r = r.start.max(of.start)..r.end.min(of.end);
            if r.is_empty() {
                continue;
            }
            let r = r.start - of.start..r.end - of.start;
            let mut on = |p: StyleProperty<'static, BrushIndex>| b.push(p, r.clone());
            on(StyleProperty::Brush(BrushIndex(s.brush as usize)));
            if s.hidden {
                on(StyleProperty::Brush(BrushIndex(TextBrush::None as usize)));
                on(StyleProperty::FontSize(HIDDEN_SIZE));
                continue;
            }
            if s.scale != 1.0 {
                on(StyleProperty::FontSize(base_size * s.scale));
            }
            if s.bold {
                on(StyleProperty::FontWeight(parley::FontWeight::BOLD));
            }
            if s.italic {
                on(StyleProperty::FontStyle(parley::FontStyle::Italic));
            }
            if s.strike {
                on(StyleProperty::Strikethrough(true));
                on(StyleProperty::StrikethroughBrush(Some(BrushIndex(
                    s.brush as usize,
                ))));
            }
            if s.mono {
                on(StyleProperty::FontFamily(
                    parley::fontique::GenericFamily::Monospace.into(),
                ));
            }
        }
    }

    /// Lets the wrapped lines of a list item start under its text.
    pub(crate) fn hang(&self, layout: &mut Layout<BrushIndex>, width: Option<f32>) {
        let mut amount = 0.0;
        if let (Some(at), Some(width)) = (self.style.hang, width) {
            layout.set_text_indent(0.0, IndentOptions::default());
            layout.set_alignment(parley::Alignment::Start, AlignmentOptions::default());
            layout.break_all_lines(None);
            let c = Cursor::from_byte_index(layout, at, parley::Affinity::Downstream);
            // A deep item in a narrow editor still leaves room for its text.
            amount = (c.geometry(layout, 1.0).x0 as f32).min(width / 2.0);
        }
        let hanging = IndentOptions {
            hanging: true,
            ..Default::default()
        };
        layout.set_text_indent(amount, hanging);
    }
}

/// The font size of hidden markup.
const HIDDEN_SIZE: f32 = 0.01;

/// Colors the code blocks in which a line changed. Every line comes with its look and whether
/// it has to be shaped, which is set where the colors changed.
#[cfg(feature = "highlight")]
pub(crate) fn highlight_code(lines: &mut [(&str, &mut Look, &mut bool)]) {
    use crate::highlight::{Kind, highlight};
    let mut n = 0;
    while n < lines.len() {
        if !lines[n].1.style.code {
            lines[n].1.fresh = false;
            n += 1;
            continue;
        }
        let start = n;
        while n < lines.len() && lines[n].1.style.code {
            n += 1;
        }
        let block = &mut lines[start..n];
        let fresh = block
            .iter_mut()
            .fold(false, |any, l| std::mem::take(&mut l.1.fresh) | any);
        let lang = block[0]
            .1
            .read
            .as_ref()
            .and_then(|r| r.0.code_lang().cloned());
        let Some(lang) = lang.filter(|_| fresh) else {
            continue;
        };
        let code: Vec<&str> = block.iter().map(|l| l.0).collect();
        let code = code.join("\n");
        let Some(pieces) = highlight(&lang, &code) else {
            continue;
        };
        let mut spans: Vec<Vec<(Range<usize>, SpanStyle)>> = vec![Vec::new(); block.len()];
        let (mut line, mut col) = (0, 0);
        for (piece, kind) in pieces {
            let brush = match kind {
                Kind::Plain => TextBrush::Text,
                Kind::Keyword => TextBrush::Accent,
                Kind::Str => TextBrush::Success,
                Kind::Number => TextBrush::Warning,
                Kind::Comment => TextBrush::Muted,
            };
            for (i, part) in piece.split('\n').enumerate() {
                if i > 0 {
                    line += 1;
                    col = 0;
                }
                if !part.is_empty() {
                    let style = SpanStyle {
                        mono: true,
                        scale: 0.9,
                        brush,
                        ..Default::default()
                    };
                    spans[line].push((col..col + part.len(), style));
                    col += part.len();
                }
            }
        }
        for ((_, look, shape), new) in block.iter_mut().zip(spans) {
            if look.style.spans != new {
                look.style.spans = new;
                **shape = true;
            }
        }
    }
}

/// What a click in the editor landed on.
pub(crate) enum Hit {
    Check,
    /// A link, and whether its line shows its markup (then a click only sets the caret).
    Link(LinkTarget, bool),
}
