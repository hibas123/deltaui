//! Themes as data: [`ThemeSpec`] is the serde form of a [`Theme`], so a theme can live in a
//! JSON (or TOML, RON, …) file that several apps share, without a shared crate or a rebuild.
//!
//! Behind the `serde` feature. A spec is a **partial overlay**: it starts from a `base` theme
//! (`dark` unless it says otherwise) and sets only what it lists, exactly like
//! `Theme { accent: .., ..Theme::dark() }`.
//!
//! ```json
//! {
//!   "base": "dark",
//!   "colors": { "accent": "#10b981", "accent_hover": "#34d399" },
//!   "radius": 2,
//!   "shape": { "border_width": 2 },
//!   "components": {
//!     "button": { "border_width": 1, "border_color": "#10b981",
//!                 "hovered": { "background": "#10b981", "color": "#000" } }
//!   }
//! }
//! ```
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::*;
//! # fn main() -> Result<(), serde_json::Error> {
//! let theme = Theme::from_json(&std::fs::read_to_string("my-theme.json").unwrap())?;
//! set_theme(theme);
//! # Ok(()) }
//! ```
//!
//! A theme also travels as one line of text: [`Theme::to_base64`] and [`Theme::from_base64`] wrap
//! the JSON in base64, which fits in an environment variable, a command line argument or a URL.
//! [`Theme::from_encoded`] takes either form and [`Theme::from_env`] reads a variable:
//!
//! ```text
//! MYAPP_THEME=$(base64 -w0 my-theme.json) ./server
//! ```
//!
//! Colors are strings: `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`. Unknown keys are an error,
//! so a typo does not silently do nothing. A key that is left out keeps the base's value (it
//! cannot be used to *unset* something the base sets).
//!
//! What a component style can say is the part of [`Style`] that themes use: background and text
//! color, border, radius (one or per corner), shadow, accent bar, corner marks, opacity, and the
//! same again for `hovered`, `focused`, `pressed` and `disabled`. Gradients, layout, transforms,
//! transitions and enter/exit looks of a component style are not part of the file; they are left
//! out when a theme is written ([`Theme::to_spec`]) and need Rust code.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

use deltaui_reactive::Easing;
use peniko::Color;
use serde::de::{self, Deserializer};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};

use crate::layout::Length;
use crate::motion::{Motion, Transition};
use crate::properties::*;
use crate::style::{Style, Variant, rgba};
use crate::theme::{
    Breakpoints, Components, Corners, ScrollbarStyle, Shadow, Shadows, Shape, TerminalColors, Theme,
};

// --- MARK: Colors

/// A color in a file: `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (the `#` is optional).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorSpec(pub Color);

impl ColorSpec {
    /// Parses `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
    pub fn parse(s: &str) -> Option<Self> {
        let h = s.trim().trim_start_matches('#');
        if !h.is_ascii() {
            return None;
        }
        let nibble = |i: usize| u8::from_str_radix(&h[i..=i], 16).ok().map(|v| v * 17);
        let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        let (r, g, b, a) = match h.len() {
            3 => (nibble(0)?, nibble(1)?, nibble(2)?, 255),
            4 => (nibble(0)?, nibble(1)?, nibble(2)?, nibble(3)?),
            6 => (byte(0)?, byte(2)?, byte(4)?, 255),
            8 => (byte(0)?, byte(2)?, byte(4)?, byte(6)?),
            _ => return None,
        };
        Some(Self(rgba(r, g, b, a)))
    }

    /// `#rrggbb`, or `#rrggbbaa` when not fully opaque.
    pub fn to_hex(self) -> String {
        let c = self.0.to_rgba8();
        if c.a == 255 {
            format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
        }
    }
}

impl Serialize for ColorSpec {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for ColorSpec {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::parse(&s).ok_or_else(|| {
            de::Error::custom(format!(
                "`{s}` is not a color (use #rgb, #rgba, #rrggbb or #rrggbbaa)"
            ))
        })
    }
}

fn color(c: Option<ColorSpec>) -> Option<Color> {
    c.map(|c| c.0)
}

fn spec(c: Option<Color>) -> Option<ColorSpec> {
    c.map(ColorSpec)
}

