//! PDF files: [`PdfDocument`], [`pdf_view`] and [`pdf_page`]. The pages are drawn by `hayro`.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use deltaui_reactive::IntoReactive;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use kurbo::{Affine, Rect, Size};

use crate::tree::{PaintState, with_tree};
use crate::view::{Element, View};
use crate::widgets::controls::custom_leaf;
use crate::widgets::display::{ImageSource, MAX_IMAGE_SIDE};
use crate::{container, scroll, virtual_list};

/// Logical pixels per PDF point (1/72 inch): a page is as large as on paper at 96 dpi.
const PX_PER_PT: f32 = 96.0 / 72.0;

/// The most pixels one page is drawn with (16 MB), however far it is zoomed in.
const MAX_PIXELS: f32 = 4.0 * 1024.0 * 1024.0;

/// Why a file cannot be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfError {
    /// The file is encrypted and needs a password, or the password is wrong.
    Password,
    /// Not a PDF file, or one too broken to be read.
    Invalid,
}

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Password => "the PDF needs a password",
            Self::Invalid => "not a readable PDF",
        })
    }
}

impl std::error::Error for PdfError {}

/// An opened PDF file, for [`pdf_view`] and [`pdf_page`]. Clones share the file.
///
/// Pages are drawn on the UI thread when they come into view: a few milliseconds for a page of
/// text, longer for large scans.
#[derive(Clone)]
pub struct PdfDocument(Rc<Pdf>);

impl PdfDocument {
    /// Reads the bytes of a PDF file.
    pub fn open(data: impl Into<Vec<u8>>) -> Result<Self, PdfError> {
        Self::load(|| Pdf::new(data.into()))
    }

    /// Reads an encrypted PDF file.
    pub fn open_with_password(data: impl Into<Vec<u8>>, password: &str) -> Result<Self, PdfError> {
        Self::load(|| Pdf::new_with_password(data.into(), password))
    }

    // Files come from anywhere: a panic of the parser must not end the app (where panics
    // unwind, so not on the web).
    fn load(read: impl FnOnce() -> Result<Pdf, LoadPdfError>) -> Result<Self, PdfError> {
        match catch_unwind(AssertUnwindSafe(read)) {
            Ok(Ok(pdf)) if !pdf.pages().is_empty() => Ok(Self(Rc::new(pdf))),
            Ok(Err(LoadPdfError::Decryption(_))) => Err(PdfError::Password),
            _ => Err(PdfError::Invalid),
        }
    }

    /// The number of pages, at least one.
    pub fn page_count(&self) -> usize {
        self.0.pages().len()
    }

    /// Width and height of a page in PDF points (1/72 inch), turned as it is shown.
    pub fn page_size(&self, page: usize) -> Option<(f32, f32)> {
        let (w, h) = self.0.pages().get(page)?.render_dimensions();
        let ok = |v: f32| v.is_finite() && v >= 1.0;
        // A page without a usable size is shown like A4.
        Some(if ok(w) && ok(h) {
            (w, h)
        } else {
            (595.0, 842.0)
        })
    }

    /// Draws a page `width` pixels wide, on white. `None` if there is no such page or it cannot
    /// be drawn. A page that would get too large for an image is drawn smaller.
    pub fn render_page(&self, page: usize, width: u32) -> Option<ImageSource> {
        let (w, h) = self.page_size(page)?;
        let side = MAX_IMAGE_SIDE as f32;
        let scale = (width.max(1) as f32 / w)
            .min(side / w.max(h))
            .min((MAX_PIXELS / (w * h)).sqrt());
        let page = self.0.pages().get(page)?;
        catch_unwind(AssertUnwindSafe(|| {
            let pixmap = hayro::render(
                page,
                &RenderCache::new(),
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
            // Opaque everywhere (the background), so premultiplied is the same as not.
            ImageSource::try_from_rgba8(width, height, pixmap.data_as_u8_slice().to_vec()).ok()
        }))
        .ok()?
    }
}

/// One page of a PDF file, as wide as there is room but not wider than on paper (see
/// [`fill_width`](PdfPageView::fill_width)). `page` counts from 0.
///
/// ```no_run
/// # use deltaui::prelude::*;
/// # fn main() { let _ = {
/// # let bytes: Vec<u8> = Vec::new();
/// let pdf = PdfDocument::open(bytes).unwrap();
/// pdf_page(&pdf, 0)
/// # }; }
/// ```
pub fn pdf_page(document: &PdfDocument, page: usize) -> PdfPageView {
    let document = document.clone();
    PdfPageView {
        mods: Default::default(),
        document,
        page,
        fill: false,
        label: None,
    }
}

/// What [`pdf_page`] returns.
pub struct PdfPageView {
    document: PdfDocument,
    page: usize,
    fill: bool,
    label: Option<String>,
    mods: crate::view::Mods,
}

impl PdfPageView {
    /// As wide as there is room, also wider than on paper.
    pub fn fill_width(mut self) -> Self {
        self.fill = true;
        self
    }

