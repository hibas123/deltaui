use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crate::layout::UnitPoint;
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

    pub(crate) fn flex_factor(&self) -> Option<f64> {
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

// --- MARK: Modifiers

type Wrap = Box<dyn FnOnce(Element) -> Element>;

/// The modifiers a view collects (`style`, `flex`, `tooltip`, …). They are applied when it is
/// built, after its own node exists, so they don't change the view's type: the widget's own
/// builder methods stay available after them, in any order.
#[doc(hidden)]
#[derive(Default)]
pub struct Mods {
    styles: Vec<BaseStyle>,
    wraps: Vec<Wrap>,
}

impl Mods {
    pub(crate) fn add_style(&mut self, f: BaseStyle) {
        self.styles.push(f);
    }

    pub(crate) fn wrap(&mut self, f: impl FnOnce(Element) -> Element + 'static) {
        self.wraps.push(Box::new(f));
    }

    pub(crate) fn bind_interaction(
        &mut self,
        kind: Interaction,
        signal: deltaui_reactive::Signal<bool>,
    ) {
        self.wrap(move |e| {
            with_tree(|t| t.bind_interaction(e.id, kind, signal));
            e
        });
    }

    /// Applies them to `element`, whose own look is `base`: one style manages the node, the
    /// styles set with `.style(..)` merged over the base in order.
    pub(crate) fn finish(self, element: Element, base: Option<BaseStyle>) -> Element {
        let styles = self.styles;
        let style: Option<BaseStyle> = match (base, styles.is_empty()) {
            (base, true) => base,
            (base, false) => Some(Rc::new(move |s: Style| {
                let mut s = match &base {
                    Some(base) => base(s),
                    None => s,
                };
                for user in &styles {
                    s = s.merged(&user(Style::default()));
                }
                s
            })),
        };
        let mut element = apply_style(element, style);
        for wrap in self.wraps {
            element = wrap(element);
        }
        element
    }
}

/// A view that collects [`Mods`]: what [`modifiers!`] needs.
#[doc(hidden)]
pub trait Modify: Sized {
    /// Adds to the view's modifiers.
    fn modify(self, f: impl FnOnce(&mut Mods)) -> Self;
}

/// A builder view of the library: its node, its own look and its modifiers. [`modifiers!`]
/// implements [`View`] and [`Modify`] for it from these.
pub(crate) trait Widget: Sized {
    /// Creates the node, without the base style or the modifiers.
    fn build_node(self) -> Element;

    /// The look this widget brings itself (a card's surface, say). A `.style(..)` on it is
    /// merged over it, so that one style manages the node.
    fn base_style(&self) -> Option<BaseStyle> {
        None
    }

    fn mods(&mut self) -> &mut Mods;
}

/// Gives a builder view the modifiers of [`ViewExt`] as methods of its own that return the
/// builder itself, so the order of the calls doesn't matter:
/// `slider(v, 0.0..=1.0).style(..).step(0.1)` works.
///
/// `modifiers!(widget SliderView)` also implements `View` and `Modify` for a type that
/// implements [`Widget`]; `modifiers!(SliderView)` only adds the methods, for a type that
/// implements `Modify` itself. Generic types: `modifiers!(widget impl[V: View] Tooltip<V>)`.
macro_rules! modifiers {
    (widget impl[$($g:tt)*] $ty:ty) => {
        impl<$($g)*> $crate::view::View for $ty {
            fn build(mut self) -> $crate::view::Element {
                let mods = ::std::mem::take($crate::view::Widget::mods(&mut self));
                let base = $crate::view::Widget::base_style(&self);
                mods.finish($crate::view::Widget::build_node(self), base)
            }
        }
        impl<$($g)*> $crate::view::Modify for $ty {
            fn modify(mut self, f: impl FnOnce(&mut $crate::view::Mods)) -> Self {
                f($crate::view::Widget::mods(&mut self));
                self
            }
        }
        $crate::view::modifiers!(impl[$($g)*] $ty);
    };
    (widget $ty:ty) => {
        $crate::view::modifiers!(widget impl[] $ty);
    };
    ($ty:ty) => {
        $crate::view::modifiers!(impl[] $ty);
    };
    (impl[$($g:tt)*] $ty:ty) => {
        #[allow(clippy::return_self_not_must_use)]
        impl<$($g)*> $ty {
            /// Sets the style. If the closure reads signals, the style updates when they change.
            /// See [`ViewExt::style`](crate::ViewExt::style).
            pub fn style(
                self,
                f: impl Fn($crate::Style) -> $crate::Style + 'static,
            ) -> Self {
                $crate::view::Modify::modify(self, |m| m.add_style(::std::rc::Rc::new(f)))
            }

            /// Lets the view grow inside a row or column. See
            /// [`ViewExt::flex`](crate::ViewExt::flex).
            pub fn flex(self, factor: f64) -> Self {
                $crate::view::Modify::modify(self, |m| {
                    m.wrap(move |e| $crate::view::apply::flex(e, factor, false))
                })
            }

            /// Like `flex`, with the share taken from a zero basis. See
            /// [`ViewExt::flex_equal`](crate::ViewExt::flex_equal).
            pub fn flex_equal(self, factor: f64) -> Self {
                $crate::view::Modify::modify(self, |m| {
                    m.wrap(move |e| $crate::view::apply::flex(e, factor, true))
                })
            }

            /// Cuts off what is drawn outside the view's box. See
            /// [`ViewExt::clip`](crate::ViewExt::clip).
            pub fn clip(self) -> Self {
                $crate::view::Modify::modify(self, |m| m.wrap($crate::view::apply::clip))
            }

            /// Lets the view reuse its rendered pixels while it scrolls. See
            /// [`ViewExt::cached`](crate::ViewExt::cached).
            pub fn cached(self) -> Self {
                $crate::view::Modify::modify(self, |m| m.wrap($crate::view::apply::cached))
            }

            /// Records the view's node in `r`, to ask for its rectangle. See
            /// [`ViewExt::node_ref`](crate::ViewExt::node_ref).
            pub fn node_ref(self, r: &$crate::NodeRef) -> Self {
                let r = r.clone();
                $crate::view::Modify::modify(self, move |m| {
                    m.wrap(move |e| $crate::view::apply::node_ref(e, &r))
                })
            }

            /// Calls `f` with the view's width whenever its layout gives it a new one. See
            /// [`ViewExt::on_width`](crate::ViewExt::on_width).
            pub fn on_width(self, f: impl FnMut(f64) + 'static) -> Self {
                $crate::view::Modify::modify(self, move |m| {
                    m.wrap(move |e| $crate::view::apply::on_width(e, f))
                })
            }

            /// See [`ViewExt::bind_hovered`](crate::ViewExt::bind_hovered).
            pub fn bind_hovered(self, signal: $crate::reactive::Signal<bool>) -> Self {
                $crate::view::Modify::modify(self, move |m| {
                    m.bind_interaction($crate::tree::Interaction::Hovered, signal)
                })
            }

            /// See [`ViewExt::bind_focused`](crate::ViewExt::bind_focused).
            pub fn bind_focused(self, signal: $crate::reactive::Signal<bool>) -> Self {
                $crate::view::Modify::modify(self, move |m| {
                    m.bind_interaction($crate::tree::Interaction::Focused, signal)
                })
            }

            /// See [`ViewExt::bind_focus_within`](crate::ViewExt::bind_focus_within).
            pub fn bind_focus_within(self, signal: $crate::reactive::Signal<bool>) -> Self {
                $crate::view::Modify::modify(self, move |m| {
                    m.bind_interaction($crate::tree::Interaction::FocusWithin, signal)
                })
            }

            /// Pressing the view leaves the focus where it is. See
            /// [`ViewExt::keep_focus`](crate::ViewExt::keep_focus).
            pub fn keep_focus(self) -> Self {
                $crate::view::Modify::modify(self, |m| {
                    m.wrap($crate::view::apply::keep_focus)
                })
            }

            /// Disables the view (and its children) while `f` returns `true`. See
            /// [`ViewExt::disabled`](crate::ViewExt::disabled).
            pub fn disabled(
                self,
                f: impl $crate::reactive::IntoReactive<bool> + 'static,
            ) -> Self {
                $crate::view::Modify::modify(self, |m| {
                    m.wrap(move |e| $crate::view::apply::disabled(e, f))
                })
            }

            /// Where this view sits inside an overlay. See
            /// [`ViewExt::align_self`](crate::ViewExt::align_self).
            pub fn align_self(self, align: $crate::UnitPoint) -> Self {
                $crate::view::Modify::modify(self, |m| {
                    m.wrap(move |e| $crate::view::apply::align_self(e, align))
                })
            }

            /// Names this view for screen readers. See
            /// [`ViewExt::accessible_name`](crate::ViewExt::accessible_name).
            pub fn accessible_name(self, name: impl $crate::IntoText) -> Self {
                let name = $crate::IntoText::into_text(name);
                $crate::view::Modify::modify(self, |m| {
                    m.wrap(move |e| $crate::view::apply::accessible_name(e, name))
                })
            }

            /// Shows `label` in a tooltip. See [`ViewExt::tooltip`](crate::ViewExt::tooltip).
            pub fn tooltip(self, label: impl $crate::IntoText) -> Self {
                let label = $crate::IntoText::into_text(label);
                $crate::view::Modify::modify(self, |m| {
                    m.wrap(move |e| $crate::view::apply::tooltip(e, label))
                })
            }

            /// Like `tooltip`, with any view as content. See
            /// [`ViewExt::tooltip_view`](crate::ViewExt::tooltip_view).
            pub fn tooltip_view<TooltipContent: $crate::View>(
                self,
                content: impl Fn() -> TooltipContent + 'static,
            ) -> Self {
                $crate::view::Modify::modify(self, |m| {
                    m.wrap(move |e| $crate::view::apply::tooltip_view(e, content))
                })
            }

            /// Opens `menu` on right click or long press. See
            /// [`ViewExt::context_menu`](crate::ViewExt::context_menu).
            pub fn context_menu(self, menu: impl Fn() -> $crate::Menu + 'static) -> Self {
                $crate::view::Modify::modify(self, |m| {
                    m.wrap(move |e| $crate::view::apply::context_menu(e, menu))
                })
            }
        }
    };
}
pub(crate) use modifiers;

/// A builder view for a widget that has no options yet: it builds with a closure. Its type is
/// its own, so options can be added later without changing what the constructor returns.
macro_rules! element_view {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        pub struct $name {
            make: Box<dyn FnOnce() -> $crate::view::Element>,
            mods: $crate::view::Mods,
        }

        impl $name {
            #[allow(dead_code)]
            pub(crate) fn new(build: impl FnOnce() -> $crate::view::Element + 'static) -> Self {
                Self {
                    make: Box::new(build),
                    mods: Default::default(),
                }
            }
        }

        impl $crate::view::Widget for $name {
            fn build_node(self) -> $crate::view::Element {
                (self.make)()
            }

            fn mods(&mut self) -> &mut $crate::view::Mods {
                &mut self.mods
            }
        }
        $crate::view::modifiers!(widget $name);
    };
}
pub(crate) use element_view;

