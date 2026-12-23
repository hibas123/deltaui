//! What the editor's commands do to the text: pure functions from a text and a selection to one
//! replacement, so that each is one step to undo.

use std::ops::Range;

use super::MarkdownCommand;
use super::syntax::list_marker;

/// Replace `range` by `text`, then select `selection` (anchor and focus in the new text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub range: Range<usize>,
    pub text: String,
    pub selection: (usize, usize),
}

const INDENT: &str = "    ";

/// The whole lines the range touches (without the last line break).
fn lines_of(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |i| i + range.end);
    start..end
}

/// Rewrites every line of the selection. The selection covers the new lines afterwards; a caret
/// keeps its distance from the end of its line.
fn each_line(text: &str, sel: &Range<usize>, mut f: impl FnMut(&str) -> String) -> Edit {
    let range = lines_of(text, sel);
    let new: Vec<String> = text[range.clone()].split('\n').map(&mut f).collect();
    let new = new.join("\n");
    let selection = if sel.is_empty() {
        let at = (range.start + new.len()).saturating_sub(range.end - sel.start);
        let mut at = at.max(range.start);
        // The rest of the line may have changed too.
        while !new.is_char_boundary(at - range.start) {
            at -= 1;
        }
        (at, at)
    } else {
        (range.start, range.start + new.len())
    };
    Edit {
        range,
        text: new,
        selection,
    }
}

/// Puts `mark` around the selection (or the word at the caret), or takes it away.
fn wrap(text: &str, sel: Range<usize>, mark: &str) -> Edit {
    let n = mark.len();
    let mut r = sel.clone();
    if r.is_empty() {
        let word = |c: char| c.is_alphanumeric();
        r.start = text[..r.start]
            .char_indices()
            .rev()
            .take_while(|(_, c)| word(*c))
            .last()
            .map_or(r.start, |(i, _)| i);
        r.end += text[r.end..]
            .chars()
            .take_while(|c| word(*c))
            .map(char::len_utf8)
            .sum::<usize>();
    } else {
        // Marks around spaces don't count as emphasis.
        let s = &text[r.clone()];
        let lead = s.len() - s.trim_start().len();
        if lead < s.len() {
            r = r.start + lead..r.end - (s.len() - s.trim_end().len());
        }
    }
    let inner = &text[r.clone()];
    let c = mark.as_bytes()[0];
    // How many marks touch the selection from outside: `*` inside `**` is no italic.
    let outside = text[..r.start]
        .bytes()
        .rev()
        .take_while(|b| *b == c)
        .count()
        .min(text[r.end..].bytes().take_while(|b| *b == c).count());
    let has = |count: usize| match n {
        1 => count % 2 == 1,
        _ => count >= n,
    };
    let edit = |range: Range<usize>, new: String, from: usize, len: usize| {
        let caret = from + (sel.start.max(r.start) - r.start).min(len);
        Edit {
            range,
            text: new,
            selection: if sel.is_empty() {
                (caret, caret)
            } else {
                (from, from + len)
            },
        }
    };
    if has(outside) {
        return edit(
            r.start - n..r.end + n,
            inner.to_owned(),
            r.start - n,
            inner.len(),
        );
    }
    if inner.len() >= 2 * n && inner.starts_with(mark) && inner.ends_with(mark) {
        let bare = &inner[n..inner.len() - n];
        return edit(r.clone(), bare.to_owned(), r.start, bare.len());
    }
    edit(
        r.clone(),
        format!("{mark}{inner}{mark}"),
        r.start + n,
        inner.len(),
    )
}

/// `None`: there is nothing to do.
pub(crate) fn command(text: &str, sel: Range<usize>, command: &MarkdownCommand) -> Option<Edit> {
    use MarkdownCommand as C;
    Some(match command {
        C::Bold => wrap(text, sel, "**"),
        C::Italic => wrap(text, sel, "*"),
        C::Strikethrough => wrap(text, sel, "~~"),
        C::Highlight => wrap(text, sel, "=="),
        C::Code => wrap(text, sel, "`"),
        C::Link => {
            let label = &text[sel.clone()];
            let is_url = label.starts_with("https://") || label.starts_with("http://");
            let (new, caret) = if is_url {
                (format!("[]({label})"), sel.start + 1)
            } else {
                (format!("[{label}]()"), sel.start + label.len() + 3)
            };
            Edit {
                range: sel,
                text: new,
                selection: (caret, caret),
            }
        }
        C::Heading(level) => {
            let level = usize::from(*level).min(6);
            each_line(text, &sel, |line| {
                let had = line.bytes().take_while(|b| *b == b'#').count();
                let bare = match line[had..].strip_prefix(' ') {
                    Some(rest) if (1..=6).contains(&had) => rest,
                    _ => line,
                };
                if level == 0 || (had == level && bare.len() < line.len()) {
                    bare.to_owned()
                } else {
                    format!("{} {bare}", "#".repeat(level))
                }
            })
        }
        C::BulletList => toggle_list(
            text,
            &sel,
            |_| "- ".into(),
            |m| m.number.is_none() && m.task.is_none(),
        ),
        C::NumberedList => toggle_list(text, &sel, |n| format!("{n}. "), |m| m.number.is_some()),
        C::TaskList => toggle_list(text, &sel, |_| "- [ ] ".into(), |m| m.task.is_some()),
        C::Quote => {
            let all = text[lines_of(text, &sel)]
                .split('\n')
                .all(|l| l.starts_with('>'));
            each_line(text, &sel, |line| match line.strip_prefix('>') {
                Some(rest) if all => rest.strip_prefix(' ').unwrap_or(rest).to_owned(),
                _ => format!("> {line}"),
            })
        }
        C::CodeBlock => {
            let range = lines_of(text, &sel);
            let body = &text[range.clone()];
            let start = range.start + 4;
            Edit {
                selection: (start, start + body.len()),
                text: format!("```\n{body}\n```"),
                range,
            }
        }
        C::ToggleTask => each_line(text, &sel, toggle_task),
        C::Indent => each_line(text, &sel, |l| format!("{INDENT}{l}")),
        C::Outdent => each_line(text, &sel, |l| outdent(l).to_owned()),
        C::Table(c) => return super::table::command(text, sel.end, *c),
    })
}

