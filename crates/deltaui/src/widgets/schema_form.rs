//! A form built from a JSON Schema (feature `schema-form`): the value is a
//! [`serde_json::Value`] in a signal, the form edits it in place.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # const SCHEMA: &str = "{}";
//! # fn main() -> Result<(), Box<dyn std::error::Error>> { let _ = {
//! # let save = |value: serde_json::Value| {};
//! let schema: serde_json::Value = serde_json::from_str(SCHEMA)?;
//! let value = signal(serde_json::json!({}));
//! let errors = signal(Vec::new());
//! column((
//!     schema_form(schema.clone(), value).errors(errors),
//!     button("Save").on_click(move || save(value.get_untracked()))
//!         .disabled(move || !errors.get().is_empty()),
//! ))
//! # }; Ok(()) }
//! ```
//!
//! **Supported:** `object` with `properties` and `required` (nested as deep as you like), `array`
//! of one `items` schema (rows with Add and Remove, `minItems`/`maxItems`), `string`
//! (`minLength`, `maxLength`, `format: "textarea"` for a multi-line field), `number` and `integer`
//! (`minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`, `multipleOf`), `boolean`,
//! `enum` and `const` (a dropdown), `oneOf`/`anyOf` (a dropdown of the variants, titled by
//! `title`, with the chosen variant's fields below), local `$ref` (`#/$defs/..`,
//! `#/definitions/..`), `title`, `description`, `default`. Anything else (tuple arrays, objects
//! without `properties`, `pattern`, `format` checks) is edited as JSON text or not checked.
//!
//! Errors show under a field once the user has left it, for all fields after
//! [`Form::submit`](crate::Form::submit) on the form given with [`SchemaFormView::form`].
//! [`validate_schema`] runs the same checks without a widget.

use std::rc::Rc;

use deltaui_reactive::{Effect, Memo, Signal, untrack};
use serde_json::{Map, Value};

use crate::control::dynamic;
use crate::view::{AnyView, Element, View, ViewExt};
use crate::widgets::{
    DropdownOption, Form, button, checkbox, column, dropdown, field, row, text, text_area,
    text_input,
};

// --- MARK: Paths

/// One step into a JSON value.
#[derive(Clone, Debug, PartialEq)]
enum Seg {
    Key(String),
    Index(usize),
}

fn pointer(path: &[Seg]) -> String {
    path.iter()
        .map(|s| match s {
            Seg::Key(k) => format!("/{k}"),
            Seg::Index(i) => format!("/{i}"),
        })
        .collect()
}

fn get<'a>(v: &'a Value, path: &[Seg]) -> Option<&'a Value> {
    let mut cur = v;
    for seg in path {
        cur = match seg {
            Seg::Key(k) => cur.get(k)?,
            Seg::Index(i) => cur.get(*i)?,
        };
    }
    Some(cur)
}

fn set(v: &mut Value, path: &[Seg], new: Value) {
    let mut cur = v;
    for seg in path {
        cur = match seg {
            Seg::Key(k) => {
                if !cur.is_object() {
                    *cur = Value::Object(Map::new());
                }
                cur.as_object_mut()
                    .expect("made an object")
                    .entry(k.clone())
                    .or_insert(Value::Null)
            }
            Seg::Index(i) => {
                if !cur.is_array() {
                    *cur = Value::Array(Vec::new());
                }
                let list = cur.as_array_mut().expect("made an array");
                if list.len() <= *i {
                    list.resize(*i + 1, Value::Null);
                }
                &mut list[*i]
            }
        };
    }
    *cur = new;
}

fn remove(v: &mut Value, path: &[Seg]) {
    let Some((last, parent)) = path.split_last() else {
        return;
    };
    let mut cur = v;
    for seg in parent {
        let next = match seg {
            Seg::Key(k) => cur.get_mut(k),
            Seg::Index(i) => cur.get_mut(*i),
        };
        match next {
            Some(n) => cur = n,
            None => return,
        }
    }
    match (last, cur) {
        (Seg::Key(k), Value::Object(map)) => {
            map.remove(k);
        }
        (Seg::Index(i), Value::Array(list)) if *i < list.len() => {
            list.remove(*i);
        }
        _ => {}
    }
}

// --- MARK: Schemas

