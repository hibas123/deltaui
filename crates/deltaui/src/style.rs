use crate::layout::{Dim, Length};
use crate::motion::Transition;
use crate::properties::{
    AccentBar, Background, BorderColor, BorderWidth, BoxShadow, ContentColor, CornerMarks,
    CornerRadius, Gap, Padding,
};
use peniko::Color;

/// Typed visual properties of a widget. Built with chained setters:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let view = container(text("Hi"));
/// view.style(|s| {
///     s.padding(8.0)
///         .background(rgb(30, 30, 40))
///         .radius(6.0)
///         .when_hovered(|s| s.background(rgb(50, 50, 60)))
///         .when_pressed(|s| s.background(rgb(20, 20, 30)))
/// })
/// # }; }
/// ```
///
/// Fields that are not set fall back to the theme.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub(crate) padding: Option<Padding>,
    pub(crate) background: Option<Background>,
    pub(crate) border_color: Option<BorderColor>,
    pub(crate) border_width: Option<BorderWidth>,
    pub(crate) corner_radius: Option<CornerRadius>,
    pub(crate) shadow: Option<BoxShadow>,
    pub(crate) accent_bar: Option<AccentBar>,
    pub(crate) corner_marks: Option<CornerMarks>,
    pub(crate) width: Option<Dim>,
    pub(crate) height: Option<Dim>,
    pub(crate) max_width: Option<f64>,
    pub(crate) min_width: Option<f64>,
    pub(crate) max_height: Option<f64>,
    pub(crate) min_height: Option<f64>,
    /// Width divided by height.
    pub(crate) aspect_ratio: Option<f64>,
    /// Space outside the border: top, right, bottom, left.
    pub(crate) margin: Option<[f64; 4]>,
    /// A border of its own width on each side (top, right, bottom, left), instead of
    /// `border_width`.
    pub(crate) border_sides: Option<[f64; 4]>,
    /// Placed at these distances from the parent's edges, out of the flow of its siblings.
    pub(crate) inset: Option<Inset>,
    pub(crate) gap: Option<Gap>,
    pub(crate) color: Option<ContentColor>,
    pub(crate) opacity: Option<f32>,
    pub(crate) translate: Option<(f64, f64)>,
    pub(crate) scale: Option<(f64, f64)>,
    pub(crate) rotate: Option<f64>,
    pub(crate) text_shadow: Option<TextShadow>,
    /// How changes of the paint properties move (see [`Style::transition`]).
    pub(crate) transition: Option<Transition>,
    /// The look a node comes in from (see [`Style::enter`]).
    pub(crate) enter: Option<Box<Style>>,
    /// The look a node goes away to (see [`Style::exit`]).
    pub(crate) exit: Option<Box<Style>>,
    pub(crate) variants: Vec<(Variant, Style)>,
    /// Where `fill_width` was called (for the migration report, see `testing::fill_width_report`).
    #[cfg(feature = "testing")]
    pub(crate) fill_loc: Option<&'static std::panic::Location<'static>>,
}

/// Distances from the edges of the parent for [`Style::absolute`]; unset sides follow from the
/// size. `Inset::new().top(8.0).right(8.0)` is the top right corner, `Inset::all(0.0)` covers the
/// parent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inset {
    /// Distance from the parent's top edge.
    pub top: Option<f64>,
    /// Distance from the parent's right edge.
    pub right: Option<f64>,
    /// Distance from the parent's bottom edge.
    pub bottom: Option<f64>,
    /// Distance from the parent's left edge.
    pub left: Option<f64>,
}

impl Inset {
    /// No side set: where it would be in the flow.
    pub const fn new() -> Self {
        Self {
            top: None,
            right: None,
            bottom: None,
            left: None,
        }
    }

    /// `px` from every edge (`Inset::all(0.0)` covers the parent).
    pub const fn all(px: f64) -> Self {
        Self {
            top: Some(px),
            right: Some(px),
            bottom: Some(px),
            left: Some(px),
        }
    }