// --- MARK: Theme

/// Which built-in theme a [`ThemeSpec`] starts from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaseTheme {
    /// [`Theme::dark`].
    #[default]
    Dark,
    /// [`Theme::light`].
    Light,
    /// [`Theme::high_contrast_dark`].
    HighContrastDark,
    /// [`Theme::high_contrast_light`].
    HighContrastLight,
    /// [`Theme::cybercore`].
    Cybercore,
}

impl BaseTheme {
    /// The built-in theme.
    pub fn theme(self) -> Theme {
        match self {
            Self::Dark => Theme::dark(),
            Self::Light => Theme::light(),
            Self::HighContrastDark => Theme::high_contrast_dark(),
            Self::HighContrastLight => Theme::high_contrast_light(),
            Self::Cybercore => Theme::cybercore(),
        }
    }
}

macro_rules! colors_spec {
    ($($f:ident),* $(,)?) => {
        /// The color tokens of a theme, every one optional.
        #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        #[allow(missing_docs)]
        pub struct ColorsSpec {
            $(#[serde(default, skip_serializing_if = "Option::is_none")] pub $f: Option<ColorSpec>,)*
        }

        impl ColorsSpec {
            fn apply(&self, t: &mut Theme) {
                $(if let Some(c) = self.$f { t.$f = c.0; })*
            }

            fn of(t: &Theme) -> Self {
                Self { $($f: Some(ColorSpec(t.$f)),)* }
            }
        }
    };
}

colors_spec!(
    background,
    surface,
    control,
    control_hover,
    control_active,
    control_disabled,
    border,
    border_hover,
    border_input,
    input_background,
    text,
    text_muted,
    text_disabled,
    placeholder,
    accent,
    accent_hover,
    accent_active,
    on_accent,
    focus,
    danger,
    success,
    warning,
);

/// A [`Theme`] as data. See the [module](self) for the format.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeSpec {
    /// The theme to start from (default `dark`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<BaseTheme>,
    /// [`Theme::is_dark`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_dark: Option<bool>,
    /// The colors.
    #[serde(skip_serializing_if = "ColorsSpec::is_empty")]
    pub colors: ColorsSpec,
    /// [`Theme::radius`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// [`Theme::font_size`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    /// [`Theme::font_family`]. The font has to be registered or installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// [`Theme::mono_family`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mono_family: Option<String>,
    /// [`Theme::spacing`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    /// [`Theme::control_height`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control_height: Option<f64>,
    /// [`Theme::shape`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<ShapeSpec>,
    /// [`Theme::shadows`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadows: Option<ShadowsSpec>,
    /// [`Theme::scrim`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrim: Option<ColorSpec>,
    /// [`Theme::terminal`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal: Option<TerminalSpec>,
    /// [`Theme::scrollbar`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrollbar: Option<ScrollbarSpec>,
    /// [`Theme::motion`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<MotionSpec>,
    /// [`Theme::breakpoints`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breakpoints: Option<BreakpointsSpec>,
    /// [`Theme::components`]: a style per widget.
    #[serde(skip_serializing_if = "ComponentsSpec::is_empty")]
    pub components: ComponentsSpec,
}

impl ColorsSpec {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl ThemeSpec {
    /// The theme this spec describes: its base with the listed values set.
    pub fn build(&self) -> Theme {
        self.apply_to(self.base.unwrap_or_default().theme())
    }

