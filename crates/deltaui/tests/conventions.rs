//! Checks the API conventions of `docs/conventions.md` on the widget sources: every public
//! constructor returns a builder view, inputs take bindings, callbacks are `FnMut`.

use std::path::Path;

fn sources() -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                out.push((path.display().to_string(), text));
            }
        }
    }
    let mut out = Vec::new();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    walk(&src.join("widgets"), &mut out);
    for file in ["window.rs", "control.rs"] {
        let path = src.join(file);
        out.push((
            path.display().to_string(),
            std::fs::read_to_string(&path).unwrap(),
        ));
    }
    out
}

/// The signature of every `pub fn` (up to its body), with the file and the name.
fn public_fns() -> Vec<(String, String, String)> {
    let mut fns = Vec::new();
    for (file, text) in sources() {
        let mut rest = text.as_str();
        while let Some(i) = rest.find("pub fn ") {
            let after = &rest[i + 7..];
            let name: String = after
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let end = after.find('{').unwrap_or(after.len());
            fns.push((file.clone(), name, after[..end].to_string()));
            rest = &after[end..];
        }
    }
    fns
}

#[test]
fn constructors_return_builder_views() {
    assert!(public_fns().len() > 300, "the parser finds the functions");
    let offenders: Vec<_> = public_fns()
        .into_iter()
        .filter(|(_, _, sig)| {
            // The return type, without a `where` clause or a path (`crate::view::Element`).
            let ret = sig.rsplit("->").next().unwrap_or("");
            let ret = ret.split("where").next().unwrap_or("").trim();
            let ret = ret.rsplit("::").next().unwrap_or("").trim();
            !sig.contains("self") && ret == "Element"
        })
        .map(|(file, name, _)| format!("{name} ({file})"))
        .collect();
    assert!(
        offenders.is_empty(),
        "constructors returning an Element: {offenders:?}"
    );
}

#[test]
fn callbacks_are_fn_mut() {
    let offenders: Vec<_> = public_fns()
        .into_iter()
        .filter(|(_, name, sig)| {
            name.starts_with("on_") && sig.contains("impl Fn(") && !sig.contains("-> V")
        })
        .map(|(file, name, _)| format!("{name} ({file})"))
        .collect();
    assert!(offenders.is_empty(), "Fn callbacks: {offenders:?}");
}

#[test]
fn inputs_take_bindings() {
    const INPUTS: &[&str] = &[
        "text_input",
        "text_area",
        "password_input",
        "search_field",
        "combobox",
        "checkbox",
        "switch",
        "slider",
        "range_slider",
        "radio_group",
        "segmented",
        "multi_select",
        "dropdown",
        "number_input",
        "time_input",
        "calendar",
        "date_picker",
        "color_picker",
        "tag_input",
        "pagination",
        "stepper",
    ];
    let fns = public_fns();
    for input in INPUTS {
        let (_, _, sig) = fns
            .iter()
            .find(|(_, name, sig)| name == input && !sig.contains("self"))
            .unwrap_or_else(|| panic!("{input} not found"));
        assert!(
            sig.contains("Binding<") && !sig.contains("Signal<"),
            "{input} doesn't take a Binding: {sig}"
        );
    }
}

/// API-08: doc examples are compiled (`no_run` where they would open a window), never
/// `ignore`d, so they can't drift from the API.
#[test]
fn doc_examples_are_compiled() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut offenders = Vec::new();
    for krate in ["deltaui/src", "reactive/src", "macros/src"] {
        let mut stack = vec![root.join(krate)];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for (i, line) in text.lines().enumerate() {
                        let t = line.trim_start();
                        if (t.starts_with("///") || t.starts_with("//!")) && t.contains("```ignore")
                        {
                            offenders.push(format!("{}:{}", path.display(), i + 1));
                        }
                    }
                }
            }
        }
    }
    assert!(offenders.is_empty(), "ignored doc examples: {offenders:?}");
}