impl Modify for Element {
    fn modify(self, f: impl FnOnce(&mut Mods)) -> Self {
        let mut mods = Mods::default();
        f(&mut mods);
        mods.finish(self, None)
    }
}
modifiers!(Element);

impl Modify for AnyView {
    fn modify(self, f: impl FnOnce(&mut Mods)) -> Self {
        let mut mods = Mods::default();
        f(&mut mods);
        AnyView(Box::new(move || {
            Child::Single(mods.finish((self.0)().into_element(), None))
        }))
    }
}
modifiers!(AnyView);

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
///
/// Often it isn't needed: two branches can return [`Either`], a list of different views can be
/// [`Children`] (`push` takes any view), "nothing" is `None` (an `Option<V>` is a view), and the
/// closures of `show`, `dynamic`, `for_each` and the widgets are generic over the view they
/// return.
pub struct AnyView(Box<dyn FnOnce() -> Child>);

/// One of two views, without boxing: for `if`/`match` branches that return different widgets.
///
/// ```no_run
/// # use deltaui::prelude::*;
/// # let busy = signal(false);
/// dynamic(move || busy.get(), |busy| {
///     if busy { Either::Left(spinner()) } else { Either::Right(text("Done")) }
/// });
/// ```
///
/// More than two: nest them (`Either::Right(Either::Left(..))`), or use
/// [`into_any`](ViewExt::into_any).
pub enum Either<A, B> {
    /// The first view.
    Left(A),
    /// The second view.
    Right(B),
}

