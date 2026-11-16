//! A terminal window: header bar with dots and title, monospace lines in a scrolling body
//! that follows the newest line, a blinking cursor or an input line.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! let lines = signal(vec![TerminalLine::input("cargo build"), TerminalLine::success("Finished")]);
//! terminal(move || lines.get())
//!     .title("bash")
//!     .on_submit(move |cmd| lines.update(|l| l.push(TerminalLine::input(cmd))))
//! # }; }
//! ```

use std::rc::Rc;
use std::time::Duration;

use deltaui_reactive::Signal;
use peniko::Color;

use crate::control::{dynamic, for_each};
use crate::theme::{TerminalPalette, theme_with};
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::{
    chip, column, container, empty, rich_text, row, scroll, spacer, span, text, text_input, wrap,
};

/// What a line of a [`terminal`] is, which gives it its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineKind {
    /// A command the user typed, behind the prompt.
    Input,
    /// Plain output.
    Output,
    /// Less important output.
    Muted,
    /// An error.
    Error,
    /// Something that worked.
    Success,
    /// A warning.
    Warning,
    /// Information.
    Info,
}

/// One line of a [`terminal`].
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalLine {
    /// What kind of line it is.
    pub kind: LineKind,
    /// The text.
    pub text: String,
}

impl TerminalLine {
    /// A line of `kind`.
    pub fn new(kind: LineKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
        }
    }

    /// A command behind the prompt.
    pub fn input(text: impl Into<String>) -> Self {
        Self::new(LineKind::Input, text)
    }

    /// Plain output.
    pub fn output(text: impl Into<String>) -> Self {
        Self::new(LineKind::Output, text)
    }

    /// Less important output.
    pub fn muted(text: impl Into<String>) -> Self {
        Self::new(LineKind::Muted, text)
    }

    /// An error.
    pub fn error(text: impl Into<String>) -> Self {
        Self::new(LineKind::Error, text)
    }

    /// Something that worked.
    pub fn success(text: impl Into<String>) -> Self {
        Self::new(LineKind::Success, text)
    }

    /// A warning.
    pub fn warning(text: impl Into<String>) -> Self {
        Self::new(LineKind::Warning, text)
    }

    /// Information.
    pub fn info(text: impl Into<String>) -> Self {
        Self::new(LineKind::Info, text)
    }
}

/// A terminal showing the lines `lines` returns (it follows the signals it reads); see the
/// module docs. Colors come from [`Theme::terminal`](crate::Theme::terminal).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let lines = signal(Vec::<TerminalLine>::new());
/// # let run_command = |cmd: String| {};
/// ui! {
///     terminal(move || lines.get(), title: "build", on_submit: run_command)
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
/// # let lines = signal(Vec::<TerminalLine>::new());
/// # let run_command = |cmd: String| {};
/// terminal(move || lines.get()).title("build").on_submit(run_command)
/// # }; }
/// ```
pub fn terminal(lines: impl Fn() -> Vec<TerminalLine> + 'static) -> TerminalView {
    TerminalView {
        mods: Default::default(),
        lines: Rc::new(lines),
        title: None,
        prompt: "$".into(),
        height: Some(200.0),
        input: None,
        suggestions: None,
        header: true,
        cursor: true,
        blink: Rc::new(|| true),
        on_submit: None,
    }
}

/// A terminal; see [`terminal`].
pub struct TerminalView {
    lines: Rc<dyn Fn() -> Vec<TerminalLine>>,
    title: Option<TextSource>,
    prompt: String,
    /// `None`: the body fills the height the terminal is given.
    height: Option<f64>,
    input: Option<deltaui_reactive::Binding<String>>,
    suggestions: Option<Rc<dyn Fn(&str) -> Vec<String>>>,
    header: bool,
    cursor: bool,
    blink: Rc<dyn Fn() -> bool>,
    on_submit: Option<Rc<dyn Fn(String)>>,
    mods: crate::view::Mods,
}

