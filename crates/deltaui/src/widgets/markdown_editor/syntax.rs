//! Reads Markdown a line at a time and says how each line looks: which bytes are bold, code or
//! markup, and what is drawn behind or over them.
//!
//! A line depends on its own text and on the state the lines before it left behind
//! ([`LineState`]: inside a code block, inside the front matter), so an edit only reads the lines
//! again whose text or state changed.

use std::ops::Range;
use std::rc::Rc;

use super::table::{self, RowKind};
use super::{Decor, LinkTarget, ParaStyle, Row, SpanStyle, TextBrush};

/// What the lines above a line leave open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum LineState {
    /// The first line of the document: front matter can start here.
    #[default]
    Start,
    Text,
    FrontMatter,
    /// Inside a fenced code block.
    Fence {
        marker: u8,
        len: usize,
        lang: Rc<str>,
    },
}

impl LineState {
    /// The language of the code block a line with this state is in.
    #[cfg(feature = "highlight")]
    pub(crate) fn code_lang(&self) -> Option<&Rc<str>> {
        match self {
            Self::Fence { lang, .. } => Some(lang),
            _ => None,
        }
    }
}

/// A list item, a task or a quote at the start of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ListMarker {
    /// Bytes of white space before the marker.
    pub indent: usize,
    /// The marker itself: `-`, `*`, `+` or `12.`.
    pub marker: Range<usize>,
    /// The number of an ordered item, with its delimiter.
    pub number: Option<(u64, char)>,
    /// `[ ]` or `[x]`, and whether it is done.
    pub task: Option<(Range<usize>, bool)>,
    /// Where the text of the item starts.
    pub content: usize,
}

