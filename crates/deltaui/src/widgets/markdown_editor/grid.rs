//! The layout of a table's rows: every cell has one of its own, so its text wraps in its column.
//! Places in the row's text and in the grid are translated here.

use std::ops::Range;

use parley::{
    Affinity, Alignment, AlignmentOptions, BoundingBox, Cursor, Layout, OverflowWrap, Selection,
    StyleProperty,
};

use super::table::TableAlign;
use crate::paint_util::BrushIndex;

/// Room beside and above the text of a cell, relative to the font size.
const PAD_X: f32 = 0.65;
const PAD_Y: f32 = 0.3;

/// A piece of a row in a layout of its own.
pub(crate) struct Cell {
    /// Its text in the row.
    pub range: Range<usize>,
    pub layout: Layout<BrushIndex>,
    /// As narrow as its words allow, and as wide as its text on one line.
    min: f32,
    max: f32,
    broken: Option<(f32, TableAlign)>,
}

impl Cell {
    pub(crate) fn new(range: Range<usize>, layout: Layout<BrushIndex>, base_size: f32) -> Self {
        let w = layout.calculate_content_widths();
        // One long word (an address) doesn't take all the room: it breaks.
        let max = w.max.ceil() + 1.0;
        let min = (w.min.ceil() + 1.0).min(base_size * 10.0).min(max);
        Self {
            range,
            layout,
            min,
            max,
            broken: None,
        }
    }

    /// Words that don't fit are broken.
    pub(crate) fn wrap() -> StyleProperty<'static, BrushIndex> {
        StyleProperty::OverflowWrap(OverflowWrap::BreakWord)
    }

    fn cursor(&self, i: usize, aff: Affinity) -> Cursor {
        let i = i.clamp(self.range.start, self.range.end) - self.range.start;
        Cursor::from_byte_index(&self.layout, i, aff)
    }

    fn place(&self, c: Cursor) -> (usize, Affinity) {
        (self.range.start + c.index(), c.affinity())
    }
}

/// A row of a table.
#[derive(Default)]
pub(crate) struct Grid {
    pub cells: Vec<Cell>,
    /// The left edges of the table's columns, and the right edge of the last.
    pub edges: Vec<f32>,
    pub height: f32,
    pad: (f32, f32),
}

impl Grid {
    pub(crate) fn new(cells: Vec<Cell>) -> Self {
        Self {
            cells,
            ..Default::default()
        }
    }

    pub(crate) fn width(&self) -> f32 {
        self.edges.last().copied().unwrap_or(0.0)
    }

    /// The cell a place in the row's text is in, or the nearest before it.
    fn cell_of(&self, i: usize) -> usize {
        self.cells
            .iter()
            .rposition(|c| c.range.start <= i)
            .unwrap_or(0)
    }

    fn cell_at_x(&self, x: f32) -> usize {
        let n = self.edges.iter().skip(1).filter(|e| **e <= x).count();
        n.min(self.cells.len() - 1)
    }

    /// Where the text of a cell starts.
    pub(crate) fn origin(&self, cell: usize) -> (f32, f32) {
        (self.edges[cell] + self.pad.0, self.pad.1)
    }

    fn shift(&self, cell: usize, b: BoundingBox) -> BoundingBox {
        let (x, y) = self.origin(cell);
        let (x, y) = (f64::from(x), f64::from(y));
        BoundingBox::new(b.x0 + x, b.y0 + y, b.x1 + x, b.y1 + y)
    }

    pub(crate) fn caret(&self, i: usize, aff: Affinity, size: f32) -> BoundingBox {
        let n = self.cell_of(i);
        let c = &self.cells[n];
        self.shift(n, c.cursor(i, aff).geometry(&c.layout, size))
    }

    /// The boxes of a piece of the row's text.
    pub(crate) fn boxes(&self, r: Range<usize>, mut f: impl FnMut(BoundingBox)) {
        for (n, c) in self.cells.iter().enumerate() {
            let (a, b) = (r.start.max(c.range.start), r.end.min(c.range.end));
            if a < b {
                let sel = Selection::new(
                    c.cursor(a, Affinity::Downstream),
                    c.cursor(b, Affinity::Upstream),
                );
                sel.geometry_with(&c.layout, |b, _| f(self.shift(n, b)));
            }
        }
    }

    pub(crate) fn at_point(&self, x: f32, y: f32) -> (usize, Affinity) {
        let n = self.cell_at_x(x);
        let (cx, cy) = self.origin(n);
        let c = &self.cells[n];
        c.place(Cursor::from_point(&c.layout, x - cx, y - cy))
    }

    /// The word at a point.
    pub(crate) fn word_at_point(&self, x: f32, y: f32) -> [(usize, Affinity); 2] {
        let n = self.cell_at_x(x);
        let (cx, cy) = self.origin(n);
        let c = &self.cells[n];
        let sel = Selection::word_from_point(&c.layout, x - cx, y - cy);
        [c.place(sel.anchor()), c.place(sel.focus())]
    }

    /// Where the caret goes from `i` a line down or up within its cell, if there is one.
    pub(crate) fn step(
        &self,
        i: usize,
        aff: Affinity,
        x: f32,
        down: bool,
    ) -> Option<(usize, Affinity)> {
        let n = self.cell_of(i);
        let c = &self.cells[n];
        let line = super::line_of(&c.layout, c.cursor(i, aff));
        let to = if down { line + 1 } else { line.checked_sub(1)? };
        (to < c.layout.len()).then(|| self.on_line(n, to, x))
    }

