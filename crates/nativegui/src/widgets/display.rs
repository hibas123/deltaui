//! Non-interactive views: indicators, images, dividers, selectable text, custom drawing.

use std::sync::Arc;

use masonry::core::NewWidget;
use masonry::imaging::Painter;
use masonry::kurbo::Size;
use masonry::peniko::{ImageAlphaType, ImageBrush, ImageData, ImageFormat};
use masonry::widgets::{
    Badge, Canvas, CanvasSizeChanged, Divider, Image, ProgressBar, Prose, TextArea,
};
use nativegui_reactive::Signal;

use crate::bridge::{self, LazyId, bind_widget};
use crate::view::{Element, IntoText, View};

/// A progress bar. `None` shows an indeterminate bar; `Some(0.0..=1.0)` the progress.
pub fn progress(value: impl Fn() -> Option<f64> + 'static) -> Element {
    let id = LazyId::new();
    let initial = bind_widget::<ProgressBar, _>(&id, value, ProgressBar::set_progress);
    let widget = NewWidget::new(ProgressBar::new(initial));
    id.set(widget.id());
    Element::new(widget)
}

/// A loading spinner.
/// It only animates while visible.
pub fn spinner() -> Element {
    Element::new(NewWidget::new(crate::widgets::SpinnerWidget::default()))
}

/// A horizontal separator line.
pub fn divider() -> Element {
    Element::new(NewWidget::new(Divider::horizontal()))
}

/// A vertical separator line.
pub fn vertical_divider() -> Element {
    Element::new(NewWidget::new(Divider::vertical()))
}

/// A small pill with text, e.g. a counter.
pub fn badge(text: impl IntoText) -> Element {
    let id = LazyId::new();
    let initial = text.into_text().bind({
        let id = id.clone();
        move |t| {
            if let Some(id) = id.get() {
                bridge::queue_edit::<Badge>(id, move |mut w| {
                    Badge::set_child(&mut w, NewWidget::new(masonry::widgets::Label::new(t)));
                });
            }
        }
    });
    let widget = NewWidget::new(Badge::with_text(initial));
    id.set(widget.id());
    Element::new(widget)
}

/// Text that can be selected and copied (but not edited).
pub fn selectable_text(text: impl IntoText) -> Element {
    let id = LazyId::new();
    let initial = text.into_text().bind({
        let id = id.clone();
        move |t| {
            if let Some(id) = id.get() {
                bridge::queue_edit::<Prose>(id, move |mut w| {
                    let mut area = Prose::text_mut(&mut w);
                    TextArea::reset_text(&mut area, &t);
                });
            }
        }
    });
    let widget = NewWidget::new(Prose::new(&initial));
    id.set(widget.id());
    Element::new(widget)
}

// --- MARK: Images

/// Decoded image pixels (RGBA8, unpremultiplied).
#[derive(Clone)]
pub struct ImageSource(ImageBrush);

impl ImageSource {
    /// Pixels in RGBA8 (4 bytes per pixel, row by row, unpremultiplied).
    pub fn from_rgba8(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        assert_eq!(
            pixels.len(),
            (width * height * 4) as usize,
            "pixel buffer has wrong size"
        );
        Self(ImageBrush::new(ImageData {
            data: masonry::peniko::Blob::new(Arc::new(pixels)),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width,
            height,
        }))
    }
}

impl PartialEq for ImageSource {
    fn eq(&self, other: &Self) -> bool {
        self.0.image.data.id() == other.0.image.data.id()
    }
}

/// An image. The source can change reactively.
pub fn image(source: impl Fn() -> ImageSource + 'static) -> ImageView {
    ImageView {
        source: Box::new(source),
        alt: None,
    }
}

/// An image; see [`image()`](crate::image()).
pub struct ImageView {
    source: Box<dyn Fn() -> ImageSource>,
    alt: Option<String>,
}

impl ImageView {
    /// Description for screen readers.
    pub fn alt(mut self, alt: impl Into<String>) -> Self {
        self.alt = Some(alt.into());
        self
    }
}

impl View for ImageView {
    fn build(self) -> Element {
        let id = LazyId::new();
        let initial = bind_widget::<Image, _>(&id, self.source, |w, s: ImageSource| {
            Image::set_image_data(w, s.0)
        });
        let mut image = Image::new(initial.0);
        image = match self.alt {
            Some(alt) => image.with_alt_text(alt),
            None => image.decorative(true),
        };
        let widget = NewWidget::new(image);
        id.set(widget.id());
        Element::new(widget)
    }
}

// --- MARK: Canvas

/// Custom drawing. `draw` re-runs when a signal it reads changes or the size changes.
///
/// ```ignore
/// canvas(move |p, size| {
///     p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), theme().accent);
/// })
/// ```
pub fn canvas(draw: impl Fn(&mut Painter<'_>, Size) + 'static) -> Element {
    let size = Signal::new(Size::ZERO);
    let widget = NewWidget::new(Canvas::default());
    let id = widget.id();
    let draw = std::rc::Rc::new(draw);
    nativegui_reactive::Effect::new(move || {
        let size = size.get();
        // Record the drawing now (tracking signals), replay it into the canvas later.
        let mut recording = masonry::imaging::record::Scene::new();
        {
            let mut painter = Painter::new(&mut recording);
            draw(&mut painter.as_dyn(), size);
        }
        bridge::queue_edit::<Canvas>(id, move |mut w| {
            Canvas::update_scene(&mut w, move |_, scene, _| {
                Painter::new(scene).replay(&recording)
            });
        });
    });
    bridge::on_typed_action::<CanvasSizeChanged>(id, move |changed| {
        size.set_if_changed(changed.size)
    });
    Element::new(widget)
}
