#!/usr/bin/env python3
"""Rewrites Rust sources for deltaui 0.1 (see docs/migration-0.1.md).

    scripts/migrate-0.1.py [--dry-run] PATH...

PATH is a file or a directory (searched for *.rs, skipping `target/`). The rewrites are the
mechanical ones of the migration guide:

- style states: `s.hovered(|s| ..)` -> `s.when_hovered(|s| ..)`, the same for `focused`,
  `pressed` and `disabled` (only calls whose argument is a closure taking a parameter, so
  `view.disabled(|| ..)` stays);
- `.disabled(|| true)` / `.disabled(|| false)` -> `.disabled(true)` / `.disabled(false)`;
- variants: `icon_sized(i, n)` -> `icon(i).size(n)`, `icon_dynamic` -> `icon`, `svg_dynamic`
  -> `svg`, `dropdown_dynamic` -> `dropdown`, `tag_input_with(t, f)` ->
  `tag_input(t).suggestions(f)`, `selectable_markdown(g, s)` -> `markdown(s).selectable(g)`,
  `selectable_rich_text(g, s)` -> `rich_text(s).selectable(g)`;
- `select(i, labels)` -> `dropdown(i, DropdownOption::indexed(labels))` (in files without an
  `fn select` of their own);
- `.on_toggle(` -> `.on_change(` (the checkbox);
- `Styled<` -> `Modified<`;
- the node tree, input dispatch and text shaping: `deltaui::with_tree` and the other names that
  moved become `deltaui::low_level::..`, also inside `use deltaui::{..}` lists.

What it can't decide is printed as a hint with the file and line: `notify(..)` used as a
`bool`, functions declared `-> Element` that return a widget, `text_input(..).on_change` closures
with an explicit `&str` parameter.
"""

import re
import sys
from pathlib import Path

# Names of deltaui::{input, text, tree} that stayed at the crate root.
ROOT_KEEPS = {
    "Cursor", "focus", "focus_when_mounted", "FontData", "Overflow", "TextAlign", "family_name",
    "mark_default", "mark_monospace", "register_font", "register_font_lazy",
    "register_symbol_fonts", "registered_fonts", "set_default_family", "set_monospace_family",
}
# Names that moved to deltaui::low_level.
LOW_LEVEL = {
    "A11yState", "add_layout_hook", "blur", "cancel_press", "commit_text", "Custom",
    "DefaultStyle", "DrawFn", "focused_node", "Fonts", "Handlers", "HandlersMut", "key", "KeyFn",
    "LayerBehavior", "LayerGroup", "MeasureFn", "PaintState", "Phase", "pinch", "pointer",
    "PointerEvent", "PointerFn", "preedit", "Ptr", "remove_layout_hook", "set_mods", "settle",
    "shape", "Spec", "Stats", "TextLeaf", "TextStyle", "Tree", "wheel", "WheelFn", "WinId",
    "with_fonts", "with_tree", "text", "tree", "input",
}
# `text` is also the label widget: only `deltaui::text::..` paths move, never `text(..)`.
MODULES = {"text", "tree", "input"}


def split_args(src, start):
    """Splits the call arguments starting after the `(` at `start`; returns (args, end)."""
    depth, i, args, cur = 0, start, [], start
    in_str = None
    while i < len(src):
        c = src[i]
        if in_str:
            if c == "\\":
                i += 2
                continue
            if c == in_str:
                in_str = None
        elif c == '"':
            in_str = c
        elif c in "([{":
            depth += 1
        elif c in ")]}":
            if depth == 0:
                args.append(src[cur:i])
                return args, i
            depth -= 1
        elif c == "," and depth == 0:
            args.append(src[cur:i])
            cur = i + 1
        i += 1
    return None, None


