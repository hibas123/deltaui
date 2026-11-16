//! Scroll bars: one geometry and one look for scroll areas (`scroll`, lists) and text areas, from
//! the theme's [`ScrollbarStyle`](crate::ScrollbarStyle).

use kurbo::{Affine, Rect, RoundedRect};

use crate::theme::{Theme, theme_peek};

/// The theme's scroll bar tokens, with the unset ones filled in.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    pub thumb: peniko::Color,
    pub thumb_active: peniko::Color,
    pub width: f64,
    pub margin: f64,
    pub min_thumb: f64,
    pub grab_zone: f64,
}

impl Look {
    pub(crate) fn of(t: &Theme) -> Self {
        let s = &t.scrollbar;
        Self {
            thumb: s.thumb.unwrap_or(t.text_muted.with_alpha(0.45)),
            thumb_active: s.thumb_active.unwrap_or(t.text_muted.with_alpha(0.75)),
            width: s.width.unwrap_or(4.0).max(1.0),
            margin: s.margin.unwrap_or(3.0).max(0.0),
            min_thumb: s.min_thumb.unwrap_or(24.0).max(1.0),
            grab_zone: s.grab_zone.unwrap_or(12.0).max(0.0),
        }
    }

    pub(crate) fn current() -> Self {
        theme_peek(Self::of)
    }

    /// The thumb's (start, length) along a track of `view` px whose content is `max` px longer,
    /// scrolled by `at`. `None` without anything to scroll.
    pub(crate) fn thumb_span(&self, view: f64, max: f64, at: f64) -> Option<(f64, f64)> {
        if max <= 0.5 || view <= 0.0 {
            return None;
        }
        let len = (view * view / (view + max)).clamp(self.min_thumb.min(view), view);
        let start = (view - len) * (at / max).clamp(0.0, 1.0);
        Some((start, len))
    }

    /// The scroll offset for a thumb dragged so that its start is at `pos` along the track.
    pub(crate) fn offset_for(&self, view: f64, len: f64, max: f64, pos: f64) -> f64 {
        let track = (view - len).max(1.0);
        (pos / track).clamp(0.0, 1.0) * max
    }

    /// Draws the thumb of a scroll area whose box is `area` (in the painter's coordinates after
    /// `xf`), at `start`/`len` along the vertical or horizontal axis.
    pub(crate) fn paint<S: imaging::PaintSink + ?Sized>(
        &self,
        p: &mut imaging::Painter<'_, S>,
        xf: Affine,
        area: Rect,
        vertical: bool,
        (start, len): (f64, f64),
        active: bool,
    ) {
        let far = self.margin + self.width;
        let r = if vertical {
            Rect::new(
                area.x1 - far,
                area.y0 + start,
                area.x1 - self.margin,
                area.y0 + start + len,
            )
        } else {
            Rect::new(
                area.x0 + start,
                area.y1 - far,
                area.x0 + start + len,
                area.y1 - self.margin,
            )
        };
        let color = if active {
            self.thumb_active
        } else {
            self.thumb
        };
        p.fill(RoundedRect::from_rect(r, self.width / 2.0), color)
            .transform(xf)
            .draw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> Look {
        Look::of(&Theme::dark())
    }

    #[test]
    fn the_thumb_is_proportional_and_has_a_minimum() {
        let l = look();
        assert_eq!(l.thumb_span(100.0, 0.0, 0.0), None, "nothing to scroll");
        assert_eq!(l.thumb_span(100.0, 100.0, 0.0), Some((0.0, 50.0)));
        assert_eq!(l.thumb_span(100.0, 100.0, 100.0), Some((50.0, 50.0)));
        let (_, len) = l.thumb_span(100.0, 100_000.0, 0.0).unwrap();
        assert_eq!(len, l.min_thumb);
        // A track shorter than the minimum thumb is filled by it.
        assert_eq!(l.thumb_span(10.0, 100.0, 0.0), Some((0.0, 10.0)));
    }

    #[test]
    fn dragging_the_thumb_maps_back_to_the_offset() {
        let l = look();
        let (view, max) = (100.0, 300.0);
        let (start, len) = l.thumb_span(view, max, 150.0).unwrap();
        assert!((l.offset_for(view, len, max, start) - 150.0).abs() < 1e-9);
        assert_eq!(l.offset_for(view, len, max, -50.0), 0.0);
        assert_eq!(l.offset_for(view, len, max, 1000.0), max);
    }
}
