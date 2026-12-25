//! The text of an editor as paragraphs, each with its own Parley layout.
//!
//! An edit re-shapes the paragraphs it touched only; a new width breaks the lines again without
//! shaping. Positions are byte offsets into the whole text (paragraphs joined with `\n`), so the
//! editor sees one string. Within a paragraph, caret movement and hit testing are Parley's
//! (`Cursor`, `Selection`); this module adds what crosses paragraph boundaries.

use std::ops::Range;

use parley::{
    Affinity, Alignment, AlignmentOptions, BoundingBox, Cursor, FontContext, Layout, LayoutContext,
    Selection, StyleProperty, StyleSet,
};

use deltaui_reactive::Instant;

use crate::paint_util::BrushIndex;
#[cfg(feature = "markdown-editor")]
use crate::widgets::markdown_editor;

/// How many steps undo goes back at most.
const HISTORY: usize = 500;
/// Typing after a pause this long is a step of its own.
const PAUSE: std::time::Duration = std::time::Duration::from_secs(1);

/// One step of the undo history: at `at`, `removed` was replaced by `inserted`.
struct Edit {
    at: usize,
    removed: String,
    inserted: String,
    /// The selection before and after (anchor, focus), as byte offsets.
    before: (usize, usize),
    after: (usize, usize),
    kind: EditKind,
    when: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditKind {
    /// One character typed: runs of them are one step.
    Typing,
    /// Backspace or Delete without a selection: runs of them are one step.
    Deleting,
    Other,
}

/// A place in the text: paragraph, byte offset in it, and which side of a line break it sticks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pos {
    p: usize,
    i: usize,
    aff: Affinity,
}

impl Pos {
    fn new(p: usize, i: usize) -> Self {
        Self {
            p,
            i,
            aff: Affinity::Downstream,
        }
    }

    fn key(self) -> (usize, usize) {
        (self.p, self.i)
    }
}

struct Para {
    text: String,
    layout: Layout<BrushIndex>,
    /// The text or the styles changed: shape it again.
    shape: bool,
    /// The width its lines were broken for.
    broken: Option<Option<f32>>,
    /// How the Markdown editor shows it.
    #[cfg(feature = "markdown-editor")]
    look: markdown_editor::Look,
    /// The cells of a table's row. The caret and the mouse use these; `layout` is only used to
    /// find the next character or word.
    #[cfg(feature = "markdown-editor")]
    grid: Option<markdown_editor::Grid>,
    /// A view is shown in its place.
    #[cfg(feature = "markdown-editor")]
    replaced: bool,
    /// Room for a view below it.
    #[cfg(feature = "markdown-editor")]
    below: f32,
}

impl Para {
    fn new(text: String) -> Self {
        Self {
            text,
            layout: Layout::new(),
            shape: true,
            broken: None,
            #[cfg(feature = "markdown-editor")]
            look: Default::default(),
            #[cfg(feature = "markdown-editor")]
            grid: None,
            #[cfg(feature = "markdown-editor")]
            replaced: false,
            #[cfg(feature = "markdown-editor")]
            below: 0.0,
        }
    }

    /// Room to its left (and right), and above it, in pixels.
    fn inset(&self) -> f32 {
        #[cfg(feature = "markdown-editor")]
        return self.look.style.inset;
        #[cfg(not(feature = "markdown-editor"))]
        0.0
    }

    fn before(&self) -> f32 {
        #[cfg(feature = "markdown-editor")]
        return self.look.before;
        #[cfg(not(feature = "markdown-editor"))]
        0.0
    }

    /// Takes no room: a table's delimiter row.
    fn hidden(&self) -> bool {
        #[cfg(feature = "markdown-editor")]
        return self.look.style.row.as_ref().is_some_and(|r| r.hidden);
        #[cfg(not(feature = "markdown-editor"))]
        false
    }

    /// Its text isn't on the screen: it is hidden, or a view is shown for it.
    fn unseen(&self) -> bool {
        #[cfg(feature = "markdown-editor")]
        return self.hidden() || self.replaced;
        #[cfg(not(feature = "markdown-editor"))]
        false
    }

    /// The room below its text.
    fn below(&self) -> f32 {
        #[cfg(feature = "markdown-editor")]
        return self.below;
        #[cfg(not(feature = "markdown-editor"))]
        0.0
    }

    /// The height of its text.
    fn height(&self) -> f32 {
        if self.unseen() {
            return 0.0;
        }
        #[cfg(feature = "markdown-editor")]
        if let Some(g) = &self.grid {
            return g.height;
        }
        self.layout.height()
    }

    fn full_width(&self) -> f32 {
        if self.unseen() {
            return 0.0;
        }
        #[cfg(feature = "markdown-editor")]
        if let Some(g) = &self.grid {
            return g.width();
        }
        self.layout.full_width() + 2.0 * self.inset()
    }

    /// The caret at `pos`, from the paragraph's top.
    fn caret(&self, pos: Pos, size: f32) -> BoundingBox {
        if self.unseen() {
            return BoundingBox::default();
        }
        #[cfg(feature = "markdown-editor")]
        if let Some(g) = &self.grid {
            return g.caret(pos.i, pos.aff, size);
        }
        let x = f64::from(self.inset());
        let b = Cursor::from_byte_index(&self.layout, pos.i, pos.aff).geometry(&self.layout, size);
        BoundingBox::new(b.x0 + x, b.y0, b.x1 + x, b.y1)
    }

    /// The boxes of the text from `a` to `b`, from the paragraph's top.
    fn boxes(&self, a: Pos, b: Pos, mut f: impl FnMut(BoundingBox)) {
        if self.unseen() {
            return;
        }
        #[cfg(feature = "markdown-editor")]
        if let Some(g) = &self.grid {
            return g.boxes(a.i..b.i, f);
        }
        let x = f64::from(self.inset());
        let sel = Selection::new(
            Cursor::from_byte_index(&self.layout, a.i, a.aff),
            Cursor::from_byte_index(&self.layout, b.i, b.aff),
        );
        sel.geometry_with(&self.layout, |b, _| {
            f(BoundingBox::new(b.x0 + x, b.y0, b.x1 + x, b.y1));
        });
    }

    /// [`boxes`](Self::boxes) of a byte range.
    fn range_boxes(&self, r: &Range<usize>, f: impl FnMut(BoundingBox)) {
        let (a, mut b) = (Pos::new(0, r.start), Pos::new(0, r.end));
        b.aff = Affinity::Upstream;
        self.boxes(a, b, f);
    }
}

pub(crate) struct Doc {
    paras: Vec<Para>,
    styles: StyleSet<BrushIndex>,
    width: Option<f32>,
    anchor: Pos,
    focus: Pos,
    /// Where up and down keep the caret horizontally, while they repeat.
    h_pos: Option<f32>,
    /// The text the input method is composing: paragraph and byte range.
    compose: Option<(usize, Range<usize>)>,
    show_cursor: bool,
    /// The top of each paragraph, and where each starts in the whole text.
    tops: Vec<f32>,
    starts: Vec<usize>,
    height: f32,
    full_width: f32,
    /// Something was laid out since `tops` and `starts` were computed.
    stale: bool,
    /// Undo and redo; off for passwords.
    history: Vec<Edit>,
    future: Vec<Edit>,
    undoable: bool,
    /// The next edit starts a new step (the caret was moved since the last one).
    seal: bool,
    /// Shows the text as Markdown.
    #[cfg(feature = "markdown-editor")]
    markdown: Option<markdown_editor::Styler>,
    #[cfg(feature = "markdown-editor")]
    blocks: markdown_editor::Blocks,
}

impl Doc {
    pub(crate) fn new(font_size: f32) -> Self {
        Self {
            paras: vec![Para::new(String::new())],
            styles: StyleSet::new(font_size),
            width: None,
            anchor: Pos::new(0, 0),
            focus: Pos::new(0, 0),
            h_pos: None,
            compose: None,
            show_cursor: true,
            tops: vec![0.0],
            starts: vec![0],
            height: 0.0,
            full_width: 0.0,
            stale: true,
            history: Vec::new(),
            future: Vec::new(),
            undoable: true,
            seal: true,
            #[cfg(feature = "markdown-editor")]
            markdown: None,
            #[cfg(feature = "markdown-editor")]
            blocks: Default::default(),
        }
    }

    /// Whether edits can be undone (not in a password field).
    pub(crate) fn set_undoable(&mut self, on: bool) {
        self.undoable = on;
        self.history.clear();
        self.future.clear();
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.history.is_empty() && self.compose.is_none()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.future.is_empty() && self.compose.is_none()
    }

    // --- MARK: Setup