impl<A: View, B: View> View for Either<A, B> {
    fn build(self) -> Element {
        match self {
            Either::Left(a) => a.build(),
            Either::Right(b) => b.build(),
        }
    }

    fn build_child(self) -> Child {
        match self {
            Either::Left(a) => a.build_child(),
            Either::Right(b) => b.build_child(),
        }
    }
}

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
    ///
    /// Builder views of the library have this (and the other modifiers below) as methods of
    /// their own that keep their type, so `slider(..).style(..).step(0.1)` works; on any other
    /// view it wraps it in a [`Modified`].
    fn style(self, f: impl Fn(Style) -> Style + 'static) -> Modified<Self> {
        Modified::new(self).style(f)
    }

    /// Lets the view grow inside a row/column with the given flex factor.
    fn flex(self, factor: f64) -> Modified<Self> {
        Modified::new(self).flex(factor)
    }

    /// Like [`flex`](Self::flex), but the share is taken from a zero basis (CSS `flex: n 1 0`):
    /// children with the same factor get the same size whatever their content, so the buttons
    /// of two rows line up in columns.
    fn flex_equal(self, factor: f64) -> Modified<Self> {
        Modified::new(self).flex_equal(factor)
    }

    /// Sets `signal` while the pointer is over the view or one of its children.
    /// Use a separate signal per view. It resets when the view is hidden or removed.
    ///
    /// ```
    /// # use deltaui::prelude::*;
    /// let over = signal(false);
    /// let focused = signal(false);
    /// let save = button("Save").bind_hovered(over).bind_focused(focused);
    /// let hint = text(move || if over.get() || focused.get() { "Ctrl+S" } else { "" });
    /// ```
    fn bind_hovered(self, signal: deltaui_reactive::Signal<bool>) -> Modified<Self> {
        Modified::new(self).bind_hovered(signal)
    }

    /// Sets `signal` while the view itself has keyboard focus. This does not make
    /// the view focusable. For a container, see [`bind_focus_within`](Self::bind_focus_within).
    fn bind_focused(self, signal: deltaui_reactive::Signal<bool>) -> Modified<Self> {
        Modified::new(self).bind_focused(signal)
    }

    /// Sets `signal` while the view or any of its descendants has keyboard focus.
    /// Moving focus between children keeps it `true`.
    fn bind_focus_within(self, signal: deltaui_reactive::Signal<bool>) -> Modified<Self> {
        Modified::new(self).bind_focus_within(signal)
    }

    /// Pressing the view leaves the focus where it is: a button next to a text field keeps the
    /// field focused (and the on-screen keyboard open) instead of taking the focus. The click
    /// still happens. Use it for "send", "search" or toolbar buttons that act on a text field.
    fn keep_focus(self) -> Modified<Self> {
        Modified::new(self).keep_focus()
    }

    /// Cuts off what the view and its children draw outside its box (a list whose rows slide
    /// in, a rounded panel with an image in it). A label is cut at the width it gets instead
    /// of running over what is next to it (table cells, narrow columns); [`TextView::ellipsis`]
    /// shows "…" there. A wrapping label stays wrapping.
    ///
    /// [`TextView::ellipsis`]: crate::TextView::ellipsis
    fn clip(self) -> Modified<Self> {
        Modified::new(self).clip()
    }

    /// Lets the view reuse its rendered pixels while it scrolls: a snapshot, made when the UI is
    /// idle, replaces drawing the view and everything in it again. Worth it for a card or a few
    /// rows that are expensive to draw and rarely change. The view clips (like [`clip`](Self::clip)),
    /// needs a solid, opaque background and no rounded corners or border of its own (put rounded
    /// cards and other decoration inside it), and is painted normally while it holds the focus, is
    /// animating, changes or has no snapshot yet. Input and accessibility use the live widgets.
    ///
    /// Sizes in multiples of 8 logical pixels are whole device pixels at every common display
    /// scale. See [`cached_scroll_section`](crate::cached_scroll_section) for the budget and
    /// the details of when a snapshot is used.
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
    /// # use deltaui::prelude::*;
    /// # fn main() { let _ = {
    /// container(card(text("Account details")))
    ///     .style(|s| s.fill_width().background(theme().background))
    ///     .cached()
    /// # }; }
    /// ```
    fn cached(self) -> Modified<Self> {
        Modified::new(self).cached()
    }

    /// Records the view's node in `r`; [`NodeRef::rect`] then says where the view is.
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
    /// # use deltaui::prelude::*;
    /// # use deltaui::*;
    /// # fn main() { let _ = {
    /// let first = NodeRef::new();
    /// let list = column((text("A").node_ref(&first), text("B")));
    /// // later, in a handler:
    /// let y = first.rect().map_or(0.0, |r| r.y0);
    /// # }; }
    /// ```
    fn node_ref(self, r: &NodeRef) -> Modified<Self> {
        Modified::new(self).node_ref(r)
    }

    /// Calls `f` with the view's own width (logical px) after a layout gave it a new one, before
    /// the frame is drawn: what `f` changes (a signal a style or a `dynamic` reads) is laid out
    /// in the same frame. For a view that adapts to the room it has rather than to the window
    /// (see also [`responsive`](crate::responsive)).
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
    /// # use deltaui::prelude::*;
    /// # fn main() { let _ = {
    /// let narrow = signal(false);
    /// column((text("Name"), text_input(signal(String::new()))))
    ///     .on_width(move |w| narrow.set_if_changed(w < 400.0))
    /// # }; }
    /// ```
    fn on_width(self, f: impl FnMut(f64) + 'static) -> Modified<Self> {
        Modified::new(self).on_width(f)
    }

    /// Disables the view (and all its children): `.disabled(true)`, or while a signal or a
    /// closure is `true` (`.disabled(move || busy.get())`).
    fn disabled(self, f: impl deltaui_reactive::IntoReactive<bool> + 'static) -> Modified<Self> {
        Modified::new(self).disabled(f)
    }

    /// Where this view sits inside an overlay ([`zstack`](crate::zstack)).
    fn align_self(self, align: UnitPoint) -> Modified<Self> {
        Modified::new(self).align_self(align)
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
    fn accessible_name(self, name: impl IntoText) -> Modified<Self> {
        Modified::new(self).accessible_name(name)
    }

    /// Shows `label` in a tooltip while the pointer rests on this view or it has keyboard
    /// focus. The text also describes the view to screen readers.
    fn tooltip(self, label: impl IntoText) -> Modified<Self> {
        Modified::new(self).tooltip(label)
    }

    /// Like [`tooltip`](Self::tooltip), with any view as content.
    fn tooltip_view<T: View>(self, content: impl Fn() -> T + 'static) -> Modified<Self> {
        Modified::new(self).tooltip_view(content)
    }

    /// Makes this view draggable inside the app; `payload` is what a matching
    /// [`drop_target`](Self::drop_target) receives. See [`Draggable`](crate::Draggable).
    fn draggable<T: 'static>(self, payload: impl Fn() -> T + 'static) -> crate::Draggable<Self, T> {
        crate::widgets::draggable(self, payload)
    }

    /// Accepts payloads of type `T` dropped on this view.
    fn drop_target<T: Clone + 'static>(
        self,
        on_drop: impl FnMut(T) + 'static,
    ) -> crate::DropTarget<Self, T> {
        crate::widgets::drop_target(self, on_drop)
    }

    /// Opens `menu` on right click, long press (touch), the Menu key or Shift+F10.
    /// See [`menu`](crate::menu()).
    fn context_menu(self, menu: impl Fn() -> crate::Menu + 'static) -> Modified<Self> {
        Modified::new(self).context_menu(menu)
    }

    /// Erases the view's type, e.g. to return different views from `if` branches.
    fn into_any(self) -> AnyView {
        AnyView(Box::new(move || self.build_child()))
    }
}

