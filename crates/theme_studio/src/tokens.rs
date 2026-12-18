//! The color tokens of a theme: name, meaning and how to read one.

use deltaui::{Color, Theme};

/// One color of a theme.
pub struct Token {
    /// The key in a theme file.
    pub name: &'static str,
    /// What it is for.
    pub doc: &'static str,
    /// Reads it from a theme.
    pub get: fn(&Theme) -> Color,
}

macro_rules! tokens {
    ($($name:ident: $doc:literal),* $(,)?) => {
        /// Every color token, in the order a person thinks about them.
        pub const COLORS: [Token; 22] = [
            $(Token { name: stringify!($name), doc: $doc, get: |t| t.$name }),*
        ];
    };
}

tokens! {
    background: "window background",
    surface: "raised elements such as cards, dialogs, menus",
    control: "background of buttons, checkboxes and other controls",
    control_hover: "control while hovered",
    control_active: "control while pressed",
    control_disabled: "control while disabled",
    input_background: "background of text inputs",
    border: "default border",
    border_hover: "border while hovered",
    border_input: "border of text inputs",
    text: "primary text",
    text_muted: "secondary text: hints, captions",
    text_disabled: "text of disabled controls",
    placeholder: "placeholder text in inputs",
    accent: "primary actions and selection (primary buttons, checked boxes, sliders)",
    accent_hover: "accent while hovered",
    accent_active: "accent while pressed",
    on_accent: "text and icons on the accent color",
    focus: "focus ring",
    danger: "destructive actions and errors",
    success: "success messages",
    warning: "warnings",
}

/// The token called `name`.
pub fn find(name: &str) -> Option<&'static Token> {
    COLORS.iter().find(|t| t.name == name)
}
