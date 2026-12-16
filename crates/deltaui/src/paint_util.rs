//! Painting helpers for boxes (shadow, background, border, accent bar, corner marks) and laid
//! out text.

use imaging::{PaintSink, Painter, record::Glyph};
use kurbo::{Affine, Join, Line, Rect, Shape, Stroke};
use parley::{Layout, PositionedLayoutItem};
use peniko::{Brush, Fill};
use smallvec::SmallVec;

use crate::layout::Length;
use crate::properties::{
    AccentBar, Background, BorderColor, BorderWidth, BoxShadow, CornerMarks, CornerRadius,
};

/// The Parley [`Brush`] used for text.
///
/// This enables updating of brush details without performing relayouts;
/// the inner values are indexes into the `brushes` argument to [`render_text()`].
///
/// [`Brush`]: parley::Brush
#[derive(Clone, PartialEq, Default, Debug)]
pub struct BrushIndex(pub usize);

/// A function that renders laid out glyphs through imaging's [`Painter`].
///
/// The `BrushIndex` values of the runs are indices into `brushes`. `hint` lines the glyphs up
/// with the device's pixel rows: vertical hinting at the size they are drawn at (window scale
/// included) and baselines on whole device pixels, for crisper body text. It is off for copies
/// offset by fractions of a pixel on purpose (soft shadows) and for text that zooms.
pub fn render_text(
    painter: &mut Painter<'_, impl PaintSink + ?Sized>,
    transform: Affine,
    layout: &Layout<BrushIndex>,
    brushes: &[Brush],
    hint: bool,
) {
    render_text_lines(painter, transform, layout, brushes, hint, None);
}

/// [`render_text`] for the lines that reach into `visible` (top and bottom, in the layout's
/// coordinates) only: a long text in a scrolled box records what can be seen.
pub(crate) fn render_text_lines(
    painter: &mut Painter<'_, impl PaintSink + ?Sized>,
    transform: Affine,
    layout: &Layout<BrushIndex>,
    brushes: &[Brush],
    hint: bool,
    visible: Option<(f32, f32)>,
) {
    for line in layout.lines() {
        if let Some((top, bottom)) = visible {
            let m = line.metrics();
            if m.block_max_coord < top {
                continue;
            }
            if m.block_min_coord > bottom {
                break; // lines go down the page
            }
        }
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let style = glyph_run.style();
            // We draw underlines under the text, then the strikethrough on top, following:
            // https://drafts.csswg.org/css-text-decor/#painting-order
            if let Some(underline) = &style.underline {
                let underline_brush = &brushes[underline.brush.0];
                let run_metrics = glyph_run.run().font_metrics();
                let offset = match underline.offset {
                    Some(offset) => offset,
                    None => run_metrics.underline_offset,
                };
                let width = match underline.size {
                    Some(size) => size,
                    None => run_metrics.underline_size,
                };
                // The `offset` is the distance from the baseline to the top of the underline
                // so we move the line down by half the width
                // Remember that we are using a y-down coordinate system
                // If there's a custom width, because this is an underline, we want the custom
                // width to go down from the default expectation
                let y = glyph_run.baseline() - offset + width / 2.;

                let line = Line::new(
                    (glyph_run.offset() as f64, y as f64),
                    ((glyph_run.offset() + glyph_run.advance()) as f64, y as f64),
                );
                painter
                    .stroke(line, &Stroke::new(width.into()), underline_brush)
                    .transform(transform)
                    .draw();
            }
            let mut x = glyph_run.offset();
            let y = glyph_run.baseline();
            let run = glyph_run.run();
            let font = run.font();
            let font_size = run.font_size();
            let synthesis = run.synthesis();
            let glyph_xform = synthesis
                .skew()
                .map(|angle| Affine::skew(angle.to_radians().tan() as f64, 0.0));
            let coords: SmallVec<[i16; 4]> = run
                .normalized_coords()
                .iter()
                .map(|c| c.to_bits())
                .collect();
            let brush = &brushes[style.brush.0];
            let glyphs: SmallVec<[Glyph; 16]> = glyph_run
                .glyphs()
                .map(|glyph| {
                    let gx = x + glyph.x;
                    let gy = y + glyph.y;
                    x += glyph.advance;
                    Glyph {
                        id: glyph.id,
                        x: gx,
                        y: gy,
                    }
                })
                .collect();
            painter
                .glyphs(font, brush)
                .pixel_snap(if hint {
                    imaging::GlyphPixelSnap::Hinted
                } else {
                    imaging::GlyphPixelSnap::None
                })
                .transform(transform)
                .glyph_transform(glyph_xform)
                .font_size(font_size)
                .normalized_coords(&coords)
                .fill_glyphs(&glyphs);

            if let Some(strikethrough) = &style.strikethrough {
                let strikethrough_brush = &brushes[strikethrough.brush.0];
                let run_metrics = glyph_run.run().font_metrics();
                let offset = match strikethrough.offset {
                    Some(offset) => offset,
                    None => run_metrics.strikethrough_offset,
                };
                let width = match strikethrough.size {
                    Some(size) => size,
                    None => run_metrics.strikethrough_size,
                };
                // The `offset` is the distance from the baseline to the *top* of the strikethrough
                // so we calculate the middle y-position of the strikethrough based on the font's
                // standard strikethrough width.
                // Remember that we are using a y-down coordinate system
                let y = glyph_run.baseline() - offset + run_metrics.strikethrough_size / 2.;

                let line = Line::new(
                    (glyph_run.offset() as f64, y as f64),
                    ((glyph_run.offset() + glyph_run.advance()) as f64, y as f64),
                );
                painter
                    .stroke(line, &Stroke::new(width.into()), strikethrough_brush)
                    .transform(transform)
                    .draw();
            }
        }
    }
}