def rewrite_calls(src, name, make):
    """Replaces every free call `name(args)` with `make(args)` (None keeps it)."""
    out, pos = [], 0
    pattern = re.compile(r"(?<![\w.:])" + name + r"\s*\(")
    while True:
        m = pattern.search(src, pos)
        if not m:
            break
        args, end = split_args(src, m.end())
        if args is None:
            break
        args = [a.strip() for a in args if a.strip()]
        new = make(args)
        if new is None:
            out.append(src[pos:end + 1])
        else:
            out.append(src[pos:m.start()] + new)
        pos = end + 1
    out.append(src[pos:])
    return "".join(out)


def two(fmt):
    return lambda a: fmt.format(*a) if len(a) == 2 else None


def fix_use_lists(src):
    """`use deltaui::{a, with_tree, b};` -> `use deltaui::{a, b};` + `use deltaui::low_level::{with_tree};`."""

    def repl(m):
        indent, body = m.group(1), m.group(2)
        items = [i.strip() for i in body.replace("\n", " ").split(",") if i.strip()]
        keep, low = [], []
        for item in items:
            base = item.split(" as ")[0].split("::")[0].strip()
            if base in LOW_LEVEL and base not in ROOT_KEEPS and "{" not in item:
                if base in MODULES and "::" not in item:
                    keep.append(item)  # `use deltaui::{text}` is the label widget
                else:
                    low.append(item)
            else:
                keep.append(item)
        if not low:
            return m.group(0)
        lines = []
        if keep:
            lines.append(f"{indent}use deltaui::{{{', '.join(keep)}}};")
        lines.append(f"{indent}use deltaui::low_level::{{{', '.join(low)}}};")
        return "\n".join(lines)

    return re.sub(r"(?m)^([ \t]*)use deltaui::\{([^;]*?)\};", repl, src)


def fix_paths(src):
    names = "|".join(sorted(LOW_LEVEL - ROOT_KEEPS - MODULES, key=len, reverse=True))
    src = re.sub(r"\bdeltaui::(" + names + r")\b", r"deltaui::low_level::\1", src)
    # `deltaui::text::TextStyle` and the like: the modules themselves are private now.
    src = re.sub(r"\bdeltaui::(text|tree|input)::", r"deltaui::low_level::", src)
    return src


def qualified(src, name):
    """`name`, or `deltaui::name` where the file defines a function of that name itself."""
    return f"deltaui::{name}" if re.search(r"\bfn\s+" + name + r"\b", src) else name


# Deprecated functions and what replaces them in an import list.
REPLACED = {
    "icon_sized": "icon", "icon_dynamic": "icon", "svg_dynamic": "svg",
    "dropdown_dynamic": "dropdown", "tag_input_with": "tag_input", "select": "dropdown",
    "selectable_markdown": "markdown", "selectable_rich_text": "rich_text",
}


def collect_options(args, name="dropdown"):
    """`dropdown(v, iter.map(..))`: options are an array, a Vec or a closure; collect an iterator."""
    if len(args) != 2:
        return None
    opts = args[1]
    if re.match(r"^(move\s*)?\|", opts) or opts.startswith(("[", "vec!", "&[")) or "collect" in opts:
        return None
    # The outermost call must be an iterator adapter (`xs.iter().map(..)`, not `f(xs.iter())`).
    depth, last = 0, None
    for i, c in enumerate(opts):
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == "." and depth == 0:
            last = re.match(r"\.(\w+)", opts[i:])
    adapters = ("map", "filter", "filter_map", "iter", "into_iter", "cloned", "copied", "enumerate", "chain", "rev", "take", "skip")
    if not last or last.group(1) not in adapters:
        return None
    return None if not opts.endswith(")") else f"{name}({args[0]}, {opts}.collect::<Vec<_>>())"