/// The list marker a line starts with.
pub(crate) fn list_marker(line: &str) -> Option<ListMarker> {
    let b = line.as_bytes();
    let indent = b.iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
    let (end, number) = match *b.get(indent)? {
        b'-' | b'*' | b'+' => (indent + 1, None),
        c if c.is_ascii_digit() => {
            let digits = b[indent..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            if digits > 9 {
                return None;
            }
            let at = indent + digits;
            let delimiter = *b.get(at)?;
            if !matches!(delimiter, b'.' | b')') {
                return None;
            }
            (
                at + 1,
                Some((line[indent..at].parse().ok()?, delimiter as char)),
            )
        }
        _ => return None,
    };
    if b.get(end) != Some(&b' ') {
        return None;
    }
    let mut content = end + 1;
    let mut task = None;
    if number.is_none()
        && let Some([b'[', mark, b']', b' ', ..] | [b'[', mark, b']']) = b.get(content..)
        && matches!(mark, b' ' | b'x' | b'X')
    {
        task = Some((content..content + 3, *mark != b' '));
        content = (content + 4).min(b.len());
    }
    Some(ListMarker {
        indent,
        marker: indent..end,
        number,
        task,
        content,
    })
}

/// How the bytes of a line look, before equal neighbours are joined to spans.
struct Marks {
    styles: Vec<SpanStyle>,
    /// Bytes that belong to code, a link target or an escape: no emphasis in them.
    taken: Vec<bool>,
}

impl Marks {
    fn on(&mut self, range: Range<usize>, f: impl Fn(&mut SpanStyle)) {
        self.styles[range].iter_mut().for_each(f);
    }

    fn take(&mut self, range: Range<usize>) {
        self.taken[range].fill(true);
    }

    /// Markup characters: hidden, or muted in the line that is being edited.
    fn markup(&mut self, range: Range<usize>, active: bool) {
        self.on(range.clone(), |s| {
            s.brush = TextBrush::Muted;
            s.hidden = !active;
        });
        self.take(range);
    }

    fn spans(&self, line: &str) -> Vec<(Range<usize>, SpanStyle)> {
        let mut out: Vec<(Range<usize>, SpanStyle)> = Vec::new();
        for (i, c) in line.char_indices() {
            let style = self.styles[i];
            let end = i + c.len_utf8();
            match out.last_mut() {
                Some((r, s)) if *s == style => r.end = end,
                _ => out.push((i..end, style)),
            }
        }
        out.retain(|(_, s)| *s != SpanStyle::default());
        out
    }
}

/// Reads `line`. `active` is the line with the caret, whose markup shows. Returns the look and
/// the state for the next line.
pub(crate) fn read_line(line: &str, state: &LineState, active: bool) -> (ParaStyle, LineState) {
    let mut look = ParaStyle::default();
    let mut m = Marks {
        styles: vec![SpanStyle::default(); line.len()],
        taken: vec![false; line.len()],
    };
    let all = 0..line.len();
    let next = match state {
        LineState::Start if line.trim_end() == "---" => {
            m.on(all, |s| s.brush = TextBrush::Muted);
            look.decor.push(Decor::Block);
            LineState::FrontMatter
        }
        LineState::FrontMatter => {
            look.decor.push(Decor::Block);
            let closes = matches!(line.trim_end(), "---" | "...");
            let key = line
                .find(':')
                .filter(|_| !line.starts_with([' ', '-', '#']));
            m.on(all, |s| {
                s.mono = true;
                s.scale = 0.9;
                if closes || line.starts_with('#') {
                    s.brush = TextBrush::Muted;
                }
            });
            if let Some(end) = key {
                m.on(0..end, |s| s.brush = TextBrush::Accent);
            }
            if closes {
                LineState::Text
            } else {
                LineState::FrontMatter
            }
        }
        LineState::Fence { marker, len, .. } => {
            look.decor.push(Decor::Block);
            look.code = true;
            let closes = fence(line)
                .is_some_and(|(c, n, info)| c == *marker && n >= *len && info.trim().is_empty());
            m.on(all, |s| {
                s.mono = true;
                s.scale = 0.9;
                if closes {
                    s.brush = TextBrush::Muted;
                }
            });
            if closes {
                look.code = false;
                LineState::Text
            } else {
                state.clone()
            }
        }
        LineState::Start | LineState::Text => {
            if let Some((marker, len, info)) = fence(line) {
                look.decor.push(Decor::Block);
                m.on(all, |s| {
                    s.mono = true;
                    s.scale = 0.9;
                    s.brush = TextBrush::Muted;
                });
                let lang = info.split_whitespace().next().unwrap_or("");
                LineState::Fence {
                    marker,
                    len,
                    lang: lang.into(),
                }
            } else {
                read_text(line, active, &mut m, &mut look);
                LineState::Text
            }
        }
    };
    look.spans = m.spans(line);
    (look, next)
}

/// Reads a row of a table. `caret` is where the caret is in it: the cell there shows its markup.
pub(crate) fn read_row(line: &str, kind: RowKind, caret: Option<usize>) -> ParaStyle {
    let mut look = ParaStyle::default();
    let mut m = Marks {
        styles: vec![SpanStyle::default(); line.len()],
        taken: vec![false; line.len()],
    };
    let mut texts = Vec::new();
    if kind == RowKind::Delimiter {
        m.on(0..line.len(), |s| {
            s.mono = true;
            s.scale = 0.9;
            s.brush = TextBrush::Muted;
        });
    } else {
        look.decor.push(Decor::Cells(kind == RowKind::Head));
        m.on(0..line.len(), |s| s.bold = kind == RowKind::Head);
        let mut from = 0;
        for cell in table::cells(line) {
            let mut text = table::content(line, &cell);
            // Spaces typed at the end show up to the caret.
            if let Some(caret) = caret
                && (text.end..=cell.end).contains(&caret)
            {
                text.end = caret;
            }
            m.markup(from..text.start, false);
            from = text.end;
            read_inline(
                &line[..text.end],
                text.start,
                caret.is_some_and(|c| (cell.start..=cell.end).contains(&c)),
                &mut m,
                &mut look,
            );
            texts.push(text);
        }
        m.markup(from..line.len(), false);
    }
    look.row = Some(Row {
        kind,
        hidden: kind == RowKind::Delimiter && caret.is_none(),
        cells: texts,
    });
    look.spans = m.spans(line);
    look
}

/// Whether the line after `before` is ordinary text: not in a code block or the front matter.
pub(crate) fn outside_code(before: &str) -> bool {
    let mut state = LineState::Start;
    for line in before.lines() {
        state = match state {
            LineState::Start if line.trim_end() == "---" => LineState::FrontMatter,
            LineState::Start | LineState::Text => match fence(line) {
                Some((marker, len, _)) => LineState::Fence {
                    marker,
                    len,
                    lang: "".into(),
                },
                None => LineState::Text,
            },
            LineState::FrontMatter if matches!(line.trim_end(), "---" | "...") => LineState::Text,
            LineState::Fence { marker, len, .. }
                if fence(line).is_some_and(|(c, n, info)| {
                    c == marker && n >= len && info.trim().is_empty()
                }) =>
            {
                LineState::Text
            }
            open => open,
        };
    }
    matches!(state, LineState::Start | LineState::Text)
}

/// A line that opens or closes a code block: the character, how many, and what follows.
fn fence(line: &str) -> Option<(u8, usize, &str)> {
    let t = line.trim_start_matches(' ');
    let c = *t.as_bytes().first()?;
    if !matches!(c, b'`' | b'~') || line.len() - t.len() > 3 {
        return None;
    }
    let n = t.bytes().take_while(|b| *b == c).count();
    let info = &t[n..];
    (n >= 3 && !(c == b'`' && info.contains('`'))).then_some((c, n, info))
}

fn is_rule(line: &str) -> bool {
    let t = line.trim();
    let Some(c @ ('-' | '*' | '_')) = t.chars().next() else {
        return false;
    };
    t.chars().filter(|x| *x == c).count() >= 3 && t.chars().all(|x| x == c || x == ' ')
}

fn read_text(line: &str, active: bool, m: &mut Marks, look: &mut ParaStyle) {
    if is_rule(line) {
        m.on(0..line.len(), |s| {
            s.brush = if active {
                TextBrush::Muted
            } else {
                TextBrush::None
            }
        });
        if !active {
            look.decor.push(Decor::Rule);
        }
        return;
    }
    let mut from = 0;
    // Quotes, also nested ones (`> > `), and callouts (`> [!note] Title`).
    let mut depth = 0;
    while line[from..].starts_with('>') {
        let end = from + 1 + usize::from(line[from + 1..].starts_with(' '));
        m.markup(from..end, active);
        depth += 1;
        from = end;
    }
    if depth > 0 {
        look.inset = 14.0 * depth as f32;
        look.decor.push(Decor::Quote(depth));
        if let Some(end) = line[from..]
            .strip_prefix("[!")
            .and_then(|r| r.find(']'))
            .map(|e| from + 2 + e + 1)
        {
            m.on(from..line.len(), |s| {
                s.bold = true;
                s.brush = TextBrush::Accent;
            });
            m.take(from..end);
            from = end;
        } else {
            m.on(from..line.len(), |s| s.brush = TextBrush::Muted);
        }
    }
    let rest = &line[from..];
    let hashes = rest.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&hashes) && (rest.len() == hashes || rest.as_bytes()[hashes] == b' ') {
        let scale = [1.7, 1.45, 1.25, 1.12, 1.0, 0.95][hashes - 1];
        look.before = [0.6, 0.5, 0.4, 0.3, 0.2, 0.2][hashes - 1];
        m.on(from..line.len(), |s| {
            s.bold = true;
            s.scale = scale;
        });
        let end = (from + hashes + 1).min(line.len());
        // A heading without text yet keeps its marks, or the line would vanish.
        m.markup(from..end, active || end == line.len());
        from = end;
    } else if let Some(item) = list_marker(rest) {
        let at = |r: &Range<usize>| r.start + from..r.end + from;
        look.hang = Some(from + item.content);
        let marker = at(&item.marker);
        // Spaces of a proportional font are too narrow to show the levels.
        m.on(from..marker.start, |s| s.mono = true);
        m.take(marker.clone());
        match &item.task {
            Some((mark, done)) => {
                // The dash gives way to the box, which is drawn over `[ ]`.
                let mark = at(mark);
                m.on(marker.start..mark.start, |s| s.hidden = true);
                m.on(mark.clone(), |s| {
                    s.mono = true;
                    s.brush = TextBrush::None;
                });
                m.take(mark.clone());
                look.decor.push(Decor::Check(mark, *done));
                if *done {
                    m.on(from + item.content..line.len(), |s| {
                        s.strike = true;
                        s.brush = TextBrush::Muted;
                    });
                }
            }
            None if item.number.is_none() => {
                m.on(marker.clone(), |s| s.brush = TextBrush::None);
                look.decor.push(Decor::Bullet(marker));
            }
            None => m.on(marker, |s| s.brush = TextBrush::Accent),
        }
        from += item.content;
    }
    read_inline(line, from, active, m, look);
}