/// Paints the widget's box shadow.
pub fn paint_box_shadow(
    painter: &mut Painter<'_>,
    border_box: Rect,
    box_shadow: &BoxShadow,
    corner_radius: &CornerRadius,
) {
    if !box_shadow.is_visible() {
        return;
    }
    let box_shadow_rect = border_box.to_rounded_rect(corner_radius.radii_inset(Length::ZERO));
    box_shadow.paint(painter, Affine::IDENTITY, box_shadow_rect);
}

/// Paints the widget's background.
pub fn paint_background(
    painter: &mut Painter<'_>,
    border_box: Rect,
    background: &Background,
    border_width: &BorderWidth,
    corner_radius: &CornerRadius,
) {
    if !background.is_visible() {
        return;
    }
    // The background is inset by the border (linebender/xilem#1592): drawing it to the outer
    // edge would need the border to be painted over it exactly.
    let bg_rect = border_width.bg_rect(border_box, corner_radius);
    let bg_brush = background.get_peniko_brush_for_rect(bg_rect.rect());
    painter.fill(bg_rect, &bg_brush).draw();
}

/// Paints the widget's border.
pub fn paint_border(
    painter: &mut Painter<'_>,
    border_box: Rect,
    border_color: &BorderColor,
    border_width: &BorderWidth,
    corner_radius: &CornerRadius,
) {
    let border_width_value = border_width.width.get();
    if border_width_value == 0. || !border_color.is_visible() {
        return;
    }
    let border_rect = border_width.border_rect(border_box, corner_radius);
    // Using Join::Miter avoids rounding corners when a widget has a wide border.
    let border_style = Stroke {
        width: border_width_value,
        join: Join::Miter,
        ..Default::default()
    };
    painter
        .stroke(border_rect, &border_style, border_color.color)
        .draw();
}