impl TerminalView {
    /// The title at the right of the header bar.
    pub fn title(mut self, title: impl IntoText) -> Self {
        self.title = Some(title.into_text());
        self
    }

    /// The prompt in front of commands (default `$`).
    pub fn prompt(mut self, prompt: impl Into<String>) -> Self {
        self.prompt = prompt.into();
        self
    }

    /// Height of the scrolling body in px (default 200).
    pub fn height(mut self, px: f64) -> Self {
        self.height = Some(px);
        self
    }

    /// The body takes the height the terminal is given (e.g. `.flex(1.0)` in a column or
    /// `fill_height` in a page) instead of a fixed one.
    pub fn height_fill(mut self) -> Self {
        self.height = None;
        self
    }

    /// The text of the input line (with [`on_submit`](Self::on_submit)), two-way: the app can read
    /// what is being typed and set it, e.g. from a tappable suggestion. The terminal clears it
    /// after a command is submitted. Without this the terminal keeps the text itself.
    pub fn input(mut self, value: impl Into<deltaui_reactive::Binding<String>>) -> Self {
        self.input = Some(value.into());
        self
    }

    /// Chips above the input line with `f(text typed so far)`; tapping one replaces the input
    /// with it and keeps the focus in the field. Needs [`on_submit`](Self::on_submit).
    pub fn suggestions(mut self, f: impl Fn(&str) -> Vec<String> + 'static) -> Self {
        self.suggestions = Some(Rc::new(f));
        self
    }

    /// Shows or hides the header bar (default shown).
    pub fn header(mut self, shown: bool) -> Self {
        self.header = shown;
        self
    }

    /// Shows or hides the cursor after the last line (default shown; not with
    /// [`on_submit`](Self::on_submit), whose input field has its own).
    pub fn cursor(mut self, shown: bool) -> Self {
        self.cursor = shown;
        self
    }

    /// The cursor only blinks while `active` returns true (e.g. while the page is visible),
    /// so a hidden terminal doesn't wake the app up. It blinks always by default.
    pub fn blink_while(
        mut self,
        active: impl deltaui_reactive::IntoReactive<bool> + 'static,
    ) -> Self {
        let active = deltaui_reactive::IntoReactive::into_reactive(active).into_fn();
        self.blink = Rc::new(active);
        self
    }

    /// Adds an input line; `f` runs with the command when Enter is pressed. It is up to `f` to
    /// add the command and its output to the lines.
    pub fn on_submit(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.on_submit = Some(crate::util::shared1(f));
        self
    }
}

/// The palette, as a view source that follows the theme.
fn palette() -> TerminalPalette {
    theme_with(|t| t.terminal_palette())
}

fn command_color() -> Color {
    theme_with(|t| t.text)
}

fn kind_color(p: &TerminalPalette, kind: LineKind) -> Color {
    match kind {
        LineKind::Input => command_color(),
        LineKind::Output => p.text,
        LineKind::Muted => p.output,
        LineKind::Error => p.error,
        LineKind::Success => p.success,
        LineKind::Warning => p.warning,
        LineKind::Info => p.info,
    }
}

fn line_view(line: TerminalLine, prompt: String) -> AnyView {
    dynamic(palette, move |p| {
        let mut spans = Vec::new();
        if line.kind == LineKind::Input {
            spans.push(span(format!("{} ", prompt)).code().color(p.prompt));
        }
        spans.push(
            span(line.text.clone())
                .code()
                .color(kind_color(&p, line.kind)),
        );
        rich_text(spans).style(|s| s.fill_width())
    })
    .into_any()
}

