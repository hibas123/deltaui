//! Color picker, skeleton placeholders, avatars, circular and segmented progress, badges
//! on top of other views, and timelines.

use std::f64::consts::{PI, TAU};
use std::rc::Rc;

use crate::draw::Painter;
use crate::layout::UnitPoint;
use deltaui_reactive::{Effect, Signal, untrack};
use kurbo::{Arc, Cap, Circle, Point, Rect, RoundedRect, Size, Stroke, Vec2};
use peniko::{Color, Gradient};

use crate::theme::theme;
use crate::view::{AnyView, Element, View, ViewExt};
use crate::widgets::controls::{animate, custom_leaf, secs};
use crate::widgets::{
    Align, BannerKind, Icon, ImageSource, canvas, center, column, container, empty, icon, place,
    row, spinner, text, text_input, wrap, zstack,
};

// --- MARK: Color helpers

/// (hue in degrees `0..360`, saturation `0..=1`, value `0..=1`).
type Hsv = (f64, f64, f64);

fn to_hsv(color: Color) -> Hsv {
    let c = color.to_rgba8();
    let (r, g, b) = (c.r as f64 / 255.0, c.g as f64 / 255.0, c.b as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

fn from_hsv((h, s, v): Hsv, alpha: f64) -> Color {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h.rem_euclid(360.0) / 60.0) as u8 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |f: f64| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::from_rgba8(byte(r), byte(g), byte(b), (alpha * 255.0).round() as u8)
}

fn format_hex(color: Color, alpha: bool) -> String {
    let c = color.to_rgba8();
    if alpha && c.a != 255 {
        format!("#{:02X}{:02X}{:02X}{:02X}", c.r, c.g, c.b, c.a)
    } else {
        format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
    }
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa`, with or without the `#`.
fn parse_hex(text: &str) -> Option<Color> {
    let digits = text.trim().trim_start_matches('#');
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    let nibble = |i: usize| {
        u8::from_str_radix(&digits[i..i + 1], 16)
            .ok()
            .map(|n| n * 17)
    };
    match digits.len() {
        3 => Some(Color::from_rgba8(nibble(0)?, nibble(1)?, nibble(2)?, 255)),
        6 => Some(Color::from_rgba8(byte(0)?, byte(2)?, byte(4)?, 255)),
        8 => Some(Color::from_rgba8(byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
        _ => None,
    }
}

// --- MARK: Color picker

const PICKER_WIDTH: f64 = 240.0;
const AREA_HEIGHT: f64 = 150.0;
const BAR_HEIGHT: f64 = 14.0;

/// A color picker: a saturation/brightness area, a hue slider, optional opacity slider, a hex
/// field and optional swatches. `value` follows every change, and the picker follows `value`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let color = signal(rgb(59, 130, 246));
/// ui! {
///     color_picker(color).alpha().swatches([rgb(239, 68, 68), rgb(34, 197, 94)])
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let color = signal(rgb(59, 130, 246));
/// color_picker(color).alpha().swatches([rgb(239, 68, 68), rgb(34, 197, 94)])
/// # }; }
/// ```
pub fn color_picker(value: impl Into<deltaui_reactive::Binding<Color>>) -> ColorPickerView {
    let value: deltaui_reactive::Binding<Color> = value.into();
    ColorPickerView {
        mods: Default::default(),
        value,
        alpha: false,
        swatches: Vec::new(),
    }
}

/// A color picker; see [`color_picker`].
pub struct ColorPickerView {
    value: deltaui_reactive::Binding<Color>,
    alpha: bool,
    swatches: Vec<Color>,
    mods: crate::view::Mods,
}

impl ColorPickerView {
    /// Called when the user changes the value, with the new color. The bound value is set first;
    /// changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(crate::Color) + 'static) -> Self {
        self.value = self.value.on_set(f);
        self
    }
}

impl ColorPickerView {
    /// Adds an opacity slider (default: colors are opaque).
    pub fn alpha(mut self) -> Self {
        self.alpha = true;
        self
    }

    /// Colors that can be picked with one click.
    pub fn swatches(mut self, colors: impl IntoIterator<Item = Color>) -> Self {
        self.swatches = colors.into_iter().collect();
        self
    }
}

fn thumb(p: &mut Painter<'_>, at: Point, fill: Color) {
    p.fill(Circle::new(at, 7.0), fill).draw();
    p.stroke(Circle::new(at, 7.0), &Stroke::new(2.0), Color::WHITE)
        .draw();
    p.stroke(
        Circle::new(at, 8.5),
        &Stroke::new(1.0),
        Color::from_rgba8(0, 0, 0, 110),
    )
    .draw();
}

fn checkerboard(p: &mut Painter<'_>, size: Size) {
    let cell = 7.0;
    let (light, dark) = (Color::WHITE, Color::from_rgba8(204, 204, 204, 255));
    p.fill_rect(Rect::from_origin_size(Point::ZERO, size), light);
    let mut y = 0.0;
    let mut row = 0;
    while y < size.height {
        let mut x = if row % 2 == 0 { cell } else { 0.0 };
        while x < size.width {
            p.fill_rect(
                Rect::new(
                    x,
                    y,
                    (x + cell).min(size.width),
                    (y + cell).min(size.height),
                ),
                dark,
            );
            x += cell * 2.0;
        }
        y += cell;
        row += 1;
    }
}

impl crate::view::Widget for ColorPickerView {
    fn build_node(self) -> Element {
        let value = self.value;
        let with_alpha = self.alpha;
        let initial = value.get_untracked();
        let hsv = Signal::new(to_hsv(initial));
        let alpha = Signal::new(initial.to_rgba8().a as f64 / 255.0);
        let hex_text = Signal::new(format_hex(initial, with_alpha));

        // The picker follows `value` (an outside change), keeping the hue when it is undefined.
        Effect::new(move || {
            let color = value.get();
            untrack(|| {
                if from_hsv(hsv.get_untracked(), alpha.get_untracked()) != color {
                    let (h, s, v) = to_hsv(color);
                    let (old_h, _, _) = hsv.get_untracked();
                    hsv.set((if s == 0.0 || v == 0.0 { old_h } else { h }, s, v));
                    alpha.set_if_changed(color.to_rgba8().a as f64 / 255.0);
                }
            });
        });
        // ...and `value` follows the picker.
        Effect::new(move || {
            let color = from_hsv(hsv.get(), if with_alpha { alpha.get() } else { 1.0 });
            untrack(|| value.set_if_changed(color));
        });
        // The hex field shows `value` unless it already holds an equal color.
        Effect::new(move || {
            let color = value.get();
            untrack(|| {
                if hex_text.with(|t| parse_hex(t)) != Some(color) {
                    hex_text.set(format_hex(color, with_alpha));
                }
            });
        });
        Effect::new(move || {
            if let Some(color) = hex_text.with(|t| parse_hex(t)) {
                untrack(|| value.set_if_changed(color));
            }
        });

        let area = canvas(move |p, size| {
            let (h, s, v) = hsv.get();
            let rect = Rect::from_origin_size(Point::ZERO, size);
            p.fill_rect(rect, from_hsv((h, 1.0, 1.0), 1.0));
            let white = Gradient::new_linear((0.0, 0.0), (size.width, 0.0)).with_stops([
                (0.0f32, Color::WHITE),
                (1.0, Color::from_rgba8(255, 255, 255, 0)),
            ]);
            p.fill_rect(rect, &white);
            let black = Gradient::new_linear((0.0, 0.0), (0.0, size.height))
                .with_stops([(0.0f32, Color::from_rgba8(0, 0, 0, 0)), (1.0, Color::BLACK)]);
            p.fill_rect(rect, &black);
            thumb(
                p,
                Point::new(s * size.width, (1.0 - v) * size.height),
                from_hsv((h, s, v), 1.0),
            );
        })
        .style(|s| s.size(PICKER_WIDTH, AREA_HEIGHT).rounded());
        let set_area = move |at: Point| {
            let (h, _, _) = hsv.get_untracked();
            hsv.set((
                h,
                (at.x / PICKER_WIDTH).clamp(0.0, 1.0),
                1.0 - (at.y / AREA_HEIGHT).clamp(0.0, 1.0),
            ));
        };
        let area = area
            .on_drag(move |d| set_area(d.position))
            .on_press(set_area);

        let hue_bar = canvas(move |p, size| {
            let stops: Vec<(f32, Color)> = (0..=6)
                .map(|i| (i as f32 / 6.0, from_hsv((i as f64 * 60.0, 1.0, 1.0), 1.0)))
                .collect();
            let gradient =
                Gradient::new_linear((0.0, 0.0), (size.width, 0.0)).with_stops(stops.as_slice());
            p.fill(
                RoundedRect::new(0.0, 0.0, size.width, size.height, 7.0),
                &gradient,
            )
            .draw();
            let (h, _, _) = hsv.get();
            thumb(
                p,
                Point::new(
                    (h / 360.0 * size.width).clamp(7.0, (size.width - 7.0).max(7.0)),
                    size.height / 2.0,
                ),
                from_hsv((h, 1.0, 1.0), 1.0),
            );
        })
        .style(|s| s.size(PICKER_WIDTH, BAR_HEIGHT));
        let set_hue = move |at: Point| {
            let (_, s, v) = hsv.get_untracked();
            hsv.set(((at.x / PICKER_WIDTH).clamp(0.0, 1.0) * 359.999, s, v));
        };
        let hue_bar = hue_bar
            .on_drag(move |d| set_hue(d.position))
            .on_press(set_hue);

        let mut parts: Vec<AnyView> = vec![area.into_any(), hue_bar.into_any()];

        if with_alpha {
            let bar = canvas(move |p, size| {
                let clip = RoundedRect::new(0.0, 0.0, size.width, size.height, 7.0);
                p.with_clip(clip, |p| {
                    checkerboard(p, size);
                    let opaque = from_hsv(hsv.get(), 1.0);
                    let gradient = Gradient::new_linear((0.0, 0.0), (size.width, 0.0))
                        .with_stops([(0.0f32, opaque.with_alpha(0.0)), (1.0, opaque)]);
                    p.fill_rect(Rect::from_origin_size(Point::ZERO, size), &gradient);
                });
                thumb(
                    p,
                    Point::new(
                        (alpha.get() * size.width).clamp(7.0, (size.width - 7.0).max(7.0)),
                        size.height / 2.0,
                    ),
                    from_hsv(hsv.get(), alpha.get()),
                );
            })
            .style(|s| s.size(PICKER_WIDTH, BAR_HEIGHT));
            let set_alpha = move |at: Point| alpha.set((at.x / PICKER_WIDTH).clamp(0.0, 1.0));
            parts.push(
                bar.on_drag(move |d| set_alpha(d.position))
                    .on_press(set_alpha)
                    .into_any(),
            );
        }

        // The checkerboard shows through a translucent color.
        let preview = canvas(move |p, size| {
            checkerboard(p, size);
            p.fill_rect(Rect::from_origin_size(Point::ZERO, size), value.get());
        })
        .style(|s| {
            s.size(32.0, 32.0)
                .rounded()
                .border(crate::theme::border_width(), theme().border)
        });
        parts.push(
            row((
                preview,
                text_input(hex_text)
                    .placeholder("#RRGGBB")
                    .style(|s| s.width(PICKER_WIDTH - 44.0)),
            ))
            .style(|s| s.gap(12.0))
            .into_any(),
        );

        if !self.swatches.is_empty() {
            let swatches: Vec<AnyView> = self
                .swatches
                .into_iter()
                .map(|color| {
                    container(empty())
                        .style(move |s| {
                            let selected = value.get() == color;
                            s.size(22.0, 22.0).rounded_small().background(color).border(
                                if selected { 2.0 } else { 1.0 },
                                if selected {
                                    theme().focus
                                } else {
                                    theme().border
                                },
                            )
                        })
                        .on_tap(move |_| value.set(color))
                        .into_any()
                })
                .collect();
            parts.push(
                wrap(swatches)
                    .gap(6.0)
                    .style(|s| s.width(PICKER_WIDTH))
                    .into_any(),
            );
        }
        column(parts).style(|s| s.gap(10.0)).build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget ColorPickerView);

// --- MARK: Skeleton

/// A placeholder block shown while content loads. Fills the available width and is 16 px high
/// unless sized with [`SkeletonView::width`] and [`SkeletonView::height`].
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     skeleton(width: 120.0, height: 16.0)
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// skeleton().width(120.0).height(16.0)
/// # }; }
/// ```
pub fn skeleton() -> SkeletonView {
    SkeletonView {
        mods: Default::default(),
        width: None,
        height: 16.0,
        radius: crate::theme::theme_with(|t| t.radius),
        circle: false,
    }
}

/// A round placeholder, e.g. for an avatar.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     skeleton_circle(40.0)
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// skeleton_circle(40.0)
/// # }; }
/// ```
pub fn skeleton_circle(diameter: f64) -> SkeletonView {
    SkeletonView {
        mods: Default::default(),
        width: Some(diameter),
        height: diameter,
        radius: diameter / 2.0,
        circle: true,
    }
}

crate::view::element_view!(
    /// What [`skeleton_text`] returns.
    SkeletonTextView
);

/// `lines` placeholder text lines; the last one is shorter.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     skeleton_text(3)
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// skeleton_text(3)
/// # }; }
/// ```
pub fn skeleton_text(lines: usize) -> SkeletonTextView {
    SkeletonTextView::new(move || {
        let items: Vec<AnyView> = (0..lines.max(1))
            .map(|i| {
                let line = skeleton().height(12.0);
                if i + 1 == lines && lines > 1 {
                    line.width(140.0).into_any()
                } else {
                    line.into_any()
                }
            })
            .collect();
        column(items)
            .align(Align::Fill)
            .style(|s| s.gap(8.0).fill_width())
            .build()
    })
}

/// A skeleton placeholder; see [`skeleton`].
pub struct SkeletonView {
    width: Option<f64>,
    height: f64,
    radius: f64,
    circle: bool,
    mods: crate::view::Mods,
}

impl SkeletonView {
    /// A fixed width instead of the available width.
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(width);
        self
    }

    /// The height (default 16).
    pub fn height(mut self, height: f64) -> Self {
        self.height = height;
        self
    }

    /// Corner radius (default 6).
    pub fn radius(mut self, radius: f64) -> Self {
        self.radius = radius;
        self
    }
}

impl crate::view::Widget for SkeletonView {
    fn build_node(self) -> Element {
        let (width, height, radius, circle) = (self.width, self.height, self.radius, self.circle);
        let id = custom_leaf(
            Some(Rc::new(move |max_w| {
                (
                    width
                        .map(|w| w as f32)
                        .unwrap_or_else(|| max_w.unwrap_or(120.0)),
                    height as f32,
                )
            })),
            false,
            move |p, size, _| {
                let t = crate::theme::theme_peek(|t| t.clone());
                // A slow breathing between two strengths of the border color.
                let pulse = 0.5 - 0.5 * (secs() / 1.6 * TAU).cos();
                let color = t.border.with_alpha(0.45 + 0.4 * pulse as f32);
                if circle {
                    p.fill(
                        Circle::new(
                            (size.width / 2.0, size.height / 2.0),
                            size.width.min(size.height) / 2.0,
                        ),
                        color,
                    )
                    .draw();
                } else {
                    p.fill(
                        RoundedRect::from_origin_size(Point::ZERO, size, radius),
                        color,
                    )
                    .draw();
                }
            },
        );
        animate(id);
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget SkeletonView);

// --- MARK: Avatar

/// Up to two initials: the first letters of the first and last word.
fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let first = words.next().and_then(|w| w.chars().next());
    let last = words.last().and_then(|w| w.chars().next());
    first
        .into_iter()
        .chain(last)
        .flat_map(char::to_uppercase)
        .collect()
}

/// A stable color per name.
fn avatar_color(name: &str) -> Color {
    const PALETTE: [(u8, u8, u8); 8] = [
        (0xDC, 0x26, 0x26),
        (0xEA, 0x58, 0x0C),
        (0xCA, 0x8A, 0x04),
        (0x16, 0xA3, 0x4A),
        (0x08, 0x91, 0xB2),
        (0x25, 0x63, 0xEB),
        (0x7C, 0x3A, 0xED),
        (0xDB, 0x27, 0x77),
    ];
    let hash = name
        .bytes()
        .fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let (r, g, b) = PALETTE[hash as usize % PALETTE.len()];
    Color::from_rgba8(r, g, b, 255)
}

/// A round avatar: the picture if there is one, otherwise the person's initials on a color
/// derived from the name.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let photo: ImageSource = todo!();
/// ui! {
///     avatar("Ada Lovelace", size: 40.0, image: photo)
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
/// # let photo: ImageSource = todo!();
/// avatar("Ada Lovelace").size(40.0).image(photo)
/// # }; }
/// ```
pub fn avatar(name: impl crate::view::IntoText) -> AvatarView {
    AvatarView {
        mods: Default::default(),
        name: name.into_text(),
        image: None,
        size: 36.0,
        ring: None,
    }
}

/// An avatar; see [`avatar`].
pub struct AvatarView {
    name: crate::view::TextSource,
    image: Option<ImageSource>,
    size: f64,
    ring: Option<Color>,
    mods: crate::view::Mods,
}

impl AvatarView {
    /// The picture to show (the initials stay underneath until it is there).
    pub fn image(mut self, image: ImageSource) -> Self {
        self.image = Some(image);
        self
    }

    /// Diameter in logical pixels (default 36).
    pub fn size(mut self, size: f64) -> Self {
        self.size = size;
        self
    }

    fn ring(mut self, color: Color) -> Self {
        self.ring = Some(color);
        self
    }
}

impl crate::view::Widget for AvatarView {
    fn build_node(self) -> Element {
        let size = self.size;
        // The initials and the color follow a name that changes.
        let name: Rc<dyn Fn() -> String> = match self.name {
            crate::view::TextSource::Static(s) => Rc::new(move || s.to_string()),
            crate::view::TextSource::Dynamic(f) => Rc::from(f),
        };
        let label = {
            let name = name.clone();
            move || initials(&name())
        };
        let ring = self.ring;
        let mut layers: Vec<AnyView> = vec![
            center(text(label).font_size((size * 0.38) as f32).bold())
                .style(move |s| {
                    let face = s
                        .size(size, size)
                        .radius(size / 2.0)
                        .background(avatar_color(&name()))
                        .color(Color::WHITE);
                    // The ring and face share a box so the border cannot shift the face.
                    match ring {
                        Some(c) => face.border(2.0, c),
                        None => face,
                    }
                })
                .into_any(),
        ];
        if let Some(image) = self.image {
            layers.push(
                canvas(move |p, area| {
                    let (w, h) = image.size();
                    // Cover the circle, centered.
                    let scale = (area.width / w as f64).max(area.height / h as f64);
                    let offset = Vec2::new(
                        (area.width - w as f64 * scale) / 2.0,
                        (area.height - h as f64 * scale) / 2.0,
                    );
                    let circle = Circle::new(
                        Point::new(area.width / 2.0, area.height / 2.0),
                        area.width.min(area.height) / 2.0,
                    );
                    p.with_clip(circle, |p| {
                        p.image(
                            image.brush(),
                            kurbo::Affine::translate(offset) * kurbo::Affine::scale(scale),
                        )
                    });
                })
                .style(move |s| s.size(size, size))
                .into_any(),
            );
        }
        zstack(layers)
            .style(move |s| s.size(size, size).radius(size / 2.0))
            .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget AvatarView);

/// Avatars overlapping in a row, with "+N" for the people that don't fit.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     avatar_group(["Ada Lovelace", "Alan Turing", "Grace Hopper", "Linus T."], 3, size: 32.0)
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// avatar_group(["Ada Lovelace", "Alan Turing", "Grace Hopper", "Linus T."], 3).size(32.0)
/// # }; }
/// ```
pub fn avatar_group(
    names: impl IntoIterator<Item = impl Into<String>>,
    max: usize,
) -> AvatarGroupView {
    AvatarGroupView {
        mods: Default::default(),
        names: names.into_iter().map(Into::into).collect(),
        max: max.max(1),
        size: 32.0,
    }
}

/// A group of avatars; see [`avatar_group`].
pub struct AvatarGroupView {
    names: Vec<String>,
    max: usize,
    size: f64,
    mods: crate::view::Mods,
}

impl AvatarGroupView {
    /// Diameter of each avatar (default 32).
    pub fn size(mut self, size: f64) -> Self {
        self.size = size;
        self
    }
}

impl crate::view::Widget for AvatarGroupView {
    fn build_node(self) -> Element {
        let size = self.size;
        let ring = theme().background;
        let hidden = self.names.len().saturating_sub(self.max);
        let mut items: Vec<AnyView> = self
            .names
            .iter()
            .take(self.max)
            .map(|name| avatar(name.clone()).size(size).ring(ring).into_any())
            .collect();
        if hidden > 0 {
            items.push(
                center(text(format!("+{hidden}")).font_size((size * 0.36) as f32))
                    .style(move |s| {
                        let t = theme();
                        s.size(size, size)
                            .radius(size / 2.0)
                            .background(t.control_active)
                            .border(2.0, ring)
                            .color(t.text)
                    })
                    .into_any(),
            );
        }
        // Overlapping: every avatar is placed with a growing left offset.
        let step = size * 0.7;
        let layers: Vec<AnyView> = items
            .into_iter()
            .enumerate()
            .map(|(i, item)| {
                place(UnitPoint::LEFT, item)
                    .style(move |s| s.padding_each(0.0, 0.0, 0.0, i as f64 * step))
                    .into_any()
            })
            .collect();
        zstack(layers).build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget AvatarGroupView);

// --- MARK: Progress variants

/// A ring showing progress: `Some(0.0..=1.0)` fills it, `None` spins. Add the percentage in
/// the middle with [`CircularProgressView::label`].
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let done = signal(0.4);
/// ui! {
///     circular_progress(move || Some(done.get()), size: 48.0).label()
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
/// # let done = signal(0.4);
/// circular_progress(move || Some(done.get())).size(48.0).label()
/// # }; }
/// ```
pub fn circular_progress(
    value: impl deltaui_reactive::IntoReactive<Option<f64>> + 'static,
) -> CircularProgressView {
    let value = deltaui_reactive::IntoReactive::into_reactive(value).into_fn();
    CircularProgressView {
        mods: Default::default(),
        value: Rc::new(value),
        size: 48.0,
        thickness: 5.0,
        label: false,
    }
}

/// A circular progress indicator; see [`circular_progress`].
pub struct CircularProgressView {
    value: Rc<dyn Fn() -> Option<f64>>,
    size: f64,
    thickness: f64,
    label: bool,
    mods: crate::view::Mods,
}

impl CircularProgressView {
    /// Diameter in logical pixels (default 48).
    pub fn size(mut self, size: f64) -> Self {
        self.size = size;
        self
    }

    /// Stroke width of the ring (default 5).
    pub fn thickness(mut self, thickness: f64) -> Self {
        self.thickness = thickness;
        self
    }

    /// Shows the percentage in the middle.
    pub fn label(mut self) -> Self {
        self.label = true;
        self
    }
}

impl crate::view::Widget for CircularProgressView {
    fn build_node(self) -> Element {
        let (size, thickness, label) = (self.size, self.thickness, self.label);
        let value = self.value;
        let determinate = {
            let value = value.clone();
            move || value().is_some()
        };
        let shown = value.clone();
        crate::control::dynamic(determinate, move |determinate| {
            if !determinate {
                return spinner().style(move |s| s.size(size, size)).into_any();
            }
            let ring = value.clone();
            let canvas = canvas(move |p, area| {
                let t = theme();
                let center = Point::new(area.width / 2.0, area.height / 2.0);
                let radius = area.width.min(area.height) / 2.0 - thickness / 2.0;
                let stroke = Stroke::new(thickness).with_caps(Cap::Round);
                let radii = Vec2::splat(radius);
                p.stroke(
                    Arc::new(center, radii, 0.0, TAU, 0.0),
                    &stroke,
                    t.control_active,
                )
                .draw();
                let fraction = ring().unwrap_or(0.0).clamp(0.0, 1.0);
                if fraction > 0.0 {
                    p.stroke(
                        Arc::new(center, radii, -PI / 2.0, fraction * TAU, 0.0),
                        &stroke,
                        t.accent,
                    )
                    .draw();
                }
            })
            .style(move |s| s.size(size, size));
            if !label {
                return canvas.into_any();
            }
            let shown = shown.clone();
            zstack((
                canvas,
                center(
                    text(move || format!("{:.0}%", shown().unwrap_or(0.0).clamp(0.0, 1.0) * 100.0))
                        .font_size((size * 0.26) as f32),
                )
                .style(move |s| s.size(size, size)),
            ))
            .into_any()
        })
        .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget CircularProgressView);

crate::view::element_view!(
    /// What [`segmented_progress`] returns.
    SegmentedProgressView
);

/// A bar of `total` separate segments, the first `done()` of them filled: for known steps
/// such as uploads of several files.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let uploaded = signal(2_usize);
/// ui! {
///     segmented_progress(move || uploaded.get(), 5)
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
/// # let uploaded = signal(2_usize);
/// segmented_progress(move || uploaded.get(), 5)
/// # }; }
/// ```
pub fn segmented_progress(
    done: impl deltaui_reactive::IntoReactive<usize> + 'static,
    total: impl deltaui_reactive::IntoReactive<usize> + 'static,
) -> SegmentedProgressView {
    SegmentedProgressView::new(move || {
        let done = Rc::new(deltaui_reactive::IntoReactive::into_reactive(done).into_fn());
        let total = deltaui_reactive::IntoReactive::into_reactive(total).into_fn();
        // One segment per step; a total that changes rebuilds them.
        crate::control::dynamic(total, move |total: usize| {
            let segments: Vec<AnyView> = (0..total.max(1))
                .map(|i| {
                    let done = done.clone();
                    container(empty())
                        .style(move |s| {
                            let t = theme();
                            s.height(6.0).radius(3.0).background(if done() > i {
                                t.accent
                            } else {
                                t.control_active
                            })
                        })
                        .flex(1.0)
                        .into_any()
                })
                .collect();
            row(segments).style(|s| s.gap(4.0).fill_width())
        })
        .style(|s| s.fill_width())
        .build()
    })
}

// --- MARK: Badge on a view

/// What a [`badged`] view shows.
enum BadgeKind {
    Count(Rc<dyn Fn() -> u32>),
    Dot(Rc<dyn Fn() -> bool>),
}

/// Puts a small notification badge on the top-right corner of `child` (an icon button, an
/// avatar, a sidebar entry). Choose what it shows with [`BadgedView::count`] or
/// [`BadgedView::dot`].
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let unread = signal(3_u32);
/// ui! {
///     badged(button(icon(Icon::Search)), count: move || unread.get())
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
/// # let unread = signal(3_u32);
/// badged(button(icon(Icon::Search))).count(move || unread.get())
/// # }; }
/// ```
pub fn badged(child: impl crate::view::IntoChild) -> BadgedView {
    BadgedView {
        mods: Default::default(),
        child: crate::view::lazy_child(child),
        kind: BadgeKind::Dot(Rc::new(|| true)),
        max: 99,
        show_zero: false,
        color: None,
    }
}

/// A view with a badge; see [`badged`].
pub struct BadgedView {
    child: crate::view::LazyChild,
    kind: BadgeKind,
    max: u32,
    show_zero: bool,
    color: Option<Color>,
    mods: crate::view::Mods,
}

impl BadgedView {
    /// Shows a number, hidden while it is zero (see [`show_zero`](Self::show_zero)).
    pub fn count(mut self, count: impl deltaui_reactive::IntoReactive<u32> + 'static) -> Self {
        let count = deltaui_reactive::IntoReactive::into_reactive(count).into_fn();
        self.kind = BadgeKind::Count(Rc::new(count));
        self
    }

    /// Shows a plain dot while `visible()` is true.
    pub fn dot(mut self, visible: impl deltaui_reactive::IntoReactive<bool> + 'static) -> Self {
        let visible = deltaui_reactive::IntoReactive::into_reactive(visible).into_fn();
        self.kind = BadgeKind::Dot(Rc::new(visible));
        self
    }

    /// Counts above `max` show as `max+` (default 99).
    pub fn max(mut self, max: u32) -> Self {
        self.max = max;
        self
    }

    /// Keeps the badge visible when the count is zero.
    pub fn show_zero(mut self) -> Self {
        self.show_zero = true;
        self
    }

    /// Badge color (default: the theme's danger color).
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

impl crate::view::Widget for BadgedView {
    fn build_node(self) -> Element {
        let color = self.color;
        let badge_color = move || color.unwrap_or(theme().danger);
        let (max, show_zero) = (self.max, self.show_zero);
        let marker: Element = match self.kind {
            BadgeKind::Count(count) => {
                let visible = count.clone();
                crate::control::show(
                    move || show_zero || visible() > 0,
                    move || {
                        let count = count.clone();
                        container(
                            text(move || {
                                let n = count();
                                if n > max {
                                    format!("{max}+")
                                } else {
                                    n.to_string()
                                }
                            })
                            .font_xsmall()
                            .bold(),
                        )
                        .style(move |s| {
                            s.padding_xy(5.0, 1.0)
                                .radius(999.0)
                                .background(badge_color())
                                .color(theme().on_accent)
                                .border(2.0, theme().background)
                        })
                    },
                )
                .build()
            }
            BadgeKind::Dot(visible) => crate::control::show(
                move || visible(),
                move || {
                    container(empty()).style(move |s| {
                        s.size(10.0, 10.0)
                            .rounded_small()
                            .background(badge_color())
                            .border(2.0, theme().background)
                    })
                },
            )
            .build(),
        };
        // The badge sits on the corner, so the child leaves room for it.
        zstack((
            container(crate::view::LazyView(self.child))
                .style(|s| s.padding_each(6.0, 6.0, 0.0, 0.0)),
            place(UnitPoint::TOP_RIGHT, marker),
        ))
        .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget BadgedView);

// --- MARK: Timeline

/// One entry of a [`timeline`].
pub struct TimelineItem {
    title: String,
    time: Option<String>,
    detail: Option<String>,
    kind: Option<BannerKind>,
    icon: Option<Icon>,
}

impl TimelineItem {
    /// An entry with a title.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            time: None,
            detail: None,
            kind: None,
            icon: None,
        }
    }

    /// When it happened, shown next to the title.
    pub fn time(mut self, time: impl Into<String>) -> Self {
        self.time = Some(time.into());
        self
    }

    /// A line of explanation under the title.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Colors the marker: success, warning, error or info (default: the accent color).
    pub fn kind(mut self, kind: BannerKind) -> Self {
        self.kind = Some(kind);
        self
    }

    /// An icon inside the marker instead of a plain dot.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
}

crate::view::element_view!(
    /// What [`timeline`] returns.
    TimelineView
);

/// A vertical list of events joined by a line.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     timeline([
///         TimelineItem::new("Order placed").time("09:12").kind(BannerKind::Success),
///         TimelineItem::new("Shipped").time("Yesterday").detail("DHL 12345"),
///     ])
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// timeline([
///     TimelineItem::new("Order placed").time("09:12").kind(BannerKind::Success),
///     TimelineItem::new("Shipped").time("Yesterday").detail("DHL 12345"),
/// ])
/// # }; }
/// ```
pub fn timeline(items: impl IntoIterator<Item = TimelineItem> + 'static) -> TimelineView {
    TimelineView::new(move || {
        let items: Vec<TimelineItem> = items.into_iter().collect();
        let last = items.len().saturating_sub(1);
        let rows: Vec<AnyView> = items
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let color = move || match item.kind {
                    Some(BannerKind::Success) => theme().success,
                    Some(BannerKind::Warning) => theme().warning,
                    Some(BannerKind::Error) => theme().danger,
                    _ => theme().accent,
                };
                // The rail is as wide as the markers. A dot sits at the height of the title's first
                // line; the line runs from just below it to the bottom of the entry, and the next
                // entry continues it to just above its own dot.
                let has_next = index < last;
                let marker: AnyView = match item.icon {
                    Some(glyph) => center(icon(glyph).size(13.0))
                        .style(move |s| {
                            s.size(22.0, 22.0)
                                .radius(11.0)
                                .background(color())
                                .color(theme().on_accent)
                        })
                        .into_any(),
                    None => canvas(move |p, size| {
                        let x = size.width / 2.0;
                        if index > 0 {
                            p.fill_rect(Rect::new(x - 1.0, 0.0, x + 1.0, 3.0), theme().border);
                        }
                        p.fill(Circle::new(Point::new(x, 10.0), 6.0), color())
                            .draw();
                    })
                    .style(|s| s.size(22.0, 16.0))
                    .into_any(),
                };
                let mut rail: Vec<AnyView> = vec![marker];
                if has_next {
                    rail.push(
                        container(empty())
                            .style(|s| s.width(2.0).radius(1.0).background(theme().border))
                            .flex(1.0)
                            .into_any(),
                    );
                }
                let rail = column(rail)
                    .align(Align::Center)
                    .style(|s| s.gap(2.0))
                    .into_any();
                let mut header: Vec<AnyView> = vec![text(item.title).bold().into_any()];
                if let Some(time) = item.time {
                    header.push(text(time).style(|s| s.color(theme().text_muted)).into_any());
                }
                let mut body: Vec<AnyView> = vec![row(header).style(|s| s.gap(8.0)).into_any()];
                if let Some(detail) = item.detail {
                    body.push(
                        text(detail)
                            .wrap()
                            .style(|s| s.color(theme().text_muted))
                            .into_any(),
                    );
                }
                row((
                    rail,
                    column(body).style(move |s| {
                        s.gap(2.0).padding_each(
                            0.0,
                            0.0,
                            if index < last { 22.0 } else { 0.0 },
                            0.0,
                        )
                    }),
                ))
                .align(Align::Fill)
                .style(|s| s.gap(12.0))
                .into_any()
            })
            .collect();
        column(rows).style(|s| s.gap(0.0)).build()
    })
}
