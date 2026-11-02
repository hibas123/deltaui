#![allow(dead_code)]
use std::sync::Arc;
use masonry::kurbo::Rect as KRect;
use masonry::parley::fontique::Blob;
use masonry::parley::style::StyleProperty;
use masonry::parley::{FontContext, FontFamily, Layout, LayoutContext};
use taffy::prelude::*;
use taffy::Style;

pub enum Ctx {
    Text { text: String, layout: Option<Layout<()>> },
    /// Height depends on width (an image with an aspect ratio, a wrapping custom widget).
    Ratio(f32),
    Fixed(f32, f32),
}
pub type Tree = TaffyTree<Ctx>;

pub struct Fonts { fcx: FontContext, lcx: LayoutContext<()> }
impl Fonts {
    pub fn new() -> Self {
        let mut fcx = FontContext::new();
        fcx.collection.register_fonts(Blob::new(Arc::new(masonry::testing::ROBOTO)), None);
        Self { fcx, lcx: LayoutContext::new() }
    }
}

pub fn ttext(t: &mut Tree, s: &str) -> NodeId {
    t.new_leaf_with_context(Style::default(), Ctx::Text { text: s.into(), layout: None }).unwrap()
}
pub fn fixed(t: &mut Tree, w: f32, h: f32) -> NodeId {
    t.new_leaf_with_context(Style::default(), Ctx::Fixed(w, h)).unwrap()
}
pub fn pad(p: f32) -> taffy::Rect<LengthPercentage> {
    taffy::Rect { left: length(p), right: length(p), top: length(p), bottom: length(p) }
}
pub fn node(t: &mut Tree, style: Style, kids: &[NodeId]) -> NodeId { t.new_with_children(style, kids).unwrap() }
/// deltaui's `column`: children aligned to the start. `row`: centered.
pub fn tcol(gap: f32) -> Style {
    Style { display: Display::Flex, flex_direction: FlexDirection::Column, align_items: AlignItems::FLEX_START,
            gap: Size { width: length(0.0), height: length(gap) }, ..Default::default() }
}
pub fn trow(gap: f32) -> Style {
    Style { display: Display::Flex, flex_direction: FlexDirection::Row, align_items: AlignItems::CENTER,
            gap: Size { width: length(gap), height: length(0.0) }, ..Default::default() }
}

pub fn compute(t: &mut Tree, root: NodeId, f: &mut Fonts, w: f32, h: f32) {
    t.compute_layout_with_measure(root, Size { width: AvailableSpace::Definite(w), height: AvailableSpace::Definite(h) },
        |inputs, _id, ctx, style| {
            taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, |known, avail| {
                let max_w = known.width.or(match avail.width {
                    AvailableSpace::Definite(w) => Some(w),
                    AvailableSpace::MinContent => Some(0.0),
                    AvailableSpace::MaxContent => None,
                });
                match ctx {
                    None => Size::ZERO,
                    Some(Ctx::Fixed(w, h)) => Size { width: known.width.unwrap_or(*w), height: known.height.unwrap_or(*h) },
                    Some(Ctx::Ratio(r)) => {
                        let w = known.width.or(max_w).unwrap_or(100.0);
                        Size { width: w, height: known.height.unwrap_or(w * *r) }
                    }
                    Some(Ctx::Text { text, layout }) => {
                        if layout.is_none() {
                            let text: &str = text.as_str();
                            let mut b = f.lcx.ranged_builder(&mut f.fcx, text, 1.0, true);
                            b.push_default(StyleProperty::FontSize(15.0));
                            b.push_default(FontFamily::named("Roboto"));
                            *layout = Some(b.build(text));
                        }
                        let l = layout.as_mut().unwrap();
                        l.break_all_lines(max_w);
                        Size { width: known.width.unwrap_or(l.full_width().ceil()), height: known.height.unwrap_or(l.height().ceil()) }
                    }
                }
            })
        }).unwrap();
}

pub fn abs(t: &Tree, root: NodeId, target: NodeId) -> KRect {
    fn walk(t: &Tree, n: NodeId, target: NodeId, ox: f64, oy: f64) -> Option<KRect> {
        let l = t.layout(n).unwrap();
        let (x, y) = (ox + l.location.x as f64, oy + l.location.y as f64);
        if n == target { return Some(KRect::new(x, y, x + l.size.width as f64, y + l.size.height as f64)); }
        t.children(n).unwrap().into_iter().find_map(|c| walk(t, c, target, x, y))
    }
    walk(t, root, target, 0.0, 0.0).expect("node in tree")
}

pub fn extent(h: &deltaui::testing::Harness, id: masonry::core::WidgetId) -> KRect {
    let w = h.widget(id);
    w.ctx().window_transform().transform_rect_bbox(w.ctx().border_box())
}

/// Prints a comparison line and returns the largest deviation.
pub fn cmp(scenario: &str, label: &str, m: KRect, t: KRect) -> f64 {
    let d = [(m.x0 - t.x0), (m.y0 - t.y0), (m.width() - t.width()), (m.height() - t.height())].iter().fold(0.0f64, |a, b| a.max(b.abs()));
    let verdict = if d <= 1.0 { "ok  " } else { "DIFF" };
    println!("[{scenario}] {verdict} {label:<10} masonry ({:.0},{:.0} {:.0}x{:.0})  taffy ({:.0},{:.0} {:.0}x{:.0})",
        m.x0, m.y0, m.width(), m.height(), t.x0, t.y0, t.width(), t.height());
    d
}
