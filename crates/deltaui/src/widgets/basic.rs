//! Text, buttons, rows and columns.

use std::rc::Rc;

use accesskit::Role;
use taffy::Style as TStyle;
use taffy::prelude::*;

use crate::text::{Overflow, TextStyle};
use crate::tree::*;
use crate::view::{BaseStyle, Child, Element, IntoText, TextSource, View, ViewSeq};

// --- MARK: Text

/// A text label; see [`text`].
pub struct TextView {
    text: TextSource,
    size: Option<f32>,
    /// A size derived from the theme, which follows theme changes.
    themed_size: Option<fn(&crate::Theme) -> f32>,
    weight: Option<f32>,
    overflow: Overflow,
    selectable: bool,
    live: bool,
    mono: bool,
    family: Option<&'static str>,
    italic: bool,
    letter_spacing: f32,
    line_height: Option<f32>,
    features: Option<&'static str>,
    align: crate::text::TextAlign,
    max_lines: Option<u32>,
    /// A color of the theme, read when painting.
    tone: Option<fn(&crate::Theme) -> crate::Color>,
    mods: crate::view::Mods,
}

/// A text label. Pass a closure for reactive text: `text(move || format!("{}", count.get()))`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let count = signal(0);
/// ui! {
///     text("{count} clicks").bold()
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
/// # let count = signal(0);
/// text(move || format!("{} clicks", count.get())).bold()
/// # }; }
/// ```
///
/// A label is one line: text wider than its box ends in "…" instead of running over what is
/// next to it. For text that should run onto more lines, use [`paragraph`].
pub fn text(text: impl IntoText) -> TextView {
    TextView {
        mods: Default::default(),
        text: text.into_text(),
        size: None,
        themed_size: Some(crate::Theme::font_base),
        weight: None,
        overflow: Overflow::Ellipsis,
        align: crate::text::TextAlign::Start,
        max_lines: None,
        selectable: false,
        live: false,
        mono: false,
        family: None,
        italic: false,
        letter_spacing: 0.0,
        line_height: None,
        features: None,
        tone: None,
    }
}

/// Running text: like [`text`], but wrapped onto as many lines as the width it gets needs
/// (the width of its container; give it `fill_width()` inside a row). A word wider than the
/// box is broken inside.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// paragraph("A longer note that wraps at the width of its container.")
/// # }; }
/// ```
pub fn paragraph(content: impl IntoText) -> TextView {
    text(content).wrap()
}

impl TextView {
    /// What happens to text wider than the room it gets, as one of [`Overflow`]. A label is
    /// one line that is cut with "…" ([`Overflow::Ellipsis`], the default), so it never leaves
    /// its box or pushes the layout around it; use [`paragraph`] or [`wrap`](Self::wrap) for
    /// text that should run onto more lines. [`Overflow::Grow`] keeps the width of the text (a row
    /// grows with it, a fixed-width box is run over), the only mode where text can leave its
    /// box.
    pub fn overflow(mut self, overflow: Overflow) -> Self {
        self.overflow = overflow;
        self
    }

    /// Wraps long text onto several lines at the width the label is given (e.g. with
    /// `.style(|s| s.width(300.0))` or inside a fixed-width container). A word wider than the
    /// width is broken inside.
    pub fn wrap(mut self) -> Self {
        self.overflow = Overflow::Wrap;
        self
    }

    /// Where the lines sit in the label's box: `text(t).wrap().align(TextAlign::Center)`
    /// centers every line of a wrapped paragraph. A one-line label is moved inside a box wider
    /// than its text (`.fill_width()`).
    pub fn align(mut self, align: crate::text::TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Wraps the text onto at most `n` lines; if there is more, the last line ends in "…".
    pub fn max_lines(mut self, n: u32) -> Self {
        self.overflow = Overflow::Wrap;
        self.max_lines = Some(n);
        self
    }

    /// Shows an ellipsis (…) where long text is cut off, so a narrow table column reads
    /// "Backe…" and not "Backenc". This is the default of a label; the call undoes
    /// [`overflow`](Self::overflow) (`Clip` or `Grow`). Ignored by [`wrap`](Self::wrap).
    pub fn ellipsis(mut self) -> Self {
        if self.overflow != Overflow::Wrap {
            self.overflow = Overflow::Ellipsis;
        }
        self
    }

    /// Font size in logical pixels.
    pub fn font_size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self.themed_size = None;
        self
    }

    /// Secondary text size of the theme ([`Theme::font_small`](crate::Theme::font_small)).
    pub fn font_small(mut self) -> Self {
        self.themed_size = Some(crate::Theme::font_small);
        self
    }

    /// Caption text size of the theme ([`Theme::font_xsmall`](crate::Theme::font_xsmall)).
    pub fn font_xsmall(mut self) -> Self {
        self.themed_size = Some(crate::Theme::font_xsmall);
        self
    }

