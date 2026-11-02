//! Form fields with labels, help texts and validation.
//!
//! ```ignore
//! let form = Form::new();
//! column((
//!     field("Email", text_input(email))
//!         .required()
//!         .help("We'll never share it.")
//!         .validate(&form, move || {
//!             if email.with(|e| e.contains('@')) { Ok(()) } else { Err("Enter an email address".into()) }
//!         }),
//!     field("Password", password_input(password))
//!         .validate(&form, move || validate::min_length(&password.get(), 8)),
//!     button("Sign up").on_click(move || {
//!         if form.submit() { sign_up() }
//!     }),
//! ))
//! ```
//!
//! Errors show once the user left a field, or for all fields after [`Form::submit`].

use std::rc::Rc;

use deltaui_reactive::{Memo, Signal, StoredValue};
use masonry::accesskit::Role;
use masonry::core::{NewWidget, WidgetId};

use crate::bridge::{self, LazyId, bind_widget};
use crate::theme::theme;
use crate::view::{Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::{
    InteractAction, InteractFlags, InteractState, InteractWidget, column, row, text,
};

/// The result of a validation: `Err` holds the message shown under the field.
pub type Validation = Result<(), String>;

type Check = (WidgetId, Memo<Validation>);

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
                bridge::queue_focus(id);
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
/// ```ignore
/// ui! {
///     field("Email", text_input(email), help: "We never share it").required()
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// field("Email", text_input(email)).help("We never share it").required()
/// ```
pub fn field<V: View>(label: impl IntoText, input: V) -> FieldView<V> {
    FieldView {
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

impl<V: View> View for FieldView<V> {
    fn build(self) -> Element {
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
        let label_name_id = label_name.id();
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
        let input_wrapper = NewWidget::new(InteractWidget::new(
            input.widget,
            Role::GenericContainer,
            InteractFlags {
                watch: true,
                ..InteractFlags::default()
            },
            InteractState::default(),
        ));
        let input_id = input_wrapper.id();
        let was_focused = StoredValue::new(false);
        bridge::on_typed_action::<InteractAction>(input_id, move |action| {
            if let InteractAction::FocusWithin(focused) = action {
                if *focused {
                    was_focused.update_value(|w| *w = true);
                } else if was_focused.get_value() {
                    touched.set(true);
                }
            }
        });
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

        // Screen readers: the label names the field's control (the first focusable widget inside).
        name_control(input_id, label_name_id, 5);
        let group = column((
            label,
            Element::new(input_wrapper).style(|s| s.fill_width()),
            below,
        ))
        .style(|s| s.gap(4.0).fill_width())
        .build();
        let id = LazyId::new();
        let initial = bind_widget::<InteractWidget, _>(
            &id,
            move || InteractState {
                label: Some(label_text.clone()),
                description: error(),
                ..InteractState::default()
            },
            InteractWidget::set_state,
        );
        let widget = NewWidget::new(InteractWidget::new(
            group.widget,
            Role::Group,
            InteractFlags::default(),
            initial,
        ));
        id.set(widget.id());
        // Fields take the form's width (a style on the field can narrow it).
        Element::new(widget).style(|s| s.fill_width()).build()
    }
}

/// Builds `label` and `control` so that screen readers announce the label as the control's
/// name. Place the two elements yourself (a grid, a column, …); [`field`] does this for you.
pub fn labelled(label: impl View, control: impl View) -> (Element, Element) {
    let (label, control) = (label.build(), control.build());
    name_control(control.id(), label.id(), 5);
    (label, control)
}

/// Makes `label` the name (AccessKit `labelled_by`) of the first focusable widget inside
/// `container`. The tree is only known after the first update: tries again a few times.
pub(crate) fn name_control(container: WidgetId, label: WidgetId, retries: u8) {
    bridge::queue_tree_op(move |tree| {
        fn first_focusable(
            w: masonry::core::WidgetRef<'_, dyn masonry::core::Widget>,
        ) -> Option<WidgetId> {
            // A group of options is named as a whole, not through its first option.
            if w.accessibility_role() == Role::RadioGroup || w.ctx().accepts_focus() {
                return Some(w.id());
            }
            w.children().into_iter().find_map(first_focusable)
        }
        let target = tree.widget(container).and_then(first_focusable);
        match target {
            Some(target) => {
                masonry::core::set_labelled_by(target, label);
                tree.edit_widget(
                    target,
                    Box::new(|mut widget| widget.ctx.request_accessibility_update()),
                );
            }
            None if retries > 0 => name_control(container, label, retries - 1),
            None => {}
        }
    });
}
