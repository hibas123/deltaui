use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use deltaui_reactive::on_cleanup;
use masonry::core::{NewWidget, PropertyStackId, Widget, WidgetId};
use masonry::widgets::Label;

use crate::bridge;
use crate::style::Style;
use crate::theme;

/// A built widget plus layout hints for its parent.
pub struct Element {
    pub(crate) widget: NewWidget<dyn Widget>,
    /// Flex factor inside a row/column. `None` means "fixed" (sized by content).
    pub(crate) flex: Option<f64>,
    /// Alignment inside an overlay (`zstack`).
    pub(crate) align: Option<masonry::layout::UnitPoint>,
    /// Nothing to show (`None` as a view): rows and columns leave it out entirely, so it
    /// takes no gap.
    pub(crate) absent: bool,
}

impl Element {
    /// Wraps a Masonry widget (for custom views; see [`custom`](crate::custom)).
    pub fn new(widget: NewWidget<impl Widget + ?Sized>) -> Self {
        Self {
            widget: widget.erased(),
            absent: false,
            flex: None,
            align: None,
        }
    }

    /// The id of the widget, e.g. to find it in tests or to anchor a popover.
    pub fn id(&self) -> WidgetId {
        self.widget.id()
    }

    /// The Masonry widget, for embedding into custom Masonry widgets.
    pub fn into_widget(self) -> NewWidget<dyn Widget> {
        self.widget
    }
}

/// What a view builds when it is a child of a row or column: one widget, or a fragment
/// (`show`, `for_each`, …) whose widgets become children of the row or column itself.
#[doc(hidden)]
#[allow(clippy::large_enum_variant)]
pub enum Child {
    #[doc(hidden)]
    Single(Element),
    #[doc(hidden)]
    Fragment(crate::control::Fragment),
}

impl Child {
    /// One widget for the child: fragments get a wrapper widget.
    pub(crate) fn into_element(self) -> Element {
        match self {
            Child::Single(element) => element,
            Child::Fragment(fragment) => fragment.into_element(),
        }
    }
}

/// A style a view starts from; see [`View::base_style`].
pub type BaseStyle = Rc<dyn Fn(Style) -> Style>;

/// Something that can be turned into a widget. Components are plain functions
/// returning `impl View`; they run exactly once.
pub trait View: 'static {
    /// Creates the widget(s) for this view. Called once.
    fn build(self) -> Element;

    /// The look this view brings itself (a card's surface, say). A `.style(..)` on the view is
    /// merged over it, so that one style manages the widget, instead of two fighting over its
    /// properties. Views without one return `None`.
    #[doc(hidden)]
    fn base_style(&self) -> Option<BaseStyle> {
        None
    }

    /// Like [`build`](Self::build), but without applying [`base_style`](Self::base_style): the
    /// caller does. Only views with a base style need to implement it.
    #[doc(hidden)]
    fn build_unstyled(self) -> Element
    where
        Self: Sized,
    {
        self.build()
    }

    /// Like [`build`](Self::build), for a view that is the child of a row or column. Views
    /// without a widget of their own (`show`, `for_each`) return a fragment there, so that
    /// their widgets are laid out as direct children, with the gaps of the row or column.
    #[doc(hidden)]
    fn build_child(self) -> Child
    where
        Self: Sized,
    {
        Child::Single(self.build())
    }
}

impl View for Element {
    fn build(self) -> Element {
        self
    }
}

impl View for &'static str {
    fn build(self) -> Element {
        Element::new(NewWidget::new(Label::new(self)))
    }
}

impl View for String {
    fn build(self) -> Element {
        Element::new(NewWidget::new(Label::new(self)))
    }
}

/// Type-erased view, e.g. for returning different views from branches.
pub struct AnyView(Box<dyn FnOnce() -> Child>);

/// `None` renders nothing: `row((text("Name"), shortcut.map(text)))`.
impl<V: View> View for Option<V> {
    fn build(self) -> Element {
        match self {
            Some(view) => view.build(),
            None => {
                let mut element = crate::widgets::empty();
                element.absent = true;
                element
            }
        }
    }
}

impl View for AnyView {
    fn build(self) -> Element {
        (self.0)().into_element()
    }

    fn build_child(self) -> Child {
        (self.0)()
    }
}

/// Modifiers available on every view.
pub trait ViewExt: View + Sized {
    /// Sets the style. If the closure reads signals, the style updates when they change.
    fn style(self, f: impl Fn(Style) -> Style + 'static) -> Styled<Self> {
        Styled {
            inner: self,
            style: Rc::new(f),
        }
    }