/// Where `needle` next starts in `line` from `from` on.
fn find(line: &str, from: usize, needle: &str) -> Option<usize> {
    line.get(from..)?.find(needle).map(|i| i + from)
}

fn read_inline(line: &str, from: usize, active: bool, m: &mut Marks, look: &mut ParaStyle) {
    let b = line.as_bytes();
    let mut i = from;
    while i < b.len() {
        if m.taken[i] {
            i += 1;
            continue;
        }
        let end = match b[i] {
            b'\\' if b.get(i + 1).is_some_and(u8::is_ascii_punctuation) => {
                m.markup(i..i + 1, active);
                m.take(i + 1..i + 2);
                Some(i + 2)
            }
            b'`' => code(line, i, active, m, look),
            b'!' if line[i..].starts_with("![[") => wiki(line, i, i + 1, active, m, look),
            b'[' if line[i..].starts_with("[[") => wiki(line, i, i, active, m, look),
            b'!' if b.get(i + 1) == Some(&b'[') => link(line, i, i + 1, active, m, look),
            b'[' => link(line, i, i, active, m, look),
            b'<' => angle_url(line, i, active, m, look),
            b'h' if boundary_before(line, i) => bare_url(line, i, m, look),
            b'#' if i == 0 || b[i - 1].is_ascii_whitespace() || b[i - 1] == b'(' => {
                tag(line, i, m, look)
            }
            _ => None,
        };
        i = end.unwrap_or(i + 1);
    }
    emphasis(line, from, active, m, look);
}

