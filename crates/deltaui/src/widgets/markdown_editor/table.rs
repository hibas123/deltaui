//! Tables: which lines are one, where their cells are, and what the commands and keys for them
//! do to the text.

use std::ops::Range;

use super::edits::Edit;
use super::syntax::{list_marker, outside_code};

/// What a [`MarkdownCommand::Table`](super::MarkdownCommand::Table) does. All but
/// [`Insert`](Self::Insert) act on the table with the caret, and do nothing outside of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableCommand {
    /// An empty table with a head and a row, below the line with the caret.
    Insert,
    /// A row above the one with the caret.
    RowAbove,
    /// A row below the one with the caret.
    RowBelow,
    /// Takes the row with the caret away; with the head goes the table.
    DeleteRow,
    /// A column to the left.
    ColumnLeft,
    /// A column to the right.
    ColumnRight,
    /// Takes the column with the caret away; with the last one goes the table.
    DeleteColumn,
    /// Aligns the text of the column.
    Align(TableAlign),
}

/// How the text of a table's column is aligned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableAlign {
    /// To the left (`---`).
    #[default]
    Left,
    /// In the middle (`:-:`).
    Center,
    /// To the right (`--:`).
    Right,
}

/// What a line of a table is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowKind {
    Head,
    /// `| --- | :-: |`: gives the alignment, and only shows while the caret is in it.
    Delimiter,
    Body,
}

/// The cells of a line: what is between its pipes, with the white space. `\|` is no border.
pub(crate) fn cells(line: &str) -> Vec<Range<usize>> {
    let b = line.as_bytes();
    let mut start = line.len() - line.trim_start().len();
    if b.get(start) == Some(&b'|') {
        start += 1;
    }
    let mut out = Vec::new();
    let mut i = start;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'|' => {
                out.push(start..i);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    // Nothing follows the last border.
    if out.is_empty() || !line[start..].trim().is_empty() {
        out.push(start..line.len());
    }
    out
}

/// The text of a cell without the white space around it; in an empty one, the place after the
/// first space.
pub(crate) fn content(line: &str, cell: &Range<usize>) -> Range<usize> {
    let raw = &line[cell.clone()];
    let text = raw.trim();
    if text.is_empty() {
        let first = raw.chars().next().map_or(0, char::len_utf8);
        return cell.start + first..cell.start + first;
    }
    let start = cell.start + raw.len() - raw.trim_start().len();
    start..start + text.len()
}

/// The columns of a delimiter row.
pub(crate) fn delimiter(line: &str) -> Option<Vec<TableAlign>> {
    if !line.contains('|') {
        return None;
    }
    cells(line)
        .iter()
        .map(|c| {
            let c = line[c.clone()].trim();
            let left = c.starts_with(':');
            let dashes = c.strip_prefix(':').unwrap_or(c);
            let right = dashes.ends_with(':');
            let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
            (!dashes.is_empty() && dashes.bytes().all(|b| b == b'-')).then_some({
                match (left, right) {
                    (true, true) => TableAlign::Center,
                    (false, true) => TableAlign::Right,
                    _ => TableAlign::Left,
                }
            })
        })
        .collect()
}

/// Whether a line can be a table's row.
pub(crate) fn is_row(line: &str) -> bool {
    line.contains('|') && !line.trim_start().starts_with(['>', '#'])
}

/// Whether a table starts with `line`, before `next`.
pub(crate) fn starts(line: &str, next: &str) -> bool {
    is_row(line)
        && list_marker(line).is_none()
        && delimiter(next).is_some_and(|d| d.len() == cells(line).len())
}

/// A table in a text.
struct Table<'a> {
    text: &'a str,
    /// Its lines; the second one is the delimiter row.
    lines: Vec<Range<usize>>,
    /// Where the caret is.
    line: usize,
    column: usize,
}