    /// `theme` with the listed values set; `base` is ignored.
    pub fn apply_to(&self, mut t: Theme) -> Theme {
        if let Some(v) = self.is_dark {
            t.is_dark = v;
        }
        self.colors.apply(&mut t);
        if let Some(v) = self.radius {
            t.radius = v;
        }
        if let Some(v) = self.font_size {
            t.font_size = v;
        }
        if let Some(v) = &self.font_family {
            t.font_family = Some(intern(v));
        }
        if let Some(v) = &self.mono_family {
            t.mono_family = Some(intern(v));
        }
        if let Some(v) = self.spacing {
            t.spacing = v;
        }
        if let Some(v) = self.control_height {
            t.control_height = v;
        }
        if let Some(v) = &self.shape {
            v.apply(&mut t.shape);
        }
        if let Some(v) = &self.shadows {
            v.apply(&mut t.shadows);
        }
        if let Some(v) = self.scrim {
            t.scrim = Some(v.0);
        }
        if let Some(v) = &self.terminal {
            v.apply(&mut t.terminal);
        }
        if let Some(v) = &self.scrollbar {
            v.apply(&mut t.scrollbar);
        }
        if let Some(v) = &self.motion {
            v.apply(&mut t.motion);
        }
        if let Some(v) = &self.breakpoints {
            v.apply(&mut t.breakpoints);
        }
        if !self.components.is_empty() {
            let mut c = (*t.components).clone();
            self.components.apply(&mut c);
            t.components = std::sync::Arc::new(c);
        }
        t
    }

    /// Every value of `t` (so the spec is complete and does not depend on its base), except what
    /// is unset. Parts of a component style that a file cannot hold are left out.
    pub fn of(t: &Theme) -> Self {
        Self {
            base: None,
            is_dark: Some(t.is_dark),
            colors: ColorsSpec::of(t),
            radius: Some(t.radius),
            font_size: Some(t.font_size),
            font_family: t.font_family.map(str::to_string),
            mono_family: t.mono_family.map(str::to_string),
            spacing: Some(t.spacing),
            control_height: Some(t.control_height),
            shape: Some(ShapeSpec::of(&t.shape)),
            shadows: Some(ShadowsSpec::of(&t.shadows)),
            scrim: spec(t.scrim),
            terminal: Some(TerminalSpec::of(&t.terminal)),
            scrollbar: Some(ScrollbarSpec::of(&t.scrollbar)),
            motion: Some(MotionSpec::of(&t.motion)),
            breakpoints: Some(BreakpointsSpec {
                compact: Some(t.breakpoints.compact),
                wide: Some(t.breakpoints.wide),
            }),
            components: ComponentsSpec::of(&t.components),
        }
    }
}

/// `&'static str` for a font family from a file. Each distinct name is leaked once, so
/// reloading a theme file again and again does not grow memory.
fn intern(s: &str) -> &'static str {
    static NAMES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let set = names.get_or_insert_with(HashSet::new);
    if let Some(&known) = set.get(s) {
        return known;
    }
    let leaked: &'static str = Box::leak(s.to_string().into_boxed_str());
    set.insert(leaked);
    leaked
}

impl Theme {
    /// The theme a [`ThemeSpec`] describes.
    pub fn from_spec(spec: &ThemeSpec) -> Theme {
        spec.build()
    }

    /// This theme as a complete [`ThemeSpec`] (see [`ThemeSpec::of`]).
    pub fn to_spec(&self) -> ThemeSpec {
        ThemeSpec::of(self)
    }

    /// Reads a theme from JSON (see the [module](crate::theme_serde) for the format).
    pub fn from_json(json: &str) -> Result<Theme, serde_json::Error> {
        Ok(serde_json::from_str::<ThemeSpec>(json)?.build())
    }

    /// This theme as pretty-printed JSON that [`from_json`](Self::from_json) reads back.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.to_spec()).expect("a theme spec is valid JSON")
    }

    /// This theme as compact JSON in standard base64 (with padding), on one line.
    pub fn to_base64(&self) -> String {
        let json = serde_json::to_string(&self.to_spec()).expect("a theme spec is valid JSON");
        base64_encode(json.as_bytes())
    }

    /// Reads a theme from base64-encoded JSON. Standard and URL-safe alphabets are accepted,
    /// with or without padding; whitespace (line breaks from `base64`) is ignored.
    pub fn from_base64(text: &str) -> Result<Theme, ThemeDataError> {
        let bytes = base64_decode(text).ok_or(ThemeDataError::Base64)?;
        let json = String::from_utf8(bytes).map_err(|_| ThemeDataError::Utf8)?;
        Theme::from_json(&json).map_err(ThemeDataError::Json)
    }

    /// Reads a theme from JSON (text starting with `{`) or from base64-encoded JSON, whichever
    /// `text` is.
    pub fn from_encoded(text: &str) -> Result<Theme, ThemeDataError> {
        if text.trim_start().starts_with('{') {
            Theme::from_json(text).map_err(ThemeDataError::Json)
        } else {
            Theme::from_base64(text)
        }
    }

    /// The theme in the environment variable `name` (JSON or base64, see
    /// [`from_encoded`](Self::from_encoded)). `None` if the variable is not set or empty.
    pub fn from_env(name: &str) -> Option<Result<Theme, ThemeDataError>> {
        let value = std::env::var(name).ok().filter(|v| !v.trim().is_empty())?;
        Some(Theme::from_encoded(&value))
    }
}

