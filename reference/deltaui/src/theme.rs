//! Themes: color tokens that are turned into Masonry default properties.
//!
//! The current theme lives in a global signal, so styles that read [`theme()`] update
//! automatically when [`set_theme`] is called.
//!
//! The whole model, with examples, is in `docs/theming.md` in the repository.

use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use deltaui_reactive::{Effect, Owner, Signal};
use masonry::core::{
    DefaultProperties, PropertySet, PropertyStack, PropertyStackId, Selector, Widget,
};
use masonry::layout::{AsUnit, Length};
use masonry::peniko::Color;
use masonry::properties::*;
use masonry::widgets::*;

use crate::bridge;
use crate::style::{Style, Variant};

/// Design tokens. Start from [`Theme::dark`] or [`Theme::light`] and adjust fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Whether this is a dark theme (e.g. to pick icons).
    pub is_dark: bool,
    /// Window background.
    pub background: Color,
    /// Background of raised elements like cards.
    pub surface: Color,
    /// Background of controls (buttons, checkboxes, …).
    pub control: Color,
    /// Control background while hovered.
    pub control_hover: Color,
    /// Control background while pressed.
    pub control_active: Color,
    /// Control background while disabled.
    pub control_disabled: Color,
    /// Default border color.
    pub border: Color,
    /// Border color while hovered.
    pub border_hover: Color,
    /// Border color of text inputs.
    pub border_input: Color,
    /// Background of text inputs.
    pub input_background: Color,
    /// Primary text color.
    pub text: Color,
    /// Secondary text (hints, captions).
    pub text_muted: Color,
    /// Text of disabled controls.
    pub text_disabled: Color,
    /// Placeholder text in inputs.
    pub placeholder: Color,
    /// Accent color for primary actions and selection.
    pub accent: Color,
    /// Accent color while hovered.
    pub accent_hover: Color,
    /// Accent color while pressed.
    pub accent_active: Color,
    /// Text on accent-colored backgrounds.
    pub on_accent: Color,
    /// Focus ring color.
    pub focus: Color,
    /// Destructive actions and errors.
    pub danger: Color,
    /// Success messages.
    pub success: Color,
    /// Warnings.
    pub warning: Color,
    /// Corner radius of controls in px.
    pub radius: f64,
    /// Size of normal text in px. [`font_small`](Self::font_small),
    /// [`font_xsmall`](Self::font_xsmall) and [`font_large`](Self::font_large) derive from it.
    pub font_size: f32,
    /// Base unit for padding and gaps in px; 4 is the default density. Controls scale their
    /// padding with it, and [`space`](Self::space) converts a size written for the default.
    pub spacing: f64,
    /// Border widths and the radii derived from [`radius`](Self::radius); everything unset
    /// follows from the other tokens.
    pub shape: Shape,
    /// Shadows of popups, menus and dialogs (or a glow).
    pub shadows: Shadows,
    /// Per-widget overrides on top of the tokens above; everything unset follows the tokens.
    /// Shared, so reading the theme stays cheap: build it with [`Theme::component`].
    pub components: Arc<Components>,
    /// The dimmed layer behind dialogs (default: translucent black).
    pub scrim: Option<Color>,
    /// Colors of the [`terminal`](crate::terminal).
    pub terminal: TerminalColors,
}

/// Colors of the terminal widget; anything unset is taken from the theme's other colors, so
/// a theme sets only what should differ (Cybercore: its greens).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerminalColors {
    /// Background of the whole terminal (default: [`Theme::surface`]).
    pub background: Option<Color>,
    /// Border and the lines between header, body and input (default: [`Theme::border`]).
    pub border: Option<Color>,
    /// Header bar (default: [`Theme::control`]).
    pub header: Option<Color>,
    /// Title in the header (default: [`Theme::text_muted`]).
    pub title: Option<Color>,
    /// Body text and the cursor's block (default: [`Theme::text`]).
    pub text: Option<Color>,
    /// The prompt (default: [`Theme::accent`]).
    pub prompt: Option<Color>,
    /// Output lines (default: [`Theme::text_muted`]).
    pub output: Option<Color>,
    /// Background of the input line (default: [`Theme::input_background`]).
    pub input_background: Option<Color>,
}

/// [`TerminalColors`] with the defaults filled in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalPalette {
    /// Background of the whole terminal.
    pub background: Color,
    /// Border and separators.
    pub border: Color,
    /// Header bar.
    pub header: Color,
    /// Title in the header.
    pub title: Color,
    /// Body text and the cursor.
    pub text: Color,
    /// The prompt.
    pub prompt: Color,
    /// Output lines.
    pub output: Color,
    /// Input line background.
    pub input_background: Color,
    /// Error lines.
    pub error: Color,
    /// Success lines.
    pub success: Color,
    /// Warning lines.
    pub warning: Color,
    /// Info lines.
    pub info: Color,
}

/// Shape tokens. `Default` leaves every value to be derived, so a theme only sets what it
/// wants to change: `Shape { border_width: Some(2.0), ..Default::default() }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    /// Width of borders in px (default 1).
    pub border_width: Option<f64>,
    /// Corner radius of small elements (default: two thirds of [`Theme::radius`]).
    pub radius_small: Option<f64>,
    /// Corner radius of cards, dialogs, menus and popups (default: 1.5 times [`Theme::radius`]).
    pub radius_large: Option<f64>,
    /// Corner radius of pills such as chips and badges (default: fully round).
    pub radius_pill: Option<f64>,
    /// Which corners are rounded, as factors of the radius (default: all fully). Cybercore's
    /// `Corners { top_left: 0.0, bottom_right: 0.0, ..Corners::default() }` rounds only two
    /// opposite corners.
    pub corners: Corners,
}

/// How much of the radius each corner gets: 1 is the whole radius, 0 a square corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corners {
    /// Top left corner.
    pub top_left: f64,
    /// Top right corner.
    pub top_right: f64,
    /// Bottom right corner.
    pub bottom_right: f64,
    /// Bottom left corner.
    pub bottom_left: f64,
}