impl<V: View> ViewExt for V {}

/// A view with modifiers, for views that don't have them as methods of their own (a component
/// returning `impl View`, `show`, `for_each`): what [`ViewExt::style`] returns on them. The
/// library's builder views keep their type instead.
pub struct Modified<V> {
    inner: V,
    mods: Mods,
}

impl<V: View> Modified<V> {
    fn new(inner: V) -> Self {
        Self {
            inner,
            mods: Mods::default(),
        }
    }
}

impl<V: View> Widget for Modified<V> {
    fn build_node(self) -> Element {
        self.inner.build()
    }

    fn mods(&mut self) -> &mut Mods {
        &mut self.mods
    }
}
modifiers!(widget impl[V: View] Modified<V>);

/// The old name of [`Modified`].
#[deprecated(since = "0.1.0", note = "renamed to `Modified`")]
pub type Styled<V> = Modified<V>;

/// The modifiers, applied to a built node.
#[doc(hidden)]
pub mod apply {
    use super::*;

    pub fn flex(element: Element, factor: f64, equal: bool) -> Element {
        with_tree(|t| {
            t.set_spec(element.id, |s| {
                s.flex = Some(factor);
                s.flex_equal = equal;
            })
        });
        element
    }

    pub fn keep_focus(element: Element) -> Element {
        with_tree(|t| t.set_keep_focus(element.id, true));
        element
    }

