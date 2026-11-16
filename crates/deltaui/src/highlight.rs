//! Syntax highlighting for code (feature `highlight`), through [arborium](https://docs.rs/arborium):
//! tree-sitter grammars that also build for the web and Android.
//!
//! [`markdown`](crate::markdown()) uses it for its code blocks. To draw code yourself:
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! if let Some(spans) = deltaui::highlight::spans("rust", "fn main() {}") {
//!     let code = rich_text(spans);
//! }
//! # }; }
//! ```
//!
//! Colors come from the theme: keywords the accent color, strings `success`, numbers and types
//! `warning`, comments the muted text color. Languages: Rust, Python, JavaScript, TypeScript, TSX,
//! JSON, Bash, HTML, CSS, YAML, TOML, C, C++, C#, Java, Go, SQL, Dockerfile, PowerShell and
//! diffs, by their usual names (`rs`, `py`, `sh`, `c++`, …). The grammars add a few megabytes to
//! the binary, which is why this is a feature.

use std::cell::RefCell;

use arborium::Highlighter;

use crate::theme::theme;
use crate::widgets::{Span, span};

/// What a piece of code is, for coloring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Everything else.
    Plain,
    /// Keywords, operators, tags.
    Keyword,
    /// Strings and characters.
    Str,
    /// Numbers, constants, types, attributes.
    Number,
    /// Comments.
    Comment,
}

thread_local! {
    /// Compiled grammars are cached in the highlighter, so keep one.
    static HIGHLIGHTER: RefCell<Highlighter> = RefCell::new(Highlighter::new());
}

/// The name arborium knows for a fence tag (`None` when no grammar is bundled for it).
pub fn language(tag: &str) -> Option<&'static str> {
    Some(match tag.to_ascii_lowercase().as_str() {
        "rust" | "rs" => "rust",
        "python" | "py" => "python",
        "javascript" | "js" | "jsx" | "mjs" => "javascript",
        "typescript" | "ts" => "typescript",
        "tsx" => "tsx",
        "json" | "jsonc" => "json",
        "bash" | "sh" | "shell" | "zsh" => "bash",
        "html" | "htm" => "html",
        "css" => "css",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "c" | "h" => "c",
        "cpp" | "c++" | "cc" | "cxx" | "hpp" => "cpp",
        "csharp" | "c-sharp" | "c#" | "cs" => "c-sharp",
        "java" => "java",
        "go" | "golang" => "go",
        "sql" | "mysql" | "postgresql" | "postgres" | "sqlite" | "psql" => "sql",
        "dockerfile" | "docker" | "containerfile" => "dockerfile",
        "powershell" | "pwsh" | "ps1" => "powershell",
        "diff" | "patch" => "diff",
        _ => return None,
    })
}

fn kind_of(capture: &str) -> Kind {
    match capture.split('.').next().unwrap_or("") {
        "keyword" | "conditional" | "repeat" | "include" | "storageclass" | "operator" | "tag"
        | "exception" | "define" | "preproc" => Kind::Keyword,
        "string" | "character" => Kind::Str,
        "number" | "float" | "boolean" | "constant" | "type" | "attribute" | "label" => {
            Kind::Number
        }
        "comment" => Kind::Comment,
        _ => Kind::Plain,
    }
}

/// `code` as (text, kind) pieces, or `None` when there is no grammar for `tag` or it fails.
pub fn highlight(tag: &str, code: &str) -> Option<Vec<(String, Kind)>> {
    let lang = language(tag)?;
    let mut spans = HIGHLIGHTER
        .with(|h| h.borrow_mut().highlight_spans(lang, code))
        .ok()?;
    // Spans can overlap (a later pattern refines an earlier one): the later one wins.
    spans.sort_by_key(|s| s.pattern_index);
    let mut kinds = vec![Kind::Plain; code.len()];
    for s in &spans {
        let (a, b) = (s.start as usize, (s.end as usize).min(code.len()));
        if a < b {
            kinds[a..b].fill(kind_of(&s.capture));
        }
    }
    let mut out: Vec<(String, Kind)> = Vec::new();
    let mut start = 0;
    while start < code.len() {
        let kind = kinds[start];
        let mut end = start;
        while end < code.len() && kinds[end] == kind {
            end += 1;
        }
        // Span edges are on character boundaries; a grammar that disagrees ends here.
        out.push((code.get(start..end)?.to_owned(), kind));
        start = end;
    }
    Some(out)
}

/// The theme color of a kind of code (`None`: the text color).
pub fn color(kind: Kind) -> Option<crate::Color> {
    let t = theme();
    match kind {
        Kind::Plain => None,
        Kind::Keyword => Some(t.accent),
        Kind::Str => Some(t.success),
        Kind::Number => Some(t.warning),
        Kind::Comment => Some(t.text_muted),
    }
}

/// `code` as colored monospace spans for [`rich_text`](crate::rich_text), or `None` when there
/// is no grammar for `lang`.
pub fn spans(lang: &str, code: &str) -> Option<Vec<Span>> {
    Some(
        highlight(lang, code)?
            .into_iter()
            .map(|(piece, kind)| {
                let s = span(piece).code();
                match color(kind) {
                    Some(c) => s.color(c),
                    None => s,
                }
            })
            .collect(),
    )
}
