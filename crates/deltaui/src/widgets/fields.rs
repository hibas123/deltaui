//! Text fields: single line, several lines, passwords.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::layout::UnitPoint;
use deltaui_reactive::Signal;

use crate::theme::theme;
use crate::view::ViewExt;
use crate::widgets::{Icon, button, place, zstack};

use super::editor::{EditorConfig, build_editor};
use super::styles;
use crate::view::{BaseStyle, Element, IntoText, TextSource, View};

macro_rules! field_view {
    ($name:ident) => {
        impl crate::view::Widget for $name {
            fn base_style(&self) -> Option<BaseStyle> {
                Some(Rc::new(styles::text_input))
            }
            fn build_node(self) -> Element {
                build_editor(self.cfg)
            }
            fn mods(&mut self) -> &mut crate::view::Mods {
                &mut self.mods
            }
        }
        crate::view::modifiers!(widget $name);
    };
}

// --- MARK: Text input

/// A single-line text field; see [`text_input`].
pub struct TextInputView {
    cfg: EditorConfig,
    mods: crate::view::Mods,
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
pub fn text_input(value: impl Into<deltaui_reactive::Binding<String>>) -> TextInputView {
    let value: deltaui_reactive::Binding<String> = value.into();
    TextInputView {
        mods: Default::default(),
        cfg: EditorConfig::new(value),
    }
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

    /// A font family by name for what is typed and the placeholder, see
    /// [`TextView::family`](crate::widgets::TextView::family).
    pub fn family(mut self, family: &'static str) -> Self {
        self.cfg.family = Some(family);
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

    /// Takes the focus when the field is shown (on Android the soft keyboard opens with it).
    pub fn autofocus(mut self) -> Self {
        self.cfg.autofocus = true;
        self
    }
}
field_view!(TextInputView);

// --- MARK: Text area

/// A multi-line text field; see [`text_area`].
pub struct TextAreaView {
    cfg: EditorConfig,
    mods: crate::view::Mods,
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
pub fn text_area(value: impl Into<deltaui_reactive::Binding<String>>) -> TextAreaView {
    let value: deltaui_reactive::Binding<String> = value.into();
    let mut cfg = EditorConfig::new(value);
    cfg.multiline = true;
    TextAreaView {
        mods: Default::default(),
        cfg,
    }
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

    /// A font family by name for what is typed and the placeholder, see
    /// [`TextView::family`](crate::widgets::TextView::family).
    pub fn family(mut self, family: &'static str) -> Self {
        self.cfg.family = Some(family);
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

// --- MARK: Password

/// A password field bound to `value`: shows dots, with a button to reveal the text.
///
/// ```ignore
/// ui! {
///     password_input(password, placeholder: "Password", on_submit: log_in)
/// }
/// ```
pub fn password_input(value: impl Into<deltaui_reactive::Binding<String>>) -> PasswordInputView {
    let value: deltaui_reactive::Binding<String> = value.into();
    PasswordInputView {
        mods: Default::default(),
        value,
        placeholder: None,
        on_submit: None,
        toggle: true,
    }
}

/// A password field; see [`password_input`].
pub struct PasswordInputView {
    value: deltaui_reactive::Binding<String>,
    placeholder: Option<TextSource>,
    on_submit: Option<Box<dyn FnMut(String)>>,
    toggle: bool,
    mods: crate::view::Mods,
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

impl crate::view::Widget for PasswordInputView {
    fn base_style(&self) -> Option<BaseStyle> {
        Some(Rc::new(styles::text_input))
    }

    fn build_node(self) -> Element {
        let value = self.value;
        let placeholder: Option<Rc<dyn Fn() -> String>> = self.placeholder.map(|p| match p {
            TextSource::Static(s) => Rc::new(move || s.to_string()) as Rc<dyn Fn() -> String>,
            TextSource::Dynamic(f) => Rc::from(f),
        });
        let on_submit = self.on_submit.map(|f| Rc::new(RefCell::new(f)));
        // The field is rebuilt when it is revealed or hidden; the focus moves with it.
        let shown = Signal::new(false);
        let refocus = Rc::new(Cell::new(false));
        let refocus_field = refocus.clone();
        let field = crate::control::dynamic(
            move || shown.get(),
            move |reveal: bool| {
                let mut cfg = EditorConfig::new(value);
                cfg.password = !reveal;
                cfg.placeholder = placeholder
                    .clone()
                    .map(|p| TextSource::Dynamic(Box::new(move || p())));
                if let Some(f) = &on_submit {
                    let f = f.clone();
                    cfg.on_submit = Some(Box::new(move |text| (f.borrow_mut())(text)));
                }
                let editor = build_editor(cfg);
                if refocus_field.replace(false) {
                    crate::widgets::menu::focus_when_mounted(editor.id, 8);
                }
                editor.into_any()
            },
        )
        .style(|s| s.fill_width());
        if !self.toggle {
            return field.build();
        }
        let toggle = button(crate::control::dynamic(
            move || shown.get(),
            |reveal| crate::widgets::icon(if reveal { Icon::EyeOff } else { Icon::Eye }),
        ))
        .on_click(move || {
            refocus.set(true);
            shown.update(|s| *s = !*s);
        })
        .style(|s| {
            s.padding(3.0)
                .background(peniko::Color::TRANSPARENT)
                .border_color(peniko::Color::TRANSPARENT)
                .color(theme().text_muted)
                .hovered(|s| s.background(theme().control_hover))
        });
        crate::row((field, toggle)).style(|s| s.gap(4.0)).build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget PasswordInputView);

// --- MARK: Search field

/// A search field bound to `query`: a magnifier, a clear button while there's text, and
/// Escape to clear. [`on_search`](SearchFieldView::on_search) runs after typing pauses.
///
/// ```ignore
/// ui! {
///     search_field(query, placeholder: "Search…", on_search: move |q| run_search(q))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// search_field(query).placeholder("Search…").on_search(move |q| run_search(q))
/// ```
pub fn search_field(query: impl Into<deltaui_reactive::Binding<String>>) -> SearchFieldView {
    let query: deltaui_reactive::Binding<String> = query.into();
    SearchFieldView {
        mods: Default::default(),
        query,
        placeholder: crate::view::IntoText::into_text(crate::i18n::ui("search")),
        on_search: None,
        on_close: None,
        autofocus: false,
        delay: std::time::Duration::from_millis(250),
    }
}

/// A search field; see [`search_field`].
pub struct SearchFieldView {
    query: deltaui_reactive::Binding<String>,
    placeholder: crate::view::TextSource,
    on_search: Option<Rc<dyn Fn(String)>>,
    on_close: Option<Box<dyn FnMut()>>,
    autofocus: bool,
    delay: std::time::Duration,
    mods: crate::view::Mods,
}

impl SearchFieldView {
    /// Hint text (default: "Search").
    pub fn placeholder(mut self, text: impl crate::view::IntoText) -> Self {
        self.placeholder = text.into_text();
        self
    }

    /// Called with the query once typing pauses, and right away on Enter or clearing.
    pub fn on_search(mut self, f: impl Fn(String) + 'static) -> Self {
        self.on_search = Some(Rc::new(f));
        self
    }

    /// Called on Escape (Back on Android) when the field is already empty. The first Escape
    /// clears a query as before; without this the empty field still consumes the key.
    pub fn on_close(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_close = Some(Box::new(f));
        self
    }

    /// Takes the focus when the field is shown.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// How long typing has to pause before [`on_search`](Self::on_search) (default 250 ms).
    pub fn debounce(mut self, delay: std::time::Duration) -> Self {
        self.delay = delay;
        self
    }
}

impl crate::view::Widget for SearchFieldView {
    fn build_node(self) -> Element {
        let query = self.query;
        let on_search = self.on_search;
        // Last query reported, so Enter after the debounce doesn't report twice.
        let reported = Rc::new(RefCell::new(query.get_untracked()));
        let report = {
            let reported = reported.clone();
            let on_search = on_search.clone();
            Rc::new(move |text: String| {
                if *reported.borrow() != text {
                    *reported.borrow_mut() = text.clone();
                    if let Some(f) = &on_search {
                        f(text);
                    }
                }
            })
        };
        if on_search.is_some() {
            let settled = deltaui_reactive::debounced(self.delay, move || query.get());
            let report = report.clone();
            deltaui_reactive::Effect::new(move || {
                let text = settled.get();
                deltaui_reactive::untrack(|| report(text));
            });
        }
        let (submit, clear) = (report.clone(), report);
        let mut on_close = self.on_close;
        let mut input = crate::widgets::text_input(query)
            .placeholder(self.placeholder)
            .on_submit(move |text| submit(text))
            .on_cancel(move || {
                if let Some(close) = on_close.as_mut()
                    && query.get_untracked().is_empty()
                {
                    close();
                    return;
                }
                query.set(String::new());
                clear(String::new());
            });
        if self.autofocus {
            input = input.autofocus();
        }
        let input = input.style(|s| s.fill_width().padding_each(6.0, 32.0, 6.0, 32.0));
        let clear_button = crate::control::show(
            move || query.with(|q| !q.is_empty()),
            move || {
                button(crate::widgets::icon(Icon::Close))
                    .on_click(move || query.set(String::new()))
                    .style(|s| {
                        s.padding(3.0)
                            .background(peniko::Color::TRANSPARENT)
                            .border_color(peniko::Color::TRANSPARENT)
                            .color(theme().text_muted)
                            .hovered(|s| s.background(theme().control_hover))
                    })
                    .label(crate::i18n::ui("clear"))
                    .tooltip(crate::i18n::ui("clear"))
            },
        );
        zstack((
            input,
            place(
                UnitPoint::LEFT,
                crate::widgets::icon(Icon::Search).style(|s| s.color(theme().text_muted)),
            )
            .style(|s| s.padding_each(0.0, 0.0, 0.0, 10.0)),
            place(UnitPoint::RIGHT, clear_button).style(|s| s.padding_each(0.0, 5.0, 0.0, 0.0)),
        ))
        .style(|s| s.fill_width())
        .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget SearchFieldView);