/// Why a theme could not be read from text.
#[derive(Debug)]
pub enum ThemeDataError {
    /// The text is not valid base64.
    Base64,
    /// The base64 decoded to bytes that are not UTF-8 text.
    Utf8,
    /// The JSON is malformed or does not describe a theme (the message names the key).
    Json(serde_json::Error),
}

impl std::fmt::Display for ThemeDataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Base64 => write!(f, "not valid base64"),
            Self::Utf8 => write!(f, "the base64 does not decode to text"),
            Self::Json(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ThemeDataError {}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    let mut padding = false;
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        let v = match c {
            'A'..='Z' => c as u32 - 'A' as u32,
            'a'..='z' => c as u32 - 'a' as u32 + 26,
            '0'..='9' => c as u32 - '0' as u32 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            '=' => {
                padding = true;
                continue;
            }
            _ => return None,
        };
        if padding {
            return None; // data after the padding
        }
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 0xff) as u8);
        }
    }
    // A lone leftover sextet (6 bits) cannot be a byte.
    (bits < 6).then_some(out)
}

// --- MARK: Sections

/// [`Shape`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[allow(missing_docs)]
pub struct ShapeSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius_small: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius_large: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius_pill: Option<f64>,
    /// Factor of the radius per corner (1 = all, 0 = square).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corners: Option<CornersSpec>,
}

/// [`Corners`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CornersSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_left: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_right: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom_right: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom_left: Option<f64>,
}

impl ShapeSpec {
    fn apply(&self, s: &mut Shape) {
        s.border_width = self.border_width.or(s.border_width);
        s.radius_small = self.radius_small.or(s.radius_small);
        s.radius_large = self.radius_large.or(s.radius_large);
        s.radius_pill = self.radius_pill.or(s.radius_pill);
        if let Some(c) = &self.corners {
            let k: &mut Corners = &mut s.corners;
            k.top_left = c.top_left.unwrap_or(k.top_left);
            k.top_right = c.top_right.unwrap_or(k.top_right);
            k.bottom_right = c.bottom_right.unwrap_or(k.bottom_right);
            k.bottom_left = c.bottom_left.unwrap_or(k.bottom_left);
        }
    }

    fn of(s: &Shape) -> Self {
        let c = &s.corners;
        Self {
            border_width: s.border_width,
            radius_small: s.radius_small,
            radius_large: s.radius_large,
            radius_pill: s.radius_pill,
            corners: (*c != Corners::default()).then_some(CornersSpec {
                top_left: Some(c.top_left),
                top_right: Some(c.top_right),
                bottom_right: Some(c.bottom_right),
                bottom_left: Some(c.bottom_left),
            }),
        }
    }
}

/// A [`Shadow`]: `x` and `y` default to 0 (a glow).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowSpec {
    /// Horizontal offset in px.
    #[serde(default)]
    pub x: f64,
    /// Vertical offset in px.
    #[serde(default)]
    pub y: f64,
    /// Blur radius in px.
    #[serde(default)]
    pub blur: f64,
    /// Color including opacity.
    pub color: ColorSpec,
}

impl ShadowSpec {
    fn of(s: Shadow) -> Self {
        Self {
            x: s.x,
            y: s.y,
            blur: s.blur,
            color: ColorSpec(s.color),
        }
    }

    fn shadow(self) -> Shadow {
        Shadow::new(self.x, self.y, self.blur, self.color.0)
    }
}