/// The prompt and a block that blinks.
fn cursor_line(prompt: String, blink: Rc<dyn Fn() -> bool>) -> Element {
    let on = Signal::new(true);
    deltaui_reactive::interval_while(
        move || blink(),
        Duration::from_millis(530),
        move || on.update(|v| *v = !*v),
    );
    row((
        dynamic(palette, move |p| {
            rich_text([span(format!("{prompt} ")).code().color(p.prompt)])
        }),
        container(empty()).style(move |s| {
            let color = if on.get() {
                palette().text
            } else {
                Color::TRANSPARENT
            };
            s.size(8.0, 16.0).background(color)
        }),
    ))
    .style(|s| s.gap(0.0))
    .build()
}

impl crate::view::Widget for TerminalView {
    fn base_style(&self) -> Option<crate::view::BaseStyle> {
        Some(std::rc::Rc::new(|s| {
            s.fill_width()
                .gap(0.0)
                .background(palette().background)
                .border(crate::theme::border_width(), palette().border)
        }))
    }

    fn build_node(self) -> Element {
        let TerminalView {
            mods: _,
            lines,
            title,
            prompt,
            height,
            input,
            suggestions,
            header,
            cursor,
            blink,
            on_submit,
        } = self;
        let mut parts: Vec<AnyView> = Vec::new();

        if header {
            let dot = |color: fn(&crate::Theme) -> Color| {
                container(empty())
                    .style(move |s| s.size(10.0, 10.0).radius(5.0).background(theme_with(color)))
            };
            let title = title.map(|title| {
                text(title)
                    .font_xsmall()
                    .style(|s| s.color(palette().title))
            });
            parts.push(
                row((
                    dot(|t| t.danger),
                    dot(|t| t.warning),
                    dot(|t| t.success),
                    spacer(),
                    title,
                ))
                .style(|s| {
                    s.gap(crate::space(6.0))
                        .padding_xy(crate::space(12.0), crate::space(6.0))
                        .background(palette().header)
                })
                .into_any(),
            );
            parts.push(separator());
        }

        let body_prompt = prompt.clone();
        // A line is keyed by what it says (and which repeat of that it is), not by its index:
        // a log that drops its oldest lines would otherwise keep every key and show stale text.
        let list = for_each(
            move || {
                let mut seen = std::collections::HashMap::<(LineKind, String), usize>::new();
                lines()
                    .into_iter()
                    .map(|line| {
                        let repeat = seen.entry((line.kind, line.text.clone())).or_default();
                        *repeat += 1;
                        (*repeat, line)
                    })
                    .collect::<Vec<_>>()
            },
            |(repeat, line)| (line.kind, line.text.clone(), *repeat),
            move |(_, line)| line_view(line, body_prompt.clone()),
        );
        let tail = (cursor && on_submit.is_none()).then(|| cursor_line(prompt.clone(), blink));
        let body = column((list, tail))
            .style(|s| s.fill_width().gap(2.0).padding(crate::space(12.0)))
            .build();
        let body = scroll(body).follow_end();
        parts.push(match height {
            Some(height) => body
                .style(move |s| s.fill_width().height(height))
                .into_any(),
            None => body.style(|s| s.fill_width()).flex(1.0).into_any(),
        });

        if let Some(submit) = on_submit {
            let value = input.unwrap_or_else(|| Signal::new(String::new()).into());
            let history = Rc::new(std::cell::RefCell::new(History::default()));
            let field_cell = Rc::new(std::cell::Cell::new(None));
            if let Some(suggest) = suggestions {
                parts.push(separator());
                parts.push(suggestion_row(value, suggest, field_cell.clone()));
            }
            parts.push(separator());
            let field = text_input(value)
                .on_submit({
                    let history = history.clone();
                    move |command| {
                        if !command.trim().is_empty() {
                            history.borrow_mut().push(&command);
                            submit(command);
                        }
                        history.borrow_mut().reset();
                        value.set(String::new());
                    }
                })
                .style(bare_input)
                .flex(1.0)
                .build();
            let field_id = field.id;
            field_cell.set(Some(field_id));
            // Up and Down are not used by a single-line field, so they reach the app's key
            // handlers; only act while this field has the focus.
            crate::on_key(move |ev| {
                use ui_events::keyboard::{Key, KeyState, NamedKey};
                if ev.state != KeyState::Down {
                    return false;
                }
                let up = match ev.key {
                    Key::Named(NamedKey::ArrowUp) => true,
                    Key::Named(NamedKey::ArrowDown) => false,
                    _ => return false,
                };
                let focused = crate::window::current_win()
                    .and_then(crate::input::focused_node)
                    .is_some_and(|f| f == field_id);
                if !focused {
                    return false;
                }
                let typed = value.get_untracked();
                let next = history.borrow_mut().step(up, &typed);
                if let Some(text) = next {
                    value.set(text);
                }
                true
            });
            parts.push(
                row((
                    dynamic(palette, move |p| {
                        rich_text([span(prompt.clone()).code().color(p.prompt)])
                    }),
                    field,
                ))
                .style(|s| {
                    s.gap(crate::space(6.0))
                        .padding_xy(crate::space(12.0), crate::space(4.0))
                        .background(palette().input_background)
                })
                .into_any(),
            );
        }

        column(parts).build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget TerminalView);

/// The commands that were submitted, for Up and Down on the input line.
#[derive(Default)]
struct History {
    commands: Vec<String>,
    /// Which command is shown (an index into `commands`); `None`: the line being typed.
    at: Option<usize>,
    /// What was typed before the first Up, to come back to with Down.
    draft: String,
}

impl History {
    fn push(&mut self, command: &str) {
        if self.commands.last().map(String::as_str) != Some(command) {
            self.commands.push(command.to_string());
        }
    }