impl Default for Corners {
    fn default() -> Self {
        Self {
            top_left: 1.0,
            top_right: 1.0,
            bottom_right: 1.0,
            bottom_left: 1.0,
        }
    }
}

/// A drop shadow; with no offset and an accent color it is a glow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    /// Horizontal offset in px.
    pub x: f64,
    /// Vertical offset in px.
    pub y: f64,
    /// Blur radius in px.
    pub blur: f64,
    /// Color including its opacity.
    pub color: Color,
}

impl Shadow {
    /// A shadow offset by `(x, y)`.
    pub fn new(x: f64, y: f64, blur: f64, color: Color) -> Self {
        Self { x, y, blur, color }
    }

    /// A shadow around the whole element.
    pub fn glow(blur: f64, color: Color) -> Self {
        Self::new(0.0, 0.0, blur, color)
    }
}

/// Shadows by elevation. `Default` keeps the built-in black shadows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shadows {
    /// Tooltips and handles.
    pub small: Option<Shadow>,
    /// Menus, dropdown lists, toasts and date pickers.
    pub medium: Option<Shadow>,
    /// Dialogs and windows.
    pub large: Option<Shadow>,
    /// Lights up the active indicator of tabs and navigation (default: none).
    pub glow: Option<Shadow>,
}

/// Per-widget style overrides. An unset [`Style`] (the default) changes nothing, so a theme
/// lists only the widgets that should look different from what the tokens give:
///
/// ```ignore
/// Theme::dark().component(|c| {
///     c.button = Style::default().radius(0.0).hovered(|s| s.shadow(0.0, 0.0, 8.0, glow));
/// })
/// ```
///
/// The base of a style applies below the theme's own hover, focus and disabled colors, and
/// its states above them. Text color set here is not inherited by the widget's label.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Components {
    /// [`button`](crate::button).
    pub button: Style,
    /// Checkboxes.
    pub checkbox: Style,
    /// Radio buttons.
    pub radio_button: Style,
    /// Switches.
    pub switch: Style,
    /// Dropdown fields.
    pub dropdown: Style,
    /// Text inputs and text areas' frame.
    pub text_input: Style,
    /// Number step inputs.
    pub step_input: Style,
    /// Progress bars.
    pub progress: Style,
    /// Sliders.
    pub slider: Style,
    /// Badges.
    pub badge: Style,
    /// Scroll bars; the color is the thumb's.
    pub scroll_bar: Style,
    /// Every tab and navigation entry; the color is the text's, inherited by its label.
    pub tab: Style,
    /// The selected tab or navigation entry, over [`tab`](Self::tab).
    pub tab_selected: Style,
    /// The strip behind a row of tabs.
    pub tab_list: Style,
    /// Menus, dropdown lists and date pickers (the surface that pops up).
    pub popup: Style,
    /// An entry of a popup; its states are the entry hovered or focused.
    pub popup_item: Style,
    /// The highlighted option of an open dropdown, over [`popup_item`](Self::popup_item).
    pub popup_item_active: Style,
    /// The box of [`card`](crate::card)s.
    pub card: Style,
    /// The box of dialogs.
    pub dialog: Style,
    /// The title of dialogs; the color is the text's.
    pub dialog_title: Style,
}

use crate::style::hex;