/// [`Shadows`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[allow(missing_docs)]
pub struct ShadowsSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small: Option<ShadowSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub medium: Option<ShadowSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large: Option<ShadowSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glow: Option<ShadowSpec>,
}

impl ShadowsSpec {
    fn apply(&self, s: &mut Shadows) {
        s.small = self.small.map(ShadowSpec::shadow).or(s.small);
        s.medium = self.medium.map(ShadowSpec::shadow).or(s.medium);
        s.large = self.large.map(ShadowSpec::shadow).or(s.large);
        s.glow = self.glow.map(ShadowSpec::shadow).or(s.glow);
    }

    fn of(s: &Shadows) -> Self {
        Self {
            small: s.small.map(ShadowSpec::of),
            medium: s.medium.map(ShadowSpec::of),
            large: s.large.map(ShadowSpec::of),
            glow: s.glow.map(ShadowSpec::of),
        }
    }
}

/// [`TerminalColors`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[allow(missing_docs)]
pub struct TerminalSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<ColorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<ColorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<ColorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<ColorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<ColorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<ColorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<ColorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_background: Option<ColorSpec>,
}

impl TerminalSpec {
    fn apply(&self, t: &mut TerminalColors) {
        t.background = color(self.background).or(t.background);
        t.border = color(self.border).or(t.border);
        t.header = color(self.header).or(t.header);
        t.title = color(self.title).or(t.title);
        t.text = color(self.text).or(t.text);
        t.prompt = color(self.prompt).or(t.prompt);
        t.output = color(self.output).or(t.output);
        t.input_background = color(self.input_background).or(t.input_background);
    }

    fn of(t: &TerminalColors) -> Self {
        Self {
            background: spec(t.background),
            border: spec(t.border),
            header: spec(t.header),
            title: spec(t.title),
            text: spec(t.text),
            prompt: spec(t.prompt),
            output: spec(t.output),
            input_background: spec(t.input_background),
        }
    }
}

/// [`ScrollbarStyle`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[allow(missing_docs)]
pub struct ScrollbarSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb: Option<ColorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb_active: Option<ColorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_thumb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grab_zone: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel_line: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel_page: Option<f64>,
}

impl ScrollbarSpec {
    fn apply(&self, s: &mut ScrollbarStyle) {
        s.thumb = color(self.thumb).or(s.thumb);
        s.thumb_active = color(self.thumb_active).or(s.thumb_active);
        s.width = self.width.or(s.width);
        s.margin = self.margin.or(s.margin);
        s.min_thumb = self.min_thumb.or(s.min_thumb);
        s.grab_zone = self.grab_zone.or(s.grab_zone);
        s.wheel_line = self.wheel_line.or(s.wheel_line);
        s.wheel_page = self.wheel_page.or(s.wheel_page);
    }

    fn of(s: &ScrollbarStyle) -> Self {
        Self {
            thumb: spec(s.thumb),
            thumb_active: spec(s.thumb_active),
            width: s.width,
            margin: s.margin,
            min_thumb: s.min_thumb,
            grab_zone: s.grab_zone,
            wheel_line: s.wheel_line,
            wheel_page: s.wheel_page,
        }
    }
}

/// [`Easing`] in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum EasingSpec {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

/// A [`Transition`]: milliseconds and an easing (default `ease_out`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransitionSpec {
    /// Duration in ms; 0 is no motion.
    pub ms: u64,
    /// The easing curve.
    #[serde(default = "ease_out")]
    pub easing: EasingSpec,
}

fn ease_out() -> EasingSpec {
    EasingSpec::EaseOut
}

impl TransitionSpec {
    fn transition(self) -> Transition {
        Transition::new(
            Duration::from_millis(self.ms),
            match self.easing {
                EasingSpec::Linear => Easing::Linear,
                EasingSpec::EaseIn => Easing::EaseIn,
                EasingSpec::EaseOut => Easing::EaseOut,
                EasingSpec::EaseInOut => Easing::EaseInOut,
            },
        )
    }

    fn of(t: Transition) -> Self {
        Self {
            ms: t.duration.as_millis() as u64,
            easing: match t.easing {
                Easing::Linear => EasingSpec::Linear,
                Easing::EaseIn => EasingSpec::EaseIn,
                Easing::EaseOut => EasingSpec::EaseOut,
                Easing::EaseInOut => EasingSpec::EaseInOut,
            },
        }
    }
}