/// Without one level of indentation.
fn outdent(line: &str) -> &str {
    if let Some(rest) = line.strip_prefix('\t') {
        return rest;
    }
    let spaces = line.bytes().take_while(|b| *b == b' ').count();
    &line[spaces.min(INDENT.len())..]
}

/// Ticks or unticks a task; an item without a box gets one, other lines become a task.
fn toggle_task(line: &str) -> String {
    match list_marker(line) {
        Some(m) => match m.task {
            Some((r, done)) => {
                let mark = if done { "[ ]" } else { "[x]" };
                format!("{}{mark}{}", &line[..r.start], &line[r.end..])
            }
            None if m.number.is_none() => {
                format!("{}[ ] {}", &line[..m.content], &line[m.content..])
            }
            None => line.to_owned(),
        },
        None if line.trim().is_empty() => line.to_owned(),
        None => {
            let indent = line.len() - line.trim_start().len();
            format!("{}- [ ] {}", &line[..indent], &line[indent..])
        }
    }
}

fn toggle_list(
    text: &str,
    sel: &Range<usize>,
    marker: impl Fn(usize) -> String,
    is_kind: impl Fn(&super::syntax::ListMarker) -> bool,
) -> Edit {
    let single = !text[lines_of(text, sel)].contains('\n');
    let skip = |l: &str| l.trim().is_empty() && !single;
    let all = text[lines_of(text, sel)]
        .split('\n')
        .filter(|l| !skip(l))
        .all(|l| list_marker(l).is_some_and(|m| is_kind(&m)));
    let mut n = 0;
    each_line(text, sel, |line| {
        if skip(line) {
            return line.to_owned();
        }
        n += 1;
        let found = list_marker(line);
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        let content = found.map_or(indent, |m| m.content);
        let marker = if all { String::new() } else { marker(n) };
        format!("{}{marker}{}", &line[..indent], &line[content..])
    })
}