    /// Lets the view grow inside a row/column with the given flex factor.
    fn flex(self, factor: f64) -> Flexed<Self> {
        Flexed {
            inner: self,
            factor,
        }
    }

    /// Disables the view (and all its children) while `f` returns `true`.
    fn disabled(self, f: impl Fn() -> bool + 'static) -> Disabled<Self> {
        Disabled {
            inner: self,
            disabled: Box::new(f),
        }
    }

    /// Where this view sits inside an overlay ([`zstack`](crate::zstack)).
    fn align_self(self, align: masonry::layout::UnitPoint) -> Aligned<Self> {
        Aligned { inner: self, align }
    }

    /// Calls `f` on a tap or click on this view. See [`Gestures`](crate::Gestures).
    fn on_tap(self, f: impl FnMut(crate::TapEvent) + 'static) -> crate::Gestures<Self> {
        crate::Gestures::new(self).on_tap(f)
    }

    /// Calls `f` when this view is pressed and held.
    fn on_long_press(
        self,
        f: impl FnMut(masonry::kurbo::Point) + 'static,
    ) -> crate::Gestures<Self> {
        crate::Gestures::new(self).on_long_press(f)
    }

    /// Calls `f` while this view is dragged.
    fn on_drag(self, f: impl FnMut(crate::DragEvent) + 'static) -> crate::Gestures<Self> {
        crate::Gestures::new(self).on_drag(f)
    }

    /// Calls `f` while this view is pinched (zoom gesture).
    fn on_pinch(self, f: impl FnMut(crate::PinchEvent) + 'static) -> crate::Gestures<Self> {
        crate::Gestures::new(self).on_pinch(f)
    }

    /// Makes this view draggable; `payload` produces the value that is dropped.
    /// Add a preview with [`Draggable::drag_preview`](crate::Draggable::drag_preview).
    fn draggable<T: 'static>(self, payload: impl Fn() -> T + 'static) -> crate::Draggable<Self, T> {
        crate::widgets::draggable(self, payload)
    }

    /// Accepts payloads of type `T` dropped onto this view.
    /// Track hovering with [`DropTarget::drag_over`](crate::DropTarget::drag_over).
    fn drop_target<T: Clone + 'static>(
        self,
        on_drop: impl Fn(T) + 'static,
    ) -> crate::DropTarget<Self, T> {
        crate::widgets::drop_target(self, on_drop)
    }

    /// Lets this view be dragged out of the app into other apps (files, text).
    /// See [`DragData`](crate::DragData).
    fn drag_out(self, data: impl Fn() -> crate::DragData + 'static) -> crate::DragOut<Self> {
        crate::drag_out::drag_out(self, data)
    }

    /// Shows `label` in a tooltip while the pointer rests on this view or it has keyboard
    /// focus. The text also describes the view to screen readers.
    fn tooltip(self, label: impl IntoText) -> crate::Tooltip<Self> {
        crate::widgets::tooltip(self, label)
    }

    /// Like [`tooltip`](Self::tooltip), with any view as content.
    fn tooltip_view<T: View>(self, content: impl Fn() -> T + 'static) -> crate::Tooltip<Self> {
        crate::widgets::tooltip_view(self, content)
    }

    /// Opens `menu` on right click, long press (touch), the Menu key or Shift+F10.
    /// See [`menu`](crate::menu()).
    fn context_menu(self, menu: impl Fn() -> crate::Menu + 'static) -> crate::ContextMenu<Self> {
        crate::widgets::context_menu(self, menu)
    }

    /// Erases the view's type, e.g. to return different views from `if` branches.
    fn into_any(self) -> AnyView {
        AnyView(Box::new(move || self.build_child()))
    }
}

impl<V: View> ViewExt for V {}

/// What `.style(..)` returns. It keeps the methods of the view it wraps, so a helper can return
/// `Styled<TextView>` and its caller can still chain `.ellipsis()` or `.font_small()`.
pub struct Styled<V> {
    inner: V,
    style: Rc<dyn Fn(Style) -> Style>,
}