    /// The default styles; changing them shapes every paragraph again.
    pub(crate) fn edit_styles(&mut self) -> &mut StyleSet<BrushIndex> {
        for p in &mut self.paras {
            p.shape = true;
        }
        self.stale = true;
        &mut self.styles
    }

    /// The width to break lines at (`None`: no wrapping). Only a change does anything.
    pub(crate) fn set_width(&mut self, width: Option<f32>) {
        if self.width != width {
            self.width = width;
            self.stale = true;
        }
    }

    /// Replaces the whole text (from outside: the history starts over); the caret goes to the
    /// start.
    pub(crate) fn set_text(&mut self, text: &str) {
        self.history.clear();
        self.future.clear();
        self.seal = true;
        self.paras = text.split('\n').map(|t| Para::new(t.to_owned())).collect();
        self.anchor = Pos::new(0, 0);
        self.focus = self.anchor;
        self.compose = None;
        self.show_cursor = true;
        self.h_pos = None;
        self.stale = true;
    }

    /// Shapes and breaks what changed, then updates the paragraph positions.
    pub(crate) fn refresh(&mut self, fcx: &mut FontContext, lcx: &mut LayoutContext<BrushIndex>) {
        if !self.stale {
            return;
        }
        let width = self.width;
        #[cfg(feature = "markdown-editor")]
        let base_size = self.styles_font_size();
        #[cfg(feature = "markdown-editor")]
        self.read_markdown(base_size);
        for (n, para) in self.paras.iter_mut().enumerate() {
            if para.shape {
                let mut b = lcx.ranged_builder(fcx, &para.text, 1.0, true);
                for prop in self.styles.inner().values() {
                    b.push_default(prop.to_owned());
                }
                #[cfg(feature = "markdown-editor")]
                para.look.push_styles(base_size, 0..para.text.len(), &mut b);
                if let Some((cp, range)) = &self.compose
                    && *cp == n
                {
                    b.push(StyleProperty::Underline(true), range.clone());
                }
                para.layout = b.build(&para.text);
                para.shape = false;
                para.broken = None;
                #[cfg(feature = "markdown-editor")]
                {
                    let compose = self.compose.as_ref().filter(|(cp, _)| *cp == n);
                    let row = para.look.style.row.as_ref();
                    para.grid = row.filter(|r| !r.cells.is_empty()).map(|r| {
                        let cell = |r: &Range<usize>| {
                            let mut b = lcx.ranged_builder(fcx, &para.text[r.clone()], 1.0, true);
                            for prop in self.styles.inner().values() {
                                b.push_default(prop.to_owned());
                            }
                            b.push_default(markdown_editor::Cell::wrap());
                            para.look.push_styles(base_size, r.clone(), &mut b);
                            if let Some((_, c)) = compose {
                                let c = c.start.max(r.start)..c.end.min(r.end);
                                if !c.is_empty() {
                                    let c = c.start - r.start..c.end - r.start;
                                    b.push(StyleProperty::Underline(true), c);
                                }
                            }
                            let layout = b.build(&para.text[r.clone()]);
                            markdown_editor::Cell::new(r.clone(), layout, base_size)
                        };
                        markdown_editor::Grid::new(r.cells.iter().map(cell).collect())
                    });
                }
            }
            if para.broken != Some(width) {
                para.layout
                    .set_alignment(Alignment::Start, AlignmentOptions::default());
                let inset = 2.0 * para.inset();
                let width = width.map(|w| (w - inset).max(1.0));
                #[cfg(feature = "markdown-editor")]
                para.look.hang(&mut para.layout, width);
                para.layout.break_all_lines(width);
                para.broken = Some(width);
            }
        }
        #[cfg(feature = "markdown-editor")]
        self.lay_out_tables(base_size);
        #[cfg(feature = "markdown-editor")]
        self.find_blocks();
        self.tops.clear();
        self.starts.clear();
        let (mut y, mut at, mut full) = (0.0_f32, 0, 0.0_f32);
        for (n, para) in self.paras.iter().enumerate() {
            if n > 0 {
                y += para.before();
            }
            self.tops.push(y);
            self.starts.push(at);
            y += para.height() + para.below();
            at += para.text.len() + 1;
            full = full.max(para.full_width());
        }
        self.height = y;
        self.full_width = full;
        self.stale = false;
        // Cursors carry affinity only; offsets may now be past a shortened paragraph.
        for pos in [&mut self.anchor, &mut self.focus] {
            pos.p = pos.p.min(self.paras.len() - 1);
            pos.i = clamp_boundary(&self.paras[pos.p].text, pos.i);
        }
    }