    /// Description for screen readers.
    pub fn alt(mut self, alt: impl Into<String>) -> Self {
        self.label = Some(alt.into());
        self
    }
}

crate::view::modifiers!(widget PdfPageView);

impl crate::view::Widget for PdfPageView {
    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }

    fn build_node(self) -> Element {
        let Self {
            document,
            page,
            fill,
            label,
            ..
        } = self;
        let (w, h) = document.page_size(page).unwrap_or((0.0, 0.0));
        let natural = (w * PX_PER_PT, h * PX_PER_PT);
        // The page as drawn last, and for which width in pixels.
        let drawn = RefCell::new(None::<(u32, Option<ImageSource>)>);
        let id = custom_leaf(
            Some(Rc::new(move |max_w: Option<f32>| match max_w {
                Some(max) if natural.0 > 0.0 && (fill || natural.0 > max) => {
                    (max, natural.1 * max / natural.0)
                }
                _ => natural,
            })),
            false,
            move |p, size: Size, state: PaintState| {
                let wanted = (size.width * state.scale).round().max(1.0) as u32;
                let mut drawn = drawn.borrow_mut();
                if drawn.as_ref().is_none_or(|(width, _)| *width != wanted) {
                    *drawn = Some((wanted, document.render_page(page, wanted)));
                }
                let content = Rect::from_origin_size((0.0, 0.0), size);
                p.fill_rect(content, peniko::Color::WHITE);
                if let Some((_, Some(image))) = drawn.as_ref() {
                    let (iw, ih) = image.size();
                    let transform = Affine::scale_non_uniform(
                        size.width / f64::from(iw),
                        size.height / f64::from(ih),
                    );
                    p.draw_image(image.brush(), transform);
                }
            },
        );
        with_tree(|t| {
            t.set_role(id, accesskit::Role::Image);
            if let Some(label) = &label {
                t.set_label(id, Some(Rc::from(label.as_str())));
            }
        });
        Element::new(id)
    }
}

/// All pages of a PDF file below each other, to scroll through. Only the pages in view are
/// drawn and kept, so long documents cost no more than short ones. It takes the height it is
/// given.
///
/// ```no_run
/// # use deltaui::prelude::*;
/// # fn main() { let _ = {
/// # let bytes: Vec<u8> = Vec::new();
/// let zoom = signal(1.0);
/// pdf_view(&PdfDocument::open(bytes).unwrap()).zoom(zoom).flex(1.0)
/// # }; }
/// ```
pub fn pdf_view(document: &PdfDocument) -> PdfView {
    PdfView {
        mods: Default::default(),
        document: document.clone(),
        zoom: Box::new(|| 1.0),
    }
}

/// What [`pdf_view`] returns.
pub struct PdfView {
    document: PdfDocument,
    zoom: Box<dyn Fn() -> f64>,
    mods: crate::view::Mods,
}

impl PdfView {
    /// How wide the pages are: 1 is as wide as the view, 2 twice as wide (to be scrolled
    /// sideways). From 0.25 to 6.
    pub fn zoom(mut self, zoom: impl IntoReactive<f64> + 'static) -> Self {
        self.zoom = zoom.into_reactive().into_fn();
        self
    }
}

crate::view::modifiers!(widget PdfView);

impl crate::view::Widget for PdfView {
    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }

    fn build_node(self) -> Element {
        let Self { document, zoom, .. } = self;
        let pages = document.page_count();
        let list = virtual_list(pages, move |i| {
            container(
                pdf_page(&document, i)
                    .fill_width()
                    .alt(format!("{}/{pages}", i + 1)),
            )
            .style(|s| s.fill_width().padding_xy(0.0, 5.0))
        })
        .style(move |s| s.width_ratio(zoom().clamp(0.25, 6.0)));
        scroll(list).horizontal().build()
    }
}
