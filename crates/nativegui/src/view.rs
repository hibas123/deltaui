use std::sync::Arc;

use masonry::core::{NewWidget, Widget, WidgetId};
use masonry::widgets::Label;

use crate::bridge;
use crate::style::Style;

/// A built widget plus layout hints for its parent.
pub struct Element {
    pub widget: NewWidget<dyn Widget>,
    /// Flex factor inside a row/column. `None` means "fixed" (sized by content).
    pub flex: Option<f64>,
}

impl Element {
    pub fn new(widget: NewWidget<impl Widget + ?Sized>) -> Self {
        Self {
            widget: widget.erased(),
            flex: None,
        }
    }

    pub fn id(&self) -> WidgetId {
        self.widget.id()
    }
}

/// Something that can be turned into a widget. Components are plain functions
/// returning `impl View`; they run exactly once.
pub trait View: 'static {
    fn build(self) -> Element;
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
pub struct AnyView(Box<dyn FnOnce() -> Element>);

impl View for AnyView {
    fn build(self) -> Element {
        (self.0)()
    }
}

/// Modifiers available on every view.
pub trait ViewExt: View + Sized {
    /// Sets the style. If the closure reads signals, the style updates when they change.
    fn style(self, f: impl Fn(Style) -> Style + 'static) -> Styled<Self> {
        Styled {
            inner: self,
            style: Box::new(f),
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

    fn into_any(self) -> AnyView {
        AnyView(Box::new(move || self.build()))
    }
}

impl<V: View> ViewExt for V {}

pub struct Styled<V> {
    inner: V,
    style: Box<dyn Fn(Style) -> Style>,
}

impl<V: View> View for Styled<V> {
    fn build(self) -> Element {
        let mut element = self.inner.build();
        let id = element.id();
        let style_fn = self.style;
        let previous = std::rc::Rc::new(std::cell::RefCell::new(Style::default()));
        let prev = previous.clone();
        let initial = bridge::bind(
            move || style_fn(Style::default()),
            move |style: Style| {
                let old = prev.replace(style.clone());
                bridge::queue_edit::<dyn Widget>(id, move |mut w| style.apply_diff(&old, &mut w));
            },
        );
        initial.write_to(&mut element.widget.properties);
        *previous.borrow_mut() = initial;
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
    fn build_seq(self, out: &mut Vec<Element>);
}

impl<V: View> ViewSeq for Vec<V> {
    fn build_seq(self, out: &mut Vec<Element>) {
        out.extend(self.into_iter().map(View::build));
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

// --- MARK: Text sources

/// A string that is either static or recomputed reactively.
pub enum TextSource {
    Static(Arc<str>),
    Dynamic(Box<dyn Fn() -> String>),
}

pub trait IntoText {
    fn into_text(self) -> TextSource;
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
    /// Returns the initial text and calls `update` with every later value.
    pub(crate) fn bind(self, update: impl Fn(Arc<str>) + 'static) -> Arc<str> {
        match self {
            TextSource::Static(text) => text,
            TextSource::Dynamic(f) => {
                bridge::bind(move || Arc::<str>::from(f()), update)
            }
        }
    }
}
