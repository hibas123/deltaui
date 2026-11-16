use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crate::layout::{Dim, UnitPoint};
use deltaui_reactive::Effect;
use taffy::NodeId;

use crate::style::Style;
use crate::tree::*;

/// Runs `compute` in an effect. The first value is returned (to initialize the node), every
/// later value is passed to `update` (which usually writes into the tree).
pub fn bind<T: 'static>(compute: impl Fn() -> T + 'static, update: impl Fn(T) + 'static) -> T {
    let initial = Rc::new(Cell::new(None));
    let slot = initial.clone();
    let mut first = true;
    Effect::new(move || {
        let value = compute();
        if first {
            first = false;
            slot.set(Some(value));
        } else {
            update(value);
        }
    });
    initial
        .take()
        .expect("effect runs synchronously on creation")
}

/// A built node plus its place in a parent. Layout hints (`flex`, alignment) live on the
/// node's spec.
#[derive(Clone, Copy, Debug)]
pub struct Element {
    pub(crate) id: NodeId,
}

impl Element {
    /// Wraps a node of the tree (for custom views).
    pub fn new(id: NodeId) -> Self {
        Self { id }
    }

    /// The node.
    pub fn id(&self) -> NodeId {
        self.id
    }

    /// Nothing to show: a hidden node, which rows and columns lay out as if it were absent.
    pub fn nothing() -> Self {
        let id = with_tree(|t| {
            let id = t.new_box(taffy::Style::default());
            t.set_displayed(id, false);
            id
        });
        Self { id }
    }

    pub(crate) fn flex(&self) -> Option<f64> {
        with_tree(|t| t.spec_of(self.id).flex)
    }
}

/// What a view builds when it is a child of a row or column: one node, or a fragment
/// (`show`, `for_each`, …) whose nodes become children of the row or column itself.
#[doc(hidden)]
pub enum Child {
    #[doc(hidden)]
    Single(Element),
    #[doc(hidden)]
    Fragment(crate::control::Fragment),
}

impl Child {
    /// One node for the child: fragments get a wrapper.
    pub(crate) fn into_element(self) -> Element {
        match self {
            Child::Single(element) => element,
            Child::Fragment(fragment) => fragment.into_element(),
        }
    }
}

/// A style a view starts from; see [`View::base_style`].
pub type BaseStyle = Rc<dyn Fn(Style) -> Style>;

/// Something that can be turned into a node. Components are plain functions returning
/// `impl View`; they run exactly once.
pub trait View: 'static {
    /// Creates the node(s) for this view. Called once.
    fn build(self) -> Element;

    /// The look this view brings itself (a card's surface, say). A `.style(..)` on the view is
    /// merged over it, so that one style manages the node. Views without one return `None`.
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
    /// without a node of their own (`show`, `for_each`) return a fragment there, so that
    /// their nodes are laid out as direct children, with the gaps of the row or column.
    #[doc(hidden)]
    fn build_child(self) -> Child
    where
        Self: Sized,
    {
        Child::Single(self.build())
    }
}

/// Binds `base` (the widget's own look, reading the theme) to the node, reactively.
pub(crate) fn apply_style(element: Element, base: Option<BaseStyle>) -> Element {
    let Some(base) = base else { return element };
    let id = element.id;
    // A widget that styles its own node and is styled again from outside (the widget's look,
    // then the user's) keeps each in a layer of its own, so neither undoes the other.
    let slot = with_tree(|t| t.add_style_layer(id));
    let initial = bind(
        move || base(Style::default()),
        move |style: Style| {
            with_tree(|t| {
                if t.exists(id) {
                    t.set_style_layer(id, slot, style)
                }
            })
        },
    );
    with_tree(|t| t.set_style_layer(id, slot, initial));
    element
}

/// Builds `view` with its base style applied.
pub(crate) fn build_styled<V: View>(view: V) -> Element {
    let base = view.base_style();
    apply_style(view.build_unstyled(), base)
}

impl View for Element {
    fn build(self) -> Element {
        self
    }
}

impl View for &'static str {
    fn build(self) -> Element {
        crate::widgets::text(self).build()
    }
}

impl View for String {
    fn build(self) -> Element {
        crate::widgets::text(self).build()
    }
}

/// Type-erased view, e.g. for returning different views from branches.
pub struct AnyView(Box<dyn FnOnce() -> Child>);

/// `None` renders nothing: `row((text("Name"), shortcut.map(text)))`.
impl<V: View> View for Option<V> {
    fn build(self) -> Element {
        match self {
            Some(view) => view.build(),
            None => Element::nothing(),
        }
    }