    pub(crate) fn driver<'a>(
        &'a mut self,
        fcx: &'a mut FontContext,
        lcx: &'a mut LayoutContext<BrushIndex>,
    ) -> DocDriver<'a> {
        self.refresh(fcx, lcx);
        DocDriver {
            doc: self,
            fcx,
            lcx,
        }
    }

    // --- MARK: Reading (after `refresh`)

    /// The whole text.
    pub(crate) fn raw_text(&self) -> String {
        let len = self.paras.iter().map(|p| p.text.len() + 1).sum::<usize>();
        let mut s = String::with_capacity(len);
        for (n, p) in self.paras.iter().enumerate() {
            if n > 0 {
                s.push('\n');
            }
            s.push_str(&p.text);
        }
        s
    }

    /// Whether the text is empty (cheaper than `raw_text().is_empty()`).
    pub(crate) fn is_empty(&self) -> bool {
        self.paras.len() == 1 && self.paras[0].text.is_empty()
    }

    /// The text before `at` (a byte offset into the whole text), at most `max_chars` characters.
    pub(crate) fn text_before(&self, at: usize, max_chars: usize) -> String {
        let pos = self.pos_of(at);
        let mut out: Vec<&str> = Vec::new();
        let mut left = max_chars;
        let mut p = pos.p;
        let mut end = pos.i;
        loop {
            let t = &self.paras[p].text[..end];
            let from = t
                .char_indices()
                .rev()
                .nth(left.saturating_sub(1))
                .map_or(0, |(i, _)| i);
            let piece = &t[from..];
            left = left.saturating_sub(piece.chars().count());
            out.push(piece);
            if left == 0 || p == 0 || from > 0 {
                break;
            }
            out.push("\n");
            left -= 1;
            p -= 1;
            end = self.paras[p].text.len();
        }
        out.reverse();
        out.concat()
    }

    pub(crate) fn is_composing(&self) -> bool {
        self.compose.is_some()
    }

    pub(crate) fn is_collapsed(&self) -> bool {
        self.anchor.key() == self.focus.key()
    }

    pub(crate) fn anchor_index(&self) -> usize {
        self.index_of(self.anchor)
    }

    pub(crate) fn focus_index(&self) -> usize {
        self.index_of(self.focus)
    }

    /// The selection as a byte range of the whole text.
    pub(crate) fn selection_range(&self) -> Range<usize> {
        let (a, b) = (self.anchor_index(), self.focus_index());
        a.min(b)..a.max(b)
    }

    pub(crate) fn selected_text(&self) -> Option<String> {
        if self.is_collapsed() {
            return None;
        }
        let (a, b) = self.ordered();
        Some(self.text_between(a, b))
    }

    /// The text from `a` to `b` (ordered).
    fn text_between(&self, a: Pos, b: Pos) -> String {
        let mut s = String::new();
        for (p, para) in self.paras.iter().enumerate().take(b.p + 1).skip(a.p) {
            let t = &para.text;
            let from = if p == a.p { a.i } else { 0 };
            let to = if p == b.p { b.i } else { t.len() };
            if p > a.p {
                s.push('\n');
            }
            s.push_str(&t[from..to]);
        }
        s
    }

    pub(crate) fn height(&self) -> f32 {
        self.height
    }

    pub(crate) fn full_width(&self) -> f32 {
        self.full_width
    }

    /// The height of the first line (0 without a layout).
    pub(crate) fn first_line_height(&self) -> f32 {
        self.paras[0]
            .layout
            .lines()
            .next()
            .map_or(0.0, |l| l.metrics().line_height)
    }

    /// The paragraphs that reach into `top..bottom`, with where they start (x and y).
    pub(crate) fn visible(
        &self,
        top: f32,
        bottom: f32,
    ) -> impl Iterator<Item = (f32, f32, &Layout<BrushIndex>)> {
        let first = self.para_at_y(top);
        self.paras[first..]
            .iter()
            .zip(&self.tops[first..])
            .take_while(move |(_, t)| **t <= bottom)
            .filter(|(p, _)| !p.unseen())
            .flat_map(|(p, t)| {
                #[cfg(feature = "markdown-editor")]
                let cells = p.grid.as_ref();
                #[cfg(feature = "markdown-editor")]
                let (whole, cells) = (
                    cells.is_none(),
                    cells.into_iter().flat_map(move |g| {
                        g.cells.iter().enumerate().map(move |(n, c)| {
                            let (x, y) = g.origin(n);
                            (x, t + y, &c.layout)
                        })
                    }),
                );
                #[cfg(not(feature = "markdown-editor"))]
                let (whole, cells) = (true, std::iter::empty());
                whole
                    .then(|| (p.inset(), *t, &p.layout))
                    .into_iter()
                    .chain(cells)
            })
    }

    /// The caret, `size` wide, unless the input method hides it.
    pub(crate) fn cursor_geometry(&self, size: f32) -> Option<BoundingBox> {
        self.show_cursor.then(|| {
            let g = self.paras[self.focus.p].caret(self.focus, size);
            self.place(self.focus.p, g)
        })
    }

    /// The rectangles of the selection that reach into `top..bottom`.
    pub(crate) fn selection_geometry(&self, top: f32, bottom: f32) -> Vec<BoundingBox> {
        let mut out = Vec::new();
        if self.is_collapsed() {
            return out;
        }
        let (a, b) = self.ordered();
        let first = a.p.max(self.para_at_y(top));
        for p in first..=b.p {
            let y = self.tops[p];
            if y as f64 > bottom as f64 {
                break;
            }
            let from = if p == a.p { a } else { Pos::new(p, 0) };
            let to = if p == b.p {
                b
            } else {
                Pos::new(p, self.paras[p].text.len())
            };
            let para = &self.paras[p];
            para.boxes(from, to, |r| out.push(self.place(p, r)));
            #[cfg(feature = "markdown-editor")]
            if para.replaced && para.below > 0.0 && from.i < to.i {
                let y = f64::from(y);
                let width = self.width.unwrap_or(self.full_width);
                let bottom = y + f64::from(para.below);
                out.push(BoundingBox::new(0.0, y, width.into(), bottom));
            }
            // The line break is selected too: a sliver at the end of the paragraph.
            #[cfg(feature = "markdown-editor")]
            let row = para.unseen() || para.grid.is_some();
            #[cfg(not(feature = "markdown-editor"))]
            let row = false;
            if p < b.p && !row {
                let c = para.caret(to, 1.0);
                let w = (self.styles_font_size() * 0.3) as f64;
                let c = self.place(p, c);
                out.push(BoundingBox::new(c.x0, c.y0, c.x0 + w, c.y1));
            }
        }
        out
    }

    /// The area the input method should keep clear: the composed text, or the caret.
    pub(crate) fn ime_area(&self) -> Option<BoundingBox> {
        let (p, range) = match &self.compose {
            Some((p, r)) => (*p, r.clone()),
            None => (self.focus.p, self.focus.i..self.focus.i),
        };
        let mut area: Option<BoundingBox> = None;
        if !range.is_empty() {
            self.paras[p].range_boxes(&range, |r| {
                let r = self.place(p, r);
                area = Some(match area {
                    Some(a) => a.union(r),
                    None => r,
                });
            });
        }
        area.or_else(|| {
            let at = Pos {
                p,
                i: range.start,
                aff: self.focus.aff,
            };
            Some(self.place(p, self.paras[p].caret(at, 1.0)))
        })
    }

    // --- MARK: Helpers

    pub(super) fn styles_font_size(&self) -> f32 {
        self.styles
            .inner()
            .values()
            .find_map(|s| match s {
                StyleProperty::FontSize(s) => Some(*s),
                _ => None,
            })
            .unwrap_or(14.0)
    }

    fn ordered(&self) -> (Pos, Pos) {
        if self.anchor.key() <= self.focus.key() {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }

    fn index_of(&self, pos: Pos) -> usize {
        self.starts.get(pos.p).copied().unwrap_or(0) + pos.i
    }

    /// The position of a byte offset into the whole text (clamped to a character boundary).
    fn pos_of(&self, at: usize) -> Pos {
        let p = match self.starts.binary_search(&at) {
            Ok(p) => p,
            Err(p) => p.saturating_sub(1),
        }
        .min(self.paras.len() - 1);
        let i = clamp_boundary(&self.paras[p].text, at.saturating_sub(self.starts[p]));
        Pos::new(p, i)
    }

    fn cursor(&self, pos: Pos) -> Cursor {
        Cursor::from_byte_index(&self.paras[pos.p].layout, pos.i, pos.aff)
    }

    fn pos_from(p: usize, c: Cursor) -> Pos {
        Pos {
            p,
            i: c.index(),
            aff: c.affinity(),
        }
    }

    /// The paragraph at the height `y` (the first or the last outside the text).
    fn para_at_y(&self, y: f32) -> usize {
        match self
            .tops
            .binary_search_by(|t| t.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Less))
        {
            Ok(p) => p,
            Err(p) => p.saturating_sub(1),
        }
        .min(self.paras.len() - 1)
    }

    /// The byte offset of the character boundary nearest to a point (in the document's
    /// coordinates), after `refresh`.
    pub(crate) fn index_at_point(&self, x: f32, y: f32) -> usize {
        self.index_of(self.pos_at_point(x, y))
    }

    fn pos_at_point(&self, x: f32, y: f32) -> Pos {
        let p = self.shown_at_y(y);
        let para = &self.paras[p];
        #[cfg(feature = "markdown-editor")]
        if para.replaced {
            return self.block_entry(p);
        }
        #[cfg(feature = "markdown-editor")]
        if let Some(g) = &para.grid {
            let (i, aff) = g.at_point(x, y - self.tops[p]);
            return Pos { p, i, aff };
        }
        let c = Cursor::from_point(&para.layout, x - para.inset(), y - self.tops[p]);
        Self::pos_from(p, c)
    }

    /// The paragraph at the height `y`, but none that is hidden.
    fn shown_at_y(&self, y: f32) -> usize {
        let p = self.para_at_y(y);
        (p..self.paras.len())
            .find(|p| !self.paras[*p].hidden())
            .or_else(|| (0..p).rev().find(|p| !self.paras[*p].hidden()))
            .unwrap_or(p)
    }

    /// A box in the layout of paragraph `p`, in the document's coordinates.
    fn place(&self, p: usize, b: BoundingBox) -> BoundingBox {
        let y = f64::from(self.tops[p]);
        BoundingBox::new(b.x0, b.y0 + y, b.x1, b.y1 + y)
    }

    fn end_of(&self, p: usize) -> Pos {
        Pos {
            p,
            i: self.paras[p].text.len(),
            aff: Affinity::Upstream,
        }
    }

    /// Whether the lines of its layout aren't the ones on the screen (a table's row).
    fn hides_lines(&self, _p: usize) -> bool {
        #[cfg(feature = "markdown-editor")]
        return self.paras[_p].grid.is_some();
        #[cfg(not(feature = "markdown-editor"))]
        false
    }

    /// The line of `pos` in its paragraph, and how many lines it has.
    fn line_of(&self, pos: Pos) -> (usize, usize) {
        let layout = &self.paras[pos.p].layout;
        let g = self.cursor(pos).geometry(layout, 1.0);
        let mid = ((g.y0 + g.y1) / 2.0) as f32;
        let n = layout.len();
        let line = layout
            .lines()
            .position(|l| mid < l.metrics().block_max_coord)
            .unwrap_or(n.saturating_sub(1));
        (line, n)
    }
}

/// The Markdown editor's side of a document.
#[cfg(feature = "markdown-editor")]
impl Doc {
    pub(crate) fn set_markdown(&mut self, styler: markdown_editor::Styler) {
        self.markdown = Some(styler);
        self.stale = true;
    }

    /// Whether the paragraph with the caret shows its markup (while the editor has the focus),
    /// and whether the others hide theirs.
    pub(crate) fn show_markup(&mut self, at_caret: bool, everywhere: bool) {
        if let Some(m) = &mut self.markdown
            && (m.at_caret, m.everywhere) != (at_caret, everywhere)
        {
            (m.at_caret, m.everywhere) = (at_caret, everywhere);
            self.stale = true;
        }
    }

    pub(crate) fn show_markup_at_caret(&mut self, on: bool) {
        let everywhere = self.markdown.as_ref().is_some_and(|m| m.everywhere);
        self.show_markup(on, everywhere);
    }