impl<'a> Table<'a> {
    fn at(text: &'a str, at: usize) -> Option<Self> {
        let line_at = |start: usize| {
            let end = text[start..].find('\n').map_or(text.len(), |i| i + start);
            start..end
        };
        let caret = line_at(text[..at].rfind('\n').map_or(0, |i| i + 1));
        if !is_row(&text[caret.clone()]) {
            return None;
        }
        let mut lines = vec![caret.clone()];
        while lines[0].start > 0 {
            let end = lines[0].start - 1;
            let start = text[..end].rfind('\n').map_or(0, |i| i + 1);
            if !is_row(&text[start..end]) {
                break;
            }
            lines.insert(0, start..end);
        }
        while let Some(last) = lines.last()
            && last.end < text.len()
        {
            let next = line_at(last.end + 1);
            if !is_row(&text[next.clone()]) {
                break;
            }
            lines.push(next);
        }
        let head = lines
            .windows(2)
            .position(|w| starts(&text[w[0].clone()], &text[w[1].clone()]))?;
        lines.drain(..head);
        let line = lines.iter().position(|l| *l == caret)?;
        if !outside_code(&text[..lines[0].start]) {
            return None;
        }
        let row = &text[caret.clone()];
        let column = column_at(&cells(row), at - caret.start);
        Some(Self {
            text,
            lines,
            line,
            column,
        })
    }

    fn row(&self, line: usize) -> &'a str {
        &self.text[self.lines[line].clone()]
    }

    fn columns(&self) -> usize {
        cells(self.row(0)).len()
    }

    fn range(&self) -> Range<usize> {
        self.lines[0].start..self.lines[self.lines.len() - 1].end
    }

    /// The caret at the end of a cell's text.
    fn to(&self, line: usize, column: usize) -> Edit {
        let row = self.row(line);
        let cells = cells(row);
        let cell = &cells[column.min(cells.len() - 1)];
        let at = self.lines[line].start + content(row, cell).end;
        Edit {
            range: at..at,
            text: String::new(),
            selection: (at, at),
        }
    }

    /// An empty row below `line`, with the caret in its first cell.
    fn add_row(&self, line: usize) -> Edit {
        let row = self.row(0);
        let indent = &row[..row.len() - row.trim_start().len()];
        let at = self.lines[line].end;
        let caret = at + 1 + indent.len() + 2;
        Edit {
            range: at..at,
            text: format!("\n{indent}{}", empty_row(self.columns())),
            selection: (caret, caret),
        }
    }

    /// All cells, without the delimiter row, and the columns' alignment. Every row has as many
    /// cells as the longest.
    fn parse(&self) -> (Vec<Vec<String>>, Vec<TableAlign>) {
        let mut rows: Vec<Vec<String>> = (0..self.lines.len())
            .filter(|n| *n != 1)
            .map(|n| {
                let row = self.row(n);
                let text = |c: &Range<usize>| row[c.clone()].trim().to_owned();
                cells(row).iter().map(text).collect()
            })
            .collect();
        let mut align = delimiter(self.row(1)).unwrap_or_default();
        let columns = rows.iter().map(Vec::len).max().unwrap_or(1);
        rows.iter_mut()
            .for_each(|r| r.resize(columns, String::new()));
        align.resize(columns, TableAlign::Left);
        (rows, align)
    }

    /// Writes the table anew, with the caret in a cell (`row` doesn't count the delimiter row).
    fn write(&self, rows: &[Vec<String>], align: &[TableAlign], row: usize, col: usize) -> Edit {
        let indent = self.row(0);
        let indent = &indent[..indent.len() - indent.trim_start().len()];
        let (text, caret) = write(rows, align, indent, (row, col));
        let caret = self.range().start + caret;
        Edit {
            range: self.range(),
            text,
            selection: (caret, caret),
        }
    }

    fn remove(&self) -> Edit {
        let range = self.range();
        Edit {
            selection: (range.start, range.start),
            range,
            text: String::new(),
        }
    }
}

/// Which of `cells` a place in the line belongs to.
pub(crate) fn column_at(cells: &[Range<usize>], at: usize) -> usize {
    cells
        .iter()
        .position(|c| at <= c.end)
        .unwrap_or(cells.len().saturating_sub(1))
}

fn empty_row(columns: usize) -> String {
    format!("|{}", "  |".repeat(columns))
}