impl Theme {
    /// Dark theme based on Tailwind's zinc palette.
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            background: hex(0x18181b),
            surface: hex(0x202024),
            control: hex(0x27272a),
            control_hover: hex(0x323238),
            control_active: hex(0x3f3f46),
            control_disabled: hex(0x1f1f22),
            border: hex(0x3f3f46),
            border_hover: hex(0x71717a),
            border_input: hex(0x52525b),
            input_background: hex(0x111113),
            text: hex(0xf4f4f5),
            text_muted: hex(0xa1a1aa),
            text_disabled: hex(0x71717a),
            placeholder: hex(0x71717a),
            accent: hex(0x3b82f6),
            accent_hover: hex(0x60a5fa),
            accent_active: hex(0x2563eb),
            on_accent: hex(0xffffff),
            focus: hex(0x93c5fd),
            danger: hex(0xef4444),
            success: hex(0x22c55e),
            warning: hex(0xf59e0b),
            radius: 6.0,
            font_size: 15.0,
            spacing: 4.0,
            shape: Shape::default(),
            shadows: Shadows::default(),
            components: Arc::default(),
            scrim: None,
            terminal: TerminalColors::default(),
        }
    }

    /// Light theme based on Tailwind's zinc palette.
    pub fn light() -> Self {
        Self {
            is_dark: false,
            background: hex(0xfafafa),
            surface: hex(0xffffff),
            control: hex(0xffffff),
            control_hover: hex(0xf4f4f5),
            control_active: hex(0xe4e4e7),
            control_disabled: hex(0xf4f4f5),
            border: hex(0xd4d4d8),
            border_hover: hex(0xa1a1aa),
            border_input: hex(0xd4d4d8),
            input_background: hex(0xffffff),
            text: hex(0x18181b),
            text_muted: hex(0x52525b),
            text_disabled: hex(0xa1a1aa),
            placeholder: hex(0xa1a1aa),
            accent: hex(0x2563eb),
            accent_hover: hex(0x3b82f6),
            accent_active: hex(0x1d4ed8),
            on_accent: hex(0xffffff),
            focus: hex(0x2563eb),
            danger: hex(0xdc2626),
            success: hex(0x16a34a),
            warning: hex(0xd97706),
            radius: 6.0,
            font_size: 15.0,
            spacing: 4.0,
            shape: Shape::default(),
            shadows: Shadows::default(),
            components: Arc::default(),
            scrim: None,
            terminal: TerminalColors::default(),
        }
    }

    /// Cyberpunk dark theme after [Cybercore CSS](https://sebyx07.github.io/cybercore-css):
    /// near-black "void" surfaces, neon cyan accent, magenta danger, tight corners, thick
    /// outlined buttons, and a cyan glow instead of drop shadows.
    ///
    /// It is also the example of a theme that sets only what differs: the palette, a few
    /// shape tokens and the glow, with everything else left to [`Default`].
    pub fn cybercore() -> Self {
        let cyan = hex(0x00f0ff);
        let glow = |blur: f64, alpha: f32| Shadow::glow(blur, cyan.with_alpha(alpha));
        Self {
            is_dark: true,
            background: hex(0x0d0e14),
            surface: hex(0x12141d),
            // Cybercore buttons are transparent with a neon outline; the fill is a faint tint.
            control: hex(0x12141d),
            control_hover: hex(0x0f2a33),
            control_active: hex(0x005d6a),
            control_disabled: hex(0x0d0e14),
            border: hex(0x00c4cc),
            border_hover: cyan,
            border_input: hex(0x2a2d3a),
            input_background: hex(0x181a25),
            text: hex(0xf0f1f5),
            text_muted: hex(0x939ab0),
            text_disabled: hex(0x5c647a),
            placeholder: hex(0x5c647a),
            accent: cyan,
            accent_hover: hex(0x54d1db),
            accent_active: hex(0x00c4cc),
            on_accent: hex(0x0d0e14),
            focus: cyan,
            danger: hex(0xff2a6d),
            success: hex(0x05ffa1),
            warning: hex(0xfcee0a),
            // `0 12px 0 12px`: only the top right and bottom left corners are rounded.
            radius: 8.0,
            shape: Shape {
                radius_pill: Some(3.0),
                corners: Corners {
                    top_left: 0.0,
                    bottom_right: 0.0,
                    ..Corners::default()
                },
                ..Shape::default()
            },
            shadows: Shadows {
                small: Some(glow(4.0, 0.25)),
                medium: Some(glow(8.0, 0.3)),
                large: Some(glow(14.0, 0.35)),
                glow: Some(Shadow::glow(3.0, cyan.with_alpha(0.5))),
            },
            // The terminal is green: `--cyber-green-*`.
            terminal: TerminalColors {
                border: Some(hex(0x03a969)),
                header: Some(hex(0x015331)),
                title: Some(hex(0x05ffa1)),
                text: Some(hex(0x43ff83)),
                prompt: Some(cyan),
                output: Some(hex(0xb2b7c7)),
                ..TerminalColors::default()
            },
            // `--cyber-void-500` at 80%.
            scrim: Some(hex(0x0d0e14).with_alpha(0.8)),
            ..Self::dark()
        }
        .component(|c| {
            let hot = glow(6.0, 0.55);
            let soft = glow(5.0, 0.4);
            // `.cyber-btn`: neon outline and text; hovering fills it with the color and the text
            // turns dark.
            let dark = hex(0x0d0e14);
            c.button = Style::default()
                .color(cyan)
                .border(2.0, cyan)
                .hovered(|s| {
                    s.background(cyan)
                        .border_color(cyan)
                        .color(dark)
                        .shadow_of(hot)
                })
                .focused(|s| s.shadow_of(hot))
                .pressed(|s| s.background(hex(0x00c4cc)).color(dark));
            // Inputs sit on `--color-bg-tertiary` and light up when focused.
            // Inputs are borderless and sharp-cornered: a field on a darker ground with the 3 px
            // bar of `.cyber-input` (cyan) or `.cyber-select` (magenta) at its left, painted over
            // the edge, so the left padding makes room. Focus lights it up.
            let none = Color::TRANSPARENT;
            c.text_input = Style::default()
                .border(0.0, none)
                .radius(0.0)
                .accent_bar(3.0, cyan)
                .padding_each(7.0, 11.0, 7.0, 15.0)
                .focused(|s| s.shadow_of(soft));
            c.dropdown = Style::default()
                .border(0.0, none)
                .radius(0.0)
                .accent_bar(3.0, hex(0xff2a6d))
                .padding_each(7.0, 15.0, 7.0, 19.0)
                .hovered(|s| s.shadow_of(soft))
                .focused(|s| s.shadow_of(soft));
            c.step_input = Style::default()
                .border(0.0, none)
                .radius(0.0)
                .background(hex(0x181a25))
                .focused(|s| s.shadow_of(soft));
            c.checkbox = Style::default().focused(|s| s.shadow_of(hot));
            c.switch = Style::default().focused(|s| s.shadow_of(hot));
            c.scroll_bar = Style::default().color(cyan.with_alpha(0.4));
            // `.cyber-tab`: flat, uppercase-ish chrome on a thin strip, the selected one
            // cyan on a lighter ground (with the glowing line from `Shadows::glow`).
            c.tab = Style::default()
                .radius(0.0)
                .background(hex(0x12141d))
                .color(hex(0xb2b7c7))
                .hovered(|s| s.background(hex(0x1f2230)).color(hex(0xf0f1f5)));
            c.tab_selected = Style::default()
                .background(hex(0x181a25))
                .color(cyan)
                .hovered(|s| s.background(hex(0x1f2230)).color(cyan));
            // `.cyber-dropdown__menu`: cyan bar on the left, items brighten to cyan.
            c.popup = Style::default()
                .border(1.0, hex(0x2a2d3a))
                .background(hex(0x12141d))
                .accent_bar(3.0, cyan)
                .padding_each(4.0, 4.0, 4.0, 7.0);
            c.popup_item = Style::default()
                .color(hex(0xb2b7c7))
                .hovered(|s| s.color(cyan).background(cyan.with_alpha(0.1)))
                .focused(|s| s.color(cyan).background(cyan.with_alpha(0.15)));
            c.popup_item_active = Style::default()
                .color(cyan)
                .background(cyan.with_alpha(0.15));
            // `.cyber-modal__dialog`: thin default border, glow, the title in accent.
            // `.cyber-card`: the thin default border and the corner brackets of modals.
            c.card = Style::default()
                .border(1.0, hex(0x2a2d3a))
                .corner_marks(30.0, 2.0, cyan);
            c.dialog = Style::default()
                .border(1.0, hex(0x2a2d3a))
                .corner_marks(30.0, 2.0, cyan);
            c.dialog_title = Style::default().color(cyan);
            c.tab_list = Style::default().background(hex(0x2a2d3a)).padding(2.0);
        })
    }

    /// Changes the per-widget overrides: `Theme::dark().component(|c| c.button = …)`.
    pub fn component(mut self, f: impl FnOnce(&mut Components)) -> Self {
        f(Arc::make_mut(&mut self.components));
        self
    }

    /// Width of borders in px.
    pub fn border_width(&self) -> f64 {
        self.shape.border_width.unwrap_or(1.0)
    }

    /// `radius` px in the theme's corner shape ([`Shape::corners`]).
    pub fn corner_radius(&self, radius: f64) -> CornerRadius {
        let c = self.shape.corners;
        CornerRadius::new(
            Length::px(radius * c.top_left),
            Length::px(radius * c.top_right),
            Length::px(radius * c.bottom_right),
            Length::px(radius * c.bottom_left),
        )
    }

    /// The color for text on a `background`: [`text`](Self::text) or
    /// [`on_accent`](Self::on_accent) if either reads well (contrast of at least 4.5), else
    /// whichever of those, black and white contrasts most.
    pub fn text_on(&self, background: Color) -> Color {
        let ratio = |c: Color| contrast_ratio(c, background);
        for color in [self.text, self.on_accent] {
            if ratio(color) >= 4.5 {
                return color;
            }
        }
        [self.text, self.on_accent, Color::BLACK, Color::WHITE]
            .into_iter()
            .max_by(|a, b| ratio(*a).total_cmp(&ratio(*b)))
            .unwrap_or(self.text)
    }

    /// The dimmed layer behind dialogs.
    pub fn scrim_color(&self) -> Color {
        self.scrim
            .unwrap_or(Color::BLACK.with_alpha(if self.is_dark { 0.55 } else { 0.35 }))
    }

    /// The terminal's colors with the defaults filled in.
    pub fn terminal_palette(&self) -> TerminalPalette {
        let c = &self.terminal;
        TerminalPalette {
            background: c.background.unwrap_or(self.surface),
            border: c.border.unwrap_or(self.border),
            header: c.header.unwrap_or(self.control),
            title: c.title.unwrap_or(self.text_muted),
            text: c.text.unwrap_or(self.text),
            prompt: c.prompt.unwrap_or(self.accent),
            output: c.output.unwrap_or(self.text_muted),
            input_background: c.input_background.unwrap_or(self.input_background),
            error: self.danger,
            success: self.success,
            warning: self.warning,
            info: self.accent,
        }
    }

    /// Glow of the active tab indicator, if the theme has one.
    pub fn glow(&self) -> Option<Shadow> {
        self.shadows.glow
    }

    /// Corner radius of pills (chips, badges).
    pub fn radius_pill(&self) -> f64 {
        self.shape.radius_pill.unwrap_or(999.0)
    }

    /// Shadow of tooltips and handles.
    pub fn shadow_small(&self) -> Shadow {
        self.shadows
            .small
            .unwrap_or(Shadow::new(0.0, 2.0, 8.0, Color::BLACK.with_alpha(0.25)))
    }

    /// Shadow of menus, dropdown lists and toasts.
    pub fn shadow_medium(&self) -> Shadow {
        self.shadows
            .medium
            .unwrap_or(Shadow::new(0.0, 6.0, 20.0, Color::BLACK.with_alpha(0.3)))
    }

    /// Shadow of dialogs and windows.
    pub fn shadow_large(&self) -> Shadow {
        self.shadows
            .large
            .unwrap_or(Shadow::new(0.0, 12.0, 32.0, Color::BLACK.with_alpha(0.4)))
    }

    /// `px` scaled by the spacing: `space(8.0)` is 8 px at the default spacing of 4 and 12 px
    /// at 6. Use it in styles that should follow the density: `s.padding(theme().space(8.0))`.
    pub fn space(&self, px: f64) -> f64 {
        (px * self.spacing / 4.0).round()
    }

    /// Size of secondary text (hints, tooltips) in px.
    pub fn font_small(&self) -> f32 {
        (self.font_size * 0.85).round()
    }

    /// Size of captions and dense labels in px.
    pub fn font_xsmall(&self) -> f32 {
        (self.font_size * 0.8).round()
    }

    /// Size of titles (dialogs, cards) in px.
    pub fn font_large(&self) -> f32 {
        (self.font_size * 1.15).round()
    }

    /// Corner radius of small elements inside controls (list items, tabs, checkboxes).
    pub fn radius_small(&self) -> f64 {
        self.shape
            .radius_small
            .unwrap_or_else(|| (self.radius * 2.0 / 3.0).round())
    }

    /// Corner radius of large surfaces (cards, dialogs, menus, popups).
    pub fn radius_large(&self) -> f64 {
        self.shape
            .radius_large
            .unwrap_or_else(|| (self.radius * 1.5).round())
    }

    /// The theme as Rust source, ready to paste into an app:
    /// `Theme { is_dark: true, background: hex(0x18181b), … }`.
    pub fn to_rust(&self) -> String {
        let color = |c: Color| {
            let c = c.to_rgba8();
            if c.a == 255 {
                format!("hex(0x{:02x}{:02x}{:02x})", c.r, c.g, c.b)
            } else {
                format!("rgba({}, {}, {}, {})", c.r, c.g, c.b, c.a)
            }
        };
        let fields = [
            ("background", self.background),
            ("surface", self.surface),
            ("control", self.control),
            ("control_hover", self.control_hover),
            ("control_active", self.control_active),
            ("control_disabled", self.control_disabled),
            ("border", self.border),
            ("border_hover", self.border_hover),
            ("border_input", self.border_input),
            ("input_background", self.input_background),
            ("text", self.text),
            ("text_muted", self.text_muted),
            ("text_disabled", self.text_disabled),
            ("placeholder", self.placeholder),
            ("accent", self.accent),
            ("accent_hover", self.accent_hover),
            ("accent_active", self.accent_active),
            ("on_accent", self.on_accent),
            ("focus", self.focus),
            ("danger", self.danger),
            ("success", self.success),
            ("warning", self.warning),
        ];
        let mut out = format!("Theme {{\n    is_dark: {},\n", self.is_dark);
        for (name, value) in fields {
            out.push_str(&format!("    {name}: {},\n", color(value)));
        }
        out.push_str(&format!("    radius: {:?},\n", self.radius));
        out.push_str(&format!("    font_size: {:?},\n", self.font_size));
        out.push_str(&format!("    spacing: {:?},\n", self.spacing));
        // Shape and shadows are written only when set; the per-widget overrides are not.
        if self.shape != Shape::default() {
            out.push_str(&format!("    shape: {:?},\n", self.shape));
        }
        if self.shadows != Shadows::default() {
            out.push_str(&format!("    shadows: {:?},\n", self.shadows));
        }
        out.push_str("    ..Theme::dark()\n}");
        out
    }

    /// Builds Masonry default properties plus the per-widget-type stacks.
    pub(crate) fn build(&self) -> BuiltTheme {
        let mut b = Builder::default();
        // Text takes its color from the closest ancestor that sets one (CSS `color`).
        b.defaults.register_inherited::<ContentColor>();
        let t = self;
        let radius = t.corner_radius(t.radius);
        let radius_small = t.corner_radius(t.radius_small());
        let border = Length::px(t.border_width());
        let pill = Length::px(t.radius_pill());
        let c = &*t.components;
        let sp = |px: f64| Length::px(t.space(px));
        let hovered = || Selector::new().with_hovered(true);
        let focused = || Selector::new().with_focused(true);
        let active = || Selector::new().with_active(true);
        let disabled = || Selector::new().with_disabled(true);

        // Button
        b.props::<Button>()
            .with(Padding::from_vh(sp(6.0), sp(14.0)))
            .with(radius)
            .with(BorderWidth::all(border))
            .with(Background::Color(t.control))
            .with(BorderColor::new(t.border));
        b.stack_with::<Button>(
            &c.button,
            &[
                (
                    hovered(),
                    PropertySet::new()
                        .with(Background::Color(t.control_hover))
                        .with(BorderColor::new(t.border_hover)),
                ),
                (focused(), PropertySet::one(BorderColor::new(t.focus))),
                (
                    active(),
                    PropertySet::one(Background::Color(t.control_active)),
                ),
                (
                    disabled(),
                    PropertySet::new()
                        .with(Background::Color(t.control_disabled))
                        .with(BorderColor::new(t.border)),
                ),
            ],
        );

        // Checkbox and radio paint `Background` behind box *and* label, so keep it clear.
        b.props::<Checkbox>()
            .with(radius_small)
            .with(BorderWidth::all(border))
            .with(Background::Color(Color::TRANSPARENT))
            .with(BorderColor::new(t.border_input))
            .with(CheckmarkStrokeWidth { width: 2.0 })
            .with(CheckmarkColor { color: t.text });
        b.stack_with::<Checkbox>(
            &c.checkbox,
            &[
                (
                    hovered(),
                    PropertySet::one(BorderColor::new(t.border_hover)),
                ),
                (focused(), PropertySet::one(BorderColor::new(t.focus))),
                (
                    disabled(),
                    PropertySet::one(CheckmarkColor {
                        color: t.text_disabled,
                    }),
                ),
            ],
        );

        // RadioButton
        b.props::<RadioButton>()
            .with(BorderWidth::all(border))
            .with(Background::Color(Color::TRANSPARENT))
            .with(BorderColor::new(t.border_input))
            .with(CheckmarkColor { color: t.accent });
        b.stack_with::<RadioButton>(
            &c.radio_button,
            &[
                (
                    hovered(),
                    PropertySet::one(BorderColor::new(t.border_hover)),
                ),
                (focused(), PropertySet::one(BorderColor::new(t.focus))),
                (
                    disabled(),
                    PropertySet::one(CheckmarkColor {
                        color: t.text_disabled,
                    }),
                ),
            ],
        );

        // Switch
        b.props::<Switch>()
            .with(CornerRadius::all(Length::px(t.radius_pill().min(10.0))))
            .with(BorderWidth::all(border))
            .with(Background::Color(t.control_active))
            .with(BorderColor::new(t.border))
            .with(ThumbColor(Color::WHITE))
            .with(ThumbRadius(8.px()))
            .with(TrackThickness(20.px()));
        b.stack_with::<Switch>(
            &c.switch,
            &[
                (
                    hovered(),
                    PropertySet::one(BorderColor::new(t.border_hover)),
                ),
                (focused(), PropertySet::one(BorderColor::new(t.focus))),
                (
                    Selector::classes(&["#toggled"]),
                    PropertySet::new()
                        .with(Background::Color(t.accent))
                        .with(BorderColor::new(t.accent))
                        // The knob on the accent color is what text on it is.
                        .with(ThumbColor(t.on_accent)),
                ),
                (
                    active(),
                    PropertySet::one(Background::Color(t.accent_active)),
                ),
                (
                    disabled(),
                    PropertySet::one(Background::Color(t.control_disabled)),
                ),
            ],
        );

        // Selector (dropdown) and its items
        b.props::<masonry::widgets::Selector>()
            .with(Padding::from_vh(sp(6.0), sp(14.0)))
            .with(radius)
            .with(BorderWidth::all(border))
            .with(Background::Color(t.control))
            .with(BorderColor::new(t.border));
        b.stack_with::<masonry::widgets::Selector>(
            &c.dropdown,
            &[
                (
                    active(),
                    PropertySet::one(Background::Color(t.control_active)),
                ),
                (
                    disabled(),
                    PropertySet::one(Background::Color(t.control_disabled)),
                ),
                (
                    hovered(),
                    PropertySet::one(BorderColor::new(t.border_hover)),
                ),
                (focused(), PropertySet::one(BorderColor::new(t.focus))),
            ],
        );
        b.props::<SelectorItem>()
            .with(Padding::from_vh(sp(6.0), sp(14.0)))
            .with(Background::Color(t.surface));
        b.stack::<SelectorItem>(&[
            (
                hovered(),
                PropertySet::one(Background::Color(t.control_hover)),
            ),
            (
                active(),
                PropertySet::one(Background::Color(t.control_active)),
            ),
            (
                disabled(),
                PropertySet::one(Background::Color(t.control_disabled)),
            ),
        ]);

        // Layout containers
        b.props::<Flex>().with(Gap::new(sp(8.0)));
        b.props::<Grid>().with(Gap::ZERO);

        // TextInput and TextArea
        b.props::<TextInput>()
            .with(Padding::from_vh(sp(6.0), sp(10.0)))
            .with(radius)
            .with(BorderWidth::all(border))
            .with(BorderColor::new(t.border_input))
            .with(PlaceholderColor::new(t.placeholder))
            .with(CaretColor { color: t.text })
            .with(SelectionColor {
                color: t.accent.with_alpha(0.45),
            })
            .with(Background::Color(t.input_background));
        b.props::<crate::widgets::PasswordWidget>()
            .with(PlaceholderColor::new(t.placeholder))
            .with(Padding::from_vh(sp(6.0), sp(10.0)))
            .with(radius)
            .with(BorderWidth::all(border))
            .with(BorderColor::new(t.border_input))
            .with(ContentColor::new(t.text))
            .with(CaretColor { color: t.text })
            .with(SelectionColor {
                color: t.accent.with_alpha(0.45),
            })
            .with(Background::Color(t.input_background));
        b.stack_with::<crate::widgets::PasswordWidget>(
            &c.text_input,
            &[
                (
                    hovered(),
                    PropertySet::one(BorderColor::new(t.border_hover)),
                ),
                (focused(), PropertySet::one(BorderColor::new(t.focus))),
                (
                    disabled(),
                    PropertySet::one(Background::Color(t.control_disabled)),
                ),
            ],
        );
        b.stack_with::<TextInput>(
            &c.text_input,
            &[
                (
                    Selector::classes(&["#unfocused"]),
                    PropertySet::one(SelectionColor {
                        color: t.text_disabled.with_alpha(0.45),
                    }),
                ),
                (
                    hovered(),
                    PropertySet::one(BorderColor::new(t.border_hover)),
                ),
                (focused(), PropertySet::one(BorderColor::new(t.focus))),
                (
                    disabled(),
                    PropertySet::one(Background::Color(t.control_disabled)),
                ),
            ],
        );
        for editable in [false, true] {
            macro_rules! text_area {
                ($ty:ty) => {
                    b.props::<$ty>()
                        .with(ContentColor::new(t.text))
                        .with(TextSize(t.font_size))
                        .with(CaretColor { color: t.text })
                        .with(SelectionColor {
                            color: t.accent.with_alpha(0.45),
                        });
                    b.stack::<$ty>(&[(
                        disabled(),
                        PropertySet::one(ContentColor::new(t.text_disabled)),
                    )]);
                };
            }
            if editable {
                text_area!(TextArea<true>);
            } else {
                text_area!(TextArea<false>);
            }
        }

        // Text
        b.props::<Label>()
            .with(ContentColor::new(t.text))
            .with(TextSize(t.font_size));
        b.stack::<Label>(&[(
            disabled(),
            PropertySet::one(ContentColor::new(t.text_disabled)),
        )]);
        b.props::<Prose>()
            .with(ContentColor::new(t.text))
            .with(TextSize(t.font_size));
        b.props::<crate::widgets::IconWidget>()
            .with(ContentColor::new(t.text));
        b.stack::<crate::widgets::IconWidget>(&[(
            disabled(),
            PropertySet::one(ContentColor::new(t.text_disabled)),
        )]);
        b.props::<crate::widgets::RichTextWidget>()
            .with(ContentColor::new(t.text))
            .with(TextSize(t.font_size));
        b.stack::<crate::widgets::RichTextWidget>(&[(
            disabled(),
            PropertySet::one(ContentColor::new(t.text_disabled)),
        )]);
        b.props::<crate::widgets::SvgWidget>()
            .with(ContentColor::new(t.text));

        // Indicators
        b.props::<ProgressBar>()
            .with(radius_small)
            .with(BorderWidth::all(border))
            .with(Background::Color(t.control))
            .with(BorderColor::new(t.border))
            .with(BarColor(t.accent));
        b.stack_with::<ProgressBar>(&c.progress, &[]);
        // Scroll bars (also the one inside multi-line text fields).
        b.props::<masonry::widgets::ScrollBar>()
            .with(ContentColor::new(t.border_hover.with_alpha(0.85)))
            .with(BorderColor::new(t.border));
        b.stack_with::<masonry::widgets::ScrollBar>(&c.scroll_bar, &[]);
        b.props::<Slider>()
            .with(TrackThickness(4.px()))
            .with(TrackColor {
                active: t.accent,
                inactive: t.control_active,
            })
            // The knob is what text on the accent color is, like the switch's, and takes the
            // shape of the pill radius (a circle unless the theme squares its pills).
            .with(ThumbColor(t.on_accent))
            .with(CornerRadius::all(Length::px(t.radius_pill().min(7.0))))
            .with(ThumbRadius(7.px()));
        b.stack_with::<Slider>(
            &c.slider,
            &[
                (
                    hovered(),
                    PropertySet::one(BorderColor::new(t.border_hover)),
                ),
                (focused(), PropertySet::one(BorderColor::new(t.focus))),
            ],
        );
        b.props::<crate::widgets::SpinnerWidget>()
            .with(TrackColor {
                active: t.accent,
                inactive: t.control_active,
            })
            .with(TrackThickness(3.px()))
            .with(AnimationDuration { seconds: 0.9 });
        b.props::<Spinner>()
            .with(TrackColor {
                active: t.text,
                inactive: Color::TRANSPARENT,
            })
            .with(TrackThickness(4.px()))
            .with(AnimationDuration { seconds: 1.2 });
        b.props::<Badge>()
            .with(Padding::from_vh(sp(2.0), sp(6.0)))
            .with(CornerRadius::all(pill))
            .with(BorderWidth::all(0.px()))
            .with(Background::Color(t.accent))
            .with(ContentColor::new(t.on_accent));
        b.stack_with::<Badge>(&c.badge, &[]);
        b.props::<crate::widgets::CollapsibleWidget>()
            .with(ContentColor::new(t.text_muted))
            .with(BorderColor::new(t.focus));
        b.props::<Divider>().with(ContentColor::new(t.border));
        b.props::<DisclosureButton>()
            .with(ContentColor::new(t.text_muted))
            .with(Dimensions::fixed(
                Length::const_px(16.),
                Length::const_px(16.),
            ))
            .with(Padding::all(4.px()));

        macro_rules! step_inputs {
            ($($ty:ty),*) => {$(
                b.props::<StepInput<$ty>>()
                        .with(Padding::from_vh(sp(6.0), sp(0.0)))
                        .with(radius)
                        .with(BorderWidth::all(border))
                        .with(ContentColor::new(t.text))
                        .with(Background::Color(t.control))
                        .with(BorderColor::new(t.border));
                b.stack_with::<StepInput<$ty>>(&c.step_input, &[
                    (disabled(), PropertySet::new().with(ContentColor::new(t.text_disabled)).with(Background::Color(t.control_disabled))),
                    (hovered(), PropertySet::one(BorderColor::new(t.border_hover))),
                    (focused(), PropertySet::one(BorderColor::new(t.focus))),
                ]);
            )*};
        }
        step_inputs!(u8, i8, u16, i16, u32, i32, u64, i64, usize, isize, f32, f64);

        let mut text_colors = HashMap::new();
        if let Some(color) = t.components.button.text_color() {
            text_colors.insert(TypeId::of::<Button>(), color);
        }
        BuiltTheme {
            defaults: Arc::new(b.defaults),
            stacks: b.stacks,
            text_colors,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

#[derive(Default)]
struct Builder {
    defaults: DefaultProperties,
    stacks: HashMap<TypeId, PropertyStack>,
}

impl Builder {
    fn props<W: Widget>(&mut self) -> DefaultsFor<'_, W> {
        DefaultsFor(&mut self.defaults, std::marker::PhantomData)
    }

    fn stack<W: Widget>(&mut self, layers: &[(Selector, PropertySet)]) {
        self.stack_with::<W>(&Style::default(), layers);
    }

    /// The theme's states for `W` with the component's style around them: its base below the
    /// theme's states, its own states above.
    fn stack_with<W: Widget>(&mut self, component: &Style, layers: &[(Selector, PropertySet)]) {
        if layers.is_empty() && *component == Style::default() {
            return;
        }
        let mut stack = PropertyStack::new();
        component.push_base_layer(&mut stack);
        for (selector, props) in layers {
            stack.push_layer(selector.clone(), props.clone());
        }
        component.push_variant_layers(&mut stack);
        self.defaults.insert_stack::<W>(stack.clone());
        self.stacks.insert(TypeId::of::<W>(), stack);
    }
}

struct DefaultsFor<'a, W>(&'a mut DefaultProperties, std::marker::PhantomData<W>);