/// Follows `$ref` (local pointers only) and merges `allOf` into one schema.
fn resolve(root: &Value, schema: &Value) -> Value {
    let mut cur = schema.clone();
    for _ in 0..16 {
        let Some(target) = cur.get("$ref").and_then(Value::as_str) else {
            break;
        };
        let Some(pointer) = target.strip_prefix('#') else {
            break;
        };
        let Some(found) = root.pointer(pointer) else {
            break;
        };
        // Keywords next to `$ref` (a title) win over the target's.
        let mut merged = found.clone();
        if let (Some(m), Some(c)) = (merged.as_object_mut(), cur.as_object()) {
            for (k, v) in c.iter().filter(|(k, _)| *k != "$ref") {
                m.insert(k.clone(), v.clone());
            }
        }
        cur = merged;
    }
    if let Some(parts) = cur.get("allOf").and_then(Value::as_array).cloned() {
        let mut merged = cur.as_object().cloned().unwrap_or_default();
        merged.remove("allOf");
        for part in parts {
            let part = resolve(root, &part);
            let Some(obj) = part.as_object() else {
                continue;
            };
            for (k, v) in obj {
                match (merged.get_mut(k), v) {
                    (Some(Value::Object(a)), Value::Object(b)) => {
                        for (k, v) in b {
                            a.insert(k.clone(), v.clone());
                        }
                    }
                    (Some(Value::Array(a)), Value::Array(b)) => a.extend(b.clone()),
                    _ => {
                        merged.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        cur = Value::Object(merged);
    }
    cur
}

/// The schema's type: `object`, `array`, `string`, `number`, `integer`, `boolean` or `null`.
fn type_of(schema: &Value) -> &'static str {
    let named = match schema.get("type") {
        Some(Value::String(t)) => Some(t.as_str()),
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).find(|t| *t != "null"),
        _ => None,
    };
    match named {
        Some("object") => "object",
        Some("array") => "array",
        Some("string") => "string",
        Some("number") => "number",
        Some("integer") => "integer",
        Some("boolean") => "boolean",
        Some("null") => "null",
        _ if schema.get("properties").is_some() => "object",
        _ if schema.get("items").is_some() => "array",
        _ => "",
    }
}

/// The value a new item or object starts with.
pub fn default_for_schema(root: &Value, schema: &Value) -> Value {
    let schema = resolve(root, schema);
    if let Some(d) = schema.get("default") {
        return d.clone();
    }
    if let Some(c) = schema.get("const") {
        return c.clone();
    }
    match type_of(&schema) {
        "object" => {
            let mut map = Map::new();
            let required: Vec<&str> = schema
                .get("required")
                .and_then(Value::as_array)
                .map(|r| r.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            if let Some(props) = schema.get("properties").and_then(Value::as_object) {
                for (key, sub) in props {
                    let sub = resolve(root, sub);
                    if required.contains(&key.as_str()) || sub.get("default").is_some() {
                        map.insert(key.clone(), default_for_schema(root, &sub));
                    }
                }
            }
            Value::Object(map)
        }
        "array" => Value::Array(Vec::new()),
        "string" => Value::String(String::new()),
        "boolean" => Value::Bool(false),
        "integer" | "number" => Value::from(0),
        _ => Value::Null,
    }
}

// --- MARK: Validation

/// A problem [`validate_schema`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaError {
    /// Where, as a JSON pointer (`/address/street`; empty for the whole value).
    pub path: String,
    /// What is wrong, ready to show.
    pub message: String,
}

/// Checks `value` against `schema` (the keywords listed in the module docs). The
/// message of a missing required property is `"Required"`.
pub fn validate_schema(schema: &Value, value: &Value) -> Vec<SchemaError> {
    let mut errors = Vec::new();
    check(schema, schema, value, &mut Vec::new(), &mut errors);
    errors
}

fn fail(errors: &mut Vec<SchemaError>, path: &[Seg], message: impl Into<String>) {
    errors.push(SchemaError {
        path: pointer(path),
        message: message.into(),
    });
}

fn check(
    root: &Value,
    schema: &Value,
    value: &Value,
    path: &mut Vec<Seg>,
    errors: &mut Vec<SchemaError>,
) {
    let schema = resolve(root, schema);
    if let Some(options) = schema.get("enum").and_then(Value::as_array)
        && !options.contains(value)
    {
        fail(errors, path, "Pick one of the options");
        return;
    }
    if let Some(c) = schema.get("const")
        && c != value
    {
        fail(errors, path, format!("Must be {c}"));
        return;
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(branches) = schema.get(key).and_then(Value::as_array) {
            let matching = branches
                .iter()
                .filter(|b| {
                    let mut sub = Vec::new();
                    check(root, b, value, &mut path.clone(), &mut sub);
                    sub.is_empty()
                })
                .count();
            let ok = if key == "oneOf" {
                matching == 1
            } else {
                matching >= 1
            };
            if !ok {
                fail(errors, path, "Doesn't match any of the options");
                return;
            }
        }
    }
    match (type_of(&schema), value) {
        ("object", Value::Object(map)) => {
            if let Some(required) = schema.get("required").and_then(Value::as_array) {
                for key in required.iter().filter_map(Value::as_str) {
                    if !map.contains_key(key) {
                        path.push(Seg::Key(key.to_string()));
                        fail(errors, path, "Required");
                        path.pop();
                    }
                }
            }
            if let Some(props) = schema.get("properties").and_then(Value::as_object) {
                for (key, sub) in props {
                    if let Some(v) = map.get(key) {
                        path.push(Seg::Key(key.clone()));
                        check(root, sub, v, path, errors);
                        path.pop();
                    }
                }
            }
        }
        ("array", Value::Array(list)) => {
            if let Some(min) = schema.get("minItems").and_then(Value::as_u64)
                && (list.len() as u64) < min
            {
                fail(errors, path, format!("At least {min} items"));
            }
            if let Some(max) = schema.get("maxItems").and_then(Value::as_u64)
                && (list.len() as u64) > max
            {
                fail(errors, path, format!("At most {max} items"));
            }
            if schema.get("uniqueItems") == Some(&Value::Bool(true))
                && list.iter().enumerate().any(|(i, a)| list[..i].contains(a))
            {
                fail(errors, path, "Items must be different");
            }
            if let Some(items) = schema.get("items").filter(|i| i.is_object()) {
                for (i, v) in list.iter().enumerate() {
                    path.push(Seg::Index(i));
                    check(root, items, v, path, errors);
                    path.pop();
                }
            }
        }
        ("string", Value::String(s)) => {
            let len = s.chars().count() as u64;
            if let Some(min) = schema.get("minLength").and_then(Value::as_u64)
                && len < min
            {
                fail(errors, path, format!("At least {min} characters"));
            }
            if let Some(max) = schema.get("maxLength").and_then(Value::as_u64)
                && len > max
            {
                fail(errors, path, format!("At most {max} characters"));
            }
        }
        (kind @ ("number" | "integer"), Value::Number(n)) => {
            let x = n.as_f64().unwrap_or(0.0);
            if kind == "integer" && n.as_f64().is_some_and(|f| f.fract() != 0.0) {
                fail(errors, path, "Must be a whole number");
            }
            let bound = |key: &str| schema.get(key).and_then(Value::as_f64);
            if let Some(min) = bound("minimum")
                && x < min
            {
                fail(errors, path, format!("At least {min}"));
            }
            if let Some(max) = bound("maximum")
                && x > max
            {
                fail(errors, path, format!("At most {max}"));
            }
            if let Some(min) = bound("exclusiveMinimum")
                && x <= min
            {
                fail(errors, path, format!("More than {min}"));
            }
            if let Some(max) = bound("exclusiveMaximum")
                && x >= max
            {
                fail(errors, path, format!("Less than {max}"));
            }
            if let Some(step) = bound("multipleOf")
                && step > 0.0
                && ((x / step).round() * step - x).abs() > 1e-9 * x.abs().max(1.0)
            {
                fail(errors, path, format!("A multiple of {step}"));
            }
        }
        ("boolean", Value::Bool(_)) | ("null", Value::Null) | ("", _) => {}
        (kind, _) => {
            let nullable = schema
                .get("type")
                .and_then(Value::as_array)
                .is_some_and(|t| t.iter().any(|t| t == "null"));
            if !(nullable && value.is_null()) {
                fail(errors, path, format!("Expected {kind}"));
            }
        }
    }
}

// --- MARK: The widget

struct Ctx {
    root: Value,
    doc: Signal<Value>,
    errors: Memo<Vec<SchemaError>>,
    form: Form,
}

/// A form for a JSON Schema; see [`schema_form`].
pub struct SchemaFormView {
    schema: Value,
    value: Signal<Value>,
    errors: Option<Signal<Vec<SchemaError>>>,
    form: Option<Form>,
    mods: crate::view::Mods,
}

/// A form that edits `value` according to `schema`. If `value` is `null` it becomes the
/// schema's default (an object with the required properties).
pub fn schema_form(schema: Value, value: Signal<Value>) -> SchemaFormView {
    SchemaFormView {
        mods: Default::default(),
        schema,
        value,
        errors: None,
        form: None,
    }
}

impl SchemaFormView {
    /// Keeps `errors` up to date with everything wrong in the value (also in fields the user
    /// has not touched yet), e.g. to disable a Save button.
    pub fn errors(mut self, errors: Signal<Vec<SchemaError>>) -> Self {
        self.errors = Some(errors);
        self
    }

    /// The [`Form`] the fields register their checks with, so `form.submit()` shows every error.
    pub fn form(mut self, form: Form) -> Self {
        self.form = Some(form);
        self
    }
}

impl crate::view::Widget for SchemaFormView {
    fn build_node(self) -> Element {
        let SchemaFormView {
            mods: _,
            schema,
            value,
            errors,
            form,
        } = self;
        let root = schema.clone();
        if value.with_untracked(Value::is_null) {
            value.set(default_for_schema(&root, &schema));
        }
        let checked_root = root.clone();
        let all_errors = Memo::new(move || value.with(|v| validate_schema(&checked_root, v)));
        if let Some(out) = errors {
            Effect::new(move || out.set(all_errors.get()));
        }
        let ctx = Rc::new(Ctx {
            root,
            doc: value,
            errors: all_errors,
            form: form.unwrap_or_default(),
        });
        node(&ctx, &schema, Vec::new(), None, false).build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget SchemaFormView);

/// What the user sees for the property `key`: its title, else the key.
fn title_of(schema: &Value, fallback: &str) -> String {
    schema
        .get("title")
        .and_then(Value::as_str)
        .map_or_else(|| fallback.to_string(), str::to_string)
}

/// The form for the value at `path`. `label` is `None` for the root and array items.
fn node(
    ctx: &Rc<Ctx>,
    schema: &Value,
    path: Vec<Seg>,
    label: Option<String>,
    required: bool,
) -> AnyView {
    let schema = resolve(&ctx.root, schema);
    let body = body(ctx, &schema, &path, required);
    let Some(label) = label else {
        return body;
    };
    // Objects and arrays carry their own frame; scalars get label, help and error.
    let mut framed = field(label, body);
    if required {
        framed = framed.required();
    }
    if let Some(help) = schema.get("description").and_then(Value::as_str) {
        framed = framed.help(help.to_string());
    }
    let (c, p) = (ctx.clone(), pointer(&path));
    framed
        .validate(&ctx.form, move || {
            c.errors.with(
                |e| match e.iter().find(|x| x.path == p && x.message != "Required") {
                    Some(err) => Err(err.message.clone()),
                    None => Ok(()),
                },
            )
        })
        .into_any()
}

fn body(ctx: &Rc<Ctx>, schema: &Value, path: &[Seg], required: bool) -> AnyView {
    if let Some(branches) = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array)
        && !branches.is_empty()
    {
        return variants(ctx, schema, branches, path, required);
    }
    if let Some(options) = schema.get("enum").and_then(Value::as_array) {
        let labelled: Vec<(Value, String)> =
            options.iter().map(|v| (v.clone(), plain(v))).collect();
        return choice(ctx, path, labelled, required);
    }
    if let Some(c) = schema.get("const") {
        return choice(ctx, path, vec![(c.clone(), plain(c))], required);
    }
    match type_of(schema) {
        "object" if schema.get("properties").is_some() => object(ctx, schema, path),
        "array" if schema.get("items").is_some_and(Value::is_object) => array(ctx, schema, path),
        "string" => {
            let multi = schema.get("format").and_then(Value::as_str) == Some("textarea");
            let draft = bound_text(
                ctx,
                path,
                |v| v.as_str().map(str::to_string),
                |s| Some(Value::String(s.to_string())),
                |a, b| a == b,
                required.then(|| Value::String(String::new())),
            );
            if multi {
                text_area(draft).into_any()
            } else {
                text_input(draft).into_any()
            }
        }
        kind @ ("number" | "integer") => {
            let whole = kind == "integer";
            let draft = bound_text(
                ctx,
                path,
                |v| v.as_number().map(ToString::to_string),
                move |s| {
                    if whole {
                        s.trim().parse::<i64>().ok().map(Value::from)
                    } else {
                        s.trim()
                            .parse::<f64>()
                            .ok()
                            .and_then(|f| serde_json::Number::from_f64(f).map(Value::Number))
                    }
                },
                |a, b| match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                    (Ok(x), Ok(y)) => x == y,
                    _ => a == b,
                },
                None,
            );
            text_input(draft).into_any()
        }
        "boolean" => {
            let flag = Signal::new(
                ctx.doc
                    .with_untracked(|d| get(d, path).and_then(Value::as_bool))
                    .unwrap_or(false),
            );
            let (doc, p) = (ctx.doc, path.to_vec());
            let to_doc = p.clone();
            Effect::new(move || {
                let now = doc
                    .with(|d| get(d, &p).and_then(Value::as_bool))
                    .unwrap_or(false);
                untrack(|| flag.set_if_changed(now));
            });
            let mut first = true;
            Effect::new(move || {
                let now = flag.get();
                if std::mem::take(&mut first) {
                    return;
                }
                untrack(|| {
                    if doc.with_untracked(|d| get(d, &to_doc).and_then(Value::as_bool)) != Some(now)
                    {
                        doc.update(|d| set(d, &to_doc, Value::Bool(now)));
                    }
                });
            });
            checkbox(flag, "").into_any()
        }
        _ => json_text(ctx, path),
    }
}

fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// A text signal that mirrors the value at `path` both ways. `to_text` reads the value,
/// `from_text` parses what was typed (`None`: leave the value alone, the text is not valid yet);
/// an empty text removes the property, unless `when_empty` gives the value to store instead.
fn bound_text(
    ctx: &Rc<Ctx>,
    path: &[Seg],
    to_text: impl Fn(&Value) -> Option<String> + Clone + 'static,
    from_text: impl Fn(&str) -> Option<Value> + 'static,
    same: impl Fn(&str, &str) -> bool + 'static,
    when_empty: Option<Value>,
) -> Signal<String> {
    let doc = ctx.doc;
    let draft = Signal::new(
        doc.with_untracked(|d| get(d, path).and_then(&to_text))
            .unwrap_or_default(),
    );
    let (read_path, write_path) = (path.to_vec(), path.to_vec());
    let read = to_text.clone();
    Effect::new(move || {
        let now = doc
            .with(|d| get(d, &read_path).and_then(&read))
            .unwrap_or_default();
        untrack(|| {
            if !draft.with_untracked(|d| same(d, &now)) {
                draft.set(now);
            }
        });
    });
    let mut first = true;
    Effect::new(move || {
        let typed = draft.get();
        if std::mem::take(&mut first) {
            return;
        }
        untrack(|| {
            let current = doc.with_untracked(|d| get(d, &write_path).cloned());
            if typed.is_empty() {
                match &when_empty {
                    Some(v) if current.as_ref() != Some(v) => {
                        doc.update(|d| set(d, &write_path, v.clone()));
                    }
                    None if current.is_some() => doc.update(|d| remove(d, &write_path)),
                    _ => {}
                }
            } else if let Some(v) = from_text(&typed)
                && current.as_ref() != Some(&v)
            {
                doc.update(|d| set(d, &write_path, v));
            }
        });
    });
    draft
}

/// Anything the form can't draw: the JSON itself, as text.
fn json_text(ctx: &Rc<Ctx>, path: &[Seg]) -> AnyView {
    let draft = bound_text(
        ctx,
        path,
        |v| serde_json::to_string_pretty(v).ok(),
        |s| serde_json::from_str(s).ok(),
        |a, b| match (
            serde_json::from_str::<Value>(a),
            serde_json::from_str::<Value>(b),
        ) {
            (Ok(x), Ok(y)) => x == y,
            _ => a == b,
        },
        None,
    );
    text_area(draft).into_any()
}

/// A dropdown over fixed values.
fn choice(ctx: &Rc<Ctx>, path: &[Seg], options: Vec<(Value, String)>, required: bool) -> AnyView {
    let doc = ctx.doc;
    let labels: Vec<String> = options.iter().map(|(_, l)| l.clone()).collect();
    let label_of = {
        let options = options.clone();
        move |v: Option<&Value>| {
            v.and_then(|v| options.iter().find(|(o, _)| o == v))
                .map(|(_, l)| l.clone())
                .unwrap_or_default()
        }
    };
    let selected = Signal::new(doc.with_untracked(|d| label_of(get(d, path))));
    let read_path = path.to_vec();
    let read_label = label_of.clone();
    Effect::new(move || {
        let now = doc.with(|d| read_label(get(d, &read_path)));
        untrack(|| selected.set_if_changed(now));
    });
    let write_path = path.to_vec();
    let mut first = true;
    Effect::new(move || {
        let label = selected.get();
        if std::mem::take(&mut first) {
            return;
        }
        untrack(|| {
            let Some((value, _)) = options.iter().find(|(_, l)| *l == label) else {
                return;
            };
            if doc
                .with_untracked(|d| get(d, &write_path).cloned())
                .as_ref()
                != Some(value)
            {
                doc.update(|d| set(d, &write_path, value.clone()));
            }
        });
    });
    let _ = required;
    dropdown(
        selected,
        labels
            .into_iter()
            .map(|l| DropdownOption::new(l.clone(), l))
            .collect::<Vec<_>>(),
    )
    .into_any()
}

/// `oneOf`/`anyOf`: a dropdown of the variants and the chosen one's form below it. Variants
/// that are only a `const` make a plain dropdown of values.
fn variants(
    ctx: &Rc<Ctx>,
    schema: &Value,
    branches: &[Value],
    path: &[Seg],
    required: bool,
) -> AnyView {
    let branches: Vec<Value> = branches.iter().map(|b| resolve(&ctx.root, b)).collect();
    if branches.iter().all(|b| b.get("const").is_some()) {
        let options = branches
            .iter()
            .map(|b| {
                let c = b["const"].clone();
                let label = b
                    .get("title")
                    .and_then(Value::as_str)
                    .map_or_else(|| plain(&c), str::to_string);
                (c, label)
            })
            .collect();
        return choice(ctx, path, options, required);
    }
    let names: Vec<String> = branches
        .iter()
        .enumerate()
        .map(|(i, b)| title_of(b, &format!("Option {}", i + 1)))
        .collect();
    let doc = ctx.doc;
    // The variant the value fits now, else the first.
    let current = doc.with_untracked(|d| {
        get(d, path).and_then(|v| {
            branches.iter().position(|b| {
                let mut found = Vec::new();
                check(&ctx.root, b, v, &mut Vec::new(), &mut found);
                found.is_empty()
            })
        })
    });
    let chosen = Signal::new(names[current.unwrap_or(0)].clone());
    let mut first = true;
    let (root, write_path, write_names, write_branches) = (
        ctx.root.clone(),
        path.to_vec(),
        names.clone(),
        branches.clone(),
    );
    Effect::new(move || {
        let name = chosen.get();
        if std::mem::take(&mut first) {
            return;
        }
        untrack(|| {
            if let Some(i) = write_names.iter().position(|n| *n == name) {
                let fresh = default_for_schema(&root, &write_branches[i]);
                doc.update(|d| set(d, &write_path, fresh));
            }
        });
    });
    let picker = dropdown(
        chosen,
        names
            .iter()
            .map(|n| DropdownOption::new(n.clone(), n.clone()))
            .collect::<Vec<_>>(),
    );
    let (ctx2, path2, lookup) = (ctx.clone(), path.to_vec(), names);
    let _ = schema;
    let variant_form = dynamic(
        move || chosen.get(),
        move |name: String| match lookup.iter().position(|n| *n == name) {
            Some(i) => body_or_object(&ctx2, &branches[i], &path2, required),
            None => column(Vec::<AnyView>::new()).into_any(),
        },
    );
    column((picker, variant_form))
        .style(|s| s.gap(8.0).fill_width())
        .into_any()
}

fn body_or_object(ctx: &Rc<Ctx>, schema: &Value, path: &[Seg], required: bool) -> AnyView {
    body(ctx, schema, path, required)
}

fn object(ctx: &Rc<Ctx>, schema: &Value, path: &[Seg]) -> AnyView {
    let required: Vec<String> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|r| {
            r.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let props = schema
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut rows: Vec<AnyView> = Vec::new();
    for (key, sub) in &props {
        let sub_path: Vec<Seg> = path
            .iter()
            .cloned()
            .chain([Seg::Key(key.clone())])
            .collect();
        let resolved = resolve(&ctx.root, sub);
        let title = title_of(&resolved, key);
        let is_required = required.contains(key);
        let nested = matches!(type_of(&resolved), "object" | "array")
            && resolved.get("oneOf").is_none()
            && resolved.get("anyOf").is_none()
            && resolved.get("enum").is_none();
        if nested {
            rows.push(group(ctx, &resolved, sub_path, title, is_required));
        } else {
            rows.push(node(ctx, &resolved, sub_path, Some(title), is_required));
        }
    }
    column(rows).style(|s| s.gap(14.0).fill_width()).into_any()
}

/// A nested object or an array: a heading, its help and the content in a frame.
fn group(ctx: &Rc<Ctx>, schema: &Value, path: Vec<Seg>, title: String, required: bool) -> AnyView {
    let content = body(ctx, schema, &path, required);
    let head = text(if required {
        format!("{title} *")
    } else {
        title
    })
    .bold();
    let mut parts: Vec<AnyView> = vec![head.into_any()];
    if let Some(help) = schema.get("description").and_then(Value::as_str) {
        parts.push(
            text(help.to_string())
                .font_small()
                .wrap()
                .style(|s| s.color(crate::theme::theme().text_muted))
                .into_any(),
        );
    }
    parts.push(content);
    let (c, p) = (ctx.clone(), pointer(&path));
    // An error on the whole array (too few items) shows under it.
    parts.push(
        text(move || {
            c.errors.with(|e| {
                e.iter()
                    .find(|x| x.path == p && x.message != "Required")
                    .map(|x| x.message.clone())
                    .unwrap_or_default()
            })
        })
        .font_small()
        .wrap()
        .style(|s| s.color(crate::theme::theme().danger))
        .into_any(),
    );
    column(parts)
        .style(|s| {
            let t = crate::theme::theme();
            s.gap(8.0)
                .padding(12.0)
                .rounded()
                .border(crate::theme::border_width(), t.border)
        })
        .into_any()
}

fn array(ctx: &Rc<Ctx>, schema: &Value, path: &[Seg]) -> AnyView {
    let items = schema.get("items").cloned().unwrap_or(Value::Null);
    let max = schema.get("maxItems").and_then(Value::as_u64);
    let doc = ctx.doc;
    let len = {
        let p = path.to_vec();
        move || doc.with(|d| get(d, &p).and_then(Value::as_array).map_or(0, Vec::len))
    };
    let (rows_ctx, rows_path, rows_items) = (ctx.clone(), path.to_vec(), items.clone());
    let rows = dynamic(len.clone(), move |n: usize| {
        let rows: Vec<AnyView> = (0..n)
            .map(|i| {
                let item_path: Vec<Seg> =
                    rows_path.iter().cloned().chain([Seg::Index(i)]).collect();
                let remove_path = rows_path.clone();
                row((
                    node(&rows_ctx, &rows_items, item_path, None, false).into_any(),
                    button("Remove").on_click(move || {
                        rows_ctx_doc(doc, &remove_path, i);
                    }),
                ))
                .style(|s| s.gap(8.0))
                .into_any()
            })
            .collect();
        column(rows).style(|s| s.gap(8.0).fill_width()).into_any()
    });
    let (add_ctx, add_path) = (ctx.clone(), path.to_vec());
    let at_max = move || max.is_some_and(|m| len() as u64 >= m);
    let add = button("Add").on_click(move || {
        let fresh = default_for_schema(&add_ctx.root, &items);
        add_ctx.doc.update(|d| {
            let mut list = get(d, &add_path)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            list.push(fresh);
            set(d, &add_path, Value::Array(list));
        });
    });
    column((rows, add.disabled(at_max)))
        .style(|s| s.gap(8.0))
        .into_any()
}

fn rows_ctx_doc(doc: Signal<Value>, list: &[Seg], index: usize) {
    doc.update(|d| {
        let mut at = list.to_vec();
        at.push(Seg::Index(index));
        remove(d, &at);
    });
}