/// A table as text with columns as wide as their longest cell, and where the text of the cell
/// `caret` ends in it.
fn write(
    rows: &[Vec<String>],
    align: &[TableAlign],
    indent: &str,
    caret: (usize, usize),
) -> (String, usize) {
    let width = |c: usize| {
        rows.iter()
            .map(|r| r[c].chars().count())
            .max()
            .unwrap_or(0)
            .max(3)
    };
    let widths: Vec<usize> = (0..align.len()).map(width).collect();
    let mut out = String::new();
    let mut at = 0;
    for (n, row) in rows.iter().enumerate() {
        if n > 0 {
            out.push('\n');
        }
        out.push_str(indent);
        out.push('|');
        for (c, cell) in row.iter().enumerate() {
            out.push(' ');
            out.push_str(cell);
            if (n, c) == caret {
                at = out.len();
            }
            let pad = widths[c] - cell.chars().count();
            out.extend(std::iter::repeat_n(' ', pad + 1));
            out.push('|');
        }
        if n == 0 {
            out.push('\n');
            out.push_str(indent);
            out.push('|');
            for (w, a) in widths.iter().zip(align) {
                let dashes = match a {
                    TableAlign::Left => "-".repeat(*w),
                    TableAlign::Center => format!(":{}:", "-".repeat(w - 2)),
                    TableAlign::Right => format!("{}:", "-".repeat(w - 1)),
                };
                out.push_str(&format!(" {dashes} |"));
            }
        }
    }
    (out, at)
}

/// Whether the caret is in a table.
pub(crate) fn inside(text: &str, at: usize) -> bool {
    Table::at(text, at).is_some()
}

/// Whether one of the lines of `sel` is a table's: what changes a line's kind would take the
/// table apart.
pub(crate) fn touches(text: &str, sel: &Range<usize>) -> bool {
    let start = text[..sel.start].rfind('\n').map_or(0, |i| i + 1);
    inside(text, start)
        || text[start..sel.end.max(start)]
            .match_indices('\n')
            .any(|(i, _)| inside(text, start + i + 1))
}

/// `typed`, with a `\` before each pipe that would end the cell. `before` is what the line has in
/// front of it.
pub(crate) fn escape(before: &str, typed: &str) -> String {
    let mut out = String::with_capacity(typed.len());
    let mut backslashes = before.len() - before.trim_end_matches('\\').len();
    for c in typed.chars() {
        if c == '|' && backslashes.is_multiple_of(2) {
            out.push('\\');
        }
        backslashes = if c == '\\' { backslashes + 1 } else { 0 };
        out.push(c);
    }
    out
}

/// Enter in a table: a new row, or out of the table from an empty last one.
pub(crate) fn enter(text: &str, at: usize) -> Option<Edit> {
    let t = Table::at(text, at)?;
    let row = t.row(t.line);
    let line = &t.lines[t.line];
    let raw = cells(row);
    if t.line == 0 && at <= line.start + content(row, &raw[0]).start {
        // In front of the table: room for text above it.
        let start = line.start;
        let caret = start + 1 + (at - start).max(content(row, &raw[0]).start);
        return Some(Edit {
            range: start..start,
            text: "\n".into(),
            selection: (caret, caret),
        });
    }
    let empty = raw.iter().all(|c| row[c.clone()].trim().is_empty());
    if t.line > 1 && t.line + 1 == t.lines.len() && empty {
        // An empty line stays between: without it, other programs take the text for a row.
        return Some(Edit {
            range: line.clone(),
            text: "\n".into(),
            selection: (line.start + 1, line.start + 1),
        });
    }
    Some(t.add_row(t.line.max(1)))
}

/// Tab in a table: to the next cell, from the last one to a new row.
pub(crate) fn tab(text: &str, at: usize, back: bool) -> Option<Edit> {
    let t = Table::at(text, at)?;
    let last = cells(t.row(t.line)).len() - 1;
    Some(if back {
        if t.column > 0 && t.line != 1 {
            t.to(t.line, t.column - 1)
        } else if t.line == 0 {
            t.to(0, 0)
        } else {
            let line = if t.line <= 2 { 0 } else { t.line - 1 };
            t.to(line, usize::MAX)
        }
    } else if t.column < last && t.line != 1 {
        t.to(t.line, t.column + 1)
    } else {
        let line = if t.line == 0 { 2 } else { t.line + 1 };
        if line < t.lines.len() {
            t.to(line, 0)
        } else {
            t.add_row(t.lines.len() - 1)
        }
    })
}