impl<W: Widget> DefaultsFor<'_, W> {
    fn with<P: masonry::core::Property>(self, value: P) -> Self {
        self.0.insert::<W, P>(value);
        self
    }
}

pub(crate) struct BuiltTheme {
    pub defaults: Arc<DefaultProperties>,
    /// The theme's own stack for each widget type, so custom styles can build on it.
    pub stacks: HashMap<TypeId, PropertyStack>,
    /// The text color the theme gives the widget types whose [`Components`] slot has one
    /// (buttons).
    pub text_colors: HashMap<TypeId, Color>,
}

// --- MARK: Global state

thread_local! {
    static THEME: RefCell<Option<Signal<Theme>>> = const { RefCell::new(None) };
    static BUILT: RefCell<Option<(Theme, Rc<BuiltTheme>)>> = const { RefCell::new(None) };
    /// Property stacks for custom styles, shared between widgets with identical styles
    /// (reference counted) and rebuilt when the theme changes.
    static STYLED: RefCell<Vec<SharedStack>> = const { RefCell::new(Vec::new()) };
    /// Stacks waiting to be added to the widget trees, and whether the op that does it is
    /// queued: everything collected before it runs is added with one pass over the tree.
    static PENDING_STACKS: RefCell<Vec<(PropertyStackId, PropertyStack)>> =
        const { RefCell::new(Vec::new()) };
    static FLUSH_QUEUED: Cell<bool> = const { Cell::new(false) };
}