/// [`Motion`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[allow(missing_docs)]
pub struct MotionSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<TransitionSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movement: Option<TransitionSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presence: Option<TransitionSpec>,
}

impl MotionSpec {
    fn apply(&self, m: &mut Motion) {
        if let Some(t) = self.state {
            m.state = t.transition();
        }
        if let Some(t) = self.movement {
            m.movement = t.transition();
        }
        if let Some(t) = self.presence {
            m.presence = t.transition();
        }
    }

    fn of(m: &Motion) -> Self {
        Self {
            state: Some(TransitionSpec::of(m.state)),
            movement: Some(TransitionSpec::of(m.movement)),
            presence: Some(TransitionSpec::of(m.presence)),
        }
    }
}

/// [`Breakpoints`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[allow(missing_docs)]
pub struct BreakpointsSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wide: Option<f64>,
}

impl BreakpointsSpec {
    fn apply(&self, b: &mut Breakpoints) {
        b.compact = self.compact.unwrap_or(b.compact);
        b.wide = self.wide.unwrap_or(b.wide);
    }
}

// --- MARK: Component styles

/// A corner radius: one value, or four (top left, top right, bottom right, bottom left).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RadiusSpec {
    /// The same on every corner.
    All(f64),
    /// Clockwise from the top left.
    Each([f64; 4]),
}

/// The bar along the left edge ([`Style::accent_bar`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccentBarSpec {
    /// Width in px.
    pub width: f64,
    /// Color.
    pub color: ColorSpec,
}

/// Bracket marks at two corners ([`Style::corner_marks`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CornerMarksSpec {
    /// Length of the arms in px.
    pub length: f64,
    /// Line width in px.
    pub thickness: f64,
    /// Color.
    pub color: ColorSpec,
}

/// The part of a [`Style`] a theme file can hold; see the [module](self).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StyleSpec {
    /// Background color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<ColorSpec>,
    /// Text and icon color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorSpec>,
    /// Border width in px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
    /// Border color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorSpec>,
    /// Corner radius.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<RadiusSpec>,
    /// Drop shadow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<ShadowSpec>,
    /// Bar along the left edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent_bar: Option<AccentBarSpec>,
    /// Corner marks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner_marks: Option<CornerMarksSpec>,
    /// Opacity 0–1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    /// While the pointer is over the widget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hovered: Option<Box<StyleSpec>>,
    /// While the widget has focus.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focused: Option<Box<StyleSpec>>,
    /// While the widget is pressed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pressed: Option<Box<StyleSpec>>,
    /// While the widget is disabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled: Option<Box<StyleSpec>>,
}

impl StyleSpec {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The [`Style`] this describes.
    #[allow(clippy::field_reassign_with_default)]
    pub fn style(&self) -> Style {
        let mut s = Style::default();
        s.background = self.background.map(|c| Background::Color(c.0));
        s.color = self.color.map(|c| ContentColor::new(c.0));
        s.border_width = self.border_width.map(|w| BorderWidth::all(Length::px(w)));
        s.border_color = self.border_color.map(|c| BorderColor::new(c.0));
        s.corner_radius = self.radius.map(|r| match r {
            RadiusSpec::All(p) => CornerRadius::all(Length::px(p)),
            RadiusSpec::Each([a, b, c, d]) => {
                CornerRadius::new(Length::px(a), Length::px(b), Length::px(c), Length::px(d))
            }
        });
        s.shadow = self.shadow.map(|sh| {
            let mut b = BoxShadow::new(sh.color.0, (sh.x, sh.y));
            b.blur_radius = Length::px(sh.blur);
            b
        });
        s.accent_bar = self
            .accent_bar
            .map(|a| AccentBar::new(Length::px(a.width), a.color.0));
        s.corner_marks = self
            .corner_marks
            .map(|m| CornerMarks::new(Length::px(m.length), Length::px(m.thickness), m.color.0));
        s.opacity = self.opacity;
        for (variant, sub) in [
            (Variant::Hovered, &self.hovered),
            (Variant::Focused, &self.focused),
            (Variant::Pressed, &self.pressed),
            (Variant::Disabled, &self.disabled),
        ] {
            if let Some(sub) = sub {
                s.variants.push((variant, sub.style()));
            }
        }
        s
    }