    /// Its top left corner at (`x`, `y`) in the parent.
    pub const fn at(x: f64, y: f64) -> Self {
        Self::new().left(x).top(y)
    }

    /// With the distance from the top edge.
    pub const fn top(mut self, px: f64) -> Self {
        self.top = Some(px);
        self
    }

    /// With the distance from the right edge.
    pub const fn right(mut self, px: f64) -> Self {
        self.right = Some(px);
        self
    }

    /// With the distance from the bottom edge.
    pub const fn bottom(mut self, px: f64) -> Self {
        self.bottom = Some(px);
        self
    }

    /// With the distance from the left edge.
    pub const fn left(mut self, px: f64) -> Self {
        self.left = Some(px);
        self
    }
}

/// A shadow behind the glyphs of a text; see [`Style::text_shadow`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TextShadow {
    pub(crate) offset: (f32, f32),
    pub(crate) blur: f32,
    pub(crate) color: Color,
}

/// Interaction states a style can react to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// The pointer is over the widget.
    Hovered,
    /// The widget has keyboard focus.
    Focused,
    /// The widget is being pressed.
    Pressed,
    /// The widget is disabled.
    Disabled,
}

/// A signal that fades to `target` whenever it changes, like [`tween`](crate::reactive::tween)
/// for colors.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # use std::time::Duration;
/// # fn main() { let _ = {
/// # let on = signal(false);
/// # let (accent, off) = (theme().accent, theme().border);
/// # let view = container(empty());
/// let fill = animate_color(Duration::from_millis(200), Easing::EaseOut, move || if on.get() { accent } else { off });
/// view.style(move |s| s.background(fill.get()))
/// # }; }
/// ```
pub fn animate_color(
    duration: std::time::Duration,
    easing: deltaui_reactive::Easing,
    target: impl Fn() -> Color + 'static,
) -> deltaui_reactive::Signal<Color> {
    deltaui_reactive::animate_with(duration, easing, target, |from, to, t| {
        from.lerp_rect(*to, t as f32)
    })
}

/// A color from red, green and blue (0–255).
pub fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb8(r, g, b)
}