    /// Title text size of the theme ([`Theme::font_large`](crate::Theme::font_large)).
    pub fn font_large(mut self) -> Self {
        self.themed_size = Some(crate::Theme::font_large);
        self
    }

    /// Secondary text: the theme's muted color.
    pub fn muted(mut self) -> Self {
        self.tone = Some(|t| t.text_muted);
        self
    }

    /// A short note: [`font_xsmall`](Self::font_xsmall) and [`muted`](Self::muted).
    pub fn caption(self) -> Self {
        self.font_xsmall().muted()
    }

    /// A heading inside a screen or card: 16 px, bold.
    pub fn heading(self) -> Self {
        self.font_size(16.0).bold()
    }

    /// The title of a screen: 24 px, bold.
    pub fn title(self) -> Self {
        self.font_size(24.0).bold()
    }

    /// The theme's danger color (errors).
    pub fn danger(mut self) -> Self {
        self.tone = Some(|t| t.danger);
        self
    }

    /// The theme's success color.
    pub fn success(mut self) -> Self {
        self.tone = Some(|t| t.success);
        self
    }

    /// The theme's warning color.
    pub fn warning(mut self) -> Self {
        self.tone = Some(|t| t.warning);
        self
    }

    /// Screen readers announce the text when it changes, once they are done speaking (a
    /// status line, an error under a field).
    pub fn live(mut self) -> Self {
        self.live = true;
        self
    }

    /// Lets the text be selected and copied.
    pub fn selectable(mut self) -> Self {
        self.selectable = true;
        self
    }

    /// Bold text.
    pub fn bold(mut self) -> Self {
        self.weight = Some(700.0);
        self
    }

    /// Font weight (100–900, 400 is regular, 700 bold).
    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = Some(weight);
        self
    }

    /// The monospace font.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// A font family by name, e.g. `"Orbitron"` after `App::font(ORBITRON)`. Falls back to the
    /// default font where the family is missing. Not for [`selectable`](Self::selectable) text.
    pub fn family(mut self, family: impl AsRef<str>) -> Self {
        let family = crate::text::family_name(family);
        self.family = Some(family);
        self
    }

    /// Italic text (the font's italic face, or a slanted regular one).
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// Extra space after every glyph, in logical px (tracking).
    pub fn letter_spacing(mut self, px: f32) -> Self {
        self.letter_spacing = px;
        self
    }

    /// The height of a line as a multiple of the font size (e.g. `1.4`).
    pub fn line_height(mut self, factor: f32) -> Self {
        self.line_height = Some(factor);
        self
    }

    /// OpenType features in CSS syntax: `"tnum"` for tabular digits (values that don't jitter),
    /// `"zero"` for a slashed zero, `"tnum, zero"` for both. Only has an effect where the font has
    /// them.
    pub fn features(mut self, features: &'static str) -> Self {
        self.features = Some(features);
        self
    }
}

impl crate::view::Widget for TextView {
    fn build_node(self) -> Element {
        if self.selectable {
            let size = self
                .size
                .or(self.themed_size.map(|rule| crate::theme_peek(rule)));
            return crate::widgets::display::selectable_with(self.text, size, self.mono);
        }
        let ts_base = self.themed_size.map(|rule| crate::theme_peek(rule));
        let style = TextStyle {
            size: self.size.or(ts_base).unwrap_or(15.0),
            weight: self.weight.unwrap_or(400.0),
            mono: self.mono,
            family: self.family,
            italic: self.italic,
            letter_spacing: self.letter_spacing,
            line_height: self.line_height,
            features: self.features,
        };
        let id_cell = Rc::new(std::cell::Cell::new(None));
        let id_for_update = id_cell.clone();
        let initial = self.text.bind(move |text: Arc<str>| {
            if let Some(id) = id_for_update.get() {
                with_tree(|t| {
                    if t.exists(id) {
                        t.set_text(id, &text)
                    }
                });
            }
        });
        let id = with_tree(|t| {
            let id = t.new_text(initial.to_string(), style, None, self.overflow);
            if self.align != crate::text::TextAlign::Start || self.max_lines.is_some() {
                t.set_text_layout(id, self.align, self.max_lines);
            }
            if self.size.is_none() {
                t.set_text_rule(id, self.themed_size);
            }
            if self.live {
                t.set_live(id, Some(accesskit::Live::Polite));
            }
            id
        });
        id_cell.set(Some(id));
        let element = Element::new(id);
        match self.tone {
            Some(tone) => {
                crate::view::ViewExt::style(element, move |s| s.color(tone(&crate::theme::theme())))
                    .build()
            }
            None => element,
        }
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget TextView);

use std::sync::Arc;

// --- MARK: Button

/// A push button; see [`button`].
pub struct ButtonView {
    kind: super::styles::ButtonKind,
    child: crate::view::LazyChild,
    on_click: Option<Box<dyn FnMut()>>,
    label: Option<TextSource>,
    mods: crate::view::Mods,
}

/// A button. `button("Save")` or `button(text(move || …))`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let dirty = signal(true);
/// # let save = || {};
/// ui! {
///     button("Save", on_click: save, disabled: move || !dirty.get())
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
/// # let dirty = signal(true);
/// # let save = || {};
/// button("Save").on_click(save).disabled(move || !dirty.get())
/// # }; }
/// ```
pub fn button(child: impl crate::view::IntoChild) -> ButtonView {
    ButtonView {
        mods: Default::default(),
        kind: super::styles::ButtonKind::Normal,
        child: crate::view::lazy_child(child),
        on_click: None,
        label: None,
    }
}

impl ButtonView {
    /// The main action of a screen or dialog: filled with the theme's accent color.
    pub fn primary(mut self) -> Self {
        self.kind = super::styles::ButtonKind::Primary;
        self
    }

