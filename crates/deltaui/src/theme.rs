//! Themes: color tokens and the default look of every widget.
//!
//! The current theme lives in a global signal, so styles that read [`theme()`] update
//! automatically when [`set_theme`] is called.
//!
//! The whole model, with examples, is in `docs/theming.md` in the repository.

use std::cell::RefCell;
use std::sync::Arc;

use crate::layout::Length;
use crate::properties::*;
use deltaui_reactive::{Owner, Signal};
use peniko::Color;

use crate::style::Style;

/// `a` moved `t` (0–1) of the way to `b`, in sRGB; alpha is kept from `a`.
fn mix(a: Color, b: Color, t: f32) -> Color {
    let (x, y) = (a.components, b.components);
    Color::new([
        x[0] + (y[0] - x[0]) * t,
        x[1] + (y[1] - x[1]) * t,
        x[2] + (y[2] - x[2]) * t,
        x[3],
    ])
}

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
    /// Family of text without a family of its own (buttons, labels, inputs). `None`: leave the
    /// default font as it is. The font has to be registered (`App::font`) or installed; a theme
    /// change switches the family of the whole app.
    pub font_family: Option<&'static str>,
    /// Family of `.mono()` text, code and the terminal, like [`font_family`](Self::font_family).
    pub mono_family: Option<&'static str>,
    /// Base unit for padding and gaps in px; 4 is the default density. Controls scale their
    /// padding with it, and [`space`](Self::space) converts a size written for the default.
    pub spacing: f64,
    /// Height of single-line controls in px at the default spacing (default 36): text fields,
    /// dropdowns, buttons with text, and the rows [`labelled`](crate::labelled) builds, so a
    /// form keeps one rhythm. Scales with [`spacing`](Self::spacing); controls with taller
    /// content grow past it. Read it with [`control_height`](crate::control_height).
    pub control_height: f64,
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
    /// Scroll bars and how far the mouse wheel scrolls.
    pub scrollbar: ScrollbarStyle,
    /// How long changes of state, movements, appearing and going away take
    /// ([`Motion::NONE`](crate::Motion::NONE): no motion). Off under
    /// [`reduced_motion`](crate::reduced_motion) whatever it says.
    pub motion: crate::motion::Motion,
    /// The widths where layouts change: [`is_compact`](crate::is_compact),
    /// [`size_class`](crate::size_class) and [`responsive`](crate::responsive) read them.
    pub breakpoints: Breakpoints,
}

/// Widths (logical px) where layouts change. Below `compact` is a phone or a narrow window,
/// from `wide` on a wide desktop window; in between is [`SizeClass::Regular`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Breakpoints {
    /// Below this width a layout is [`SizeClass::Compact`] (default 760).
    pub compact: f64,
    /// From this width on a layout is [`SizeClass::Wide`] (default 1200).
    pub wide: f64,
}

impl Default for Breakpoints {
    fn default() -> Self {
        Self {
            compact: crate::widgets::COMPACT_WIDTH,
            wide: 1200.0,
        }
    }
}

impl Breakpoints {
    /// The class of a window or view `width` px wide.
    pub fn class(&self, width: f64) -> SizeClass {
        if width < self.compact {
            SizeClass::Compact
        } else if width >= self.wide {
            SizeClass::Wide
        } else {
            SizeClass::Regular
        }
    }
}

/// How much room a layout has, by the theme's [`Breakpoints`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SizeClass {
    /// A phone or a narrow window: one column, navigation in a drawer.
    Compact,
    /// A laptop or a half-screen window.
    Regular,
    /// A wide desktop window: room for side panels.
    Wide,
}

/// The look of scroll bars (scroll areas, lists, text areas) and the wheel's scroll step;
/// anything unset follows the other tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollbarStyle {
    /// Color of the thumb (default: [`Theme::text_muted`], translucent).
    pub thumb: Option<Color>,
    /// Color of the thumb while it is dragged (default: [`Theme::text_muted`], less translucent).
    pub thumb_active: Option<Color>,
    /// Thickness of the thumb in px (default 4).
    pub width: Option<f64>,
    /// Space between the thumb and the edge of the area in px (default 3).
    pub margin: Option<f64>,
    /// Shortest thumb in px (default 24).
    pub min_thumb: Option<f64>,
    /// How far from the edge a press grabs the bar, in px (default 12).
    pub grab_zone: Option<f64>,
    /// How far one line of the mouse wheel scrolls, in px (default 48).
    pub wheel_line: Option<f64>,
    /// How far one page of the mouse wheel scrolls, in px (default 400).
    pub wheel_page: Option<f64>,
}