pub(crate) fn command(text: &str, at: usize, command: TableCommand) -> Option<Edit> {
    use TableCommand as T;
    let t = Table::at(text, at);
    if command == T::Insert {
        return t.is_none().then(|| insert(text, at));
    }
    let t = t?;
    let (mut rows, mut align) = t.parse();
    // Without the delimiter row, which counts as the head.
    let row = t.line.saturating_sub(1);
    let col = t.column.min(align.len() - 1);
    let (row, col) = match command {
        T::Insert => return None,
        T::RowAbove | T::RowBelow => {
            // Nothing goes above the head.
            let new = if command == T::RowAbove { row } else { row + 1 };
            let new = new.max(1);
            rows.insert(new, vec![String::new(); align.len()]);
            (new, col)
        }
        T::DeleteRow => {
            if row == 0 {
                return Some(t.remove());
            }
            rows.remove(row);
            (row.min(rows.len() - 1), col)
        }
        T::ColumnLeft | T::ColumnRight => {
            let new = col + usize::from(command == T::ColumnRight);
            rows.iter_mut().for_each(|r| r.insert(new, String::new()));
            align.insert(new, TableAlign::Left);
            (row, new)
        }
        T::DeleteColumn => {
            if align.len() == 1 {
                return Some(t.remove());
            }
            rows.iter_mut().for_each(|r| {
                r.remove(col);
            });
            align.remove(col);
            (row, col.min(align.len() - 1))
        }
        T::Align(a) => {
            align[col] = a;
            (row, col)
        }
    };
    Some(t.write(&rows, &align, row, col))
}