def fix_imports(src):
    """Swaps deprecated names in `use deltaui::{..}` lists for their replacements once unused."""

    def repl(m):
        items = [i.strip() for i in m.group(2).replace("\n", " ").split(",") if i.strip()]
        out = []
        for item in items:
            new = REPLACED.get(item)
            if new and not re.search(r"(?<![\w:])" + item + r"\s*\(", src):
                item = new
            if item not in out:
                out.append(item)
        return f"{m.group(1)}use deltaui::{{{', '.join(out)}}};"

    return re.sub(r"(?m)^([ \t]*)use deltaui::\{([^;]*?)\};", repl, src)


def migrate(src):
    q = {n: qualified(src, n) for n in ("icon", "svg", "dropdown", "tag_input", "markdown", "rich_text")}
    for state in ("hovered", "focused", "pressed", "disabled"):
        src = re.sub(
            r"\.(" + state + r")\((\s*(?:move\s*)?\|\s*[A-Za-z_]\w*\s*(?::[^|]*)?\|)",
            r".when_\1(\2",
            src,
        )
    src = re.sub(r"\.disabled\(\s*(?:move\s*)?\|\|\s*(true|false)\s*\)", r".disabled(\1)", src)
    src = rewrite_calls(src, "icon_sized", two(q["icon"] + "({}).size({})"))
    src = rewrite_calls(src, "tag_input_with", two(q["tag_input"] + "({}).suggestions({})"))
    src = rewrite_calls(src, "selectable_markdown", two(q["markdown"] + "({1}).selectable({0})"))
    src = rewrite_calls(src, "selectable_rich_text", two(q["rich_text"] + "({1}).selectable({0})"))
    src = re.sub(r"(?<![\w.:])icon_dynamic\s*\(", q["icon"] + "(", src)
    src = re.sub(r"(?<![\w.:])svg_dynamic\s*\(", q["svg"] + "(", src)
    src = re.sub(r"(?<![\w.:])dropdown_dynamic\s*\(", q["dropdown"] + "(", src)
    if not re.search(r"\bfn\s+select\b", src):
        option = "DropdownOption" if "prelude::*" in src else "deltaui::DropdownOption"
        src = rewrite_calls(src, "select", two(q["dropdown"] + "({}, " + option + "::indexed({}))"))
    src = rewrite_calls(src, "dropdown", collect_options)
    src = rewrite_calls(src, "deltaui::dropdown", lambda a: collect_options(a, "deltaui::dropdown"))
    src = fix_imports(src)
    src = re.sub(r"\.on_toggle\(", ".on_change(", src)
    src = re.sub(r"\bStyled<", "Modified<", src)
    src = fix_use_lists(src)
    src = fix_paths(src)
    return src


HINTS = [
    (re.compile(r"\bif\s+!?\s*(?:deltaui::)?notify\("), "notify returns a Result: add `.is_ok()`"),
    (re.compile(r"->\s*(?:deltaui::)?Element\b"), "returns an Element: `-> impl View`, or `.build()` the widget"),
    (re.compile(r"on_change\(\s*(?:move\s*)?\|\s*\w+\s*:\s*&str"), "text fields' on_change gets a String"),
    (re.compile(r"\bBox::leak\("), "fonts take a Vec<u8>: the leak may be unnecessary"),
]


def files(paths):
    for p in map(Path, paths):
        if p.is_file():
            yield p
        else:
            for f in sorted(p.rglob("*.rs")):
                if "target" not in f.parts:
                    yield f


def main(argv):
    dry = "--dry-run" in argv
    paths = [a for a in argv if a != "--dry-run"]
    if not paths:
        print(__doc__)
        return 2
    changed = 0
    for f in files(paths):
        old = f.read_text()
        new = migrate(old)
        if new != old:
            changed += 1
            if not dry:
                f.write_text(new)
            print(f"{'would rewrite' if dry else 'rewrote'} {f}")
        for i, line in enumerate(new.splitlines(), 1):
            for pattern, hint in HINTS:
                if pattern.search(line):
                    print(f"  hint {f}:{i}: {hint}")
    print(f"{changed} file(s) {'to rewrite' if dry else 'rewritten'}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