    pub fn clip(element: Element) -> Element {
        with_tree(|t| {
            t.set_clip(element.id, true);
            // A label that keeps its text's width is cut at the width it gets instead (a
            // wrapping or ellipsized one stays as it is).
            if t.text_overflow(element.id) == Some(crate::text::Overflow::Grow) {
                t.set_text_overflow(element.id, crate::text::Overflow::Clip);
            }
        });
        element
    }

    pub fn cached(element: Element) -> Element {
        with_tree(|t| t.set_cached(element.id));
        element
    }

    pub fn on_width(element: Element, f: impl FnMut(f64) + 'static) -> Element {
        let id = element.id;
        let f = std::cell::RefCell::new(f);
        let last = std::cell::Cell::new(f64::NAN);
        let hook = crate::tree::add_layout_hook(Rc::new(move || {
            let width = with_tree(|t| {
                (t.exists(id) && t.window_of(id).is_some()).then(|| t.size_of(id).0 as f64)
            });
            match width {
                Some(w) if w != last.get() => {
                    last.set(w);
                    (f.borrow_mut())(w);
                    // What `f` changed is laid out again before the frame is drawn.
                    true
                }
                _ => false,
            }
        }));
        deltaui_reactive::on_cleanup(move || crate::tree::remove_layout_hook(hook));
        element
    }