fn theme_signal() -> Signal<Theme> {
    THEME.with(|t| {
        *t.borrow_mut().get_or_insert_with(|| {
            // The theme outlives every component, so it gets its own root.
            let owner = Owner::new_root();
            owner.with(|| {
                let theme = Signal::new(Theme::default());
                // Push theme changes into the widget tree.
                let mut first = true;
                Effect::new(move || {
                    theme.track();
                    if std::mem::take(&mut first) {
                        return;
                    }
                    let built = built_theme();
                    let defaults = built.defaults.clone();
                    // Every stack is composed again below, including the ones still waiting.
                    PENDING_STACKS.with(|p| p.borrow_mut().clear());
                    let stacks: Vec<_> = STYLED.with(|s| {
                        s.borrow()
                            .iter()
                            .map(|e| (e.id, compose_stack(&built, e.type_id, &e.style)))
                            .collect()
                    });
                    // One pass over the tree for everything: one pass per stack was most of
                    // the time of a theme change.
                    bridge::queue_tree_op(move |tree| {
                        tree.replace_theme_properties(defaults, stacks)
                    });
                });
                theme
            })
        })
    })
}

/// The current theme. Reading it inside a style or effect subscribes to theme changes.
pub fn theme() -> Theme {
    theme_signal().get()
}