fn boundary_before(line: &str, at: usize) -> bool {
    line[..at]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_alphanumeric())
}

/// `` `code` ``, also with several backticks.
fn code(line: &str, at: usize, active: bool, m: &mut Marks, look: &mut ParaStyle) -> Option<usize> {
    let b = line.as_bytes();
    let run = |from: usize| b[from..].iter().take_while(|c| **c == b'`').count();
    let n = run(at);
    let mut close = at + n;
    loop {
        close = find(line, close, "`")?;
        let len = run(close);
        if len == n {
            break;
        }
        close += len;
    }
    let inner = at + n..close;
    m.on(inner.clone(), |s| {
        s.mono = true;
        s.scale *= 0.9;
    });
    look.decor.push(Decor::Code(inner.clone()));
    m.markup(at..at + n, active);
    m.take(inner);
    m.markup(close..close + n, active);
    Some(close + n)
}

/// `[[Note]]`, `[[Note#Heading|shown]]` and `![[embedded.png]]`.
fn wiki(
    line: &str,
    at: usize,
    open: usize,
    active: bool,
    m: &mut Marks,
    look: &mut ParaStyle,
) -> Option<usize> {
    let from = open + 2;
    let close = find(line, from, "]]")?;
    let inner = &line[from..close];
    if inner.trim().is_empty() || inner.contains("[[") {
        return None;
    }
    let (target, shown) = match inner.find('|') {
        Some(bar) if bar + 1 < inner.len() => (&inner[..bar], from + bar + 1),
        Some(bar) => (&inner[..bar], from),
        None => (inner, from),
    };
    m.on(at..close + 2, |s| s.brush = TextBrush::Accent);
    m.markup(at..shown, active);
    m.markup(close..close + 2, active);
    m.take(shown..close);
    look.links.push((
        shown..close,
        LinkTarget::Wiki {
            // In a table the bar is written `\\|`.
            target: target.trim_end_matches('\\').trim().to_owned(),
            embed: open > at,
        },
    ));
    Some(close + 2)
}

/// `[text](target)`, `![alt](target)` and footnotes (`[^1]`).
fn link(
    line: &str,
    at: usize,
    open: usize,
    active: bool,
    m: &mut Marks,
    look: &mut ParaStyle,
) -> Option<usize> {
    let b = line.as_bytes();
    let mut depth = 0;
    let mut i = open;
    let close = loop {
        match b.get(i)? {
            b'\\' => i += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    break i;
                }
            }
            _ => {}
        }
        i += 1;
    };
    if b[open + 1] == b'^' && close > open + 2 {
        m.on(at..close + 1, |s| {
            s.brush = TextBrush::Accent;
            s.scale *= 0.85;
        });
        m.take(at..close + 1);
        return Some(close + 1);
    }
    if b.get(close + 1) != Some(&b'(') || close == open + 1 {
        return None;
    }
    // A target may hold balanced parentheses, as in Wikipedia's addresses.
    let mut depth = 0;
    let end = close
        + 1
        + b[close + 1..].iter().position(|c| {
            match c {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            depth == 0
        })?;
    let target = line[close + 2..end].trim();
    let target = match target.strip_prefix('<').and_then(|t| t.strip_suffix('>')) {
        Some(t) => t,
        None => target.split(" \"").next().unwrap_or(target),
    };
    m.on(open + 1..close, |s| s.brush = TextBrush::Accent);
    m.markup(at..open + 1, active);
    m.markup(close..end + 1, active);
    look.links
        .push((open + 1..close, LinkTarget::Url(target.trim().to_owned())));
    // Emphasis inside the text still counts, so only the markup is taken.
    Some(end + 1)
}