/// A color from a hex number: `hex(0x3b82f6)`.
pub const fn hex(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// A color from red, green, blue and alpha (0–255).
pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

impl Style {
    /// The same padding on all four sides (logical px).
    pub fn padding(mut self, px: f64) -> Self {
        self.padding = Some(Padding::all(Length::px(px)));
        self
    }

    /// Horizontal (left/right) and vertical (top/bottom) padding.
    pub fn padding_xy(mut self, horizontal: f64, vertical: f64) -> Self {
        self.padding = Some(Padding::from_vh(
            Length::px(vertical),
            Length::px(horizontal),
        ));
        self
    }

    /// Padding per side, in CSS order: top, right, bottom, left.
    pub fn padding_each(mut self, top: f64, right: f64, bottom: f64, left: f64) -> Self {
        self.padding = Some(Padding {
            top: Length::px(top),
            right: Length::px(right),
            bottom: Length::px(bottom),
            left: Length::px(left),
        });
        self
    }

    /// A solid background color.
    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(Background::Color(color));
        self
    }

    /// A gradient as the background:
    /// `s.background_gradient(Gradient::new_linear(0.0).with_stops([top, bottom]))`. See also
    /// [`linear_gradient`](Self::linear_gradient).
    pub fn background_gradient(mut self, gradient: crate::properties::types::Gradient) -> Self {
        self.background = Some(Background::Gradient(gradient));
        self
    }

    /// A linear gradient background through `colors`, evenly spaced, at `degrees` the way CSS
    /// measures it: 180 runs from top to bottom, 90 from left to right.
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
    /// # use deltaui::prelude::*;
    /// # fn main() { let _ = {
    /// container(text("Header")).style(|s| s.linear_gradient(90.0, [hex(0x6366f1), hex(0xec4899)]))
    /// # }; }
    /// ```
    pub fn linear_gradient<const N: usize>(self, degrees: f64, colors: [Color; N]) -> Self {
        self.background_gradient(
            crate::properties::types::Gradient::new_linear(degrees.to_radians())
                .with_stops(colors.as_slice()),
        )
    }

    /// A border of `width` px in `color`.
    pub fn border(mut self, width: f64, color: Color) -> Self {
        self.border_width = Some(BorderWidth::all(Length::px(width)));
        self.border_sides = None;
        self.border_color = Some(BorderColor::new(color));
        self
    }

    /// A border of its own width on each side, in `color`: `border_each(0.0, 0.0, 1.0, 0.0, c)`
    /// is a line under the widget.
    pub fn border_each(
        mut self,
        top: f64,
        right: f64,
        bottom: f64,
        left: f64,
        color: Color,
    ) -> Self {
        self.border_sides = Some([top, right, bottom, left].map(|w| w.max(0.0)));
        self.border_width = None;
        self.border_color = Some(BorderColor::new(color));
        self
    }

    /// Space around the widget, outside its border (the same on every side). Unlike a parent's
    /// gap it belongs to the widget; negative values pull it over its neighbors.
    pub fn margin(self, px: f64) -> Self {
        self.margin_each(px, px, px, px)
    }

    /// Space around the widget: `horizontal` left and right, `vertical` above and below.
    pub fn margin_xy(self, horizontal: f64, vertical: f64) -> Self {
        self.margin_each(vertical, horizontal, vertical, horizontal)
    }

    /// Space around the widget, per side.
    pub fn margin_each(mut self, top: f64, right: f64, bottom: f64, left: f64) -> Self {
        self.margin = Some([top, right, bottom, left]);
        self
    }

    /// The tallest this may get (logical px); content beyond it overflows (put it in a
    /// [`scroll`](crate::scroll) to scroll).
    pub fn max_height(mut self, px: f64) -> Self {
        self.max_height = Some(px);
        self
    }

    /// The shortest this may get (logical px).
    pub fn min_height(mut self, px: f64) -> Self {
        self.min_height = Some(px);
        self
    }

    /// Keeps width ÷ height at `ratio` (16.0 / 9.0 for video) when one of them is free: a
    /// `fill_width()` box with `aspect_ratio(2.0)` is half as tall as it is wide.
    pub fn aspect_ratio(mut self, ratio: f64) -> Self {
        self.aspect_ratio = (ratio > 0.0 && ratio.is_finite()).then_some(ratio);
        self
    }

    /// Takes the widget out of the flow of its siblings and places it at the distances `inset`
    /// gives from its parent's edges (inside the parent's border): a badge in a corner, a
    /// close button over an image. Later siblings are drawn over earlier ones.
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
    /// # use deltaui::prelude::*;
    /// # use deltaui::*;
    /// # fn main() { let _ = {
    /// column((
    ///     container(empty()).style(|s| s.size(240.0, 160.0).background(theme().surface)),
    ///     text("New").style(|s| s.absolute(Inset::new().top(8.0).right(8.0))),
    /// ))
    /// # }; }
    /// ```
    pub fn absolute(mut self, inset: Inset) -> Self {
        self.inset = Some(inset);
        self
    }

    /// Only the border color (keeps the theme's border width).
    pub fn border_color(mut self, color: Color) -> Self {
        self.border_color = Some(BorderColor::new(color));
        self
    }

    /// Rounded corners with radius `px`.
    pub fn radius(mut self, px: f64) -> Self {
        self.corner_radius = Some(CornerRadius::all(Length::px(px)));
        self
    }

    /// Different radii per corner, clockwise from the top left.
    pub fn radius_each(
        mut self,
        top_left: f64,
        top_right: f64,
        bottom_right: f64,
        bottom_left: f64,
    ) -> Self {
        self.corner_radius = Some(CornerRadius::new(
            Length::px(top_left),
            Length::px(top_right),
            Length::px(bottom_right),
            Length::px(bottom_left),
        ));
        self
    }

    /// The theme's corner radius for controls, in the theme's corner shape.
    pub fn rounded(mut self) -> Self {
        self.corner_radius = Some(crate::theme::theme_with(|t| t.corner_radius(t.radius)));
        self
    }

    /// The theme's corner radius for small elements (list items, tabs, checkboxes).
    pub fn rounded_small(mut self) -> Self {
        self.corner_radius = Some(crate::theme::theme_with(|t| {
            t.corner_radius(t.radius_small())
        }));
        self
    }

    /// The theme's corner radius for large surfaces (cards, dialogs, menus, popups).
    pub fn rounded_large(mut self) -> Self {
        self.corner_radius = Some(crate::theme::theme_with(|t| {
            t.corner_radius(t.radius_large())
        }));
        self
    }

    /// The theme's corner radius for pills (chips, badges).
    pub fn rounded_pill(mut self) -> Self {
        self.corner_radius = Some(CornerRadius::all(Length::px(crate::theme::radius_pill())));
        self
    }

    /// This style with everything `other` sets laid over it (its states replace the
    /// states of the same kind).
    pub fn merged(mut self, other: &Style) -> Self {
        macro_rules! over {
            ($($field:ident),*) => {$(
                if other.$field.is_some() {
                    self.$field = other.$field.clone();
                }
            )*};
        }
        over!(
            padding,
            background,
            border_color,
            border_width,
            corner_radius,
            shadow,
            accent_bar,
            corner_marks,
            width,
            height,
            max_width,
            min_width,
            max_height,
            min_height,
            aspect_ratio,
            margin,
            border_sides,
            inset,
            gap,
            color,
            opacity,
            translate,
            scale,
            rotate,
            text_shadow,
            transition,
            enter,
            exit
        );
        #[cfg(feature = "testing")]
        if other.width.is_some() {
            self.fill_loc = other.fill_loc;
        }
        for (variant, style) in &other.variants {
            match self.variants.iter_mut().find(|(v, _)| v == variant) {
                Some((_, mine)) => {
                    // A fill of its own in a state replaces the label color made for the
                    // fill below (a theme's dark hover text on its bright hover fill).
                    let mut below = std::mem::take(mine);
                    if matches!(variant, Variant::Hovered | Variant::Pressed)
                        && style.background.is_some()
                        && style.color.is_none()
                    {
                        below.color = None;
                    }
                    *mine = below.merged(style);
                }
                None => self.variants.push((*variant, style.clone())),
            }
        }
        self
    }

    /// A shadow that follows the shapes of the glyphs of this node's text: offset (`x`, `y`),
    /// blur radius and color. Without an offset it is a glow, the way neon text looks. It is drawn
    /// once and kept with the node's cached scene.
    pub fn text_shadow(mut self, x: f64, y: f64, blur: f64, color: Color) -> Self {
        self.text_shadow = Some(TextShadow {
            offset: (x as f32, y as f32),
            blur: blur as f32,
            color,
        });
        self
    }

    /// A glow around the glyphs of this node's text; shorthand for
    /// [`text_shadow(0, 0, blur, color)`](Self::text_shadow).
    pub fn text_glow(self, blur: f64, color: Color) -> Self {
        self.text_shadow(0.0, 0.0, blur, color)
    }

    /// How opaque the node and everything in it is, 0 (invisible) to 1. Drawn as one layer, so
    /// overlapping children don't show through each other. Changing it does not lay out again.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = Some(opacity.clamp(0.0, 1.0));
        self
    }

    /// Moves the node and everything in it by (`x`, `y`) logical px from where layout put it,
    /// without laying out again. Pointer hits follow the move; positions inside the moved node
    /// are reported relative to its layout position, not the moved one.
    pub fn translate(mut self, x: f64, y: f64) -> Self {
        self.translate = Some((x, y));
        self
    }

    /// Scales the node and everything in it around its center, without laying out again.
    pub fn scale(mut self, factor: f64) -> Self {
        self.scale = Some((factor, factor));
        self
    }

    /// Scales the node around its center by different factors along x and y.
    pub fn scale_xy(mut self, x: f64, y: f64) -> Self {
        self.scale = Some((x, y));
        self
    }

    /// Rotates the node and everything in it around its center by `radians` (clockwise),
    /// without laying out again.
    pub fn rotate(mut self, radians: f64) -> Self {
        self.rotate = Some(radians);
        self
    }

    /// A drop shadow: offset, blur radius and color.
    pub fn shadow(mut self, x: f64, y: f64, blur: f64, color: Color) -> Self {
        let mut shadow = BoxShadow::new(color, (x, y));
        shadow.blur_radius = Length::px(blur);
        self.shadow = Some(shadow);
        self
    }

    /// A bar of `width` px in `color` along the left edge, drawn over the border (like CSS
    /// `border-left`, but it takes no space: add padding for it).
    pub fn accent_bar(mut self, width: f64, color: Color) -> Self {
        self.accent_bar = Some(AccentBar::new(Length::px(width), color));
        self
    }

    /// Bracket marks at the top left and bottom right corners: arms of `length` px and a line
    /// width of `thickness` px in `color`, drawn over the border (they take no space).
    pub fn corner_marks(mut self, length: f64, thickness: f64, color: Color) -> Self {
        self.corner_marks = Some(CornerMarks::new(
            Length::px(length),
            Length::px(thickness),
            color,
        ));
        self
    }

    /// A theme shadow, see [`Shadow`](crate::Shadow).
    pub fn shadow_of(mut self, shadow: crate::Shadow) -> Self {
        let mut s = BoxShadow::new(shadow.color, (shadow.x, shadow.y));
        s.blur_radius = Length::px(shadow.blur);
        self.shadow = Some(s);
        self
    }

    /// A fixed width (logical px).
    pub fn width(mut self, px: f64) -> Self {
        self.width = Some(Dim::Fixed(Length::px(px)));
        self
    }

    /// A fixed height (logical px).
    pub fn height(mut self, px: f64) -> Self {
        self.height = Some(Dim::Fixed(Length::px(px)));
        self
    }

    /// A fixed width and height (logical px).
    pub fn size(self, width: f64, height: f64) -> Self {
        self.width(width).height(height)
    }

    /// Fills the available width.
    #[cfg_attr(feature = "testing", track_caller)]
    pub fn fill_width(mut self) -> Self {
        self.width = Some(Dim::Stretch);
        #[cfg(feature = "testing")]
        {
            self.fill_loc = Some(std::panic::Location::caller());
        }
        self
    }

    /// The widest this may get (logical px), even with `fill_width`: `fill_width().max_width(520.0)`
    /// is "as wide as the container, up to 520 px" (a dialog, a form column on a wide screen).
    pub fn max_width(mut self, px: f64) -> Self {
        self.max_width = Some(px);
        self
    }

    /// The narrowest this may get (logical px).
    pub fn min_width(mut self, px: f64) -> Self {
        self.min_width = Some(px);
        self
    }

    /// Sized by the content, undoing the default of containers (rows, columns, cards) in a column
    /// to be as wide as the column.
    pub fn shrink_width(mut self) -> Self {
        self.width = Some(Dim::Auto);
        self
    }

    /// Fills the available height.
    pub fn fill_height(mut self) -> Self {
        self.height = Some(Dim::Stretch);
        self
    }

    /// Sized by the content again, undoing a `fill_height` (or fixed height) from further down.
    pub fn auto_height(mut self) -> Self {
        self.height = Some(Dim::Auto);
        self
    }

    /// Width as a fraction (0.0–1.0) of the available width.
    pub fn width_ratio(mut self, ratio: f64) -> Self {
        self.width = Some(Dim::Ratio(ratio));
        self
    }

    /// Space between children of a row/column.
    pub fn gap(mut self, px: f64) -> Self {
        self.gap = Some(Gap::new(Length::px(px)));
        self
    }

    /// Makes changes of this style's colors, opacity, transform, corner radius and shadow move
    /// over `transition` instead of snapping: states (hover, press, focus), changes from a
    /// signal the style closure reads, and [`enter`](Self::enter) / [`exit`](Self::exit). Sizes
    /// and padding still snap (animate them with [`motion_tween`](crate::motion_tween)).
    ///
    /// Styles with states and no transition use the theme's
    /// [`motion.state`](crate::Motion::state); [`Transition::NONE`] turns that off. Under
    /// [`reduced_motion`](crate::reduced_motion) everything snaps.
    pub fn transition(mut self, transition: Transition) -> Self {
        self.transition = Some(transition);
        self
    }

    /// The look the node comes in from when it appears (shown by [`show`](crate::show), added
    /// by [`for_each`](crate::for_each), opened in a layer): it moves from this style laid over
    /// its own to its own, over its [`transition`](Self::transition) or the theme's
    /// [`motion.presence`](crate::Motion::presence).
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
    /// # use deltaui::prelude::*;
    /// # use deltaui::*;
    /// # fn main() { let _ = {
    /// card(text("Saved")).style(|s| s.enter(|s| s.opacity(0.0).translate(0.0, 8.0)))
    /// # }; }
    /// ```
    pub fn enter(mut self, f: impl FnOnce(Self) -> Self) -> Self {
        self.enter = Some(Box::new(f(Style::default())));
        self
    }

    /// The look the node goes away to when it is removed: it stays on screen (above its old
    /// place, not taking part in layout or input) while it moves there, then it is gone. The
    /// counterpart of [`enter`](Self::enter).
    pub fn exit(mut self, f: impl FnOnce(Self) -> Self) -> Self {
        self.exit = Some(Box::new(f(Style::default())));
        self
    }

    /// Fades in and out: [`enter`](Self::enter) and [`exit`](Self::exit) at opacity 0.
    pub fn fade(self) -> Self {
        self.enter(|s| s.opacity(0.0)).exit(|s| s.opacity(0.0))
    }

    /// Text and icon color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(ContentColor::new(color));
        self
    }

    /// Applies `f` only if `condition` holds:
    /// `s.when(selected.get(), |s| s.background(ACCENT))`.
    pub fn when(self, condition: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if condition { f(self) } else { self }
    }

    /// Overrides applied while the pointer is over the widget.
    pub fn when_hovered(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.variant(Variant::Hovered, f)
    }

    /// Overrides applied while the widget has keyboard focus.
    pub fn when_focused(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.variant(Variant::Focused, f)
    }

    /// Overrides applied while the widget is being pressed.
    pub fn when_pressed(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.variant(Variant::Pressed, f)
    }

    /// Overrides applied while the widget (or one of its parents) is disabled. Disabling a
    /// view is [`ViewExt::disabled`](crate::ViewExt::disabled).
    pub fn when_disabled(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.variant(Variant::Disabled, f)
    }

    #[deprecated(since = "0.1.0", note = "use `when_hovered`")]
    #[doc(hidden)]
    pub fn hovered(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.when_hovered(f)
    }

    #[deprecated(since = "0.1.0", note = "use `when_focused`")]
    #[doc(hidden)]
    pub fn focused(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.when_focused(f)
    }

    #[deprecated(since = "0.1.0", note = "use `when_pressed`")]
    #[doc(hidden)]
    pub fn pressed(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.when_pressed(f)
    }

    #[deprecated(
        since = "0.1.0",
        note = "use `when_disabled`; disabling a view is `ViewExt::disabled`"
    )]
    #[doc(hidden)]
    pub fn disabled(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.when_disabled(f)
    }

    /// Overrides applied in an interaction state; [`when_hovered`](Self::when_hovered) and friends are shortcuts.
    pub fn variant(mut self, variant: Variant, f: impl FnOnce(Self) -> Self) -> Self {
        let style = f(Style::default());
        self.variants.retain(|(v, _)| *v != variant);
        self.variants.push((variant, style));
        self
    }

    /// The text color, if set (inherited by text below this widget).
    pub(crate) fn text_color(&self) -> Option<Color> {
        self.color.map(|c| c.color)
    }

    /// The text color of a variant, if set.
    pub(crate) fn variant_text_color(&self, variant: Variant) -> Option<Color> {
        self.variants
            .iter()
            .find(|(v, _)| *v == variant)
            .and_then(|(_, s)| s.text_color())
    }

    /// Whether the hovered state sets a background.
    pub(crate) fn sets_hover_background(&self) -> bool {
        self.variants
            .iter()
            .any(|(v, s)| *v == Variant::Hovered && s.background.is_some())
    }

    /// Whether a node with this style may draw outside its layout box: a shadow, a glow or a
    /// transform, in any state.
    pub(crate) fn draws_outside(&self) -> bool {
        self.shadow.is_some()
            || self.text_shadow.is_some()
            || self.translate.is_some()
            || self.scale.is_some()
            || self.rotate.is_some()
            || self.enter.as_ref().is_some_and(|s| s.draws_outside())
            || self.exit.as_ref().is_some_and(|s| s.draws_outside())
            || self.variants.iter().any(|(_, s)| s.draws_outside())
    }

    /// Whether a node with this style may be drawn moved, scaled or rotated, in any state.
    pub(crate) fn transforms(&self) -> bool {
        self.translate.is_some()
            || self.scale.is_some()
            || self.rotate.is_some()
            || self.enter.as_ref().is_some_and(|s| s.transforms())
            || self.exit.as_ref().is_some_and(|s| s.transforms())
            || self.variants.iter().any(|(_, s)| s.transforms())
    }

    /// Whether this style sets opacity or a transform.
    pub(crate) fn has_layer(&self) -> bool {
        self.opacity.is_some()
            || self.translate.is_some()
            || self.scale.is_some()
            || self.rotate.is_some()
    }

    /// The transform (about the center of `rect`) of `translate`, `scale` and `rotate`.
    pub(crate) fn layer_transform(&self, rect: kurbo::Rect) -> Option<kurbo::Affine> {
        if self.translate.is_none() && self.scale.is_none() && self.rotate.is_none() {
            return None;
        }
        let c = rect.center();
        let (tx, ty) = self.translate.unwrap_or((0.0, 0.0));
        let (sx, sy) = self.scale.unwrap_or((1.0, 1.0));
        Some(
            kurbo::Affine::translate((c.x + tx, c.y + ty))
                * kurbo::Affine::rotate(self.rotate.unwrap_or(0.0))
                * kurbo::Affine::scale_non_uniform(sx, sy)
                * kurbo::Affine::translate((-c.x, -c.y)),
        )
    }

    /// This style with opacity and transform taken out (what the cached scene of a node holds).
    pub(crate) fn without_layer(&self) -> Style {
        let mut s = self.clone();
        s.opacity = None;
        s.translate = None;
        s.scale = None;
        s.rotate = None;
        s
    }

    pub(crate) fn has_variants(&self) -> bool {
        !self.variants.is_empty()
    }

    /// Whether the properties a transition moves without rebuilding the node's scene (opacity
    /// and transform) are the same in both.
    pub(crate) fn same_layer(&self, other: &Style) -> bool {
        self.opacity == other.opacity
            && self.translate == other.translate
            && self.scale == other.scale
            && self.rotate == other.rotate
    }

    /// Whether the properties a transition moves in the node's own scene are the same in both.
    pub(crate) fn same_paint(&self, other: &Style) -> bool {
        self.background == other.background
            && self.border_color == other.border_color
            && self.color == other.color
            && self.corner_radius == other.corner_radius
            && self.shadow == other.shadow
    }

    /// `to` with what a transition moves taken `t` (0–1) of the way from `self`: colors,
    /// opacity, transform, corner radius and shadow. Everything else is `to`'s.
    pub(crate) fn toward(&self, to: &Style, t: f64) -> Style {
        let mut out = to.clone();
        let tf = t as f32;
        let mix = |a: Color, b: Color| a.lerp_rect(b, tf);
        // A color that comes or goes fades from or to its transparent self.
        let fade = |a: Option<Color>, b: Option<Color>| match (a, b) {
            (Some(a), Some(b)) => Some(mix(a, b)),
            (None, Some(b)) => Some(mix(b.with_alpha(0.0), b)),
            (Some(a), None) => Some(mix(a, a.with_alpha(0.0))),
            (None, None) => None,
        };
        let solid = |b: &Option<Background>| match b {
            Some(Background::Color(c)) => Some(Some(*c)),
            None => Some(None),
            Some(Background::Gradient(_)) => None,
        };
        if let (Some(a), Some(b)) = (solid(&self.background), solid(&to.background)) {
            out.background = fade(a, b).map(Background::Color);
        }
        out.border_color = fade(
            self.border_color.map(|c| c.color),
            to.border_color.map(|c| c.color),
        )
        .map(|color| BorderColor { color });
        if let (Some(a), Some(b)) = (self.color, to.color) {
            out.color = Some(ContentColor {
                color: mix(a.color, b.color),
            });
        }
        let num = |a: f64, b: f64| a + (b - a) * t;
        let pair = |a: (f64, f64), b: (f64, f64)| (num(a.0, b.0), num(a.1, b.1));
        if self.opacity.is_some() || to.opacity.is_some() {
            let (a, b) = (self.opacity.unwrap_or(1.0), to.opacity.unwrap_or(1.0));
            out.opacity = Some(a + (b - a) * tf);
        }
        if self.translate.is_some() || to.translate.is_some() {
            let z = (0.0, 0.0);
            out.translate = Some(pair(self.translate.unwrap_or(z), to.translate.unwrap_or(z)));
        }
        if self.scale.is_some() || to.scale.is_some() {
            let one = (1.0, 1.0);
            out.scale = Some(pair(self.scale.unwrap_or(one), to.scale.unwrap_or(one)));
        }
        if self.rotate.is_some() || to.rotate.is_some() {
            out.rotate = Some(num(self.rotate.unwrap_or(0.0), to.rotate.unwrap_or(0.0)));
        }
        if let (Some(a), Some(b)) = (self.corner_radius, to.corner_radius) {
            let l = |a: Length, b: Length| Length::px(num(a.get(), b.get()).max(0.0));
            out.corner_radius = Some(CornerRadius {
                top_left: l(a.top_left, b.top_left),
                top_right: l(a.top_right, b.top_right),
                bottom_right: l(a.bottom_right, b.bottom_right),
                bottom_left: l(a.bottom_left, b.bottom_left),
            });
        }
        let gone = |s: BoxShadow| BoxShadow {
            color: s.color.with_alpha(0.0),
            ..s
        };
        out.shadow = match (self.shadow, to.shadow) {
            (None, None) => None,
            (a, b) => {
                let (a, b) = (
                    a.unwrap_or_else(|| gone(b.unwrap())),
                    b.unwrap_or_else(|| gone(a.unwrap())),
                );
                Some(BoxShadow {
                    color: mix(a.color, b.color),
                    offset: kurbo::Point::new(
                        num(a.offset.x, b.offset.x),
                        num(a.offset.y, b.offset.y),
                    ),
                    blur_radius: Length::px(num(a.blur_radius.get(), b.blur_radius.get()).max(0.0)),
                })
            }
        };
        out
    }
}