    /// A destructive action: red text and border, a faint red fill on hover.
    pub fn danger(mut self) -> Self {
        self.kind = super::styles::ButtonKind::Danger;
        self
    }

    /// A button without frame or fill that shows one on hover; for icon buttons and toolbars.
    pub fn ghost(mut self) -> Self {
        self.kind = super::styles::ButtonKind::Ghost;
        self
    }

    /// The name screen readers announce, for a button that shows only an icon.
    pub fn label(mut self, label: impl IntoText) -> Self {
        self.label = Some(label.into_text());
        self
    }

    /// Called when the button is clicked (or activated by keyboard or screen reader).
    pub fn on_click(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }

    /// Dispatches `action` with `input` when clicked. While it runs the button is disabled and
    /// shows a spinner before its content, so it can't be started twice.
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
    /// # use deltaui::prelude::*;
    /// # use deltaui::*;
    /// # fn main() { let _ = {
    /// # let save = action(|doc: String| async move {});
    /// # let doc = String::new();
    /// button("Save").primary().action(save, doc)
    /// # }; }
    /// ```
    pub fn action<I: Clone + 'static, O: 'static>(
        mut self,
        action: deltaui_reactive::Action<I, O>,
        input: I,
    ) -> Self {
        let busy = move || action.pending();
        let spin = crate::control::show(busy, || {
            crate::widgets::spinner().style(|s| s.size(14.0, 14.0))
        });
        let child = std::mem::replace(
            &mut self.child,
            Box::new(|| crate::widgets::empty().build()),
        );
        self.child = Box::new(move || {
            crate::widgets::row((spin, crate::view::LazyView(child)))
                .style(|s| s.gap(6.0))
                .build()
        });
        self.on_click = Some(Box::new(move || {
            if !action.pending() {
                action.dispatch(input.clone());
            }
        }));
        crate::view::Modify::modify(self, move |m| {
            m.wrap(move |e| crate::view::apply::disabled(e, busy))
        })
    }
}

impl crate::view::Widget for ButtonView {
    fn base_style(&self) -> Option<BaseStyle> {
        let kind = self.kind;
        Some(Rc::new(move |s| super::styles::button_kind(kind, s)))
    }

    fn build_node(self) -> Element {
        let child = (self.child)();
        let id = with_tree(|t| {
            let id = t.new_box(TStyle {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            });
            t.add_child(id, child.id);
            t.set_focusable(id, true);
            t.set_role(id, Role::Button);
            t.set_cursor(id, Cursor::Pointer);
            id
        });
        if let Some(label) = self.label {
            let l = label.bind(move |text| {
                with_tree(|t| {
                    if t.exists(id) {
                        t.set_label(id, Some(Rc::from(&*text)))
                    }
                })
            });
            with_tree(|t| t.set_label(id, Some(Rc::from(&*l))));
        }
        let mut on_click = self.on_click;
        let click: Rc<dyn Fn()> = Rc::new({
            let cell = Rc::new(std::cell::RefCell::new(on_click.take()));
            move || {
                if let Some(f) = cell.borrow_mut().as_mut() {
                    f();
                }
            }
        });
        with_tree(|t| t.set_on_click(id, click));
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget ButtonView);

// --- MARK: Stacks

/// Alignment along the cross axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// Start (left in a column, top in a row).
    Start,
    /// Centered.
    Center,
    /// End.
    End,
    /// Stretched to fill.
    Fill,
    /// By text baseline.
    Baseline,
}

impl From<Align> for AlignItems {
    fn from(a: Align) -> Self {
        match a {
            Align::Start => AlignItems::START,
            Align::Center => AlignItems::CENTER,
            Align::End => AlignItems::END,
            Align::Fill => AlignItems::STRETCH,
            Align::Baseline => AlignItems::BASELINE,
        }
    }
}

/// Distribution along the main axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    /// At the start.
    Start,
    /// Centered.
    Center,
    /// At the end.
    End,
    /// Space between children.
    SpaceBetween,
    /// Space around children (half at the ends).
    SpaceAround,
    /// Equal space between and around children.
    SpaceEvenly,
}

