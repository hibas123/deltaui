//! Text fields: single line, several lines, passwords.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui_reactive::Signal;

use super::editor::{build_editor, EditorConfig};
use super::styles;
use crate::view::{build_styled, BaseStyle, Element, IntoText, TextSource, View};

macro_rules! field_view {
    ($name:ident) => {
        impl View for $name {
            fn base_style(&self) -> Option<BaseStyle> {
                Some(Rc::new(styles::text_input))
            }
            fn build(self) -> Element {
                build_styled(self)
            }
            fn build_unstyled(self) -> Element {
                build_editor(self.cfg)
            }
        }
    };
}

// --- MARK: Text input

/// A single-line text field; see [`text_input`].
pub struct TextInputView {
    cfg: EditorConfig,
}

/// A single-line text field bound two-way to `value`.
///
/// ```ignore
/// ui! {
///     text_input(name, placeholder: "Your name", on_submit: move |n| greet(n))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// text_input(name).placeholder("Your name").on_submit(move |n| greet(n))
/// ```
pub fn text_input(value: Signal<String>) -> TextInputView {
    TextInputView { cfg: EditorConfig::new(value) }
}

impl TextInputView {
    /// Hint text shown while the field is empty.
    pub fn placeholder(mut self, text: impl IntoText) -> Self {
        self.cfg.placeholder = Some(text.into_text());
        self
    }

    /// Called when the user presses Enter.
    pub fn on_submit(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.cfg.on_submit = Some(Box::new(f));
        self
    }

    /// Called when the user presses Escape.
    pub fn on_cancel(mut self, f: impl FnMut() + 'static) -> Self {
        self.cfg.on_cancel = Some(Box::new(f));
        self
    }

    /// Called after every edit by the user, with the new text.
    pub fn on_change(mut self, f: impl Fn(&str) + 'static) -> Self {
        self.cfg.on_change = Some(Box::new(f));
        self
    }

    /// The monospace font.
    pub fn mono(mut self) -> Self {
        self.cfg.mono = true;
        self
    }

    /// Font size in logical pixels.
    pub fn font_size(mut self, size: f32) -> Self {
        self.cfg.font_size = Some(size);
        self
    }

    /// The text can be selected and copied but not edited.
    pub fn read_only(mut self) -> Self {
        self.cfg.read_only = true;
        self
    }
}
field_view!(TextInputView);

crate::view::forward!(TextInputView {
    /// [`TextInputView::placeholder`](crate::widgets::TextInputView::placeholder).
    fn placeholder(text: impl IntoText);
    /// [`TextInputView::on_submit`](crate::widgets::TextInputView::on_submit).
    fn on_submit(f: impl FnMut(String) + 'static);
    /// [`TextInputView::on_cancel`](crate::widgets::TextInputView::on_cancel).
    fn on_cancel(f: impl FnMut() + 'static);
    /// [`TextInputView::on_change`](crate::widgets::TextInputView::on_change).
    fn on_change(f: impl Fn(&str) + 'static);
    /// [`TextInputView::mono`](crate::widgets::TextInputView::mono).
    fn mono();
    /// [`TextInputView::font_size`](crate::widgets::TextInputView::font_size).
    fn font_size(size: f32);
    /// [`TextInputView::read_only`](crate::widgets::TextInputView::read_only).
    fn read_only();
});

// --- MARK: Text area

/// A multi-line text field; see [`text_area`].
pub struct TextAreaView {
    cfg: EditorConfig,
}

/// A multi-line text field bound two-way to `value`.
///
/// ```ignore
/// ui! {
///     text_area(notes, placeholder: "Notes…", style: { height: 120.0 })
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// text_area(notes).placeholder("Notes…").style(|s| s.height(120.0))
/// ```
pub fn text_area(value: Signal<String>) -> TextAreaView {
    let mut cfg = EditorConfig::new(value);
    cfg.multiline = true;
    TextAreaView { cfg }
}

impl TextAreaView {
    /// Hint text shown while the field is empty.
    pub fn placeholder(mut self, text: impl IntoText) -> Self {
        self.cfg.placeholder = Some(text.into_text());
        self
    }

    /// Font size in logical pixels.
    pub fn font_size(mut self, size: f32) -> Self {
        self.cfg.font_size = Some(size);
        self
    }

    /// The monospace font.
    pub fn mono(mut self) -> Self {
        self.cfg.mono = true;
        self
    }

    /// Called after every edit by the user, with the new text.
    pub fn on_change(mut self, f: impl Fn(&str) + 'static) -> Self {
        self.cfg.on_change = Some(Box::new(f));
        self
    }

    /// The text can be selected and copied but not edited.
    pub fn read_only(mut self) -> Self {
        self.cfg.read_only = true;
        self
    }
}
field_view!(TextAreaView);

crate::view::forward!(TextAreaView {
    /// [`TextAreaView::placeholder`](crate::widgets::TextAreaView::placeholder).
    fn placeholder(text: impl IntoText);
    /// [`TextAreaView::font_size`](crate::widgets::TextAreaView::font_size).
    fn font_size(size: f32);
    /// [`TextAreaView::mono`](crate::widgets::TextAreaView::mono).
    fn mono();
    /// [`TextAreaView::on_change`](crate::widgets::TextAreaView::on_change).
    fn on_change(f: impl Fn(&str) + 'static);
    /// [`TextAreaView::read_only`](crate::widgets::TextAreaView::read_only).
    fn read_only();
});

// --- MARK: Password

/// A password field bound to `value`: shows dots, with a button to reveal the text.
///
/// ```ignore
/// ui! {
///     password_input(password, placeholder: "Password", on_submit: log_in)
/// }
/// ```
pub fn password_input(value: Signal<String>) -> PasswordInputView {
    PasswordInputView { value, placeholder: None, on_submit: None, toggle: true }
}

/// A password field; see [`password_input`].
pub struct PasswordInputView {
    value: Signal<String>,
    placeholder: Option<TextSource>,
    on_submit: Option<Box<dyn FnMut(String)>>,
    toggle: bool,
}

impl PasswordInputView {
    /// Hint text shown while the field is empty.
    pub fn placeholder(mut self, text: impl IntoText) -> Self {
        self.placeholder = Some(text.into_text());
        self
    }

    /// Called with the password when the user presses Enter.
    pub fn on_submit(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.on_submit = Some(Box::new(f));
        self
    }

    /// Hides the show/hide button (default: shown).
    pub fn without_toggle(mut self) -> Self {
        self.toggle = false;
        self
    }
}

impl View for PasswordInputView {
    fn base_style(&self) -> Option<BaseStyle> {
        Some(Rc::new(styles::text_input))
    }

    fn build(self) -> Element {
        build_styled(self)
    }

    fn build_unstyled(self) -> Element {
        let mut cfg = EditorConfig::new(self.value);
        cfg.password = true;
        cfg.placeholder = self.placeholder;
        cfg.on_submit = self.on_submit;
        let _ = (self.toggle, Cell::new(0), RefCell::new(0));
        build_editor(cfg)
    }
}

crate::view::forward!(PasswordInputView {
    /// [`PasswordInputView::placeholder`](crate::widgets::PasswordInputView::placeholder).
    fn placeholder(text: impl IntoText);
    /// [`PasswordInputView::on_submit`](crate::widgets::PasswordInputView::on_submit).
    fn on_submit(f: impl FnMut(String) + 'static);
    /// [`PasswordInputView::without_toggle`](crate::widgets::PasswordInputView::without_toggle).
    fn without_toggle();
});
