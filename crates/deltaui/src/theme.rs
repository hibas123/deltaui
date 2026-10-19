//! Themes: color tokens that are turned into Masonry default properties.
//!
//! The current theme lives in a global signal, so styles that read [`theme()`] update
//! automatically when [`set_theme`] is called.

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
use crate::style::Style;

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
        }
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
        (self.radius * 2.0 / 3.0).round()
    }

    /// Corner radius of large surfaces (cards, dialogs, menus, popups).
    pub fn radius_large(&self) -> f64 {
        (self.radius * 1.5).round()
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
        out.push_str(&format!("    spacing: {:?},\n}}", self.spacing));
        out
    }

    /// Builds Masonry default properties plus the per-widget-type stacks.
    pub(crate) fn build(&self) -> BuiltTheme {
        let mut b = Builder::default();
        let t = self;
        let radius = Length::px(t.radius);
        let radius_small = Length::px(t.radius_small());
        let border = Length::const_px(1.0);
        let sp = |px: f64| Length::px(t.space(px));
        let hovered = || Selector::new().with_hovered(true);
        let focused = || Selector::new().with_focused(true);
        let active = || Selector::new().with_active(true);
        let disabled = || Selector::new().with_disabled(true);

        // Button
        b.props::<Button>()
            .with(Padding::from_vh(sp(6.0), sp(14.0)))
            .with(CornerRadius::all(radius))
            .with(BorderWidth::all(border))
            .with(Background::Color(t.control))
            .with(BorderColor::new(t.border));
        b.stack::<Button>(&[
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
        ]);

        // Checkbox and radio paint `Background` behind box *and* label, so keep it clear.
        b.props::<Checkbox>()
            .with(CornerRadius::all(radius_small))
            .with(BorderWidth::all(border))
            .with(Background::Color(Color::TRANSPARENT))
            .with(BorderColor::new(t.border_input))
            .with(CheckmarkStrokeWidth { width: 2.0 })
            .with(CheckmarkColor { color: t.text });
        b.stack::<Checkbox>(&[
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
        ]);

        // RadioButton
        b.props::<RadioButton>()
            .with(BorderWidth::all(border))
            .with(Background::Color(Color::TRANSPARENT))
            .with(BorderColor::new(t.border_input))
            .with(CheckmarkColor { color: t.accent });
        b.stack::<RadioButton>(&[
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
        ]);

        // Switch
        b.props::<Switch>()
            .with(CornerRadius::all(10.px()))
            .with(BorderWidth::all(border))
            .with(Background::Color(t.control_active))
            .with(BorderColor::new(t.border))
            .with(ThumbColor(Color::WHITE))
            .with(ThumbRadius(8.px()))
            .with(TrackThickness(20.px()));
        b.stack::<Switch>(&[
            (
                hovered(),
                PropertySet::one(BorderColor::new(t.border_hover)),
            ),
            (focused(), PropertySet::one(BorderColor::new(t.focus))),
            (
                Selector::classes(&["#toggled"]),
                PropertySet::new()
                    .with(Background::Color(t.accent))
                    .with(BorderColor::new(t.accent)),
            ),
            (
                active(),
                PropertySet::one(Background::Color(t.accent_active)),
            ),
            (
                disabled(),
                PropertySet::one(Background::Color(t.control_disabled)),
            ),
        ]);

        // Selector (dropdown) and its items
        b.props::<masonry::widgets::Selector>()
            .with(Padding::from_vh(sp(6.0), sp(14.0)))
            .with(CornerRadius::all(radius))
            .with(BorderWidth::all(border))
            .with(Background::Color(t.control))
            .with(BorderColor::new(t.border));
        b.stack::<masonry::widgets::Selector>(&[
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
        ]);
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
            .with(CornerRadius::all(radius))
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
            .with(CornerRadius::all(radius))
            .with(BorderWidth::all(border))
            .with(BorderColor::new(t.border_input))
            .with(ContentColor::new(t.text))
            .with(CaretColor { color: t.text })
            .with(SelectionColor {
                color: t.accent.with_alpha(0.45),
            })
            .with(Background::Color(t.input_background));
        b.stack::<crate::widgets::PasswordWidget>(&[
            (
                hovered(),
                PropertySet::one(BorderColor::new(t.border_hover)),
            ),
            (focused(), PropertySet::one(BorderColor::new(t.focus))),
            (
                disabled(),
                PropertySet::one(Background::Color(t.control_disabled)),
            ),
        ]);
        b.stack::<TextInput>(&[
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
        ]);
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
            .with(CornerRadius::all(radius_small))
            .with(BorderWidth::all(border))
            .with(Background::Color(t.control))
            .with(BorderColor::new(t.border))
            .with(BarColor(t.accent));
        // Scroll bars (also the one inside multi-line text fields).
        b.props::<masonry::widgets::ScrollBar>()
            .with(ContentColor::new(t.border_hover.with_alpha(0.85)))
            .with(BorderColor::new(t.border));
        b.props::<Slider>()
            .with(TrackThickness(4.px()))
            .with(TrackColor {
                active: t.accent,
                inactive: t.control_active,
            })
            .with(ThumbColor(t.text))
            .with(ThumbRadius(7.px()));
        b.stack::<Slider>(&[
            (
                hovered(),
                PropertySet::one(BorderColor::new(t.border_hover)),
            ),
            (focused(), PropertySet::one(BorderColor::new(t.focus))),
        ]);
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
            .with(CornerRadius::all(999.px()))
            .with(BorderWidth::all(0.px()))
            .with(Background::Color(t.accent))
            .with(ContentColor::new(t.on_accent));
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
                        .with(CornerRadius::all(radius))
                        .with(BorderWidth::all(border))
                        .with(ContentColor::new(t.text))
                        .with(Background::Color(t.control))
                        .with(BorderColor::new(t.border));
                b.stack::<StepInput<$ty>>(&[
                    (disabled(), PropertySet::new().with(ContentColor::new(t.text_disabled)).with(Background::Color(t.control_disabled))),
                    (hovered(), PropertySet::one(BorderColor::new(t.border_hover))),
                    (focused(), PropertySet::one(BorderColor::new(t.focus))),
                ]);
            )*};
        }
        step_inputs!(u8, i8, u16, i16, u32, i32, u64, i64, usize, isize, f32, f64);

        BuiltTheme {
            defaults: Arc::new(b.defaults),
            stacks: b.stacks,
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
        let mut stack = PropertyStack::new();
        for (selector, props) in layers {
            stack.push_layer(selector.clone(), props.clone());
        }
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