/// An empty table in place of an empty line, or below the line with the caret.
fn insert(text: &str, at: usize) -> Edit {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| i + at);
    let blank = text[start..end].trim().is_empty();
    let range = if blank { start..end } else { end..end };
    let rows = vec![vec![String::new(); 2]; 2];
    let (table, caret) = write(&rows, &[TableAlign::Left; 2], "", (0, 0));
    // Other programs only see a table with an empty line above it and below.
    let above = text[..range.start].trim_end_matches(' ');
    let before = if !blank {
        "\n\n"
    } else if above.is_empty() || above.ends_with("\n\n") {
        ""
    } else {
        "\n"
    };
    let below = &text[end..];
    let after = match below.strip_prefix('\n') {
        Some(rest) if !rest.is_empty() && !rest.starts_with('\n') => "\n",
        _ => "",
    };
    let caret = range.start + before.len() + caret;
    Edit {
        range,
        text: format!("{before}{table}{after}"),
        selection: (caret, caret),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `f` with the caret at `^` and shows the result the same way.
    fn run(marked: &str, f: impl FnOnce(&str, usize) -> Option<Edit>) -> String {
        let at = marked.find('^').unwrap();
        let mut text = marked.replacen('^', "", 1);
        let e = f(&text, at).expect("in a table");
        text.replace_range(e.range, &e.text);
        text.insert(e.selection.1, '^');
        text
    }

    const T: &str = "| a | b |\n|---|--:|\n";

    #[test]
    fn cells_are_between_the_pipes() {
        let of =
            |l: &str| -> Vec<String> { cells(l).into_iter().map(|c| l[c].to_owned()).collect() };
        assert_eq!(of("| a | b |"), [" a ", " b "]);
        assert_eq!(of("a | b"), ["a ", " b"]);
        assert_eq!(of("||x|"), ["", "x"]);
        assert_eq!(of(r"| a\|b | c"), [r" a\|b ", " c"]);
        assert_eq!(of("|"), [""]);
        assert_eq!(of("| ä\\"), [" ä\\"]);
        assert_eq!(content("|   |", &(1..4)), 2..2);
        assert_eq!(content("||", &(1..1)), 1..1);
        assert_eq!(content("|  a b  |", &(1..8)), 3..6);
    }

    #[test]
    fn a_delimiter_row_makes_a_table() {
        use TableAlign::*;
        assert_eq!(
            delimiter("| --- | :-: | -: | :- |"),
            Some(vec![Left, Center, Right, Left])
        );
        for no in ["---", "| -- | x |", "| : | - |", "| |", ""] {
            assert_eq!(delimiter(no), None, "{no}");
        }
        assert!(starts("a | b", "-|-"));
        assert!(!starts("| a | b |", "|---|"));
        assert!(!starts("- a | b", "---|---"));
        assert!(!starts("no pipe", "---"));
        let t = "x\n| a |\n|---|\n| b |\n\n| c |";
        assert!(!inside(t, 0));
        assert!(inside(t, 3) && inside(t, 18));
        assert!(!inside(t, t.len()));
        assert!(!inside("```\n| a |\n|---|\n```", 6));
    }

    #[test]
    fn enter_adds_rows_and_leaves() {
        assert_eq!(
            run(&format!("{T}| c^ | d |"), enter),
            format!("{T}| c | d |\n| ^ |  |")
        );
        assert_eq!(
            run("| a^ | b |\n|---|--:|\n| c | d |", enter),
            format!("{T}| ^ |  |\n| c | d |")
        );
        assert_eq!(run(&format!("{T}| ^ |  |\nx"), enter), format!("{T}\n^\nx"));
        assert_eq!(
            run("| ^a |\n|---|", enter),
            "\n| ^a |\n|---|",
            "text above a table at the start"
        );
        assert_eq!(enter("no table", 3), None);
    }

    #[test]
    fn pipes_are_escaped_once() {
        assert_eq!(escape("| a", "|b|"), r"\|b\|");
        assert_eq!(escape(r"| a\", "|"), "|");
        assert_eq!(escape("", r"\| \\|"), r"\| \\\|");
    }

    #[test]
    fn tab_walks_the_cells() {
        let next = |s: &str| run(s, |t, a| tab(t, a, false));
        let back = |s: &str| run(s, |t, a| tab(t, a, true));
        let all = [
            "| a^ | b |\n|---|--:|\n| c |  |",
            "| a | b^ |\n|---|--:|\n| c |  |",
            "| a | b |\n|---|--:|\n| c^ |  |",
            "| a | b |\n|---|--:|\n| c | ^ |",
        ];
        for w in all.windows(2) {
            assert_eq!(next(w[0]), w[1]);
            assert_eq!(back(w[1]), w[0]);
        }
        assert_eq!(back(all[0]), all[0]);
        assert_eq!(next(all[3]), format!("{T}| c |  |\n| ^ |  |"));
        // From the delimiter row to the rows around it.
        assert_eq!(next("| a | b |\n|-^--|--:|\n| c |  |"), all[2]);
        assert_eq!(back("| a | b |\n|-^--|--:|\n| c |  |"), all[1]);
    }

    #[test]
    fn commands_change_rows_and_columns() {
        use TableCommand::*;
        let cmd = |s: &str, c| run(s, |t, a| command(t, a, c));
        let t = "| a | b |\n|---|--:|\n| lang^ | d |";
        assert_eq!(
            cmd(t, ColumnRight),
            "| a    |     |   b |\n| ---- | --- | --: |\n| lang | ^    | d   |"
                .replace("|   b |", "| b   |")
        );
        assert_eq!(
            cmd(t, ColumnLeft),
            "|     | a    | b   |\n| --- | ---- | --: |\n| ^    | lang | d   |"
        );
        assert_eq!(cmd(t, DeleteColumn), "| b   |\n| --: |\n| d^   |");
        assert_eq!(cmd(t, DeleteRow), "| a^   | b   |\n| --- | --: |");
        assert_eq!(
            cmd(t, RowAbove),
            "| a    | b   |\n| ---- | --: |\n| ^     |     |\n| lang | d   |"
        );
        assert_eq!(
            cmd(t, RowBelow),
            "| a    | b   |\n| ---- | --: |\n| lang | d   |\n| ^     |     |"
        );
        assert_eq!(
            cmd(t, Align(TableAlign::Center)),
            "| a    | b   |\n| :--: | --: |\n| lang^ | d   |"
        );
        assert_eq!(cmd("x\n| a^ |\n|---|\n| b |\ny", DeleteRow), "x\n^\ny");
        assert_eq!(command("text", 1, RowBelow), None);
    }

    #[test]
    fn a_new_table_has_room_around_it() {
        let new = "| ^    |     |\n| --- | --- |\n|     |     |";
        let cmd = |s: &str| run(s, |t, a| command(t, a, TableCommand::Insert));
        assert_eq!(cmd("^"), new);
        assert_eq!(cmd("a^b"), format!("ab\n\n{new}"));
        assert_eq!(cmd("a\n^\nb"), format!("a\n\n{new}\n\nb"));
        assert_eq!(cmd("a\n\n^\n\nb"), format!("a\n\n{new}\n\nb"));
        assert_eq!(command("| a |\n|---|", 3, TableCommand::Insert), None);
    }
}