    pub fn node_ref(element: Element, r: &NodeRef) -> Element {
        r.0.set(Some(element.id));
        element
    }

    pub fn disabled(
        element: Element,
        disabled: impl deltaui_reactive::IntoReactive<bool> + 'static,
    ) -> Element {
        let disabled = deltaui_reactive::IntoReactive::into_reactive(disabled).into_fn();
        let id = element.id;
        let initial = bind(disabled, move |disabled| {
            with_tree(|t| {
                if t.exists(id) {
                    t.set_disabled(id, disabled)
                }
            })
        });
        with_tree(|t| t.set_disabled(id, initial));
        element
    }

    pub fn align_self(element: Element, align: UnitPoint) -> Element {
        let p = align.resolve(kurbo::Rect::new(0.0, 0.0, 1.0, 1.0));
        let a = (p.x as f32, p.y as f32);
        with_tree(|t| t.set_spec(element.id, |s| s.align = Some(a)));
        element
    }

    pub fn accessible_name(element: Element, name: TextSource) -> Element {
        crate::widgets::accessible_name(element, name).build()
    }

    pub fn tooltip(element: Element, label: TextSource) -> Element {
        crate::widgets::tooltip(element, label).build()
    }

    pub fn tooltip_view<T: View>(element: Element, content: impl Fn() -> T + 'static) -> Element {
        crate::widgets::tooltip_view(element, content).build()
    }