// Gives `Styled<$ty>` the builder methods of `$ty`.
macro_rules! forward {
    ($ty:ty { $( $(#[$doc:meta])* fn $name:ident($($arg:ident: $argty:ty),*); )* }) => {
        impl Styled<$ty> {
            $(
                $(#[$doc])*
                pub fn $name(mut self, $($arg: $argty),*) -> Self {
                    self.inner = self.inner.$name($($arg),*);
                    self
                }
            )*
        }
    };
}

forward!(crate::widgets::TextView {
    /// [`TextView::wrap`](crate::widgets::TextView::wrap).
    fn wrap();
    /// [`TextView::clip`](crate::widgets::TextView::clip).
    fn clip();
    /// [`TextView::ellipsis`](crate::widgets::TextView::ellipsis).
    fn ellipsis();
    /// [`TextView::font_size`](crate::widgets::TextView::font_size).
    fn font_size(size: f32);
    /// [`TextView::font_small`](crate::widgets::TextView::font_small).
    fn font_small();
    /// [`TextView::font_xsmall`](crate::widgets::TextView::font_xsmall).
    fn font_xsmall();
    /// [`TextView::font_large`](crate::widgets::TextView::font_large).
    fn font_large();
    /// [`TextView::selectable`](crate::widgets::TextView::selectable).
    fn selectable();
    /// [`TextView::bold`](crate::widgets::TextView::bold).
    fn bold();
    /// [`TextView::weight`](crate::widgets::TextView::weight).
    fn weight(weight: f32);
});

forward!(crate::widgets::ButtonView {
    /// [`ButtonView::label`](crate::widgets::ButtonView::label), after a `.style(..)`.
    fn label(label: impl IntoText);
    /// [`ButtonView::on_click`](crate::widgets::ButtonView::on_click).
    fn on_click(f: impl FnMut() + 'static);
});

forward!(crate::widgets::CheckboxView {
    /// [`CheckboxView::indeterminate`](crate::widgets::CheckboxView::indeterminate).
    fn indeterminate(f: impl Fn() -> bool + 'static);
    /// [`CheckboxView::on_toggle`](crate::widgets::CheckboxView::on_toggle).
    fn on_toggle(f: impl Fn(bool) + 'static);
});

forward!(crate::widgets::TextInputView {
    /// [`TextInputView::placeholder`](crate::widgets::TextInputView::placeholder).
    fn placeholder(text: impl IntoText);
    /// [`TextInputView::on_submit`](crate::widgets::TextInputView::on_submit).
    fn on_submit(f: impl FnMut(String) + 'static);
    /// [`TextInputView::on_cancel`](crate::widgets::TextInputView::on_cancel).
    fn on_cancel(f: impl FnMut() + 'static);
});

impl<V: View> View for Styled<V> {
    /// The base of the view below, with this style merged over it, so that a chain of
    /// `.style(..)` calls is applied by one manager in the end.
    fn base_style(&self) -> Option<BaseStyle> {
        let user = self.style.clone();
        Some(match self.inner.base_style() {
            Some(base) => Rc::new(move |s| base(s).merged(&user(Style::default()))),
            None => Rc::new(move |s| s.merged(&user(Style::default()))),
        })
    }

    fn build_unstyled(self) -> Element {
        self.inner.build_unstyled()
    }

    fn build(self) -> Element {
        let composed = self.base_style().unwrap_or_else(|| Rc::new(|s| s));
        let mut element = self.inner.build_unstyled();
        let id = element.id();
        let type_id = {
            let widget: &dyn std::any::Any = &*element.widget.widget;
            widget.type_id()
        };
        let state = Rc::new(RefCell::new(StyleState::default()));
        let update_state = state.clone();
        let initial = bridge::bind(
            move || composed(Style::default()),
            move |style: Style| update_state.borrow_mut().update(id, type_id, style),
        );

        // Initial style: local props are written directly into the new widget.
        if initial.has_variants() {
            let stack_id = theme::acquire_stack(type_id, &initial);
            element.widget.property_stack_id = Some(stack_id);
            state.borrow_mut().stack = Some(stack_id);
        } else {
            initial.write_to(&mut element.widget.properties);
        }
        state.borrow_mut().current = initial;

        let cleanup_state = state;
        on_cleanup(move || {
            if let Some(stack_id) = cleanup_state.borrow_mut().stack.take() {
                theme::release_stack(stack_id);
            }
        });
        element
    }
}

/// Where a styled widget's properties currently live.
#[derive(Default)]
struct StyleState {
    current: Style,
    /// The shared property stack in use while the style has variants.
    stack: Option<PropertyStackId>,
}

impl StyleState {
    fn update(&mut self, id: WidgetId, type_id: std::any::TypeId, new: Style) {
        let old = std::mem::replace(&mut self.current, new.clone());
        // Styles without variants live in local properties (cheap). Styles with variants
        // live in a (shared) property stack, because local properties would override them.
        let empty = Style::default();
        let old_local = if old.has_variants() { &empty } else { &old }.clone();
        let old_stack = self.stack.take();
        if new.has_variants() {
            let stack = theme::acquire_stack(type_id, &new);
            self.stack = Some(stack);
            let changed = old_stack != Some(stack);
            bridge::queue_edit::<dyn Widget>(id, move |mut w| {
                Style::default().apply_diff(&old_local, &mut w);
                if changed {
                    w.ctx.set_property_stack(stack);
                }
            });
        } else {
            bridge::queue_edit::<dyn Widget>(id, move |mut w| {
                new.apply_diff(&old_local, &mut w);
                if old_stack.is_some() {
                    // An unknown id falls back to the theme's stack for the widget type.
                    w.ctx.set_property_stack(PropertyStackId::next());
                }
            });
        }
        if let Some(old_stack) = old_stack {
            theme::release_stack(old_stack);
        }
    }
}

pub struct Aligned<V> {
    inner: V,
    align: masonry::layout::UnitPoint,
}

impl<V: View> View for Aligned<V> {
    fn build(self) -> Element {
        let mut element = self.inner.build();
        element.align = Some(self.align);
        element
    }
}

pub struct Flexed<V> {
    inner: V,
    factor: f64,
}

impl<V: View> View for Flexed<V> {
    fn build(self) -> Element {
        let mut element = self.inner.build();
        element.flex = Some(self.factor);
        element
    }
}

pub struct Disabled<V> {
    inner: V,
    disabled: Box<dyn Fn() -> bool>,
}

impl<V: View> View for Disabled<V> {
    fn build(self) -> Element {
        let mut element = self.inner.build();
        let id = element.id();
        let initial = bridge::bind(self.disabled, move |disabled| {
            bridge::queue_edit::<dyn Widget>(id, move |mut w| w.ctx.set_disabled(disabled));
        });
        element.widget.options.disabled = initial;
        element
    }
}

// --- MARK: Sequences

/// A list of children, implemented for tuples and `Vec`s of views.
pub trait ViewSeq: 'static {
    /// Builds all views in order into `out`.
    fn build_seq(self, out: &mut Vec<Element>);

    /// Like [`build_seq`](Self::build_seq) for the children of a row or column.
    #[doc(hidden)]
    fn build_children(self, out: &mut Vec<Child>)
    where
        Self: Sized,
    {
        let mut built = Vec::new();
        self.build_seq(&mut built);
        out.extend(built.into_iter().map(Child::Single));
    }
}

impl<V: View> ViewSeq for Vec<V> {
    fn build_seq(self, out: &mut Vec<Element>) {
        out.extend(self.into_iter().map(View::build));
    }

    fn build_children(self, out: &mut Vec<Child>) {
        out.extend(self.into_iter().map(View::build_child));
    }
}

macro_rules! impl_view_seq_tuple {
    ($($name:ident),+) => {
        impl<$($name: View),+> ViewSeq for ($($name,)+) {
            #[allow(non_snake_case)]
            fn build_seq(self, out: &mut Vec<Element>) {
                let ($($name,)+) = self;
                $(out.push($name.build());)+
            }

            #[allow(non_snake_case)]
            fn build_children(self, out: &mut Vec<Child>) {
                let ($($name,)+) = self;
                $(out.push($name.build_child());)+
            }
        }
    };
}

impl_view_seq_tuple!(A);
impl_view_seq_tuple!(A, B);
impl_view_seq_tuple!(A, B, C);
impl_view_seq_tuple!(A, B, C, D);
impl_view_seq_tuple!(A, B, C, D, E);
impl_view_seq_tuple!(A, B, C, D, E, F);
impl_view_seq_tuple!(A, B, C, D, E, F, G);
impl_view_seq_tuple!(A, B, C, D, E, F, G, H);
impl_view_seq_tuple!(A, B, C, D, E, F, G, H, I);
impl_view_seq_tuple!(A, B, C, D, E, F, G, H, I, J);
impl_view_seq_tuple!(A, B, C, D, E, F, G, H, I, J, K);
impl_view_seq_tuple!(A, B, C, D, E, F, G, H, I, J, K, L);
impl_view_seq_tuple!(A, B, C, D, E, F, G, H, I, J, K, L, M);
impl_view_seq_tuple!(A, B, C, D, E, F, G, H, I, J, K, L, M, N);
impl_view_seq_tuple!(A, B, C, D, E, F, G, H, I, J, K, L, M, N, O);
impl_view_seq_tuple!(A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P);

// --- MARK: Children for the `ui!` macro

/// The children written inside `{ … }` of a [`ui!`](crate::ui) node. It is a [`ViewSeq`], so
/// it can be passed to `row`/`column`, and widgets that take one child
/// (`container`, `scroll`, `button`, …) accept it too (they panic if it holds more than one).
/// Components can take `Children` to let callers put views inside them.
#[derive(Default)]
pub struct Children(Vec<ChildBuilder>);

type ChildBuilder = Box<dyn FnOnce(&mut Vec<Child>)>;

impl Children {
    /// No children yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one view.
    pub fn view(mut self, view: impl View) -> Self {
        self.0
            .push(Box::new(move |out| out.push(view.build_child())));
        self
    }

    /// Adds all views of a sequence (a `Vec`, a tuple or other `Children`).
    pub fn seq(mut self, seq: impl ViewSeq) -> Self {
        self.0.push(Box::new(move |out| seq.build_children(out)));
        self
    }
}

impl ViewSeq for Children {
    fn build_seq(self, out: &mut Vec<Element>) {
        let mut built = Vec::new();
        self.build_children(&mut built);
        out.extend(built.into_iter().map(Child::into_element));
    }

    fn build_children(self, out: &mut Vec<Child>) {
        for build in self.0 {
            build(out);
        }
    }
}

/// What the single-child widgets accept: any [`View`], or [`Children`] holding exactly one.
pub trait IntoChild {
    /// The view that builds the child.
    type View: View;
    /// Converts into that view.
    fn into_child(self) -> Self::View;
}

impl<V: View> IntoChild for V {
    type View = V;
    fn into_child(self) -> V {
        self
    }
}

/// [`Children`] used where exactly one child is expected.
pub struct OneChild(Children);

impl IntoChild for Children {
    type View = OneChild;
    fn into_child(self) -> OneChild {
        OneChild(self)
    }
}

impl View for OneChild {
    fn build(self) -> Element {
        let mut built = Vec::new();
        self.0.build_seq(&mut built);
        match built.len() {
            0 => View::build(None::<Element>),
            1 => built.remove(0),
            n => panic!(
                "this widget takes exactly one child, but {n} were given; wrap them in a row or column"
            ),
        }
    }
}

/// An interpolated string from [`ui!`](crate::ui) (`"Count: {count}"`): recomputed whenever
/// the signals it reads change. It is a text source and a view (a label).
pub struct Interp<F>(F);

/// Creates an interpolated string; used by the `ui!` macro.
pub fn interp<F: Fn() -> String + 'static>(f: F) -> Interp<F> {
    Interp(f)
}

impl<F: Fn() -> String + 'static> IntoText for Interp<F> {
    fn into_text(self) -> TextSource {
        TextSource::Dynamic(Box::new(self.0))
    }
}

impl<F: Fn() -> String + 'static> View for Interp<F> {
    fn build(self) -> Element {
        View::build(crate::widgets::text(self))
    }
}

// --- MARK: Text sources

/// A string that is either static or recomputed reactively.
pub enum TextSource {
    /// A fixed string.
    Static(Arc<str>),
    /// A string recomputed (reactively) by the closure.
    Dynamic(Box<dyn Fn() -> String>),
}

/// Anything usable as text: `&'static str`, `String`, or a closure returning a string (reactive).
pub trait IntoText {
    /// Converts into a [`TextSource`].
    fn into_text(self) -> TextSource;
}

impl IntoText for TextSource {
    fn into_text(self) -> TextSource {
        self
    }
}

impl IntoText for &'static str {
    fn into_text(self) -> TextSource {
        TextSource::Static(self.into())
    }
}

impl IntoText for String {
    fn into_text(self) -> TextSource {
        TextSource::Static(self.into())
    }
}

impl IntoText for Arc<str> {
    fn into_text(self) -> TextSource {
        TextSource::Static(self)
    }
}

impl<F, S> IntoText for F
where
    F: Fn() -> S + 'static,
    S: Into<String>,
{
    fn into_text(self) -> TextSource {
        TextSource::Dynamic(Box::new(move || self().into()))
    }
}

impl TextSource {
    /// The text now (running the closure of a dynamic source).
    pub(crate) fn get(&self) -> String {
        match self {
            TextSource::Static(s) => s.to_string(),
            TextSource::Dynamic(f) => f(),
        }
    }

    /// Returns the initial text and calls `update` with every later value.
    pub(crate) fn bind(self, update: impl Fn(Arc<str>) + 'static) -> Arc<str> {
        match self {
            TextSource::Static(text) => text,
            TextSource::Dynamic(f) => bridge::bind(move || Arc::<str>::from(f()), update),
        }
    }
}
