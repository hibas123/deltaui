//! An editable list of key/value rows (MIS-14).

use std::collections::HashMap;

use deltaui_reactive::{Effect, Signal, StoredValue, untrack};

use crate::control::for_each;
use crate::theme::theme;
use crate::view::{Element, View, ViewExt};
use crate::widgets::{DropdownOption, Icon, button, column, dropdown, icon, row, text, text_input};

/// What [`key_value_editor`] returns.
pub struct KeyValueEditor {
    rows: Signal<Vec<(String, String)>>,
    keys: Option<&'static [&'static str]>,
    headers: Option<(String, String)>,
    key_placeholder: String,
    value_placeholder: String,
    key_width: f64,
    mods: crate::view::Mods,
}

/// An editable table of key/value rows bound two-way to `rows`: a field (or a choice, see
/// [`keys`](KeyValueEditor::keys)) for the key, a field for the value, a remove button per row
/// and an add button below. Editing a row keeps its fields (and the focus); setting `rows` from
/// outside shows the new rows.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let names = signal(vec![("DNS".to_string(), "example.org".to_string())]);
/// key_value_editor(names)
///     .keys(&["DNS", "IP", "URI", "email"])
///     .headers("Type", "Value")
///     .value_placeholder("example.org")
/// # }; }
/// ```
pub fn key_value_editor(rows: Signal<Vec<(String, String)>>) -> KeyValueEditor {
    KeyValueEditor {
        rows,
        keys: None,
        headers: None,
        key_placeholder: String::new(),
        value_placeholder: String::new(),
        key_width: 150.0,
        mods: Default::default(),
    }
}

impl KeyValueEditor {
    /// The keys to choose from, as a dropdown instead of a field. A key a row already has that
    /// isn't in the list stays selectable for that row.
    pub fn keys(mut self, keys: &'static [&'static str]) -> Self {
        self.keys = Some(keys);
        self
    }

    /// Column titles above the rows.
    pub fn headers(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers = Some((key.into(), value.into()));
        self
    }

    /// The hint in an empty key field.
    pub fn key_placeholder(mut self, text: impl Into<String>) -> Self {
        self.key_placeholder = text.into();
        self
    }

    /// The hint in an empty value field.
    pub fn value_placeholder(mut self, text: impl Into<String>) -> Self {
        self.value_placeholder = text.into();
        self
    }

    /// The width of the key column (default 150 px; the value takes the rest).
    pub fn key_width(mut self, width: f64) -> Self {
        self.key_width = width;
        self
    }
}

type Row = (Signal<String>, Signal<String>);

impl crate::view::Widget for KeyValueEditor {
    fn build_node(self) -> Element {
        let KeyValueEditor {
            rows,
            keys,
            headers,
            key_placeholder,
            value_placeholder,
            key_width,
            mods: _,
        } = self;
        // Each row has an id and its own two signals, so editing one doesn't rebuild the list.
        let ids = Signal::new(Vec::<u64>::new());
        let cells = StoredValue::new(HashMap::<u64, Row>::new());
        let next = StoredValue::new(0u64);
        let composed = move || -> Vec<(String, String)> {
            ids.with(|ids| {
                cells.with_value(|c| {
                    ids.iter()
                        .filter_map(|id| c.get(id))
                        .map(|(k, v)| (k.get(), v.get()))
                        .collect()
                })
            })
        };
        // Row signals belong to the editor, not to the effect that happens to make them.
        let owner = deltaui_reactive::Owner::current();
        let add_row = move |key: String, value: String| {
            let id = next.get_value();
            next.update_value(|n| *n += 1);
            let make = || (Signal::new(key), Signal::new(value));
            let cell = match owner {
                Some(o) => o.with(make),
                None => make(),
            };
            cells.update_value(|c| {
                c.insert(id, cell);
            });
            id
        };
        // From outside: rows that differ from what the fields hold replace them.
        Effect::new(move || {
            let outer = rows.get();
            untrack(|| {
                if outer != composed() {
                    cells.update_value(HashMap::clear);
                    let fresh: Vec<u64> = outer.into_iter().map(|(k, v)| add_row(k, v)).collect();
                    ids.set(fresh);
                }
            });
        });
        // From the fields: every edit lands in `rows`.
        Effect::new(move || {
            let now = composed();
            untrack(|| rows.set_if_changed(now));
        });

        let key_placeholder = std::rc::Rc::<str>::from(key_placeholder);
        let value_placeholder = std::rc::Rc::<str>::from(value_placeholder);
        let row_view = move |id: u64| {
            let (key, value) = cells.with_value(|c| c[&id]);
            let key_view = match keys {
                Some(keys) => dropdown(key, move || {
                    let current = key.get();
                    let mut options: Vec<DropdownOption<String>> = keys
                        .iter()
                        .map(|k| DropdownOption::new((*k).to_string(), *k))
                        .collect();
                    if !current.is_empty() && !keys.contains(&current.as_str()) {
                        options.push(DropdownOption::new(current.clone(), current));
                    }
                    options
                })
                .style(move |s| s.width(key_width))
                .into_any(),
                None => text_input(key)
                    .placeholder(key_placeholder.to_string())
                    .style(move |s| s.width(key_width))
                    .into_any(),
            };
            row((
                key_view,
                text_input(value)
                    .placeholder(value_placeholder.to_string())
                    .flex(1.0),
                button(icon(Icon::Close).size(14.0))
                    .on_click(move || ids.update(|v| v.retain(|x| *x != id)))
                    .label(crate::i18n::ui("remove"))
                    .tooltip(crate::i18n::ui("remove")),
            ))
            .style(|s| s.gap(crate::space(8.0)).fill_width())
        };
        let header = headers.map(|(k, v)| {
            row((
                text(k)
                    .font_small()
                    .style(move |s| s.width(key_width).color(theme().text_muted)),
                text(v).font_small().style(|s| s.color(theme().text_muted)),
            ))
            .style(|s| s.gap(crate::space(8.0)))
        });
        let first_key = keys.and_then(|k| k.first()).map(|k| k.to_string());
        column((
            header,
            for_each(move || ids.get(), |id| *id, row_view),
            button(crate::i18n::ui("add_row")).on_click(move || {
                let id = add_row(first_key.clone().unwrap_or_default(), String::new());
                ids.update(|v| v.push(id));
            }),
        ))
        .style(|s| s.gap(crate::space(8.0)).fill_width())
        .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget KeyValueEditor);