    fn build_child(self) -> Child {
        Child::Single(self.build())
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
            equal: false,
        }
    }

    /// Like [`flex`](Self::flex), but the share is taken from a zero basis (CSS `flex: n 1 0`):
    /// children with the same factor get the same size whatever their content, so the buttons
    /// of two rows line up in columns.
    fn flex_equal(self, factor: f64) -> Flexed<Self> {
        Flexed {
            inner: self,
            factor,
            equal: true,
        }
    }

    /// Pressing the view leaves the focus where it is: a button next to a text field keeps the
    /// field focused (and the on-screen keyboard open) instead of taking the focus. The click
    /// still happens. Use it for "send", "search" or toolbar buttons that act on a text field.
    fn keep_focus(self) -> KeepFocus<Self> {
        KeepFocus(self)
    }

    /// Disables the view (and all its children) while `f` returns `true`.
    fn disabled(self, f: impl Fn() -> bool + 'static) -> Disabled<Self> {
        Disabled {
            inner: self,
            disabled: Box::new(f),
        }
    }

    /// Where this view sits inside an overlay ([`zstack`](crate::zstack)).
    fn align_self(self, align: UnitPoint) -> Aligned<Self> {
        Aligned { inner: self, align }
    }

    /// Calls `f` on a tap or click on this view. See [`Gestures`](crate::Gestures).
    fn on_tap(self, f: impl FnMut(crate::TapEvent) + 'static) -> crate::Gestures<Self> {
        crate::Gestures::new(self).on_tap(f)
    }

    /// Calls `f` when this view is pressed and held.
    fn on_long_press(self, f: impl FnMut(kurbo::Point) + 'static) -> crate::Gestures<Self> {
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

    /// Makes this view draggable out of the app into other apps; see [`DragData`](crate::DragData).
    fn drag_out(self, data: impl Fn() -> crate::DragData + 'static) -> crate::DragOut<Self> {
        crate::drag_out::drag_out(self, data)
    }

    /// Names this view for screen readers (a switch or an icon-only control).
    fn accessible_name(self, name: impl IntoText) -> crate::AccessibleName<Self> {
        crate::widgets::accessible_name(self, name)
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

    /// Makes this view draggable inside the app; `payload` is what a matching
    /// [`drop_target`](Self::drop_target) receives. See [`Draggable`](crate::Draggable).
    fn draggable<T: 'static>(self, payload: impl Fn() -> T + 'static) -> crate::Draggable<Self, T> {
        crate::widgets::draggable(self, payload)
    }

    /// Accepts payloads of type `T` dropped on this view.
    fn drop_target<T: Clone + 'static>(
        self,
        on_drop: impl Fn(T) + 'static,
    ) -> crate::DropTarget<Self, T> {
        crate::widgets::drop_target(self, on_drop)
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
    pub(crate) inner: V,
    pub(crate) style: Rc<dyn Fn(Style) -> Style>,
}

// Gives `Styled<$ty>` the builder methods of `$ty`.
macro_rules! forward {
    ($ty:ty { $( $(#[$doc:meta])* fn $name:ident($($arg:ident: $argty:ty),*); )* }) => {
        impl $crate::view::Styled<$ty> {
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
pub(crate) use forward;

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
        let base = self.base_style();
        apply_style(self.inner.build_unstyled(), base)
    }
}

pub struct Aligned<V> {
    inner: V,
    align: UnitPoint,
}

impl<V: View> View for Aligned<V> {
    fn build(self) -> Element {
        let element = self.inner.build();
        let p = self.align.resolve(kurbo::Rect::new(0.0, 0.0, 1.0, 1.0));
        let a = (p.x as f32, p.y as f32);
        with_tree(|t| t.set_spec(element.id, |s| s.align = Some(a)));
        element
    }
}

pub struct Flexed<V> {
    inner: V,
    factor: f64,
    equal: bool,
}

impl<V: View> View for Flexed<V> {
    fn build(self) -> Element {
        let element = self.inner.build();
        let (f, equal) = (self.factor, self.equal);
        with_tree(|t| {
            t.set_spec(element.id, |s| {
                s.flex = Some(f);
                s.flex_equal = equal;
            })
        });
        element
    }
}

/// See [`ViewExt::keep_focus`].
pub struct KeepFocus<V>(V);

impl<V: View> View for KeepFocus<V> {
    fn build(self) -> Element {
        let element = self.0.build();
        with_tree(|t| t.set_keep_focus(element.id, true));
        element
    }
}

pub struct Disabled<V> {
    inner: V,
    disabled: Box<dyn Fn() -> bool>,
}

impl<V: View> View for Disabled<V> {
    fn build(self) -> Element {
        let element = self.inner.build();
        let id = element.id;
        let initial = bind(self.disabled, move |disabled| {
            with_tree(|t| {
                if t.exists(id) {
                    t.set_disabled(id, disabled)
                }
            })
        });
        with_tree(|t| t.set_disabled(id, initial));
        element
    }
}

// --- MARK: Sequences

/// A list of children: a single view, a tuple of views (up to 16) or a `Vec` of views.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a view or a list of views",
    label = "expected a view, a tuple of views or a `Vec` of views",
    note = "children are a single view, a tuple `(a, b, c)` (up to 16 views; nest or use a `Vec<AnyView>` for more) or a `Vec` of views"
)]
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

/// A single child: `column(for_each(..))` is the same as `column((for_each(..),))`.
impl<V: View> ViewSeq for V {
    fn build_seq(self, out: &mut Vec<Element>) {
        out.push(self.build());
    }

    fn build_children(self, out: &mut Vec<Child>) {
        out.push(self.build_child());
    }
}

/// No children: `column(())` is an empty stack.
impl ViewSeq for () {
    fn build_seq(self, _out: &mut Vec<Element>) {}

    fn build_children(self, _out: &mut Vec<Child>) {}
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
            TextSource::Dynamic(f) => bind(move || Arc::<str>::from(f()), update),
        }
    }
}

/// Convenience: whether a dimension is the "fill" kind.
#[allow(dead_code)]
pub(crate) fn is_stretch(d: Option<Dim>) -> bool {
    matches!(d, Some(Dim::Stretch))
}
