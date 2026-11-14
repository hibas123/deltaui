//! Highlighting and the code blocks of `markdown`.
#![cfg(feature = "highlight")]

use deltaui::highlight::{self, Kind};
use deltaui::prelude::*;
use deltaui::testing::Harness;

const SAMPLES: &[(&str, &str)] = &[
    ("rust", "fn main() { let x = 1; // c\n println!(\"hi\"); }"),
    ("python", "def f(x):\n    return \"a\" + str(1)  # c"),
    (
        "javascript",
        "const x = 1; // c\nfunction f() { return \"a\"; }",
    ),
    (
        "typescript",
        "const x: number = 1; // c\ninterface A { b: string }",
    ),
    ("tsx", "const A = () => <div className=\"a\">{1}</div>;"),
    ("json", "{\"a\": 1, \"b\": \"c\", \"d\": true}"),
    ("bash", "if [ -f a ]; then echo \"x\"; fi # c"),
    ("html", "<div class=\"a\">text</div><!-- c -->"),
    ("css", "a { color: red; } /* c */"),
    ("yaml", "a: 1\nb: \"c\" # c\n"),
    ("toml", "[a]\nb = 1\nc = \"d\" # c\n"),
    ("c", "int main() { return 0; } // c"),
    ("cpp", "int main() { return 0; } // c\nclass A {};"),
    ("c#", "class A { int B() { return 1; } } // c"),
    ("java", "class A { int b() { return 1; } } // c"),
    ("go", "func main() { x := 1 } // c"),
    ("sql", "SELECT a, 1 FROM b WHERE c = 'd'; -- c"),
    ("dockerfile", "FROM rust:1\nRUN echo \"x\" # c"),
    (
        "powershell",
        "function F { param($a) Write-Host \"x\" } # c",
    ),
    ("diff", "--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new\n"),
];

#[test]
fn every_bundled_language_highlights() {
    for (lang, code) in SAMPLES {
        let pieces =
            highlight::highlight(lang, code).unwrap_or_else(|| panic!("no grammar for {lang}"));
        let text: String = pieces.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(&text, code, "{lang}: the pieces are the whole code");
        assert!(
            pieces.iter().any(|(_, k)| *k != Kind::Plain),
            "{lang}: nothing was colored"
        );
    }
    assert!(highlight::highlight("brainfuck", "+-").is_none());
    assert!(highlight::highlight("", "x").is_none());
}

#[test]
fn csharp_has_several_names() {
    for tag in ["c#", "cs", "csharp", "c-sharp", "CSharp"] {
        assert_eq!(highlight::language(tag), Some("c-sharp"), "{tag}");
    }
}

#[test]
fn markdown_draws_highlighted_code_and_a_streaming_fence() {
    let mut h = Harness::with_size(480, 320, || {
        column((
            markdown("Text\n\n```rust\nfn main() {}\n```\n\nAfter"),
            // The answer is still streaming: the fence is not closed.
            markdown("Intro\n\n```python\nprint(1)"),
        ))
    });
    h.pump();
    assert!(h.find_text("fn").is_some() || h.find_text("fn main() {}").is_some());
    assert!(h.find_text("After").is_some());
    assert!(h.find_text("print").is_some() || h.find_text("print(1)").is_some());
}

#[test]
fn a_code_block_hook_draws_the_blocks() {
    let mut h = Harness::with_size(480, 320, || {
        markdown("```rust extra words\nlet a = 1;\n```\n\n    indented\n")
            .code_block(|lang, code| text(format!("[{lang}] {code}")))
    });
    h.pump();
    assert!(h.find_text("[rust] let a = 1;").is_some());
    assert!(h.find_text("[] indented").is_some());
}