    /// The part of `s` a file can hold.
    pub fn of(s: &Style) -> Self {
        let sub = |v: Variant| {
            s.variants
                .iter()
                .find(|(x, _)| *x == v)
                .map(|(_, st)| Box::new(Self::of(st)))
                .filter(|b| !b.is_empty())
        };
        Self {
            background: match s.background {
                Some(Background::Color(c)) => Some(ColorSpec(c)),
                _ => None,
            },
            color: s.color.map(|c| ColorSpec(c.color)),
            border_width: s.border_width.map(|w| w.width.get()),
            border_color: s.border_color.map(|c| ColorSpec(c.color)),
            radius: s.corner_radius.map(|r| {
                let v = [
                    r.top_left.get(),
                    r.top_right.get(),
                    r.bottom_right.get(),
                    r.bottom_left.get(),
                ];
                if v.iter().all(|x| *x == v[0]) {
                    RadiusSpec::All(v[0])
                } else {
                    RadiusSpec::Each(v)
                }
            }),
            shadow: s.shadow.map(|b| ShadowSpec {
                x: b.offset.x,
                y: b.offset.y,
                blur: b.blur_radius.get(),
                color: ColorSpec(b.color),
            }),
            accent_bar: s.accent_bar.map(|a| AccentBarSpec {
                width: a.width.get(),
                color: ColorSpec(a.color),
            }),
            corner_marks: s.corner_marks.map(|m| CornerMarksSpec {
                length: m.length.get(),
                thickness: m.thickness.get(),
                color: ColorSpec(m.color),
            }),
            opacity: s.opacity,
            hovered: sub(Variant::Hovered),
            focused: sub(Variant::Focused),
            pressed: sub(Variant::Pressed),
            disabled: sub(Variant::Disabled),
        }
    }
}

macro_rules! components_spec {
    ($($f:ident),* $(,)?) => {
        /// [`Components`]: a style per widget. A widget that is listed gets exactly the style
        /// written here; one that is not keeps the base's.
        #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        #[allow(missing_docs)]
        pub struct ComponentsSpec {
            $(#[serde(skip_serializing_if = "Option::is_none")] pub $f: Option<StyleSpec>,)*
        }

        impl ComponentsSpec {
            fn is_empty(&self) -> bool {
                *self == Self::default()
            }

            fn apply(&self, c: &mut Components) {
                $(if let Some(s) = &self.$f { c.$f = s.style(); })*
            }

            fn of(c: &Components) -> Self {
                Self {
                    $($f: Some(StyleSpec::of(&c.$f)).filter(|s| !s.is_empty()),)*
                }
            }
        }
    };
}

components_spec!(
    button,
    checkbox,
    radio_button,
    switch,
    dropdown,
    text_input,
    step_input,
    progress,
    slider,
    badge,
    scroll_bar,
    tab,
    tab_selected,
    tab_list,
    popup,
    popup_item,
    popup_item_active,
    card,
    dialog,
    dialog_title,
);

#[cfg(test)]
mod tests {
    use super::{base64_decode, base64_encode};

    #[test]
    fn base64_matches_rfc_4648() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(plain.as_bytes()), coded);
            assert_eq!(base64_decode(coded).unwrap(), plain.as_bytes());
            assert_eq!(
                base64_decode(coded.trim_end_matches('=')).unwrap(),
                plain.as_bytes()
            );
        }
    }

    #[test]
    fn base64_alphabets() {
        let bytes = [0xfb, 0xff, 0xbe, 0x3e, 0x3f];
        let standard = base64_encode(&bytes);
        assert_eq!(standard, "+/++Pj8=");
        assert_eq!(base64_decode(&standard).unwrap(), bytes);
        assert_eq!(base64_decode("-_--Pj8").unwrap(), bytes);
        assert!(base64_decode("a$b=").is_none() && base64_decode("ab=c").is_none());
    }
}
