//! Form fields with labels, help texts and validation.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! # let email = signal(String::new());
//! # let sign_up = || {};
//! let form = Form::new();
//! column((
//!     field("Email", text_input(email))
//!         .required()
//!         .help("We'll never share it.")
//!         .validate(&form, move || {
//!             if email.with(|e| e.contains('@')) { Ok(()) } else { Err("Enter an email address".into()) }
//!         }),
//!     button("Sign up").on_click(move || {
//!         if form.submit() { sign_up() }
//!     }),
//! ))
//! # }; }
//! ```
//!
//! Errors show once the user left a field, or for all fields after [`Form::submit`].

use std::rc::Rc;

use accesskit::Role;
use deltaui_reactive::{Effect, Memo, Signal, StoredValue};
use taffy::NodeId;

use crate::theme::theme;
use crate::tree::with_tree;
use crate::view::{Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::{InteractAction, InteractFlags, InteractState, column, interact, row, text};

/// The result of a validation: `Err` holds the message shown under the field.
pub type Validation = Result<(), String>;

type Check = (NodeId, Memo<Validation>);

/// A group of validated fields: each [`field`] with [`FieldView::validate`] adds a check.
/// Errors show once the user left a field, or for all fields after [`Form::submit`].
#[derive(Clone, Copy)]
pub struct Form {
    /// Show all errors (after a submit attempt).
    show_all: Signal<bool>,
    checks: StoredValue<Vec<Check>>,
}

impl Form {
    /// An empty form.
    pub fn new() -> Self {
        Self {
            show_all: Signal::new(false),
            checks: StoredValue::new(Vec::new()),
        }
    }

    /// Whether every field is valid (reactive).
    pub fn is_valid(&self) -> bool {
        self.checks
            .with_value(|c| c.iter().map(|(_, m)| *m).collect::<Vec<_>>())
            .iter()
            .all(|m| m.with(|r| r.is_ok()))
    }

    /// A submit attempt: shows all errors and focuses the first invalid field. Returns
    /// whether the form is valid.
    pub fn submit(&self) -> bool {
        self.show_all.set(true);
        let first_invalid = self.checks.with_value(|c| {
            c.iter()
                .find(|(_, m)| m.with_untracked(|r| r.is_err()))
                .map(|(id, _)| *id)
        });
        match first_invalid {
            Some(id) => {
                crate::input::focus(id);
                false
            }
            None => true,
        }
    }

    /// Hides the errors again (e.g. after resetting the fields).
    pub fn reset(&self) {
        self.show_all.set(false);
    }
}

impl Default for Form {
    fn default() -> Self {
        Self::new()
    }
}

/// Ready-made checks for [`FieldView::validate`].
pub mod validate {
    use super::Validation;

    /// Not empty (after trimming).
    pub fn required(value: &str) -> Validation {
        if value.trim().is_empty() {
            Err("Required".into())
        } else {
            Ok(())
        }
    }

    /// At least `min` characters.
    pub fn min_length(value: &str, min: usize) -> Validation {
        if value.chars().count() < min {
            Err(format!("At least {min} characters"))
        } else {
            Ok(())
        }
    }

    /// A number (`12`, `-3.5`; no thousands separators).
    pub fn number(value: &str) -> Validation {
        match value.trim().parse::<f64>() {
            Ok(n) if n.is_finite() => Ok(()),
            _ => Err("Enter a number".into()),
        }
    }

    /// A whole number.
    pub fn integer(value: &str) -> Validation {
        match value.trim().parse::<i64>() {
            Ok(_) => Ok(()),
            Err(_) => Err("Enter a whole number".into()),
        }
    }

    /// A number between `min` and `max` (both included).
    pub fn range(value: &str, min: f64, max: f64) -> Validation {
        number(value)?;
        let n: f64 = value.trim().parse().unwrap_or(f64::NAN);
        if n < min || n > max {
            Err(format!("Between {min} and {max}"))
        } else {
            Ok(())
        }
    }

    /// A date written `YYYY-MM-DD` that exists (not `2026-02-30`).
    pub fn date(value: &str) -> Validation {
        let invalid = || Err("Enter a date as YYYY-MM-DD".to_string());
        let mut parts = value.trim().split('-');
        let (Some(y), Some(m), Some(d), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return invalid();
        };
        if y.len() != 4 || m.len() != 2 || d.len() != 2 {
            return invalid();
        }
        let (Ok(y), Ok(m), Ok(d)) = (y.parse::<i32>(), m.parse::<u8>(), d.parse::<u8>()) else {
            return invalid();
        };
        if crate::Date::new(y, m, d).is_some() {
            Ok(())
        } else {
            invalid()
        }
    }

    /// Looks like an email address (something@something.something).
    pub fn email(value: &str) -> Validation {
        let valid = value.split_once('@').is_some_and(|(user, domain)| {
            !user.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        });
        if valid {
            Ok(())
        } else {
            Err("Enter a valid email address".into())
        }
    }
}

/// A labeled form field around `input`: the label above, help text or the error below.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let email = signal(String::new());
/// ui! {
///     field("Email", text_input(email), help: "We never share it").required()
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let email = signal(String::new());
/// field("Email", text_input(email)).help("We never share it").required()
/// # }; }
/// ```
pub fn field<V: View>(label: impl IntoText, input: V) -> FieldView<V> {
    FieldView {
        mods: Default::default(),
        label: label.into_text(),
        input,
        help: None,
        required: false,
        check: None,
    }
}

/// A form field; see [`field`].
pub struct FieldView<V> {
    label: TextSource,
    input: V,
    help: Option<TextSource>,
    required: bool,
    check: Option<(Form, Rc<dyn Fn() -> Validation>)>,
    mods: crate::view::Mods,
}

impl<V> FieldView<V> {
    /// A hint under the field (replaced by the error while there is one).
    pub fn help(mut self, help: impl IntoText) -> Self {
        self.help = Some(help.into_text());
        self
    }

    /// Marks the label as required (`*`). Add a check with [`validate`](Self::validate).
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// Validates the field as part of `form`; `check` reads the field's signals.
    pub fn validate(mut self, form: &Form, check: impl Fn() -> Validation + 'static) -> Self {
        self.check = Some((*form, Rc::new(check)));
        self
    }
}

impl<V: View> crate::view::Widget for FieldView<V> {
    fn build_node(self) -> Element {
        let touched = Signal::new(false);
        let check = self.check.map(|(form, check)| {
            let result = Memo::new(move || check());
            (form, result)
        });
        let error = move || -> Option<String> {
            let (form, result) = check.as_ref()?;
            if !touched.get() && !form.show_all.get() {
                return None;
            }
            result.with(|r| r.clone().err())
        };
        let has_error = { move || error().is_some() };

        let label_text: String = match &self.label {
            TextSource::Static(s) => s.to_string(),
            TextSource::Dynamic(f) => f(),
        };
        let required = self.required;
        let label_name = text(self.label).style(|s| s.color(theme().text)).build();
        let label = row((
            label_name,
            required.then(|| text("*").style(|s| s.color(theme().danger))),
        ))
        .style(|s| s.gap(3.0));

        let input = {
            self.input
                .style(move |s| s.when(has_error(), |s| s.border_color(theme().danger)))
        }
        .build();
        // Watches focus: leaving the field shows its error.
        let was_focused = StoredValue::new(false);
        let input_wrapper = interact(
            input,
            Role::GenericContainer,
            InteractFlags {
                watch: true,
                ..InteractFlags::default()
            },
            InteractState::default(),
            move |action| {
                if let InteractAction::FocusWithin(focused) = action {
                    if *focused {
                        was_focused.update_value(|w| *w = true);
                    } else if was_focused.get_value() {
                        touched.set(true);
                    }
                }
            },
        );
        let input_id = input_wrapper.id;
        if let Some((form, result)) = &check {
            form.checks.update_value(|c| c.push((input_id, *result)));
            let (form, id) = (*form, input_id);
            deltaui_reactive::on_cleanup(move || {
                // The form may be gone already (disposed with an outer component).
                if form.checks.try_with_value(|_| ()).is_some() {
                    form.checks
                        .update_value(|c| c.retain(|(other, _)| *other != id));
                }
            });
        }

        let help = self.help;
        let below = {
            let help: Option<Rc<dyn Fn() -> String>> = help.map(|h| -> Rc<dyn Fn() -> String> {
                match h {
                    TextSource::Static(s) => Rc::new(move || s.to_string()),
                    TextSource::Dynamic(f) => Rc::from(f),
                }
            });
            let shown = {
                let help = help.clone();
                move || error().or_else(|| help.as_ref().map(|h| h()))
            };
            crate::control::show(
                {
                    let shown = shown.clone();
                    move || shown().is_some()
                },
                move || {
                    let (shown, error) = (shown.clone(), error);
                    text(move || shown().unwrap_or_default())
                        .wrap()
                        .live()
                        .font_xsmall()
                        .style(move |s| {
                            let t = theme();
                            s.color(if error().is_some() {
                                t.danger
                            } else {
                                t.text_muted
                            })
                        })
                },
            )
        };

        let group = column((label, input_wrapper.style(|s| s.fill_width()), below))
            .style(|s| s.gap(4.0).fill_width())
            .build();
        let (group_id, label_text) = (group.id, label_text);
        Effect::new(move || {
            let description = error();
            crate::widgets::set_state(
                group_id,
                &InteractState {
                    label: Some(label_text.clone()),
                    description,
                    ..InteractState::default()
                },
            );
        });
        // Fields take the form's width (a style on the field can narrow it).
        group.build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[V: View] FieldView<V>);

/// Builds `label` and `control`; place the two elements yourself (a grid, a column, …).
/// [`field`] does the same with its own layout.
///
/// The label's text is also the control's name for screen readers.
pub fn labelled(label: impl View, control: impl View) -> (Element, Element) {
    let (label, control) = (label.build(), control.build());
    let target = label.id;
    with_tree(|t| t.node_mut(control.id).labelled_by = Some(target));
    (label, control)
}

/// A view with a name for screen readers; see [`ViewExt::accessible_name`].
pub struct AccessibleName<V> {
    inner: V,
    name: TextSource,
    mods: crate::view::Mods,
}

pub(crate) fn accessible_name<V>(inner: V, name: impl IntoText) -> AccessibleName<V> {
    AccessibleName {
        mods: Default::default(),
        inner,
        name: name.into_text(),
    }
}

impl<V: View> crate::view::Widget for AccessibleName<V> {
    fn build_node(self) -> Element {
        let el = self.inner.build();
        let node = el.id;
        let initial = self.name.bind(move |n| {
            with_tree(|t| {
                if t.exists(node) {
                    t.set_label(node, Some(Rc::from(&*n)));
                }
            })
        });
        with_tree(|t| t.set_label(node, Some(Rc::from(&*initial))));
        el
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[V: View] AccessibleName<V>);

// --- MARK: Form grid

/// Rows of label and control with one rhythm (VIS-04): labels in a column of their own, each
/// centred on the first line of its control, every row at least
/// [`control_height`](crate::control_height) tall so a switch and a text field take the same
/// space. In a compact window ([`is_compact`](crate::is_compact)) each label sits above its
/// control. The label is the control's name for screen readers.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let (name, notify, volume) = (signal(String::new()), signal(true), signal(0.5));
/// form_grid()
///     .row("Name", text_input(name))
///     .row("Notifications", switch(notify))
///     .row("Volume", slider(volume, 0.0..=1.0))
/// # }; }
/// ```
pub fn form_grid() -> FormGrid {
    FormGrid {
        rows: Vec::new(),
        label_width: 140.0,
        mods: Default::default(),
    }
}

/// What [`form_grid`] returns.
pub struct FormGrid {
    rows: Vec<(TextSource, crate::view::AnyView)>,
    label_width: f64,
    mods: crate::view::Mods,
}

impl FormGrid {
    /// Adds a row: `label` beside (or above) `control`.
    pub fn row(mut self, label: impl IntoText, control: impl View) -> Self {
        self.rows.push((label.into_text(), control.into_any()));
        self
    }

    /// The width of the label column in px (default 140).
    pub fn label_width(mut self, width: f64) -> Self {
        self.label_width = width;
        self
    }
}

impl crate::view::Widget for FormGrid {
    fn build_node(self) -> Element {
        let label_width = self.label_width;
        let rows: Vec<crate::view::AnyView> = self
            .rows
            .into_iter()
            .map(|(label, control)| {
                let (label, control) = labelled(
                    crate::widgets::text(label)
                        .wrap()
                        .style(|s| s.color(theme().text_muted)),
                    control,
                );
                let label = crate::widgets::row(label).style(move |s| {
                    if crate::is_compact() {
                        s.width_ratio(1.0)
                    } else {
                        // The label's line in the middle of the control's first line.
                        s.width(label_width)
                            .min_height(crate::control_height())
                            .padding_each(0.0, crate::space(8.0), 0.0, 0.0)
                    }
                });
                let control = crate::widgets::column(control)
                    .justify(crate::widgets::Justify::Center)
                    .style(|s| s.min_height(crate::control_height()))
                    .flex_equal(1.0);
                crate::widgets::wrap((label, control))
                    .gap(crate::space(4.0))
                    .style(|s| s.fill_width())
                    .into_any()
            })
            .collect();
        crate::widgets::column(rows)
            .style(|s| s.gap(crate::space(10.0)).fill_width())
            .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget FormGrid);