/// The current theme without subscribing to it.
pub(crate) fn theme_untracked() -> Theme {
    theme_signal().get_untracked()
}

/// Reads a single value from the current theme (avoids cloning the whole theme).
pub fn theme_with<R>(f: impl FnOnce(&Theme) -> R) -> R {
    theme_signal().with(f)
}

/// `px` scaled by the theme's spacing; see [`Theme::space`]. Reading it in a style makes the
/// style follow theme changes.
pub fn space(px: f64) -> f64 {
    theme_signal().with(|t| t.space(px))
}

/// Width of borders in the current theme.
pub fn border_width() -> f64 {
    theme_with(Theme::border_width)
}

/// Corner radius of pills (chips, badges) in the current theme.
pub fn radius_pill() -> f64 {
    theme_with(Theme::radius_pill)
}

/// Shadow of tooltips and handles in the current theme.
pub fn shadow_small() -> Shadow {
    theme_with(Theme::shadow_small)
}

/// Shadow of menus, dropdown lists and toasts in the current theme.
pub fn shadow_medium() -> Shadow {
    theme_with(Theme::shadow_medium)
}

/// Shadow of dialogs and windows in the current theme.
pub fn shadow_large() -> Shadow {
    theme_with(Theme::shadow_large)
}

/// Relative luminance (WCAG) of an opaque color.
fn luminance(color: Color) -> f64 {
    let c = color.to_rgba8();
    let lin = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG contrast ratio between two colors (1 to 21).
fn contrast_ratio(a: Color, b: Color) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `s` as the surface of a popup (menu, dropdown list), with the theme's overrides.
pub(crate) fn popup_style(s: Style) -> Style {
    theme_with(|t| s.merged(&t.components.popup))
}

/// `s` as an entry of a popup; `active` for the highlighted option of a dropdown.
pub(crate) fn popup_item_style(s: Style, active: bool) -> Style {
    theme_with(|t| {
        let s = s.merged(&t.components.popup_item);
        if active {
            s.merged(&t.components.popup_item_active)
        } else {
            s
        }
    })
}

/// Switches the theme of the whole app.
pub fn set_theme(theme: Theme) {
    theme_signal().set_if_changed(theme);
}

/// Updates the current theme in place: `update_theme(|t| t.accent = rgb(…))`.
pub fn update_theme(f: impl FnOnce(&mut Theme)) {
    let mut theme = theme_signal().get_untracked();
    f(&mut theme);
    set_theme(theme);
}

/// The built form of the current theme (cached).
pub(crate) fn built_theme() -> Rc<BuiltTheme> {
    let current = theme_signal().get_untracked();
    BUILT.with(|b| {
        let mut b = b.borrow_mut();
        match &*b {
            Some((theme, built)) if *theme == current => built.clone(),
            _ => {
                let built = Rc::new(current.build());
                *b = Some((current, built.clone()));
                built
            }
        }
    })
}

/// Fresh default properties for the current theme (Masonry wants them by value at startup).
pub(crate) fn default_properties() -> DefaultProperties {
    let current = theme_signal().get_untracked();
    Arc::try_unwrap(current.build().defaults).unwrap_or_else(|_| unreachable!())
}

fn compose_stack(built: &BuiltTheme, type_id: TypeId, style: &Style) -> PropertyStack {
    let mut stack = built.stacks.get(&type_id).cloned().unwrap_or_default();
    style.push_layers(&mut stack);
    // The theme's hover text color (a button's) was made for the theme's hover background. A
    // style with a hover background of its own and no hover text color keeps the text as it is.
    if style.sets_hover_background()
        && style.variant_text_color(Variant::Hovered).is_none()
        && let Some(color) = style
            .text_color()
            .or(built.text_colors.get(&type_id).copied())
    {
        let hovered = PropertySet::one(ContentColor::new(color));
        stack.push_layer(Variant::Hovered.selector(), hovered.clone());
        stack.push_layer(Selector::classes(&[masonry::core::HOVERED_WITHIN]), hovered);
    }
    stack
}

struct SharedStack {
    id: PropertyStackId,
    type_id: TypeId,
    style: Style,
    refs: usize,
}

/// Returns a property stack for widgets of `type_id` with `style`, layered on the theme's
/// stack for that type. Identical (type, style) pairs share one stack, because adding a
/// stack makes Masonry re-run its passes over the whole tree (see [`queue_stack`]). Pair with [`release_stack`].
pub(crate) fn acquire_stack(type_id: TypeId, style: &Style) -> PropertyStackId {
    let existing = STYLED.with(|s| {
        let mut stacks = s.borrow_mut();
        let entry = stacks
            .iter_mut()
            .find(|e| e.type_id == type_id && e.style == *style)?;
        entry.refs += 1;
        Some(entry.id)
    });
    if let Some(id) = existing {
        return id;
    }
    let id = PropertyStackId::next();
    let stack = compose_stack(&built_theme(), type_id, style);
    STYLED.with(|s| {
        s.borrow_mut().push(SharedStack {
            id,
            type_id,
            style: style.clone(),
            refs: 1,
        });
    });
    queue_stack(id, stack);
    id
}

/// Adds `stack` to the widget trees. Masonry walks the whole tree and runs its passes for
/// every change it is given, so the stacks added in one go are added together.
fn queue_stack(id: PropertyStackId, stack: PropertyStack) {
    PENDING_STACKS.with(|p| p.borrow_mut().push((id, stack)));
    queue_flush();
}

fn queue_flush() {
    if !FLUSH_QUEUED.replace(true) {
        bridge::queue_tree_op(|tree| {
            FLUSH_QUEUED.set(false);
            let added = PENDING_STACKS.with(|p| std::mem::take(&mut *p.borrow_mut()));
            if !added.is_empty() {
                tree.update_property_stacks(added, Vec::new());
            }
        });
    }
}

/// Number of distinct custom style stacks currently alive (for tests and diagnostics).
#[cfg_attr(not(feature = "testing"), allow(dead_code))]
pub(crate) fn shared_stack_count() -> usize {
    STYLED.with(|s| s.borrow().len())
}

/// Gives up one reference to a stack from [`acquire_stack`]; unused stacks are removed.
pub(crate) fn release_stack(id: PropertyStackId) {
    let unused = STYLED.with(|s| {
        let mut stacks = s.borrow_mut();
        let index = stacks.iter().position(|e| e.id == id)?;
        stacks[index].refs -= 1;
        (stacks[index].refs == 0).then(|| stacks.swap_remove(index))
    });
    if unused.is_some() {
        bridge::queue_tree_op(move |tree| tree.update_property_stacks(Vec::new(), vec![id]));
    }
}