    /// Reads the paragraphs again whose text, place or caret changed.
    fn read_markdown(&mut self, base_size: f32) {
        let Some(m) = &self.markdown else { return };
        let caret = m.at_caret.then_some(self.focus.p);
        let everywhere = m.everywhere;
        let mut state = Default::default();
        let mut tables = markdown_editor::Tables::default();
        for n in 0..self.paras.len() {
            // Without live preview a table is shown as it is written.
            let row = (!everywhere)
                .then(|| {
                    let next = self.paras.get(n + 1).map(|p| p.text.as_str());
                    tables.line(&self.paras[n].text, next, &state)
                })
                .flatten();
            let place = markdown_editor::Place {
                active: everywhere || caret == Some(n),
                caret: (caret == Some(n)).then_some(self.focus.i),
                row,
            };
            let para = &mut self.paras[n];
            state = para
                .look
                .read(&para.text, state, place, base_size, &mut para.shape);
        }
        #[cfg(feature = "highlight")]
        markdown_editor::highlight_code(
            &mut self
                .paras
                .iter_mut()
                .map(|p| (p.text.as_str(), &mut p.look, &mut p.shape))
                .collect::<Vec<_>>(),
        );
    }

    /// Finds the pictures and code blocks, and makes room for their views.
    fn find_blocks(&mut self) {
        let Some(m) = self.markdown.as_ref().filter(|m| m.blocks) else {
            return;
        };
        let caret = m.at_caret.then_some(self.focus.p);
        let mut found = Vec::new();
        // Without live preview everything is shown as it is written.
        let mut n = if m.everywhere { self.paras.len() } else { 0 };
        while n < self.paras.len() {
            let para = &self.paras[n];
            let mut end = n + 1;
            if let Some(lang) = para.look.opens_code() {
                let rest = &self.paras[n + 1..];
                let Some(len) = rest.iter().position(|p| p.look.closes_code()) else {
                    break;
                };
                end = n + len + 2;
                let code: Vec<&str> = rest[..len].iter().map(|p| p.text.as_str()).collect();
                let source = markdown_editor::Source::Code(lang, code.join("\n"));
                found.push((n..end, source));
            } else if para.look.is_text()
                && let Some((target, text)) = markdown_editor::picture(&para.text)
            {
                found.push((n..end, markdown_editor::Source::Image(target, text)));
            }
            n = end;
        }
        self.blocks.update(found);
        for p in &mut self.paras {
            (p.replaced, p.below) = (false, 0.0);
        }
        for b in &self.blocks.list {
            let Some(height) = b.height else { continue };
            let edited = caret.is_some_and(|c| b.lines.contains(&c));
            for p in &mut self.paras[b.lines.clone()] {
                p.replaced = !edited;
            }
            self.paras[b.lines.end - 1].below = height;
        }
    }

    /// The blocks, with the version of their list.
    pub(crate) fn blocks(&self) -> (u64, &[markdown_editor::Block]) {
        (self.blocks.version, &self.blocks.list)
    }

    /// The top of a block's view.
    pub(crate) fn block_top(&self, b: &markdown_editor::Block) -> f32 {
        let last = b.lines.end - 1;
        self.tops[last] + self.paras[last].height()
    }

    /// Says how tall the view of a block is, or that it has none.
    pub(crate) fn set_block_height(&mut self, id: u64, height: Option<f32>) -> bool {
        let block = self.blocks.list.iter_mut().find(|b| b.id == id);
        let Some(block) = block.filter(|b| b.height != height) else {
            return false;
        };
        block.height = height;
        self.stale = true;
        true
    }

    /// Where a click on a block's view puts the caret: at the end of a picture's line, or at the
    /// start of the code.
    fn block_entry(&self, p: usize) -> Pos {
        let block = self.blocks.list.iter().find(|b| b.lines.contains(&p));
        match block {
            Some(b) if b.lines.len() > 1 => Pos::new(b.lines.start + 1, 0),
            _ => self.end_of(p),
        }
    }

    /// Gives each table its columns.
    fn lay_out_tables(&mut self, base_size: f32) {
        use markdown_editor::RowKind;
        let kind = |p: &Para| p.look.style.row.as_ref().map(|r| r.kind);
        let mut n = 0;
        while n < self.paras.len() {
            if kind(&self.paras[n]) != Some(RowKind::Head) {
                n += 1;
                continue;
            }
            let start = n;
            n += 1;
            while n < self.paras.len()
                && matches!(
                    kind(&self.paras[n]),
                    Some(RowKind::Delimiter | RowKind::Body)
                )
            {
                n += 1;
            }
            let align = markdown_editor::alignment(&self.paras[start + 1].text);
            let mut rows: Vec<_> = self.paras[start..n]
                .iter_mut()
                .filter_map(|p| p.grid.as_mut())
                .collect();
            markdown_editor::lay_out(&mut rows, &align, self.width, base_size);
        }
    }

    /// Whether the text from `a` to `b` is in the cells of one table, and more than one of them.
    /// Replacing it leaves the table whole.
    fn in_cells(&self, a: Pos, b: Pos) -> bool {
        let rows = &self.paras[a.p..=b.p];
        let start = |p: usize| self.paras[p].grid.as_ref().map(|g| g.range_at(0).start);
        rows.iter().all(|p| p.look.style.row.is_some())
            && !rows[1..].iter().any(|p| {
                p.look.style.row.as_ref().map(|r| r.kind) == Some(markdown_editor::RowKind::Head)
            })
            && start(a.p).is_some_and(|s| a.i >= s)
            && start(b.p).is_some_and(|s| b.i >= s)
            && (a.p != b.p
                || self.paras[a.p]
                    .grid
                    .as_ref()
                    .is_some_and(|g| g.range_at(a.i) != g.range_at(b.i)))
    }

    /// The text from `a` to `b` without what is in the cells.
    fn borders_between(&self, a: Pos, b: Pos) -> String {
        let mut out = String::new();
        for p in a.p..=b.p {
            let para = &self.paras[p];
            let mut from = if p == a.p { a.i } else { 0 };
            let to = if p == b.p { b.i } else { para.text.len() };
            if p > a.p {
                out.push('\n');
            }
            for c in para.grid.iter().flat_map(|g| &g.cells) {
                if c.range.end > from && c.range.start < to {
                    out.push_str(&para.text[from..c.range.start.max(from)]);
                    from = c.range.end.min(to);
                }
            }
            out.push_str(&para.text[from..to]);
        }
        out
    }

    /// `s` as it goes into the table row at `a`, if that is not as it is: a pipe would end the
    /// cell.
    fn escaped(&self, a: Pos, b: Pos, s: &str) -> Option<String> {
        let para = &self.paras[a.p];
        let grid = para.grid.as_ref()?;
        if !s.contains('|') {
            return None;
        }
        // A row that is still being written by hand takes its pipes as they come.
        let line = para.text.trim_end();
        let by_hand = grid.cells.len() + 1 < grid.edges.len()
            || (a.p == b.p && b.i >= line.len() && !line.ends_with('|'));
        (!by_hand).then(|| markdown_editor::escape(&para.text[..a.i], s))
    }

    /// Whether the caret is on the last line of a table that ends the text.
    pub(crate) fn table_ends(&self) -> bool {
        let f = self.focus;
        let last = self.paras.len() - 1;
        let row = |p: usize| self.paras[p].look.style.row.is_some();
        self.is_collapsed()
            && row(last)
            && match &self.paras[f.p].grid {
                // A table without rows ends with the line of dashes.
                Some(g) => {
                    (f.p == last || (f.p + 1 == last && self.paras[last].grid.is_none()))
                        && g.step(f.i, f.aff, 0.0, true).is_none()
                }
                None => false,
            }
    }

    /// The nearest place to `pos` where the caret can be: in the cell of a table, not beside it.
    /// Without a direction it stays in its row.
    fn snap(&self, pos: Pos, right: Option<bool>) -> Pos {
        let Some(grid) = &self.paras[pos.p].grid else {
            return if self.paras[pos.p].hidden() {
                // Between the head and the first row.
                let row = |p: usize, right| {
                    let g = self.paras.get(p)?.grid.as_ref()?;
                    let i = if right { 0 } else { usize::MAX };
                    Some(Pos::new(p, g.snap(i, right)?))
                };
                let (head, body) = (|| row(pos.p - 1, false), || row(pos.p + 1, true));
                match right {
                    Some(false) => head(),
                    _ => body().or_else(head),
                }
                .unwrap_or(pos)
            } else {
                pos
            };
        };
        let side = |right: bool| grid.snap(pos.i, right).map(|i| Pos { i, ..pos });
        match right {
            None => side(false).or_else(|| side(true)).unwrap_or(pos),
            Some(right) => side(right).unwrap_or_else(|| {
                let next = if right {
                    (pos.p + 1 < self.paras.len()).then(|| Pos::new(pos.p + 1, 0))
                } else {
                    (pos.p > 0).then(|| self.end_of(pos.p - 1))
                };
                match next {
                    Some(next) => self.snap(next, Some(right)),
                    None => self.snap(pos, None),
                }
            }),
        }
    }