    pub fn context_menu(element: Element, menu: impl Fn() -> crate::Menu + 'static) -> Element {
        crate::widgets::context_menu(element, menu).build()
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

    /// Appends one view of any type: a list of different widgets needs no `.into_any()`.
    ///
    /// ```no_run
    /// # use deltaui::prelude::*;
    /// # let (title, error) = ("Title", Some("failed"));
    /// let mut parts = Children::new();
    /// parts.push(text(title).bold());
    /// if let Some(error) = error {
    ///     parts.push(banner(deltaui::BannerKind::Error, error));
    /// }
    /// column(parts);
    /// ```
    pub fn push(&mut self, view: impl View) {
        self.0
            .push(Box::new(move |out| out.push(view.build_child())));
    }

    /// The number of entries (a sequence added with [`seq`](Self::seq) counts as one).
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether nothing was added.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// `iter.map(|m| message(m)).collect::<Children>()`.
impl<V: View> FromIterator<V> for Children {
    fn from_iter<I: IntoIterator<Item = V>>(iter: I) -> Self {
        let mut children = Self::new();
        children.extend(iter);
        children
    }
}

impl<V: View> Extend<V> for Children {
    fn extend<I: IntoIterator<Item = V>>(&mut self, iter: I) {
        for view in iter {
            self.push(view);
        }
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

/// A child that is built later, when its parent widget is built, not when the widget is
/// created. Building inside the parent's build is what makes it part of the parent's
/// surroundings: a `themed` scope, or any other context, around the parent applies to the child
/// too (a child built while the arguments of `themed(..)` are evaluated would be outside).
pub(crate) type LazyChild = Box<dyn FnOnce() -> Element>;

/// A [`LazyChild`] as a view: built when it is.
pub(crate) struct LazyView(pub(crate) LazyChild);

impl View for LazyView {
    fn build(self) -> Element {
        (self.0)()
    }
}

/// `child` as a [`LazyChild`].
pub(crate) fn lazy_child(child: impl IntoChild) -> LazyChild {
    let view = child.into_child();
    Box::new(move || view.build())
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

/// Where a view is: set with [`ViewExt::node_ref`], then [`rect`](NodeRef::rect) gives its
/// rectangle from the last layout. Cheap to clone; clones refer to the same view.
#[derive(Clone, Default)]
pub struct NodeRef(Rc<Cell<Option<NodeId>>>);

impl NodeRef {
    /// A reference that isn't set yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The view's node, while it exists and the tree is available outside paint.
    pub fn id(&self) -> Option<NodeId> {
        self.0
            .get()
            .filter(|id| try_read_tree(|t| t.exists(*id)) == Some(true))
    }

    /// The view's rectangle in its window, in logical pixels (scroll offsets applied), as of
    /// the last layout. Returns `None` before mounting, after removal or during paint.
    pub fn rect(&self) -> Option<kurbo::Rect> {
        self.0.get().and_then(rect_of)
    }
}

/// The rectangle of the node `id` in its window, in logical pixels, as of the last layout;
/// `None` if the node is gone or the tree is busy (e.g. during paint). See also [`NodeRef`].
pub fn rect_of(id: NodeId) -> Option<kurbo::Rect> {
    try_read_tree(|t| t.exists(id).then(|| t.rect_of(id))).flatten()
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

/// Any `&str` (copied): `text(&name)` works without `.clone()`.
impl IntoText for &str {
    fn into_text(self) -> TextSource {
        TextSource::Static(self.into())
    }
}

impl IntoText for &String {
    fn into_text(self) -> TextSource {
        TextSource::Static(self.as_str().into())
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