/// Enter: a list item or a quote goes on in the next line, an empty one ends. `None` for a plain
/// line break.
pub(crate) fn enter(text: &str, sel: Range<usize>) -> Option<Edit> {
    let start = text[..sel.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[sel.start..]
        .find('\n')
        .map_or(text.len(), |i| i + sel.start);
    let line = &text[start..end];
    let quote = line
        .bytes()
        .take_while(|b| matches!(b, b'>' | b' '))
        .count();
    let quote = if line.starts_with('>') { quote } else { 0 };
    let item = list_marker(&line[quote..]);
    let content = start + quote + item.as_ref().map_or(0, |m| m.content);
    if (quote == 0 && item.is_none()) || sel.start < content {
        return None;
    }
    if text[content..end].trim().is_empty() && sel.is_empty() {
        // An empty item: one level up, or out of the list.
        let new = match &item {
            Some(m) if m.indent > 0 => {
                format!("{}{}", &line[..quote], outdent(&line[quote..]))
            }
            Some(_) => line[..quote].to_owned(),
            None => String::new(),
        };
        let caret = start + new.len();
        return Some(Edit {
            range: start..end,
            text: new,
            selection: (caret, caret),
        });
    }
    let mut new = format!("\n{}", &line[..quote]);
    if let Some(m) = &item {
        let line = &line[quote..];
        new.push_str(&line[..m.indent]);
        match m.number {
            Some((n, delimiter)) => new.push_str(&format!("{}{delimiter} ", n + 1)),
            None => new.push_str(&format!("{} ", &line[m.marker.clone()])),
        }
        if m.task.is_some() {
            new.push_str("[ ] ");
        }
    }
    let caret = sel.start + new.len();
    Some(Edit {
        range: sel,
        text: new,
        selection: (caret, caret),
    })
}

/// What is being typed that the app can complete: the start of a `[[link` or a `#tag` before
/// the caret. Returns whether it is a tag and where the typed part starts.
pub(crate) fn completion_at(text: &str, caret: usize) -> Option<(bool, Range<usize>)> {
    let start = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[start..caret];
    if let Some(open) = line.rfind("[[")
        && !line[open + 2..].contains(['[', ']', '|'])
    {
        return Some((false, start + open + 2..caret));
    }
    let hash = line.rfind('#')?;
    let typed = &line[hash + 1..];
    let starts = line[..hash]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    let ok = typed
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'));
    (starts && ok && !typed.is_empty()).then_some((true, start + hash + 1..caret))
}

#[cfg(test)]
mod tests {
    use super::*;
    use MarkdownCommand as C;

    /// Runs `f` on a text whose selection is between `|` marks (one mark: a caret) and shows the
    /// result the same way.
    fn run(marked: &str, f: impl FnOnce(&str, Range<usize>) -> Edit) -> String {
        let a = marked.find('|').unwrap();
        let mut text = marked.replacen('|', "", 1);
        let b = text.find('|').unwrap_or(a);
        text = text.replacen('|', "", 1);
        let e = f(&text, a..b);
        text.replace_range(e.range, &e.text);
        let (a, b) = e.selection;
        text.insert(b, '|');
        if a != b {
            text.insert(a, '|');
        }
        text
    }

    fn cmd(marked: &str, c: C) -> String {
        run(marked, |t, s| command(t, s, &c).unwrap())
    }

    #[test]
    fn marks_go_on_and_off() {
        assert_eq!(cmd("a |b| c", C::Bold), "a **|b|** c");
        assert_eq!(cmd("a **|b|** c", C::Bold), "a |b| c");
        assert_eq!(cmd("a |**b**| c", C::Bold), "a |b| c");
        assert_eq!(cmd("wö|rd x", C::Italic), "*wö|rd* x");
        assert_eq!(cmd("*wö|rd* x", C::Italic), "wö|rd x");
        // Italic inside bold adds a mark, and takes only its own away again.
        assert_eq!(cmd("**|b|**", C::Italic), "***|b|***");
        assert_eq!(cmd("***|b|***", C::Italic), "**|b|**");
        assert_eq!(cmd("x |b |c", C::Bold), "x **|b|** c");
        assert_eq!(cmd("|", C::Code), "`|`");
    }

    #[test]
    fn lines_change_their_kind() {
        assert_eq!(cmd("Ti|tle", C::Heading(2)), "## Ti|tle");
        assert_eq!(cmd("# Ti|tle", C::Heading(2)), "## Ti|tle");
        assert_eq!(cmd("## Ti|tle", C::Heading(2)), "Ti|tle");
        assert_eq!(cmd("|a\n\nb|", C::NumberedList), "|1. a\n\n2. b|");
        assert_eq!(cmd("|1. a\n2. b|", C::TaskList), "|- [ ] a\n- [ ] b|");
        assert_eq!(cmd("- a|", C::BulletList), "a|");
        assert_eq!(cmd("|", C::BulletList), "- |");
        assert_eq!(cmd("|a\nb|", C::Quote), "|> a\n> b|");
        assert_eq!(cmd("|> a\n> b|", C::Quote), "|a\nb|");
        assert_eq!(cmd("- [ ] a|", C::ToggleTask), "- [x] a|");
        assert_eq!(cmd("a|", C::ToggleTask), "- [ ] a|");
        assert_eq!(cmd("- a|", C::Indent), "    - a|");
        assert_eq!(cmd("  - |a", C::Outdent), "- |a");
        assert_eq!(cmd("|  - a", C::Outdent), "|- a");
    }

    #[test]
    fn enter_continues_lists() {
        let enter = |s: &str| run(s, |t, r| super::enter(t, r).unwrap());
        assert_eq!(enter("- a|"), "- a\n- |");
        assert_eq!(enter("- [x] a|b"), "- [x] a\n- [ ] |b");
        assert_eq!(enter("9. a|"), "9. a\n10. |");
        assert_eq!(enter("> - a|"), "> - a\n> - |");
        assert_eq!(enter("- a\n    - |"), "- a\n- |");
        assert_eq!(enter("- a\n- |"), "- a\n|");
        assert_eq!(enter("> |"), "|");
        assert_eq!(super::enter("abc", 3..3), None);
        assert_eq!(super::enter("- a", 0..0), None);
    }

    #[test]
    fn completions_start_at_links_and_tags() {
        let at = |s: &str| completion_at(s, s.len()).map(|(tag, r)| (tag, s[r].to_owned()));
        assert_eq!(at("see [[No"), Some((false, "No".into())));
        assert_eq!(at("[["), Some((false, String::new())));
        assert_eq!(at("[[a]] b"), None);
        assert_eq!(at("x #ga"), Some((true, "ga".into())));
        assert_eq!(at("# "), None);
        assert_eq!(at("a#b"), None);
    }
}