    /// Where the caret goes that comes into the row from above, or from below (`last`).
    pub(crate) fn enter(&self, x: f32, last: bool) -> (usize, Affinity) {
        let n = self.cell_at_x(x);
        let lines = self.cells[n].layout.len();
        self.on_line(n, if last { lines.saturating_sub(1) } else { 0 }, x)
    }

    fn on_line(&self, cell: usize, line: usize, x: f32) -> (usize, Affinity) {
        let c = &self.cells[cell];
        let y = super::line_middle(&c.layout, line);
        c.place(Cursor::from_point(&c.layout, x - self.origin(cell).0, y))
    }

    /// The start or the end of the line in the cell.
    pub(crate) fn line_edge(&self, i: usize, aff: Affinity, end: bool) -> (usize, Affinity) {
        let c = &self.cells[self.cell_of(i)];
        let sel = Selection::from(c.cursor(i, aff));
        let sel = if end {
            sel.line_end(&c.layout, false)
        } else {
            sel.line_start(&c.layout, false)
        };
        c.place(sel.focus())
    }

    /// The text of the cell with `i`, or of the nearest before it.
    pub(crate) fn range_at(&self, i: usize) -> Range<usize> {
        self.cells[self.cell_of(i)].range.clone()
    }

    /// The nearest place in a cell from `i` on, to the right or to the left. `None`: the row
    /// has none.
    pub(crate) fn snap(&self, i: usize, right: bool) -> Option<usize> {
        if self
            .cells
            .iter()
            .any(|c| (c.range.start..=c.range.end).contains(&i))
        {
            Some(i)
        } else if right {
            self.cells.iter().map(|c| c.range.start).find(|s| *s > i)
        } else {
            self.cells.iter().map(|c| c.range.end).rfind(|e| *e < i)
        }
    }
}

/// Gives the rows of a table their columns and breaks the text of the cells.
pub(crate) fn lay_out(
    rows: &mut [&mut Grid],
    align: &[TableAlign],
    width: Option<f32>,
    base_size: f32,
) {
    let columns = rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
    let pad = ((base_size * PAD_X).round(), (base_size * PAD_Y).round());
    let widest = |f: fn(&Cell) -> f32| -> Vec<f32> {
        (0..columns)
            .map(|c| {
                rows.iter()
                    .filter_map(|r| r.cells.get(c))
                    .map(f)
                    // Room to click into an empty column.
                    .fold(base_size * 2.0, f32::max)
            })
            .collect()
    };
    let (min, max) = (widest(|c| c.min), widest(|c| c.max));
    let room_with =
        |pad: f32| width.map(|w| (w - 1.0 - 2.0 * pad * columns as f32).max(columns as f32));
    // Where the words don't fit, the text moves closer to the borders first.
    let pad = match room_with(pad.0) {
        Some(room) if min.iter().sum::<f32>() > room => ((base_size * PAD_X / 2.5).round(), pad.1),
        _ => pad,
    };
    let widths = share(&min, &max, room_with(pad.0));
    let mut edges = vec![0.0];
    let mut x = 0.0;
    for w in &widths {
        x += w + 2.0 * pad.0;
        edges.push(x);
    }
    for row in rows {
        let mut height = 0.0_f32;
        for (n, cell) in row.cells.iter_mut().enumerate() {
            let look = (widths[n], align.get(n).copied().unwrap_or_default());
            if cell.broken != Some(look) {
                let to = match look.1 {
                    TableAlign::Left => Alignment::Start,
                    TableAlign::Center => Alignment::Center,
                    TableAlign::Right => Alignment::End,
                };
                cell.layout.set_alignment(to, AlignmentOptions::default());
                cell.layout.break_all_lines(Some(look.0));
                cell.broken = Some(look);
            }
            height = height.max(cell.layout.height());
        }
        row.height = (height + 2.0 * pad.1).ceil();
        row.edges.clone_from(&edges);
        row.pad = pad;
    }
}

/// The widths of columns that have `room` together: as wide as their text if that fits, else
/// each gets its longest word and a share of the rest.
fn share(min: &[f32], max: &[f32], room: Option<f32>) -> Vec<f32> {
    let (low, high) = (min.iter().sum::<f32>(), max.iter().sum::<f32>());
    match room {
        Some(room) if low >= room => cap(min, room),
        Some(room) if high > room => {
            let part = (room - low) / (high - low);
            min.iter()
                .zip(max)
                .map(|(a, b)| a + (b - a) * part)
                .collect()
        }
        _ => max.to_vec(),
    }
}

/// `widths` that have `room` together: the widest give way, so that short words stay whole.
fn cap(widths: &[f32], room: f32) -> Vec<f32> {
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = room;
    let mut limit = f32::INFINITY;
    for (n, w) in sorted.iter().enumerate() {
        let each = left / (sorted.len() - n) as f32;
        if *w > each {
            limit = each;
            break;
        }
        left -= w;
    }
    widths.iter().map(|w| w.min(limit)).collect()
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn columns_share_the_room() {
        let (min, max) = ([10.0, 20.0], [30.0, 80.0]);
        assert_eq!(share(&min, &max, None), max);
        assert_eq!(share(&min, &max, Some(200.0)), max);
        assert_eq!(share(&min, &max, Some(70.0)), [20.0, 50.0]);
        assert_eq!(share(&min, &max, Some(15.0)), [7.5, 7.5]);
        assert_eq!(share(&min, &max, Some(25.0)), [10.0, 15.0]);
    }
}
