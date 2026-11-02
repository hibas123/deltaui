use masonry::core::{PropertySet, PropertyStack, Selector, Widget, WidgetMut};
use masonry::layout::{Dim, Length};
use masonry::peniko::Color;
use masonry::properties::{
    AccentBar, Background, BorderColor, BorderWidth, BoxShadow, ContentColor, CornerMarks,
    CornerRadius, Dimensions, Gap, Padding,
};

/// Typed visual properties of a widget. Built with chained setters:
///
/// ```ignore
/// view.style(|s| {
///     s.padding(8.0)
///         .background(rgb(30, 30, 40))
///         .radius(6.0)
///         .hovered(|s| s.background(rgb(50, 50, 60)))
///         .pressed(|s| s.background(rgb(20, 20, 30)))
/// })
/// ```
///
/// Fields that are not set fall back to the theme.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    padding: Option<Padding>,
    background: Option<Background>,
    border_color: Option<BorderColor>,
    border_width: Option<BorderWidth>,
    corner_radius: Option<CornerRadius>,
    shadow: Option<BoxShadow>,
    accent_bar: Option<AccentBar>,
    corner_marks: Option<CornerMarks>,
    width: Option<Dim>,
    height: Option<Dim>,
    gap: Option<Gap>,
    color: Option<ContentColor>,
    variants: Vec<(Variant, Style)>,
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

impl Variant {
    pub(crate) fn selector(self) -> Selector {
        match self {
            Variant::Hovered => Selector::new().with_hovered(true),
            Variant::Focused => Selector::new().with_focused(true),
            Variant::Pressed => Selector::new().with_active(true),
            Variant::Disabled => Selector::new().with_disabled(true),
        }
    }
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

    /// A border of `width` px in `color`.
    pub fn border(mut self, width: f64, color: Color) -> Self {
        self.border_width = Some(BorderWidth::all(Length::px(width)));
        self.border_color = Some(BorderColor::new(color));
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
            gap,
            color
        );
        for (variant, style) in &other.variants {
            match self.variants.iter_mut().find(|(v, _)| v == variant) {
                Some((_, mine)) => *mine = std::mem::take(mine).merged(style),
                None => self.variants.push((*variant, style.clone())),
            }
        }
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
    pub fn fill_width(mut self) -> Self {
        self.width = Some(Dim::Stretch);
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
    pub fn hovered(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.variant(Variant::Hovered, f)
    }

    /// Overrides applied while the widget has keyboard focus.
    pub fn focused(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.variant(Variant::Focused, f)
    }

    /// Overrides applied while the widget is being pressed.
    pub fn pressed(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.variant(Variant::Pressed, f)
    }

    /// Overrides applied while the widget is disabled.
    pub fn disabled(self, f: impl FnOnce(Self) -> Self) -> Self {
        self.variant(Variant::Disabled, f)
    }

    /// Overrides applied in an interaction state; [`hovered`](Self::hovered) and friends are shortcuts.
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

    pub(crate) fn has_variants(&self) -> bool {
        !self.variants.is_empty()
    }

    fn dimensions(&self) -> Option<Dimensions> {
        if self.width.is_none() && self.height.is_none() {
            return None;
        }
        Some(Dimensions::new(
            self.width.unwrap_or(Dim::Auto),
            self.height.unwrap_or(Dim::Auto),
        ))
    }

    /// The base properties (without variants).
    pub(crate) fn property_set(&self) -> PropertySet {
        let mut props = PropertySet::new();
        self.write_to(&mut props);
        props
    }

    pub(crate) fn write_to(&self, props: &mut PropertySet) {
        macro_rules! write {
            ($($value:expr),*) => {$(
                if let Some(value) = $value {
                    props.insert(value);
                }
            )*};
        }
        write!(
            self.padding,
            self.background.clone(),
            self.border_color,
            self.border_width,
            self.corner_radius,
            self.shadow,
            self.accent_bar,
            self.corner_marks,
            self.dimensions(),
            self.gap,
            self.color
        );
    }

    /// Appends this style's layers (base, then variants in a fixed order) to `stack`.
    pub(crate) fn push_layers(&self, stack: &mut PropertyStack) {
        self.push_base_layer(stack);
        self.push_variant_layers(stack);
    }

    /// Appends the layer of the properties that apply in every state.
    pub(crate) fn push_base_layer(&self, stack: &mut PropertyStack) {
        stack.push_layer(Selector::new(), self.property_set());
    }

    /// Appends the layers of the interaction states.
    pub(crate) fn push_variant_layers(&self, stack: &mut PropertyStack) {
        // Later layers win: pressed beats hover, disabled beats everything.
        for variant in [
            Variant::Hovered,
            Variant::Focused,
            Variant::Pressed,
            Variant::Disabled,
        ] {
            if let Some((_, style)) = self.variants.iter().find(|(v, _)| *v == variant) {
                stack.push_layer(variant.selector(), style.property_set());
                // Interactive widgets that wrap other widgets are hovered through their
                // children: they carry a class instead.
                if variant == Variant::Hovered {
                    stack.push_layer(
                        Selector::classes(&[masonry::core::HOVERED_WITHIN]),
                        style.property_set(),
                    );
                }
            }
        }
    }

    /// Updates only the local properties that differ from `old`.
    pub(crate) fn apply_diff(&self, old: &Style, widget: &mut WidgetMut<'_, dyn Widget>) {
        macro_rules! diff {
            ($($ty:ty => $new:expr, $old:expr;)*) => {$(
                let new: Option<$ty> = $new;
                if new != $old {
                    match new {
                        Some(value) => { widget.insert_prop(value); }
                        None => { widget.remove_prop::<$ty>(); }
                    }
                }
            )*};
        }
        diff! {
            Padding => self.padding, old.padding;
            Background => self.background.clone(), old.background.clone();
            BorderColor => self.border_color, old.border_color;
            BorderWidth => self.border_width, old.border_width;
            CornerRadius => self.corner_radius, old.corner_radius;
            BoxShadow => self.shadow, old.shadow;
            AccentBar => self.accent_bar, old.accent_bar;
            CornerMarks => self.corner_marks, old.corner_marks;
            Dimensions => self.dimensions(), old.dimensions();
            Gap => self.gap, old.gap;
            ContentColor => self.color, old.color;
        }
    }
}
