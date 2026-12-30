//! The text of a PDF page and where each character stands, for selecting and searching.
//!
//! A PDF knows no words or lines, only glyphs at positions: spaces and line breaks are made
//! up from the gaps between them, in the order the file draws them.

use std::ops::Range;

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::kurbo::{Affine, BezPath, Point, Vec2};
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, TransformExt, hayro_cmap::BfString,
    interpret_page,
};
use hayro::hayro_syntax::page::Page;
use kurbo::Rect;

/// One character and its box on the page, in points from the top left corner.
#[derive(Debug)]
struct Char {
    /// Where it starts in the text.
    at: usize,
    rect: Rect,
    line: u32,
}

/// The text of one page.
#[derive(Debug, Default)]
pub(super) struct PageText {
    pub(super) text: String,
    chars: Vec<Char>,
}

impl PageText {
    pub(super) fn extract(page: &Page<'_>) -> Self {
        let (width, height) = page.render_dimensions();
        let (width, height) = (f64::from(width), f64::from(height));
        let cache = InterpreterCache::new();
        let mut context = Context::new(
            page.initial_transform(true).to_kurbo(),
            hayro::hayro_interpret::kurbo::Rect::new(0.0, 0.0, width, height),
            &cache,
            page.xref(),
            InterpreterSettings::default(),
        );
        let mut collector = Collector::default();
        interpret_page(page, &mut context, &mut collector);
        let mut out = collector.out;
        // What is cut off the page cannot be seen, so it is not part of its text either.
        let page = Rect::new(0.0, 0.0, width, height);
        if out.chars.iter().any(|c| !page.contains(c.rect.center())) {
            out = out.retain(|c| page.contains(c.rect.center()));
        }
        out
    }

    fn retain(&self, keep: impl Fn(&Char) -> bool) -> Self {
        let mut out = Self::default();
        let mut last = None::<(usize, u32)>;
        for (i, c) in self.chars.iter().enumerate().filter(|(_, c)| keep(c)) {
            if let Some((end, line)) = last {
                if line != c.line {
                    out.text.push('\n');
                } else if self.text[end..c.at].contains(' ') {
                    out.text.push(' ');
                }
            }
            let end = self.end_of(i);
            last = Some((end, c.line));
            let at = out.text.len();
            out.text
                .push_str(self.text[c.at..end].trim_end_matches([' ', '\n']));
            out.chars.push(Char { at, ..*c });
        }
        out
    }

    /// Where character `i` ends, with what was made up after it.
    fn end_of(&self, i: usize) -> usize {
        let start = self.chars[i].at;
        start + self.text[start..].chars().next().map_or(0, char::len_utf8)
    }

    /// The caret position next to the point, in the line nearest to it.
    pub(super) fn position(&self, x: f64, y: f64) -> usize {
        let Some(i) = self.nearest(x, y) else {
            return 0;
        };
        let c = &self.chars[i];
        if x < c.rect.center().x {
            c.at
        } else {
            self.end_of(i)
        }
    }

    fn nearest(&self, x: f64, y: f64) -> Option<usize> {
        let away = |v: f64, from: f64, to: f64| (from - v).max(v - to).max(0.0);
        let score = |c: &Char| (away(y, c.rect.y0, c.rect.y1), away(x, c.rect.x0, c.rect.x1));
        (0..self.chars.len()).min_by(|a, b| {
            let (a, b) = (score(&self.chars[*a]), score(&self.chars[*b]));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
    }

    /// The word at the point.
    pub(super) fn word(&self, x: f64, y: f64) -> Range<usize> {
        let Some(i) = self.nearest(x, y) else {
            return 0..0;
        };
        let part = |c: char| c.is_alphanumeric() || c == '_';
        let at = self.chars[i].at;
        let end = self.end_of(i);
        if !self.text[at..end].chars().all(part) {
            return at..end;
        }
        let start = self.text[..at]
            .char_indices()
            .rev()
            .take_while(|(_, c)| part(*c))
            .last()
            .map_or(at, |(i, _)| i);
        let end = self.text[at..]
            .find(|c| !part(c))
            .map_or(self.text.len(), |i| at + i);
        start..end
    }

    /// The line around byte `at`.
    pub(super) fn line(&self, at: usize) -> Range<usize> {
        let at = at.min(self.text.len());
        let start = self.text[..at].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |i| at + i);
        start..end
    }

    /// The boxes around the characters in `range`, one for each line.
    pub(super) fn rects(&self, range: &Range<usize>) -> Vec<Rect> {
        let from = self.chars.partition_point(|c| c.at < range.start);
        let mut out: Vec<(u32, Rect)> = Vec::new();
        for c in self.chars[from..].iter().take_while(|c| c.at < range.end) {
            match out.last_mut() {
                Some((line, rect)) if *line == c.line => *rect = rect.union(c.rect),
                _ => out.push((c.line, c.rect)),
            }
        }
        out.into_iter().map(|(_, rect)| rect).collect()
    }

    /// Where `query` stands in the text, not caring about case. A space also finds a line
    /// break.
    pub(super) fn find(&self, query: &str) -> Vec<Range<usize>> {
        let (needle, _) = fold(query);
        if needle.trim().is_empty() {
            return Vec::new();
        }
        let (hay, at) = fold(&self.text);
        hay.match_indices(&needle)
            .map(|(i, m)| at[i].start..at[i + m.len() - 1].end)
            .collect()
    }
}

/// `text` in lower case with every kind of white space as a space, and for each of its bytes
/// the character of `text` it comes from.
fn fold(text: &str) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len());
    let mut from = Vec::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        let before = out.len();
        if c.is_whitespace() {
            out.push(' ');
        } else {
            out.extend(c.to_lowercase());
        }
        from.resize(from.len() + out.len() - before, i..i + c.len_utf8());
    }
    (out, from)
}