    /// What the paragraphs in `top..bottom` have drawn behind and over their text: the
    /// decoration, the paragraph's box (x and width are the document's) and, for a decoration of
    /// a part of the text, the boxes of that part.
    pub(crate) fn decorations(
        &self,
        top: f32,
        bottom: f32,
    ) -> Vec<(&markdown_editor::Decor, kurbo::Rect, Vec<BoundingBox>)> {
        let mut out = Vec::new();
        for p in self.para_at_y(top)..self.paras.len() {
            let para = &self.paras[p];
            let y = self.tops[p];
            if y > bottom {
                break;
            }
            if para.replaced {
                continue;
            }
            let area = kurbo::Rect::new(
                0.0,
                f64::from(y),
                f64::from(self.width.unwrap_or(self.full_width)),
                f64::from(y + para.height()),
            );
            for decor in &para.look.style.decor {
                let mut boxes = Vec::new();
                if let Some(r) = decor.range() {
                    para.range_boxes(r, |b| boxes.push(self.place(p, b)));
                }
                if let (markdown_editor::Decor::Cells(_), Some(g)) = (decor, &para.grid) {
                    boxes.extend(
                        g.edges
                            .windows(2)
                            .map(|e| BoundingBox::new(e[0].into(), area.y0, e[1].into(), area.y1)),
                    );
                }
                out.push((decor, area, boxes));
            }
        }
        out
    }

    /// The link, tag or check box drawn at a point, with where it is in the whole text.
    pub(crate) fn hit(&self, x: f32, y: f32) -> Option<(markdown_editor::Hit, Range<usize>)> {
        let p = self.para_at_y(y);
        let para = &self.paras[p];
        if y < self.tops[p] || y > self.tops[p] + para.height() {
            return None;
        }
        let over = |r: &Range<usize>| {
            let mut hit = false;
            para.range_boxes(r, |b| {
                let b = self.place(p, b);
                hit |=
                    (b.x0..=b.x1).contains(&f64::from(x)) && (b.y0..=b.y1).contains(&f64::from(y));
            });
            hit
        };
        let global = |r: &Range<usize>| self.starts[p] + r.start..self.starts[p] + r.end;
        for d in &para.look.style.decor {
            if let markdown_editor::Decor::Check(r, _) = d
                && over(r)
            {
                return Some((markdown_editor::Hit::Check, global(r)));
            }
        }
        para.look
            .style
            .links
            .iter()
            .find(|(r, _)| over(r))
            .map(|(r, l)| {
                (
                    markdown_editor::Hit::Link(l.clone(), para.look.active()),
                    global(r),
                )
            })
    }
}

/// `at`, moved back to the nearest character boundary of `s` (and to its end at most).
fn clamp_boundary(s: &str, at: usize) -> usize {
    let mut at = at.min(s.len());
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Edits and moves; the same operations as Parley's `PlainEditorDriver`.
pub(crate) struct DocDriver<'a> {
    doc: &'a mut Doc,
    fcx: &'a mut FontContext,
    lcx: &'a mut LayoutContext<BrushIndex>,
}