    fn reset(&mut self) {
        self.at = None;
        self.draft.clear();
    }

    /// The text to show after Up (`up`) or Down; `None` leaves the input as it is.
    fn step(&mut self, up: bool, typed: &str) -> Option<String> {
        if up {
            let at = match self.at {
                None if self.commands.is_empty() => return None,
                None => {
                    self.draft = typed.to_string();
                    self.commands.len() - 1
                }
                Some(0) => 0,
                Some(i) => i - 1,
            };
            self.at = Some(at);
            Some(self.commands[at].clone())
        } else {
            match self.at {
                None => None,
                Some(i) if i + 1 < self.commands.len() => {
                    self.at = Some(i + 1);
                    Some(self.commands[i + 1].clone())
                }
                Some(_) => {
                    self.at = None;
                    Some(std::mem::take(&mut self.draft))
                }
            }
        }
    }
}

/// Tappable chips for what `suggest` offers for the current input.
fn suggestion_row(
    value: deltaui_reactive::Binding<String>,
    suggest: Rc<dyn Fn(&str) -> Vec<String>>,
    field: Rc<std::cell::Cell<Option<crate::NodeId>>>,
) -> AnyView {
    dynamic(
        move || suggest(&value.get()),
        move |items| {
            let chips: Vec<_> = items
                .into_iter()
                .map(|item| {
                    let label = item.clone();
                    let field = field.clone();
                    chip(label).on_click(move || {
                        value.set(item.clone());
                        if let Some(id) = field.get() {
                            crate::focus(id);
                        }
                    })
                })
                .collect();
            wrap(chips).style(|s| s.padding_xy(crate::space(12.0), crate::space(4.0)))
        },
    )
    .into_any()
}

/// A line between the parts of the terminal.
fn separator() -> AnyView {
    container(empty())
        .style(|s| s.height(1.0).background(palette().border))
        .into_any()
}

/// A text field without frame, bar or glow: it sits on the terminal's input line.
fn bare_input(s: crate::Style) -> crate::Style {
    let none = Color::TRANSPARENT;
    s.background(none)
        .border(0.0, none)
        .padding_xy(0.0, 2.0)
        .accent_bar(0.0, none)
        .shadow(0.0, 0.0, 0.0, none)
        .when_hovered(|s| s.border_color(none))
        .when_focused(|s| s.border_color(none).shadow(0.0, 0.0, 0.0, none))
}