impl From<Justify> for JustifyContent {
    fn from(j: Justify) -> Self {
        match j {
            Justify::Start => JustifyContent::START,
            Justify::Center => JustifyContent::CENTER,
            Justify::End => JustifyContent::END,
            Justify::SpaceBetween => JustifyContent::SPACE_BETWEEN,
            Justify::SpaceAround => JustifyContent::SPACE_AROUND,
            Justify::SpaceEvenly => JustifyContent::SPACE_EVENLY,
        }
    }
}

/// A row or column; see [`row`] and [`column()`].
pub struct StackView<C> {
    direction: FlexDirection,
    align: Align,
    justify: Justify,
    children: C,
    mods: crate::view::Mods,
}

/// Children laid out vertically.
///
/// Children are aligned to the start (left) by default; see [`StackView::align`].
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     column(align: Align::Center) {
///         style { gap: 8.0, padding: 16.0 },
///         text("Title").bold(),
///         text("Some details"),
///     }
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
/// column((text("Title").bold(), text("Some details")))
///     .align(Align::Center)
///     .style(|s| s.gap(8.0).padding(16.0))
/// # }; }
/// ```
pub fn column<C: ViewSeq>(children: C) -> StackView<C> {
    StackView {
        mods: Default::default(),
        direction: FlexDirection::Column,
        align: Align::Start,
        justify: Justify::Start,
        children,
    }
}

/// Children laid out horizontally.
///
/// Children are centered vertically by default; see [`StackView::align`].
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     row {
///         style { gap: 8.0 },
///         button("Cancel"),
///         button("OK"),
///     }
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
/// row((button("Cancel"), button("OK"))).style(|s| s.gap(8.0))
/// # }; }
/// ```
///
/// A child is only as wide as its content. One that should take the remaining width, such as
/// the page area next to a sidebar, needs `.flex(1.0)`; without it a `scroll` or `column` there
/// gets the width of its widest child.
pub fn row<C: ViewSeq>(children: C) -> StackView<C> {
    StackView {
        mods: Default::default(),
        direction: FlexDirection::Row,
        align: Align::Center,
        justify: Justify::Start,
        children,
    }
}

impl<C> StackView<C> {
    /// How children are aligned across the stack (vertically in a row, horizontally in a column).
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// How children are distributed along the stack.
    pub fn justify(mut self, justify: Justify) -> Self {
        self.justify = justify;
        self
    }
}

/// Adds built children to `parent`: single nodes as they are, fragments with their anchor.
pub(crate) fn add_children(parent: NodeId, children: Vec<Child>) {
    let mut ids = Vec::new();
    for c in children {
        match c {
            Child::Single(e) => ids.push(e.id),
            Child::Fragment(f) => ids.extend(f.nodes()),
        }
    }
    with_tree(|t| {
        for (i, id) in ids.into_iter().enumerate() {
            t.insert_child(parent, i, id);
        }
    });
}

impl<C: ViewSeq> crate::view::Widget for StackView<C> {
    fn build_node(self) -> Element {
        let mut children = Vec::new();
        self.children.build_children(&mut children);
        let id = with_tree(|t| {
            let id = t.new_box(TStyle {
                display: Display::Flex,
                flex_direction: self.direction,
                align_items: self.align.into(),
                justify_content: self.justify.into(),
                ..Default::default()
            });
            t.set_stack(id, true);
            id
        });
        add_children(id, children);
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[C: ViewSeq] StackView<C>);

crate::view::element_view!(
    /// What [`empty`] returns.
    EmptyView
);

/// An empty, invisible node.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     empty(style: { size: (8.0, 8.0) })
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
/// empty().style(|s| s.size(8.0, 8.0))
/// # }; }
/// ```
pub fn empty() -> EmptyView {
    EmptyView::new(move || {
        let id = with_tree(|t| t.new_box(TStyle::default()));
        Element::new(id)
    })
}

crate::view::element_view!(
    /// What [`spacer`] returns.
    SpacerView
);

/// Flexible empty space inside a row/column.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     row {
///         text("Left"),
///         spacer(),
///         button("Right"),
///     }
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
/// row((text("Left"), spacer(), button("Right")))
/// # }; }
/// ```
pub fn spacer() -> SpacerView {
    SpacerView::new(move || {
        let e = crate::view::View::build(empty());
        with_tree(|t| t.set_spec(e.id, |s| s.flex = Some(1.0)));
        e
    })
}