/// What a line that is only an embedded picture (or note) shows, and the text for it.
pub(crate) fn picture(line: &str) -> Option<(LinkTarget, String)> {
    let line = line.trim();
    if !line.starts_with("![") {
        return None;
    }
    // Without a text it is no link otherwise, as nothing of it would show.
    let nameless = line.strip_prefix("![](").map(|rest| format!("![-]({rest}"));
    let read = nameless.as_deref().unwrap_or(line);
    let mut look = ParaStyle::default();
    let mut m = Marks {
        styles: vec![SpanStyle::default(); read.len()],
        taken: vec![false; read.len()],
    };
    let end = if read.starts_with("![[") {
        wiki(read, 0, 1, false, &mut m, &mut look)
    } else {
        link(read, 0, 1, false, &mut m, &mut look)
    };
    let (text, target) = look.links.pop().filter(|_| end == Some(read.len()))?;
    let text = if nameless.is_some() { "" } else { &read[text] };
    Some((target, text.to_owned()))
}

fn angle_url(
    line: &str,
    at: usize,
    active: bool,
    m: &mut Marks,
    look: &mut ParaStyle,
) -> Option<usize> {
    let close = find(line, at, ">")?;
    let url = &line[at + 1..close];
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:"))
        || url.contains(char::is_whitespace)
    {
        return None;
    }
    m.on(at + 1..close, |s| s.brush = TextBrush::Accent);
    m.markup(at..at + 1, active);
    m.markup(close..close + 1, active);
    m.take(at + 1..close);
    look.links
        .push((at + 1..close, LinkTarget::Url(url.to_owned())));
    Some(close + 1)
}

fn bare_url(line: &str, at: usize, m: &mut Marks, look: &mut ParaStyle) -> Option<usize> {
    let rest = &line[at..];
    let scheme = ["https://", "http://"]
        .into_iter()
        .find(|s| rest.starts_with(s))?;
    let len = rest
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '|'))
        .unwrap_or(rest.len());
    let mut url = &rest[..len];
    // Punctuation at the end belongs to the sentence, and so does a parenthesis around it.
    while let Some(c) = url.chars().next_back() {
        let unbalanced = c == ')' && url.matches(')').count() > url.matches('(').count();
        if !matches!(
            c,
            '.' | ',' | ':' | ';' | '!' | '?' | '\'' | '*' | '_' | '~'
        ) && !unbalanced
        {
            break;
        }
        url = &url[..url.len() - c.len_utf8()];
    }
    if url.len() <= scheme.len() {
        return None;
    }
    let range = at..at + url.len();
    m.on(range.clone(), |s| s.brush = TextBrush::Accent);
    m.take(range.clone());
    look.links
        .push((range.clone(), LinkTarget::Url(url.to_owned())));
    Some(range.end)
}

/// `#tag`, `#area/topic`: at least one character that is not a digit.
fn tag(line: &str, at: usize, m: &mut Marks, look: &mut ParaStyle) -> Option<usize> {
    let rest = &line[at + 1..];
    let len = rest
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '/')))
        .unwrap_or(rest.len());
    let name = &rest[..len];
    if name.is_empty() || name.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let range = at..at + 1 + len;
    m.on(range.clone(), |s| s.brush = TextBrush::Accent);
    m.take(range.clone());
    look.decor.push(Decor::Tag(range.clone()));
    look.links
        .push((range.clone(), LinkTarget::Tag(name.to_owned())));
    Some(range.end)
}

