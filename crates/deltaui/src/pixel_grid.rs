//! The device-pixel grid. Layout works in whole logical pixels, the renderer in device pixels,
//! and the two only line up at some scales and positions. Everything that depends on that
//! (cached tiles, rectangular clips, scrolling) asks the same questions here, so they agree on
//! what "on a device pixel" means.

use kurbo::Affine;

/// Products of a logical size and a scale are off a whole number by rounding error, not by
/// design: this much counts as on the grid.
const TOLERANCE: f64 = 1e-6;

/// `value` as a whole number of device pixels, if it is one (within rounding error).
pub(crate) fn whole(value: f64) -> Option<f64> {
    let rounded = value.round();
    ((value - rounded).abs() <= TOLERANCE).then_some(rounded)
}

/// A logical `value` moved to the nearest device pixel at `scale`.
pub(crate) fn snap(value: f64, scale: f64) -> f64 {
    (value * scale).round() / scale
}

/// The scale of a transform that only scales (and moves): the case where logical positions have
/// a fixed relation to device pixels. Rotations, skews, flips and mirrored axes have none.
pub(crate) fn uniform_scale(transform: Affine) -> Option<f64> {
    let [a, b, c, d, _, _] = transform.as_coeffs();
    (b == 0.0 && c == 0.0 && a > 0.0 && a.is_finite() && (a - d).abs() <= a * 1e-9).then_some(a)
}

/// A scroll offset as drawn: on a whole device pixel, so that scrolled content keeps its
/// relation to the grid (crisp text, reusable cached tiles). The stored offset stays exact, a
/// fling keeps its sub-pixel progress and input is not affected.
pub(crate) fn scroll_offset(offset: (f64, f64), transform: Affine) -> (f64, f64) {
    match uniform_scale(transform) {
        Some(scale) if offset != (0.0, 0.0) => (snap(offset.0, scale), snap(offset.1, scale)),
        _ => offset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_tolerate_rounding_error_only() {
        assert_eq!(whole(105.0), Some(105.0));
        assert_eq!(whole(40.0 * 2.625 + 1e-12), Some(105.0));
        assert_eq!(whole(107.625), None);
        assert_eq!(whole(0.5), None);
        assert_eq!(whole(f64::NAN), None);
    }

    #[test]
    fn scroll_offsets_land_on_device_pixels() {
        let (x, y) = scroll_offset((0.0, 13.3), Affine::scale(2.0));
        assert_eq!((x, y), (0.0, 13.5));
        assert_eq!(scroll_offset((0.0, 13.3), Affine::scale(1.0)).1, 13.0);
        assert_eq!(
            scroll_offset((0.0, -4.4), Affine::scale(2.625)).1 * 2.625,
            -12.0
        );
        assert!(whole(scroll_offset((0.0, 91.17), Affine::scale(2.625)).1 * 2.625).is_some());
    }

    #[test]
    fn rotated_or_mirrored_transforms_leave_the_offset_alone() {
        let offset = (0.3, 13.3);
        assert_eq!(scroll_offset(offset, Affine::rotate(0.3)), offset);
        assert_eq!(
            scroll_offset(offset, Affine::scale_non_uniform(2.0, 3.0)),
            offset
        );
        assert_eq!(
            scroll_offset(offset, Affine::scale_non_uniform(2.0, -2.0)),
            offset
        );
        assert_eq!(
            uniform_scale(Affine::scale(2.0) * Affine::translate((0.3, 0.7))),
            Some(2.0)
        );
    }
}