impl DocDriver<'_> {
    fn refresh(&mut self) {
        self.doc.refresh(self.fcx, self.lcx);
    }

    /// Moves the selection; the next edit starts a new undo step.
    fn set(&mut self, anchor: Pos, focus: Pos) {
        self.place(anchor, focus);
        self.doc.seal = true;
    }

    /// Puts the selection where an edit left it.
    fn place(&mut self, anchor: Pos, focus: Pos) {
        // The paragraph with the caret shows its Markdown.
        #[cfg(feature = "markdown-editor")]
        if self.doc.markdown.is_some()
            && (self.doc.focus.p != focus.p || self.doc.paras[focus.p].grid.is_some())
        {
            self.doc.stale = true;
        }
        self.doc.anchor = anchor;
        self.doc.focus = focus;
        self.doc.h_pos = None;
    }

    fn caret(&mut self, pos: Pos) {
        self.set(pos, pos);
    }

    /// Moves the focus; `extend` keeps the anchor.
    fn go(&mut self, focus: Pos, extend: bool) {
        #[cfg(feature = "markdown-editor")]
        let focus = if extend {
            focus
        } else {
            self.doc.snap(focus, None)
        };
        let anchor = if extend { self.doc.anchor } else { focus };
        self.set(anchor, focus);
    }

    // --- MARK: Editing

    /// Replaces the text between `a` and `b` (ordered) with `s` as a step of the history; returns
    /// where the new text ends.
    fn replace(&mut self, a: Pos, b: Pos, s: &str) -> Pos {
        if self.doc.undoable {
            self.record(a, b, s);
        }
        self.replace_raw(a, b, s)
    }

    /// Adds the replacement of `a..b` by `s` to the history, or extends the last step with it.
    fn record(&mut self, a: Pos, b: Pos, s: &str) {
        let doc = &mut *self.doc;
        let at = doc.index_of(a);
        let removed = doc.text_between(a, b);
        let before = (doc.index_of(doc.anchor), doc.index_of(doc.focus));
        let after = (at + s.len(), at + s.len());
        let mut chars = s.chars();
        let kind = match (chars.next(), chars.next()) {
            (Some(c), None) if removed.is_empty() && c != '\n' => EditKind::Typing,
            (None, _) if before.0 == before.1 && !removed.is_empty() => EditKind::Deleting,
            _ => EditKind::Other,
        };
        let now = Instant::now();
        doc.future.clear();
        if let Some(last) = doc.history.last_mut()
            && !doc.seal
            && kind != EditKind::Other
            && last.kind == kind
            && now.duration_since(last.when) < PAUSE
        {
            let merged = match kind {
                // A new word starts a new step: "hello world" undoes "world" first.
                EditKind::Typing => {
                    let word_start = !s.starts_with(char::is_whitespace)
                        && last.inserted.ends_with(char::is_whitespace);
                    (last.at + last.inserted.len() == at && !word_start).then(|| {
                        last.inserted.push_str(s);
                    })
                }
                EditKind::Deleting if at + removed.len() == last.at => {
                    last.at = at;
                    last.removed.insert_str(0, &removed);
                    Some(())
                }
                EditKind::Deleting if at == last.at => {
                    last.removed.push_str(&removed);
                    Some(())
                }
                _ => None,
            };
            if merged.is_some() {
                last.after = after;
                last.when = now;
                doc.seal = false;
                return;
            }
        }
        doc.history.push(Edit {
            at,
            removed,
            inserted: s.to_owned(),
            before,
            after,
            kind,
            when: now,
        });
        if doc.history.len() > HISTORY {
            doc.history.remove(0);
        }
        doc.seal = false;
    }

    /// Undoes the last step; returns whether there was one.
    pub(crate) fn undo(&mut self) -> bool {
        if self.doc.compose.is_some() {
            return false;
        }
        let Some(e) = self.doc.history.pop() else {
            return false;
        };
        let (a, b) = (
            self.doc.pos_of(e.at),
            self.doc.pos_of(e.at + e.inserted.len()),
        );
        self.replace_raw(a, b, &e.removed);
        let (anchor, focus) = (self.doc.pos_of(e.before.0), self.doc.pos_of(e.before.1));
        self.set(anchor, focus);
        self.doc.future.push(e);
        true
    }

    /// Does the last undone step again; returns whether there was one.
    pub(crate) fn redo(&mut self) -> bool {
        if self.doc.compose.is_some() {
            return false;
        }
        let Some(e) = self.doc.future.pop() else {
            return false;
        };
        let (a, b) = (
            self.doc.pos_of(e.at),
            self.doc.pos_of(e.at + e.removed.len()),
        );
        self.replace_raw(a, b, &e.inserted);
        let (anchor, focus) = (self.doc.pos_of(e.after.0), self.doc.pos_of(e.after.1));
        self.set(anchor, focus);
        self.doc.history.push(e);
        true
    }

    /// Replaces the text between `a` and `b` (ordered) with `s`; returns where the new text ends.
    fn replace_raw(&mut self, a: Pos, b: Pos, s: &str) -> Pos {
        let doc = &mut *self.doc;
        let suffix = doc.paras[b.p].text[b.i..].to_owned();
        let mut lines = s.split('\n');
        let first = lines.next().unwrap_or("");
        let head = &mut doc.paras[a.p];
        head.text.truncate(a.i);
        head.text.push_str(first);
        head.shape = true;
        let mut new: Vec<Para> = lines.map(|l| Para::new(l.to_owned())).collect();
        let end = match new.last_mut() {
            Some(last) => {
                let at = last.text.len();
                last.text.push_str(&suffix);
                Pos::new(a.p + new.len(), at)
            }
            None => {
                let at = doc.paras[a.p].text.len();
                doc.paras[a.p].text.push_str(&suffix);
                Pos::new(a.p, at)
            }
        };
        doc.paras.splice(a.p + 1..=b.p, new);
        // The composition is over once text around it changes.
        if let Some((cp, _)) = doc.compose.take() {
            if let Some(p) = doc.paras.get_mut(cp) {
                p.shape = true;
            }
            doc.show_cursor = true;
        }
        doc.stale = true;
        self.refresh();
        end
    }

    /// Inserts `s` at the caret or in place of the selection.
    pub(crate) fn insert_or_replace_selection(&mut self, s: &str) {
        let (a, b) = self.doc.ordered();
        #[cfg(feature = "markdown-editor")]
        let escaped = self.doc.escaped(a, b, s);
        #[cfg(feature = "markdown-editor")]
        let s = escaped.as_deref().unwrap_or(s);
        #[cfg(feature = "markdown-editor")]
        if self.doc.paras[a.p].grid.is_some() && self.doc.paras[b.p].grid.is_some() {
            // A line break would end the row. Cut and typed over, a table keeps its borders.
            let one_line = s
                .trim_end_matches('\n')
                .replace("\r\n", " ")
                .replace('\n', " ");
            let whole = self.doc.in_cells(a, b);
            if whole || (a.p == b.p && s != "\n" && s.contains('\n')) {
                let (at, to) = (self.doc.index_of(a), self.doc.index_of(b));
                let caret = at + one_line.len();
                let rest = if whole {
                    self.doc.borders_between(a, b)
                } else {
                    String::new()
                };
                return self.replace_range(at..to, &(one_line + &rest), (caret, caret));
            }
        }
        let mut end = self.replace(a, b, s);
        end.aff = if s.ends_with('\n') {
            Affinity::Downstream
        } else {
            Affinity::Upstream
        };
        self.place(end, end);
    }

    /// Replaces a byte range of the text as a step of its own and selects `selection`.
    #[cfg(feature = "markdown-editor")]
    pub(crate) fn replace_range(
        &mut self,
        range: Range<usize>,
        s: &str,
        selection: (usize, usize),
    ) {
        let (a, b) = (self.doc.pos_of(range.start), self.doc.pos_of(range.end));
        self.doc.seal = true;
        self.replace(a, b, s);
        if let Some(step) = self.doc.history.last_mut() {
            step.after = selection;
        }
        self.select_byte_range(selection.0, selection.1);
    }

    pub(crate) fn delete_selection(&mut self) {
        self.insert_or_replace_selection("");
    }

    fn delete_range(&mut self, a: Pos, b: Pos) {
        if a.key() == b.key() {
            return;
        }
        let end = self.replace(a, b, "");
        self.place(end, end);
    }

    /// Backspace and Delete don't take a table's borders away, nor pull a text into one: at
    /// the edge of a cell nothing happens, and at a table's side only the caret moves. Backspace
    /// does take an empty row away. `true`: that was all.
    #[cfg(feature = "markdown-editor")]
    fn table_edge(&mut self, right: bool) -> bool {
        let f = self.doc.focus;
        let para = &self.doc.paras[f.p];
        let Some(g) = &para.grid else {
            return self.beside_table(right);
        };
        let cell = g.range_at(f.i);
        if (right && f.i < cell.end) || (!right && f.i > cell.start) {
            return false;
        }
        let first = g.range_at(0);
        let body =
            para.look.style.row.as_ref().map(|r| r.kind) == Some(markdown_editor::RowKind::Body);
        let empty = g.cells.iter().all(|c| c.range.is_empty());
        if !right && empty && cell != first {
            // Nothing to lose in an empty row: back to its start.
            let pos = self.doc.snap(Pos::new(f.p, cell.start - 1), Some(false));
            self.caret(pos);
        } else if !right && body && empty {
            let end = self.doc.end_of(f.p - 1);
            self.delete_range(end, self.doc.end_of(f.p));
            let pos = self.doc.snap(end, Some(false));
            self.place(pos, pos);
        }
        true
    }

    /// Like [`table_edge`](Self::table_edge), from a line that is no table's.
    #[cfg(feature = "markdown-editor")]
    fn beside_table(&mut self, right: bool) -> bool {
        let f = self.doc.focus;
        let paras = &self.doc.paras;
        let table = |p: usize| paras.get(p).is_some_and(|p| p.look.style.row.is_some());
        let blank = |p: usize| paras.get(p).is_some_and(|p| p.text.trim().is_empty());
        if table(f.p) {
            return false;
        }
        let empty = blank(f.p);
        // Where the caret goes instead.
        let to = if right {
            if f.i < paras[f.p].text.len() {
                return false;
            }
            let below = !blank(f.p + 1) && f.p + 1 < paras.len();
            // Text to a table's head, or the line that keeps a table from the text below.
            let keep = if empty {
                f.p > 0 && table(f.p - 1) && below && !table(f.p + 1)
            } else {
                table(f.p + 1)
            };
            keep.then(|| Pos::new(f.p + 1, 0))
        } else {
            if f.i > 0 || f.p == 0 {
                return false;
            }
            if table(f.p - 1) {
                let below = f.p + 1 < paras.len() && !blank(f.p + 1) && !table(f.p + 1);
                if empty && !below {
                    // The empty line goes, and the caret into the last cell.
                    let end = self.doc.end_of(f.p - 1);
                    self.delete_range(end, f);
                    let pos = self.doc.snap(end, Some(false));
                    self.place(pos, pos);
                    return true;
                }
                Some(self.doc.end_of(f.p - 1))
            } else {
                let apart = f.p > 1 && blank(f.p - 1) && table(f.p - 2) && !empty;
                apart.then(|| self.doc.end_of(f.p - 2))
            }
        };
        let Some(to) = to else { return false };
        let pos = self.doc.snap(to, Some(right));
        self.caret(pos);
        true
    }

    #[cfg(not(feature = "markdown-editor"))]
    fn table_edge(&mut self, _right: bool) -> bool {
        false
    }

    /// Delete the selection or the next character (Delete).
    pub(crate) fn delete(&mut self) {
        if !self.doc.is_collapsed() {
            return self.delete_selection();
        }
        if self.table_edge(true) {
            return;
        }
        let f = self.doc.focus;
        let layout = &self.doc.paras[f.p].layout;
        let next = self.doc.cursor(f).logical_clusters(layout)[1]
            .as_ref()
            .map(|c| c.text_range())
            .filter(|r| !r.is_empty() && r.start >= f.i);
        match next {
            Some(r) => self.delete_range(f, Pos::new(f.p, r.end)),
            None if f.p + 1 < self.doc.paras.len() => self.delete_range(f, Pos::new(f.p + 1, 0)),
            None => {}
        }
    }

    /// Delete the selection or up to the next word boundary (Ctrl+Delete).
    pub(crate) fn delete_word(&mut self) {
        if !self.doc.is_collapsed() {
            return self.delete_selection();
        }
        if self.table_edge(true) {
            return;
        }
        let f = self.doc.focus;
        if f.i == self.doc.paras[f.p].text.len() {
            if f.p + 1 < self.doc.paras.len() {
                self.delete_range(f, Pos::new(f.p + 1, 0));
            }
            return;
        }
        let layout = &self.doc.paras[f.p].layout;
        let end = self
            .doc
            .cursor(f)
            .next_logical_word(layout)
            .index()
            .max(f.i);
        #[cfg(feature = "markdown-editor")]
        let end = match &self.doc.paras[f.p].grid {
            Some(g) => end.min(g.range_at(f.i).end),
            None => end,
        };
        self.delete_range(f, Pos::new(f.p, end));
    }

    /// Delete the selection or the previous character (Backspace).
    pub(crate) fn backdelete(&mut self) {
        if !self.doc.is_collapsed() {
            return self.delete_selection();
        }
        if self.table_edge(false) {
            return;
        }
        let f = self.doc.focus;
        if f.i == 0 {
            if f.p > 0 {
                let prev = self.doc.end_of(f.p - 1);
                self.delete_range(prev, f);
            }
            return;
        }
        let layout = &self.doc.paras[f.p].layout;
        let text = &self.doc.paras[f.p].text;
        let start = match self.doc.cursor(f).logical_clusters(layout)[0] {
            Some(c) if c.is_emoji() => c.text_range().start,
            _ => text[..f.i].char_indices().next_back().map_or(0, |(i, _)| i),
        };
        self.delete_range(Pos::new(f.p, start), f);
    }

    /// Delete the selection or back to the previous word boundary (Ctrl+Backspace).
    pub(crate) fn backdelete_word(&mut self) {
        if !self.doc.is_collapsed() {
            return self.delete_selection();
        }
        if self.table_edge(false) {
            return;
        }
        let f = self.doc.focus;
        if f.i == 0 {
            if f.p > 0 {
                let prev = self.doc.end_of(f.p - 1);
                self.delete_range(prev, f);
            }
            return;
        }
        let layout = &self.doc.paras[f.p].layout;
        let start = self
            .doc
            .cursor(f)
            .previous_logical_word(layout)
            .index()
            .min(f.i);
        #[cfg(feature = "markdown-editor")]
        let start = match &self.doc.paras[f.p].grid {
            Some(g) => start.max(g.range_at(f.i).start),
            None => start,
        };
        self.delete_range(Pos::new(f.p, start), f);
    }

    // --- MARK: Composition

    /// Shows `text` as the word the input method composes, in place of the selection.
    /// `cursor` is the selection inside it (bytes); `None` hides the caret.
    pub(crate) fn set_compose(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        let text = text.replace('\n', " ");
        let (p, start) = match self.doc.compose.take() {
            Some((p, range)) => {
                let para = &mut self.doc.paras[p];
                para.text.replace_range(range.clone(), &text);
                para.shape = true;
                (p, range.start)
            }
            None => {
                let (a, b) = self.doc.ordered();
                self.replace(a, b, "");
                let para = &mut self.doc.paras[a.p];
                para.text.insert_str(a.i, &text);
                para.shape = true;
                (a.p, a.i)
            }
        };
        self.doc.compose = Some((p, start..start + text.len()));
        self.doc.show_cursor = cursor.is_some();
        self.doc.stale = true;
        self.refresh();
        let (c0, c1) = cursor.unwrap_or((0, 0));
        let len = text.len();
        self.set(
            Pos::new(p, start + c0.min(len)),
            Pos::new(p, start + c1.min(len)),
        );
    }

    /// Removes the composed word; the caret goes where it started.
    pub(crate) fn clear_compose(&mut self) {
        if let Some((p, range)) = self.doc.compose.take() {
            let para = &mut self.doc.paras[p];
            para.text.replace_range(range.clone(), "");
            para.shape = true;
            self.doc.show_cursor = true;
            self.doc.stale = true;
            self.refresh();
            self.caret(Pos::new(p, range.start));
        }
    }

    /// Keeps the composed word as text.
    pub(crate) fn finish_compose(&mut self) {
        if let Some((p, range)) = self.doc.compose.clone()
            && self.doc.undoable
            && !range.is_empty()
        {
            // The composed word becomes one step, as if it had been inserted at once.
            let word = self.doc.paras[p].text[range.clone()].to_owned();
            let at = Pos::new(p, range.start);
            let (anchor, focus) = (self.doc.anchor, self.doc.focus);
            self.doc.anchor = at;
            self.doc.focus = at;
            self.doc.seal = true;
            self.record(at, at, &word);
            self.doc.anchor = anchor;
            self.doc.focus = focus;
        }
        if let Some((p, _)) = self.doc.compose.take() {
            self.doc.paras[p].shape = true;
            self.doc.show_cursor = true;
            self.doc.stale = true;
            self.refresh();
        }
    }

    // --- MARK: Selection

    pub(crate) fn select_all(&mut self) {
        let end = self.doc.end_of(self.doc.paras.len() - 1);
        self.set(Pos::new(0, 0), end);
    }

    pub(crate) fn collapse_selection(&mut self) {
        let f = self.doc.focus;
        self.caret(f);
    }

    /// Selects from `anchor` to `focus`, byte offsets into the whole text.
    pub(crate) fn select_byte_range(&mut self, anchor: usize, focus: usize) {
        let (a, f) = (self.doc.pos_of(anchor), self.doc.pos_of(focus));
        self.set(a, f);
    }

    pub(crate) fn move_to_byte(&mut self, at: usize) {
        let pos = self.doc.pos_of(at);
        self.caret(pos);
    }

    pub(crate) fn move_to_text_start(&mut self) {
        self.go(Pos::new(0, 0), false);
    }

    pub(crate) fn move_to_text_end(&mut self) {
        let end = self.doc.end_of(self.doc.paras.len() - 1);
        self.go(end, false);
    }

    pub(crate) fn select_to_text_start(&mut self) {
        self.go(Pos::new(0, 0), true);
    }

    pub(crate) fn select_to_text_end(&mut self) {
        let end = self.doc.end_of(self.doc.paras.len() - 1);
        self.go(end, true);
    }

    // --- MARK: Moving

    /// One character to the left: within the paragraph Parley's visual order, at its start the
    /// end of the one before. Without `extend`, a selection collapses to its left end.
    fn horizontal(&mut self, right: bool, word: bool, extend: bool) {
        let doc = &*self.doc;
        if !extend && !doc.is_collapsed() && !word {
            let (a, b) = doc.ordered();
            return self.caret(if right { b } else { a });
        }
        let f = doc.focus;
        let len = doc.paras[f.p].text.len();
        let next = if right && f.i >= len {
            (f.p + 1 < doc.paras.len()).then(|| Pos::new(f.p + 1, 0))
        } else if !right && f.i == 0 {
            (f.p > 0).then(|| doc.end_of(f.p - 1))
        } else {
            let layout = &doc.paras[f.p].layout;
            let c = doc.cursor(f);
            let c = match (right, word) {
                (true, false) => c.next_visual(layout),
                (false, false) => c.previous_visual(layout),
                (true, true) => c.next_visual_word(layout),
                (false, true) => c.previous_visual_word(layout),
            };
            Some(Doc::pos_from(f.p, c))
        };
        #[cfg(feature = "markdown-editor")]
        let next = next.map(|pos| {
            // A word ends where its cell does.
            let pos = match &doc.paras[f.p].grid {
                Some(g) if word && pos.p == f.p => {
                    let cell = g.range_at(f.i);
                    if right && f.i < cell.end {
                        Pos::new(f.p, pos.i.min(cell.end))
                    } else if !right && f.i > cell.start {
                        Pos::new(f.p, pos.i.max(cell.start))
                    } else {
                        Pos::new(f.p, if right { f.i + 1 } else { f.i - 1 })
                    }
                }
                _ => pos,
            };
            doc.snap(pos, Some(right))
        });
        if let Some(pos) = next {
            self.go(pos, extend);
        } else if !extend {
            self.caret(f);
        }
    }

    pub(crate) fn move_left(&mut self) {
        self.horizontal(false, false, false);
    }
    pub(crate) fn move_right(&mut self) {
        self.horizontal(true, false, false);
    }
    pub(crate) fn select_left(&mut self) {
        self.horizontal(false, false, true);
    }
    pub(crate) fn select_right(&mut self) {
        self.horizontal(true, false, true);
    }
    pub(crate) fn move_word_left(&mut self) {
        self.horizontal(false, true, false);
    }
    pub(crate) fn move_word_right(&mut self) {
        self.horizontal(true, true, false);
    }
    pub(crate) fn select_word_left(&mut self) {
        self.horizontal(false, true, true);
    }
    pub(crate) fn select_word_right(&mut self) {
        self.horizontal(true, true, true);
    }

    /// One line up or down, keeping the horizontal position while the keys repeat. Past the first
    /// or last line the caret goes to the start or the end of the text.
    fn vertical(&mut self, down: bool, extend: bool) {
        let doc = &*self.doc;
        let f = doc.focus;
        let x = doc
            .h_pos
            .unwrap_or_else(|| doc.paras[f.p].caret(f, 1.0).x0 as f32);
        // The paragraph below or above, past a hidden one.
        let beside = if down {
            (f.p + 1..doc.paras.len()).find(|p| !doc.paras[*p].hidden())
        } else {
            (0..f.p).rev().find(|p| !doc.paras[*p].hidden())
        };
        #[cfg(feature = "markdown-editor")]
        {
            let within = doc.paras[f.p]
                .grid
                .as_ref()
                .map(|g| g.step(f.i, f.aff, x, down));
            let into = |p: usize| {
                let g = doc.paras[p].grid.as_ref()?;
                let (i, aff) = g.enter(x, !down);
                Some(Pos { p, i, aff })
            };
            let (line, lines) = doc.line_of(f);
            let leaves = within.is_some() || if down { line + 1 >= lines } else { line == 0 };
            let pos = match within.flatten() {
                Some((i, aff)) => Some(Pos { p: f.p, i, aff }),
                None if leaves => beside.and_then(into),
                None => None,
            };
            if let Some(pos) = pos {
                self.go(pos, extend);
                self.doc.h_pos = Some(x);
                return;
            }
        }
        let (line, lines) = match doc.hides_lines(f.p) {
            true => (0, 1),
            false => doc.line_of(f),
        };
        let target = if down {
            if line + 1 < lines {
                Some((f.p, line + 1))
            } else {
                beside.map(|p| (p, 0))
            }
        } else if line > 0 {
            Some((f.p, line - 1))
        } else {
            beside.map(|p| (p, doc.paras[p].layout.len().saturating_sub(1)))
        };
        let pos = match target {
            Some((p, l)) => {
                let layout = &doc.paras[p].layout;
                let y = layout.get(l).map_or(0.0, |l| {
                    let m = l.metrics();
                    (m.block_min_coord + m.block_max_coord) / 2.0
                });
                let x = x - doc.paras[p].inset();
                Doc::pos_from(p, Cursor::from_point(layout, x, y))
            }
            None if down => doc.end_of(doc.paras.len() - 1),
            None => Pos::new(0, 0),
        };
        self.go(pos, extend);
        self.doc.h_pos = Some(x);
    }

    pub(crate) fn move_up(&mut self) {
        self.vertical(false, false);
    }
    pub(crate) fn move_down(&mut self) {
        self.vertical(true, false);
    }
    pub(crate) fn select_up(&mut self) {
        self.vertical(false, true);
    }
    pub(crate) fn select_down(&mut self) {
        self.vertical(true, true);
    }

    /// A page up or down (`height`, the visible height): the caret moves that far, keeping its
    /// horizontal position; past the first or last line it goes to the start or the end.
    pub(crate) fn page(&mut self, down: bool, height: f32, extend: bool) {
        let doc = &*self.doc;
        let f = doc.focus;
        let caret = doc.paras[f.p].caret(f, 1.0);
        let x = doc.h_pos.unwrap_or(caret.x0 as f32);
        let y = doc.tops[f.p] + ((caret.y0 + caret.y1) / 2.0) as f32;
        let target = if down { y + height } else { y - height };
        let pos = if target < 0.0 {
            Pos::new(0, 0)
        } else if target >= doc.height {
            doc.end_of(doc.paras.len() - 1)
        } else {
            doc.pos_at_point(x, target)
        };
        self.go(pos, extend);
        self.doc.h_pos = Some(x);
    }

    /// To the start of the paragraph, or of the one before when already there (`down`: to the
    /// start of the next paragraph, or the end of the text).
    pub(crate) fn paragraph(&mut self, down: bool, extend: bool) {
        let doc = &*self.doc;
        let f = doc.focus;
        let pos = if down {
            if f.p + 1 < doc.paras.len() {
                Pos::new(f.p + 1, 0)
            } else {
                doc.end_of(f.p)
            }
        } else if f.i > 0 || f.p == 0 {
            Pos::new(f.p, 0)
        } else {
            Pos::new(f.p - 1, 0)
        };
        self.go(pos, extend);
    }

    fn line_edge(&mut self, end: bool, extend: bool) {
        let doc = &*self.doc;
        let f = doc.focus;
        #[cfg(feature = "markdown-editor")]
        if let Some(g) = &doc.paras[f.p].grid {
            let (i, aff) = g.line_edge(f.i, f.aff, end);
            return self.go(Pos { p: f.p, i, aff }, extend);
        }
        let layout = &doc.paras[f.p].layout;
        let sel = Selection::from(doc.cursor(f));
        let sel = if end {
            sel.line_end(layout, false)
        } else {
            sel.line_start(layout, false)
        };
        let pos = Doc::pos_from(f.p, sel.focus());
        self.go(pos, extend);
    }

    pub(crate) fn move_to_line_start(&mut self) {
        self.line_edge(false, false);
    }
    pub(crate) fn move_to_line_end(&mut self) {
        self.line_edge(true, false);
    }
    pub(crate) fn select_to_line_start(&mut self) {
        self.line_edge(false, true);
    }
    pub(crate) fn select_to_line_end(&mut self) {
        self.line_edge(true, true);
    }

    // --- MARK: Pointer

    pub(crate) fn move_to_point(&mut self, x: f32, y: f32) {
        let pos = self.doc.pos_at_point(x, y);
        self.caret(pos);
    }

    pub(crate) fn extend_selection_to_point(&mut self, x: f32, y: f32) {
        let pos = self.doc.pos_at_point(x, y);
        self.go(pos, true);
    }

    pub(crate) fn shift_click_extension(&mut self, x: f32, y: f32) {
        self.extend_selection_to_point(x, y);
    }

    pub(crate) fn select_word_at_point(&mut self, x: f32, y: f32) {
        let p = self.doc.shown_at_y(y);
        let para = &self.doc.paras[p];
        #[cfg(feature = "markdown-editor")]
        if para.replaced {
            let pos = self.doc.block_entry(p);
            return self.caret(pos);
        }
        #[cfg(feature = "markdown-editor")]
        if let Some(g) = &para.grid {
            let [a, b] = g
                .word_at_point(x, y - self.doc.tops[p])
                .map(|(i, aff)| Pos { p, i, aff });
            return self.set(a, b);
        }
        let (x, y) = (x - para.inset(), y - self.doc.tops[p]);
        let sel = Selection::word_from_point(&para.layout, x, y);
        self.set(
            Doc::pos_from(p, sel.anchor()),
            Doc::pos_from(p, sel.focus()),
        );
    }

    /// Selects the paragraph at the point, with its line break.
    pub(crate) fn select_hard_line_at_point(&mut self, _x: f32, y: f32) {
        let p = self.doc.shown_at_y(y);
        let end = if p + 1 < self.doc.paras.len() {
            Pos::new(p + 1, 0)
        } else {
            self.doc.end_of(p)
        };
        self.set(Pos::new(p, 0), end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_doc(text: &str, f: impl FnOnce(&mut DocDriver<'_>)) -> (String, Range<usize>) {
        crate::text::with_fonts(|fo| {
            let mut doc = Doc::new(14.0);
            doc.set_text(text);
            doc.set_width(Some(200.0));
            let mut d = doc.driver(&mut fo.fcx, &mut fo.lcx);
            f(&mut d);
            (doc.raw_text(), doc.selection_range())
        })
    }

    #[test]
    fn typing_and_deleting_across_paragraphs() {
        let (t, sel) = with_doc("ab\ncd", |d| {
            d.move_to_byte(3); // start of "cd"
            d.backdelete(); // joins the paragraphs
        });
        assert_eq!((t.as_str(), sel), ("abcd", 2..2));
        let (t, sel) = with_doc("ab\ncd", |d| {
            d.move_to_byte(2);
            d.delete();
        });
        assert_eq!((t.as_str(), sel), ("abcd", 2..2));
        let (t, sel) = with_doc("ab\ncd", |d| {
            d.move_to_byte(1);
            d.insert_or_replace_selection("X\nY");
        });
        assert_eq!((t.as_str(), sel), ("aX\nYb\ncd", 4..4));
        let (t, sel) = with_doc("ab\ncd\nef", |d| {
            d.select_byte_range(1, 7);
            d.insert_or_replace_selection("-");
        });
        assert_eq!((t.as_str(), sel), ("a-f", 2..2));
    }

    #[test]
    fn moving_crosses_paragraphs() {
        let (_, sel) = with_doc("ab\ncd", |d| {
            d.move_to_byte(3);
            d.move_left();
        });
        assert_eq!(sel, 2..2);
        let (_, sel) = with_doc("ab\ncd", |d| {
            d.move_to_byte(2);
            d.move_right();
        });
        assert_eq!(sel, 3..3);
        let (_, sel) = with_doc("abc\ndef", |d| {
            d.move_to_byte(1);
            d.move_down();
        });
        assert_eq!(sel, 5..5);
        let (_, sel) = with_doc("abc\ndef", |d| {
            d.move_to_byte(5);
            d.select_up();
        });
        assert_eq!(sel, 1..5);
        let (_, sel) = with_doc("abc\ndef", |d| d.select_all());
        assert_eq!(sel, 0..7);
    }

    #[test]
    fn selected_text_and_text_before() {
        crate::text::with_fonts(|fo| {
            let mut doc = Doc::new(14.0);
            doc.set_text("one\ntwo\nthree");
            doc.set_width(Some(200.0));
            doc.driver(&mut fo.fcx, &mut fo.lcx).select_byte_range(2, 9);
            assert_eq!(doc.selected_text().as_deref(), Some("e\ntwo\nt"));
            assert_eq!(doc.text_before(9, 5), "two\nt");
            assert_eq!(doc.text_before(9, 100), "one\ntwo\nt");
        });
    }

    #[test]
    fn composing_underlines_and_commits() {
        let (t, sel) = with_doc("ab", |d| {
            d.move_to_byte(1);
            d.set_compose("xyz", Some((3, 3)));
            d.finish_compose();
        });
        assert_eq!((t.as_str(), sel), ("axyzb", 4..4));
        let (t, sel) = with_doc("ab", |d| {
            d.move_to_byte(1);
            d.set_compose("xyz", Some((3, 3)));
            d.set_compose("xy", Some((2, 2)));
            d.clear_compose();
        });
        assert_eq!((t.as_str(), sel), ("ab", 1..1));
    }
}