/// `*italic*`, `**bold**`, `~~struck~~` and `==marked==`.
fn emphasis(line: &str, from: usize, active: bool, m: &mut Marks, look: &mut ParaStyle) {
    let b = line.as_bytes();
    /// An opening run: its character, where it is and how much of it is still open.
    struct Open {
        c: u8,
        at: usize,
        n: usize,
    }
    let mut open: Vec<Open> = Vec::new();
    let mut i = from;
    while i < b.len() {
        let c = b[i];
        if m.taken[i] || !matches!(c, b'*' | b'_' | b'~' | b'=') {
            i += 1;
            continue;
        }
        let mut n = (i..b.len())
            .take_while(|j| b[*j] == c && !m.taken[*j])
            .count();
        let start = i;
        i += n;
        if matches!(c, b'~' | b'=') && n != 2 {
            continue;
        }
        let before = line[..start].chars().next_back();
        let after = line[i..].chars().next();
        let space = |x: Option<char>| x.is_none_or(char::is_whitespace);
        let word = |x: Option<char>| x.is_some_and(char::is_alphanumeric);
        let can_open = !space(after) && !(c == b'_' && word(before));
        let can_close = !space(before) && !(c == b'_' && word(after));
        let mut at = start;
        while can_close && n > 0 {
            let Some(k) = open.iter().rposition(|o| o.c == c) else {
                break;
            };
            let used = if matches!(c, b'~' | b'=') {
                2
            } else {
                n.min(open[k].n).min(3)
            };
            // What opened in between never closed.
            open.truncate(k + 1);
            let o = &mut open[k];
            let left = o.at + o.n - used;
            let inner = left + used..at;
            m.on(inner.clone(), |s| match c {
                b'~' => s.strike = true,
                b'=' => s.brush = TextBrush::Text,
                _ => {
                    s.bold |= used >= 2;
                    s.italic |= used != 2;
                }
            });
            if c == b'=' {
                look.decor.push(Decor::Mark(inner));
            }
            m.markup(left..left + used, active);
            m.markup(at..at + used, active);
            o.n -= used;
            if o.n == 0 {
                open.pop();
            }
            at += used;
            n -= used;
        }
        if can_open && n > 0 {
            open.push(Open { c, at, n });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> ParaStyle {
        read_line(text, &LineState::Text, false).0
    }

    /// The pieces of `text` whose style `f` accepts.
    fn pick(text: &str, f: impl Fn(&SpanStyle) -> bool) -> Vec<&str> {
        line(text)
            .spans
            .into_iter()
            .filter(|(_, s)| f(s))
            .map(|(r, _)| &text[r])
            .collect()
    }

    /// What is left to see of a line without the caret.
    fn shown(text: &str) -> String {
        let mut out = text.to_owned();
        for (r, s) in line(text).spans.into_iter().rev() {
            if s.hidden {
                out.replace_range(r, "");
            }
        }
        out
    }

    #[test]
    fn emphasis_hides_its_marks() {
        assert_eq!(shown("a **b** *c* ~~d~~ ==e== `f`"), "a b c d e f");
        assert_eq!(pick("a **b** c", |s| s.bold), ["b"]);
        assert_eq!(pick("a *b* _c_", |s| s.italic), ["b", "c"]);
        assert_eq!(pick("***x***", |s| s.bold && s.italic), ["x"]);
        assert_eq!(pick("**a *b* c**", |s| s.bold && s.italic), ["b"]);
    }

    #[test]
    fn what_is_no_emphasis_stays() {
        for text in [
            "2 * 3 * 4",
            "snake_case_name",
            "a ** b",
            "**open",
            r"\*no\*x",
        ] {
            assert!(pick(text, |s| s.bold || s.italic).is_empty(), "{text}");
        }
        assert_eq!(shown("snake_case_name"), "snake_case_name");
        assert!(pick("`**a**`", |s| s.bold).is_empty());
    }

    #[test]
    fn links_and_tags() {
        let links = |t: &str| {
            line(t)
                .links
                .into_iter()
                .map(|(_, l)| l)
                .collect::<Vec<_>>()
        };
        let wiki = |t: &str, embed| LinkTarget::Wiki {
            target: t.into(),
            embed,
        };
        assert_eq!(links("see [[Note#Part|that]]"), [wiki("Note#Part", false)]);
        assert_eq!(shown("see [[Note#Part|that]]"), "see that");
        assert_eq!(links("![[a.png]]"), [wiki("a.png", true)]);
        assert_eq!(
            links("[w](https://e.org/A_(b)) (https://x.org/y)."),
            [
                LinkTarget::Url("https://e.org/A_(b)".into()),
                LinkTarget::Url("https://x.org/y".into())
            ]
        );
        assert_eq!(
            links("#home/garden but not #12 or a#b"),
            [LinkTarget::Tag("home/garden".into())]
        );
        assert!(links("[[ ]] and [x] and [a](").is_empty());
    }

    #[test]
    fn a_picture_is_alone_in_its_line() {
        let url = |t: &str| LinkTarget::Url(t.into());
        let wiki = |t: &str| LinkTarget::Wiki {
            target: t.into(),
            embed: true,
        };
        for (text, expected) in [
            ("![[a b.png]]", Some((wiki("a b.png"), "a b.png"))),
            ("  ![[a.png|300]] ", Some((wiki("a.png"), "300"))),
            ("![x](a_(1).png)", Some((url("a_(1).png"), "x"))),
            ("![](<a b.png>)", Some((url("a b.png"), ""))),
            ("![[a.png]] and", None),
            ("![[a.png]] ![[b.png]]", None),
            ("see ![[a.png]]", None),
            ("[[a.png]]", None),
            ("![^1]", None),
            ("![", None),
            ("![](", None),
        ] {
            let expected = expected.map(|(l, t)| (l, t.to_owned()));
            assert_eq!(picture(text), expected, "{text}");
        }
    }

    #[test]
    fn list_markers() {
        let m = list_marker("  - [x] done").unwrap();
        assert_eq!((m.indent, m.content), (2, 8));
        assert_eq!(m.task, Some((4..7, true)));
        assert_eq!(list_marker("12. x").unwrap().number, Some((12, '.')));
        assert_eq!(list_marker("- [ ]").unwrap().content, 5);
        assert!(list_marker("-x").is_none());
        assert!(list_marker("1x").is_none());
        assert!(list_marker("").is_none());
    }

    #[test]
    fn blocks_carry_over_lines() {
        let mut state = LineState::Start;
        let mut code = Vec::new();
        for l in ["---", "a: 1", "---", "# T", "```rust", "**x**", "````", "y"] {
            let (look, next) = read_line(l, &state, false);
            code.push(look.code);
            state = next;
        }
        assert_eq!(
            code,
            [false, false, false, false, false, true, false, false]
        );
        assert_eq!(state, LineState::Text);
        // Three dashes further down are a rule, not front matter.
        let (look, next) = read_line("---", &LineState::Text, false);
        assert!(look.decor.contains(&Decor::Rule));
        assert_eq!(next, LineState::Text);
    }

    #[test]
    fn rows_are_read_cell_by_cell() {
        let text = r"| **a** | *b | c* | [[N\|x]] |".replace("\\\\", "\\");
        let look = read_row(&text, RowKind::Body, None);
        let cells = look.row.unwrap().cells;
        let shown: Vec<&str> = cells.iter().map(|c| &text[c.clone()]).collect();
        assert_eq!(
            shown,
            [
                "**a**",
                "*b",
                "c*",
                r"[[N\|x]]".replace("\\\\", "\\").as_str()
            ]
        );
        // Emphasis doesn't go on in the next cell.
        assert!(look.spans.iter().all(|(_, s)| !s.italic));
        assert_eq!(
            look.links[0].1,
            LinkTarget::Wiki {
                target: "N".into(),
                embed: false
            }
        );
        // A space at the end counts once the caret is behind it.
        let cell = |caret| read_row("| a  |", RowKind::Body, caret).row.unwrap().cells[0].clone();
        assert_eq!(cell(None), 2..3);
        assert_eq!(cell(Some(2)), 2..3);
        assert_eq!(cell(Some(4)), 2..4);
        assert!(
            read_row("|-|", RowKind::Delimiter, None)
                .row
                .unwrap()
                .hidden
        );
    }

    #[test]
    fn never_fails_on_odd_text() {
        // Every prefix and suffix of a line with everything in it, on character boundaries.
        let all = "> - [ ] **ä*b`c`[[d|é]]![f](g \"h\")<https://i>#ü/ö ==k==~~l~~[^m]\\*_n_ 🎉***";
        for (i, _) in all.char_indices() {
            for t in [&all[i..], &all[..i]] {
                for active in [false, true] {
                    let row = read_row(t, RowKind::Body, active.then_some(t.len()));
                    for (r, _) in row.spans {
                        assert!(t.is_char_boundary(r.start) && t.is_char_boundary(r.end));
                    }
                    for (r, _) in read_line(t, &LineState::Start, active).0.spans {
                        assert!(t.is_char_boundary(r.start) && t.is_char_boundary(r.end));
                    }
                }
            }
        }
    }
}