/// The glyph before, to see where the next one goes.
struct Last {
    origin: Point,
    end: Point,
    direction: Vec2,
    text: String,
}

#[derive(Default)]
struct Collector {
    out: PageText,
    last: Option<Last>,
    line: u32,
}

impl Collector {
    /// Takes one glyph: its text, where it starts, how far it reaches and how large it is.
    fn push(&mut self, text: &str, origin: Point, advance: Vec2, direction: Vec2, em: f64) {
        let end = origin + advance;
        let up = Vec2::new(direction.y, -direction.x);
        let mut space = false;
        if let Some(last) = &self.last {
            // Bold faked by drawing a glyph twice.
            if last.text == text && (origin - last.origin).hypot() < em * 0.1 {
                return;
            }
            let gap = origin - last.end;
            let (along, across) = (gap.dot(last.direction), gap.cross(last.direction));
            if direction.dot(last.direction) < 0.9 || across.abs() > em * 0.5 || along < -em {
                self.line += 1;
                self.out.text.push('\n');
            } else {
                space = along > em * 0.18
                    && !self.out.text.ends_with(char::is_whitespace)
                    && !text.starts_with(char::is_whitespace);
            }
        }
        if space {
            self.out.text.push(' ');
        }
        let box_of = |from: Point, to: Point| {
            let (low, high) = (up * (-0.2 * em), up * (0.8 * em));
            Rect::from_points(to_ui(from + low), to_ui(from + high))
                .union(Rect::from_points(to_ui(to + low), to_ui(to + high)))
        };
        // A ligature stands for several characters, which share its width.
        let count = text.chars().count() as f64;
        for (i, c) in text.chars().enumerate() {
            let from = origin + advance * (i as f64 / count);
            let to = origin + advance * ((i + 1) as f64 / count);
            self.out.chars.push(Char {
                at: self.out.text.len(),
                rect: box_of(from, to),
                line: self.line,
            });
            self.out.text.push(c);
        }
        self.last = Some(Last {
            origin,
            end,
            direction,
            text: text.to_owned(),
        });
    }
}

fn to_ui(p: Point) -> kurbo::Point {
    kurbo::Point::new(p.x, p.y)
}

/// The characters of a ligature, so that a search finds them.
fn plain(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{fb00}' => "ff",
        '\u{fb01}' => "fi",
        '\u{fb02}' => "fl",
        '\u{fb03}' => "ffi",
        '\u{fb04}' => "ffl",
        '\u{fb05}' | '\u{fb06}' => "st",
        _ => return None,
    })
}

impl<'a> Device<'a> for Collector {
    fn draw_glyph_run(
        &mut self,
        run: &GlyphRun<'_, 'a>,
        props: DrawProps<'a>,
        // Also what is not painted: the text recognized in a scanned page lies over it unseen.
        _: &DrawMode,
    ) {
        for glyph in run.glyphs() {
            let Some(unicode) = glyph.as_unicode() else {
                continue;
            };
            let mut text = String::new();
            let mut add = |c: char| match plain(c) {
                Some(letters) => text.push_str(letters),
                None if c.is_control() => {}
                None => text.push(c),
            };
            match unicode {
                BfString::Char(c) => add(c),
                BfString::String(s) => s.chars().for_each(add),
            }
            if text.is_empty() {
                continue;
            }
            let (advance, outline) = match &**glyph {
                Glyph::Outline(g) => (g.advance_width(), true),
                Glyph::Type3(g) => (g.advance_width(), false),
            };
            let transform: Affine = props.transform * glyph.transform();
            let origin = transform * Point::ZERO;
            let advance = f64::from(advance.unwrap_or(500.0));
            let advance = transform * Point::new(advance, 0.0) - origin;
            let along = if advance.hypot() > 1e-6 {
                advance
            } else {
                transform * Point::new(1.0, 0.0) - origin
            };
            if !(along.hypot() > 0.0 && along.hypot().is_finite()) {
                continue;
            }
            // Outlines are drawn in thousandths of the font size; the units of a Type 3 font
            // are its own, so its size is guessed from the width.
            let em = if outline {
                (transform * Point::new(0.0, 1000.0) - origin).hypot()
            } else {
                advance.hypot() * 2.0
            };
            self.push(&text, origin, advance, along.normalize(), em);
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
