use masonry::core::{PropertySet, Widget, WidgetMut};
use masonry::layout::{Dim, Length};
use masonry::peniko::Color;
use masonry::properties::{
    Background, BorderColor, BorderWidth, ContentColor, CornerRadius, Dimensions, Gap, Padding,
};

/// Typed visual properties of a widget. Built with chained setters:
///
/// ```ignore
/// view.style(|s| s.padding(8.0).background(rgb(30, 30, 40)).radius(6.0))
/// ```
///
/// Fields that are not set fall back to the theme defaults.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    padding: Option<Padding>,
    background: Option<Background>,
    border_color: Option<BorderColor>,
    border_width: Option<BorderWidth>,
    corner_radius: Option<CornerRadius>,
    width: Option<Dim>,
    height: Option<Dim>,
    gap: Option<Gap>,
    color: Option<ContentColor>,
}

pub fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb8(r, g, b)
}

pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

impl Style {
    pub fn padding(mut self, px: f64) -> Self {
        self.padding = Some(Padding::all(Length::px(px)));
        self
    }

    pub fn padding_xy(mut self, horizontal: f64, vertical: f64) -> Self {
        self.padding = Some(Padding::from_vh(Length::px(vertical), Length::px(horizontal)));
        self
    }

    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(Background::Color(color));
        self
    }

    pub fn border(mut self, width: f64, color: Color) -> Self {
        self.border_width = Some(BorderWidth::all(Length::px(width)));
        self.border_color = Some(BorderColor::new(color));
        self
    }

    pub fn radius(mut self, px: f64) -> Self {
        self.corner_radius = Some(CornerRadius::all(Length::px(px)));
        self
    }

    pub fn width(mut self, px: f64) -> Self {
        self.width = Some(Dim::Fixed(Length::px(px)));
        self
    }

    pub fn height(mut self, px: f64) -> Self {
        self.height = Some(Dim::Fixed(Length::px(px)));
        self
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

    /// Applies `f` only if `condition` holds. Handy for state-dependent styles:
    /// `s.when(selected.get(), |s| s.background(ACCENT))`.
    pub fn when(self, condition: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if condition { f(self) } else { self }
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
            self.dimensions(),
            self.gap,
            self.color
        );
    }

    /// Updates only the properties that differ from `old`.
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
            Dimensions => self.dimensions(), old.dimensions();
            Gap => self.gap, old.gap;
            ContentColor => self.color, old.color;
        }
    }
}