/// PATCH (deltaui): paints the accent bar along the left edge, over the border.
pub fn paint_accent_bar(
    painter: &mut Painter<'_>,
    border_box: Rect,
    accent_bar: &AccentBar,
    corner_radius: &CornerRadius,
) {
    if !accent_bar.is_visible() {
        return;
    }
    let width = accent_bar.width.get();
    let bar = Rect::new(
        border_box.x0,
        border_box.y0,
        (border_box.x0 + width).min(border_box.x1),
        border_box.y1,
    );
    // Clipped to the rounded box, so the bar follows the curve of the left corners.
    let outline = border_box.to_rounded_rect(corner_radius.radii_inset(Length::ZERO));
    painter.with_fill_clip_transformed(
        Shape::to_path(&outline, 0.1),
        Affine::IDENTITY,
        |painter| {
            painter.fill(bar, accent_bar.color).draw();
        },
    );
}

/// PATCH (deltaui): paints the bracket marks at the top left and bottom right corners.
pub fn paint_corner_marks(painter: &mut Painter<'_>, border_box: Rect, marks: &CornerMarks) {
    if !marks.is_visible() {
        return;
    }
    let t = marks.thickness.get();
    // Arms never run past the middle of a side, so small boxes keep two separate marks.
    let len = marks
        .length
        .get()
        .min(border_box.width() / 2.0)
        .min(border_box.height() / 2.0);
    let (x0, y0, x1, y1) = (border_box.x0, border_box.y0, border_box.x1, border_box.y1);
    let color = marks.color;
    for rect in [
        Rect::new(x0, y0, x0 + len, y0 + t),
        Rect::new(x0, y0, x0 + t, y0 + len),
        Rect::new(x1 - len, y1 - t, x1, y1),
        Rect::new(x1 - t, y1 - len, x1, y1),
    ] {
        painter.fill(rect, color).draw();
    }
}

/// The inside of a border with its own width per side (top, right, bottom, left): the box inset
/// by them, each corner's radius less the wider of the two sides it joins.
fn inside_sides(border_box: Rect, sides: [f64; 4], radius: &CornerRadius) -> kurbo::RoundedRect {
    let [top, right, bottom, left] = sides;
    let r = |corner: Length, a: f64, b: f64| (corner.get() - a.max(b)).max(0.0);
    Rect::new(
        border_box.x0 + left,
        border_box.y0 + top,
        (border_box.x1 - right).max(border_box.x0 + left),
        (border_box.y1 - bottom).max(border_box.y0 + top),
    )
    .to_rounded_rect(kurbo::RoundedRectRadii::new(
        r(radius.top_left, top, left),
        r(radius.top_right, top, right),
        r(radius.bottom_right, bottom, right),
        r(radius.bottom_left, bottom, left),
    ))
}

/// Paints the background inside a border with a width per side (see [`Style::border_each`](crate::Style::border_each)).
pub(crate) fn paint_background_sides(
    painter: &mut Painter<'_>,
    border_box: Rect,
    background: &Background,
    sides: [f64; 4],
    corner_radius: &CornerRadius,
) {
    if !background.is_visible() {
        return;
    }
    let inside = inside_sides(border_box, sides, corner_radius);
    let brush = background.get_peniko_brush_for_rect(inside.rect());
    painter.fill(inside, &brush).draw();
}

/// Paints a border with a width per side: the rounded box less its inside.
pub(crate) fn paint_border_sides(
    painter: &mut Painter<'_>,
    border_box: Rect,
    border_color: &BorderColor,
    sides: [f64; 4],
    corner_radius: &CornerRadius,
) {
    if sides.iter().all(|w| *w <= 0.0) || !border_color.is_visible() {
        return;
    }
    let outside = border_box.to_rounded_rect(corner_radius.radii_inset(Length::ZERO));
    let mut ring = outside.to_path(0.1);
    ring.extend(inside_sides(border_box, sides, corner_radius).to_path(0.1));
    painter
        .fill(&ring, border_color.color)
        .fill_rule(Fill::EvenOdd)
        .draw();
}