impl Theme {
    /// How far one line and one page of the mouse wheel scroll, in px (see [`ScrollbarStyle`]).
    pub fn wheel_steps(&self) -> (f64, f64) {
        (
            self.scrollbar.wheel_line.unwrap_or(48.0),
            self.scrollbar.wheel_page.unwrap_or(400.0),
        )
    }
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
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let glow = theme().accent;
/// Theme::dark().component(|c| {
///     c.button = Style::default().radius(0.0).when_hovered(|s| s.shadow(0.0, 0.0, 8.0, glow));
/// })
/// # }; }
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
            font_family: None,
            mono_family: None,
            spacing: 4.0,
            shape: Shape::default(),
            shadows: Shadows::default(),
            components: Arc::default(),
            scrim: None,
            terminal: TerminalColors::default(),
            scrollbar: ScrollbarStyle::default(),
            motion: crate::motion::Motion::default(),
            breakpoints: Breakpoints::default(),
            control_height: 36.0,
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
            font_family: None,
            mono_family: None,
            spacing: 4.0,
            shape: Shape::default(),
            shadows: Shadows::default(),
            components: Arc::default(),
            scrim: None,
            terminal: TerminalColors::default(),
            scrollbar: ScrollbarStyle::default(),
            motion: crate::motion::Motion::default(),
            breakpoints: Breakpoints::default(),
            control_height: 36.0,
        }
    }

    /// High contrast on black: white text and borders, yellow accent, every pair of text and
    /// background at least 7:1 (WCAG AAA), 2 px borders, a thick focus color. For people who
    /// asked their system for more contrast; [`follow_system_theme`](crate::follow_system_theme)
    /// picks it then.
    pub fn high_contrast_dark() -> Self {
        Self {
            is_dark: true,
            background: hex(0x000000),
            surface: hex(0x000000),
            control: hex(0x000000),
            control_hover: hex(0x1a1a1a),
            // Tracks and pressed controls: 3:1 against the background, 7:1 under white text.
            control_active: hex(0x595959),
            control_disabled: hex(0x000000),
            border: hex(0xffffff),
            border_hover: hex(0xffd400),
            border_input: hex(0xffffff),
            input_background: hex(0x000000),
            text: hex(0xffffff),
            text_muted: hex(0xe0e0e0),
            text_disabled: hex(0xa6a6a6),
            placeholder: hex(0xbdbdbd),
            accent: hex(0xffd400),
            accent_hover: hex(0xffe066),
            accent_active: hex(0xe6bf00),
            on_accent: hex(0x000000),
            focus: hex(0x00e5ff),
            danger: hex(0xff6b6b),
            success: hex(0x5cff8a),
            warning: hex(0xffb347),
            shape: Shape {
                border_width: Some(2.0),
                ..Shape::default()
            },
            scrim: Some(Color::BLACK.with_alpha(0.8)),
            ..Self::dark()
        }
    }

    /// High contrast on white: black text and borders, a dark blue accent, every pair of text
    /// and background at least 7:1, 2 px borders.
    pub fn high_contrast_light() -> Self {
        Self {
            is_dark: false,
            background: hex(0xffffff),
            surface: hex(0xffffff),
            control: hex(0xffffff),
            control_hover: hex(0xebebeb),
            control_active: hex(0x959595),
            control_disabled: hex(0xffffff),
            border: hex(0x000000),
            border_hover: hex(0x0033a0),
            border_input: hex(0x000000),
            input_background: hex(0xffffff),
            text: hex(0x000000),
            text_muted: hex(0x262626),
            text_disabled: hex(0x595959),
            placeholder: hex(0x4d4d4d),
            accent: hex(0x0033a0),
            accent_hover: hex(0x00287d),
            accent_active: hex(0x001f61),
            on_accent: hex(0xffffff),
            focus: hex(0xc2185b),
            danger: hex(0xa50000),
            success: hex(0x005c1f),
            warning: hex(0x7a4100),
            shape: Shape {
                border_width: Some(2.0),
                ..Shape::default()
            },
            scrim: Some(Color::BLACK.with_alpha(0.6)),
            ..Self::light()
        }
    }

    /// Cyberpunk dark theme after [Cybercore CSS](https://sebyx07.github.io/cybercore-css):
    /// near-black "void" surfaces, neon cyan accent, magenta danger, tight corners, thick
    /// outlined buttons, and a cyan glow instead of drop shadows.
    ///
    /// It is also the example of a theme that sets only what differs: the palette, a few
    /// shape tokens and the glow, with everything else left to [`Default`].
    pub fn cybercore() -> Self {
        Self::cybercore_with(hex(0x00f0ff))
    }

    /// [`cybercore`](Self::cybercore) with another neon accent (amber, magenta, green, …): the
    /// outlines, glow, focus, scroll bar, tabs, popups, cards and dialogs all take the color,
    /// and the hover and pressed shades are derived from it.
    pub fn cybercore_with(accent: Color) -> Self {
        let cyan = accent;
        let black = hex(0x000000);
        let shade = mix(cyan, black, 0.2);
        let glow = |blur: f64, alpha: f32| Shadow::glow(blur, cyan.with_alpha(alpha));
        Self {
            is_dark: true,
            background: hex(0x0d0e14),
            surface: hex(0x12141d),
            // Cybercore buttons are transparent with a neon outline; the fill is a faint tint.
            control: hex(0x12141d),
            control_hover: mix(hex(0x0d0e14), cyan, 0.15),
            control_active: mix(cyan, black, 0.6),
            control_disabled: hex(0x0d0e14),
            border: shade,
            border_hover: cyan,
            border_input: hex(0x2a2d3a),
            input_background: hex(0x181a25),
            text: hex(0xf0f1f5),
            text_muted: hex(0x939ab0),
            text_disabled: hex(0x5c647a),
            placeholder: hex(0x5c647a),
            accent: cyan,
            accent_hover: mix(cyan, hex(0xffffff), 0.25),
            accent_active: shade,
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
            scrollbar: ScrollbarStyle {
                thumb: Some(cyan.with_alpha(0.45)),
                thumb_active: Some(cyan),
                ..ScrollbarStyle::default()
            },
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
                .when_hovered(|s| {
                    s.background(cyan)
                        .border_color(cyan)
                        .color(dark)
                        .shadow_of(hot)
                })
                .when_focused(|s| s.shadow_of(hot))
                .when_pressed(|s| s.background(shade).color(dark));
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
                .when_focused(|s| s.shadow_of(soft));
            c.dropdown = Style::default()
                .border(0.0, none)
                .radius(0.0)
                .accent_bar(3.0, hex(0xff2a6d))
                .padding_each(7.0, 15.0, 7.0, 19.0)
                .when_hovered(|s| s.shadow_of(soft))
                .when_focused(|s| s.shadow_of(soft));
            c.step_input = Style::default()
                .border(0.0, none)
                .radius(0.0)
                .background(hex(0x181a25))
                .when_focused(|s| s.shadow_of(soft));
            c.checkbox = Style::default().when_focused(|s| s.shadow_of(hot));
            c.switch = Style::default().when_focused(|s| s.shadow_of(hot));
            c.scroll_bar = Style::default().color(cyan.with_alpha(0.4));
            // `.cyber-tab`: flat, uppercase-ish chrome on a thin strip, the selected one
            // cyan on a lighter ground (with the glowing line from `Shadows::glow`).
            c.tab = Style::default()
                .radius(0.0)
                .background(hex(0x12141d))
                .color(hex(0xb2b7c7))
                .when_hovered(|s| s.background(hex(0x1f2230)).color(hex(0xf0f1f5)));
            c.tab_selected = Style::default()
                .background(hex(0x181a25))
                .color(cyan)
                .when_hovered(|s| s.background(hex(0x1f2230)).color(cyan));
            // `.cyber-dropdown__menu`: cyan bar on the left, items brighten to cyan.
            c.popup = Style::default()
                .border(1.0, hex(0x2a2d3a))
                .background(hex(0x12141d))
                .accent_bar(3.0, cyan)
                .padding_each(4.0, 4.0, 4.0, 7.0);
            c.popup_item = Style::default()
                .color(hex(0xb2b7c7))
                .when_hovered(|s| s.color(cyan).background(cyan.with_alpha(0.1)))
                .when_focused(|s| s.color(cyan).background(cyan.with_alpha(0.15)));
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

    /// This theme with another accent color: `accent` and the hover, pressed and focus shades
    /// made from it, and text on it in white, or in black where white would be too faint (a
    /// contrast below 3, the minimum for controls). For the
    /// desktop's accent see [`follow_system_accent`](crate::follow_system_accent).
    pub fn with_accent(mut self, accent: Color) -> Self {
        let white = Color::WHITE;
        let black = Color::BLACK;
        self.accent = accent;
        self.accent_hover = mix(accent, white, 0.2);
        self.accent_active = mix(accent, black, 0.2);
        self.focus = mix(accent, if self.is_dark { white } else { black }, 0.35);
        self.on_accent = if contrast_ratio(white, accent) >= 3.0 {
            white
        } else {
            black
        };
        self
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

    /// The height of single-line controls at this theme's spacing; see
    /// [`control_height`](Self::control_height).
    pub fn control_min_height(&self) -> f64 {
        self.space(self.control_height)
    }

    /// Size of normal text in px.
    pub fn font_base(&self) -> f32 {
        self.font_size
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
        if let Some(f) = self.font_family {
            out.push_str(&format!("    font_family: Some({f:?}),\n"));
        }
        if let Some(f) = self.mono_family {
            out.push_str(&format!("    mono_family: Some({f:?}),\n"));
        }
        out.push_str(&format!("    spacing: {:?},\n", self.spacing));
        // Shape and shadows are written only when set; the per-widget overrides are not.
        if self.shape != Shape::default() {
            out.push_str(&format!("    shape: {:?},\n", self.shape));
        }
        if self.shadows != Shadows::default() {
            out.push_str(&format!("    shadows: {:?},\n", self.shadows));
        }
        if self.control_height != 36.0 {
            out.push_str(&format!("    control_height: {:?},\n", self.control_height));
        }
        if self.breakpoints != Breakpoints::default() {
            out.push_str(&format!(
                "    breakpoints: Breakpoints {{ compact: {:?}, wide: {:?} }},\n",
                self.breakpoints.compact, self.breakpoints.wide
            ));
        }
        if self.motion != crate::motion::Motion::default() {
            let t = |t: crate::motion::Transition| {
                format!(
                    "Transition::new(Duration::from_millis({}), Easing::{:?})",
                    t.duration.as_millis(),
                    t.easing
                )
            };
            out.push_str(&format!(
                "    motion: Motion {{\n        state: {},\n        movement: {},\n        presence: {},\n    }},\n",
                t(self.motion.state),
                t(self.motion.movement),
                t(self.motion.presence)
            ));
        }
        out.push_str("    ..Theme::dark()\n}");
        out
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

// --- MARK: Global state

thread_local! {
    static THEME: RefCell<Option<Signal<Theme>>> = const { RefCell::new(None) };
}

thread_local! {
    /// How many `themed` scopes exist: without any, nothing is looked up.
    static SCOPES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The theme of the node being painted, when it was built inside a scope.
    static PAINTING: std::cell::Cell<Option<Signal<Theme>>> = const { std::cell::Cell::new(None) };
}

/// The theme of a `themed` scope, as a context value.
#[derive(Clone, Copy)]
struct ScopedTheme(Signal<Theme>);

/// The theme of the innermost `themed` scope around the current code, if any.
pub(crate) fn scoped_theme() -> Option<Signal<Theme>> {
    if SCOPES.get() == 0 {
        return None;
    }
    deltaui_reactive::use_context::<ScopedTheme>().map(|s| s.0)
}

/// Makes `theme` the theme of the current owner and everything built inside it, until the
/// owner is disposed.
pub(crate) fn provide_scope(theme: Signal<Theme>) {
    SCOPES.set(SCOPES.get() + 1);
    deltaui_reactive::provide_context(ScopedTheme(theme));
    deltaui_reactive::on_cleanup(|| {
        let _ = SCOPES.try_with(|s| s.set(s.get().saturating_sub(1)));
    });
}

/// The theme that applies here (scoped or the app's) as a signal: what `themed` derives from.
pub(crate) fn current_theme_signal() -> Signal<Theme> {
    theme_signal()
}

/// While alive, `theme()` and friends read the theme of the node being painted.
pub(crate) struct PaintScope(Option<Signal<Theme>>);

impl PaintScope {
    pub(crate) fn enter(theme: Signal<Theme>) -> Self {
        Self(PAINTING.replace(Some(theme)))
    }
}

impl Drop for PaintScope {
    fn drop(&mut self) {
        PAINTING.set(self.0);
    }
}

/// The theme signal that applies here: the node being painted's, the innermost `themed`
/// scope's, else the app's.
fn theme_signal() -> Signal<Theme> {
    if let Some(t) = PAINTING.get() {
        return t;
    }
    scoped_theme().unwrap_or_else(global_theme)
}

fn global_theme() -> Signal<Theme> {
    THEME.with(|t| {
        *t.borrow_mut().get_or_insert_with(|| {
            // The theme outlives every component, so it gets its own root.
            let owner = Owner::new_root();
            owner.with(|| Signal::new(Theme::default()))
        })
    })
}

/// The current theme: the one of the innermost [`themed`](crate::themed) around the code, else
/// the app's. Reading it inside a style or effect subscribes to theme changes.
pub fn theme() -> Theme {
    theme_signal().get()
}

/// The app's theme (not a `themed` scope's) without subscribing to it.
pub(crate) fn theme_untracked() -> Theme {
    global_theme().get_untracked()
}

/// Reads a single value from the current theme (avoids cloning the whole theme).
pub fn theme_with<R>(f: impl FnOnce(&Theme) -> R) -> R {
    theme_signal().with(f)
}

/// Reads a value from the current theme without subscribing to changes.
pub fn theme_peek<R>(f: impl FnOnce(&Theme) -> R) -> R {
    theme_signal().with_untracked(f)
}

/// `px` scaled by the theme's spacing; see [`Theme::space`]. Reading it in a style makes the
/// style follow theme changes.
pub fn space(px: f64) -> f64 {
    theme_signal().with(|t| t.space(px))
}

/// The height of single-line controls in the current theme (reactive): text fields, dropdowns,
/// buttons with text and form rows. See [`Theme::control_height`].
pub fn control_height() -> f64 {
    theme_signal().with(Theme::control_min_height)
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
    let old = global_theme().get_untracked();
    if old.font_family != theme.font_family
        && let Some(name) = theme.font_family
    {
        crate::text::set_default_family(name);
    }
    if old.mono_family != theme.mono_family
        && let Some(name) = theme.mono_family
    {
        crate::text::set_monospace_family(name);
    }
    global_theme().set_if_changed(theme);
}

/// Updates the app's theme in place: `update_theme(|t| t.accent = rgb(…))`.
pub fn update_theme(f: impl FnOnce(&mut Theme)) {
    let mut theme = global_theme().get_untracked();
    f(&mut theme);
    set_theme(theme);
}

#[cfg(test)]
mod contrast_tests {
    use super::*;

    /// The high-contrast themes keep their promise: text 7:1 on every surface it sits on,
    /// placeholders 4.5:1, borders, tracks and focus 3:1 against the background (to the
    /// rounding of 8-bit colors: one gray is exactly 3:1 to black and 7:1 to white).
    #[test]
    fn high_contrast_themes_have_high_contrast() {
        for t in [Theme::high_contrast_dark(), Theme::high_contrast_light()] {
            let surfaces = [
                t.background,
                t.surface,
                t.control,
                t.control_hover,
                t.control_active,
                t.input_background,
            ];
            for bg in surfaces {
                for (name, fg, min) in [
                    ("text", t.text, 7.0),
                    ("muted", t.text_muted, 7.0),
                    ("placeholder", t.placeholder, 4.5),
                ] {
                    // Only labels sit on a pressed control.
                    if bg == t.control_active && name != "text" {
                        continue;
                    }
                    let r = contrast_ratio(fg, bg);
                    assert!(
                        r >= min - 0.01,
                        "{name} on {bg:?}: {r:.2} (dark: {})",
                        t.is_dark
                    );
                }
            }
            assert!(contrast_ratio(t.on_accent, t.accent) >= 7.0);
            for (name, c) in [
                ("border", t.border),
                ("track", t.control_active),
                ("focus", t.focus),
                ("accent", t.accent),
            ] {
                let r = contrast_ratio(c, t.background);
                assert!(r >= 3.0 - 0.01, "{name}: {r:.2} (dark: {})", t.is_dark);
            }
            for (name, c) in [
                ("danger", t.danger),
                ("success", t.success),
                ("warning", t.warning),
            ] {
                let r = contrast_ratio(c, t.background);
                assert!(r >= 4.5 - 0.01, "{name}: {r:.2} (dark: {})", t.is_dark);
            }
        }
    }
}
