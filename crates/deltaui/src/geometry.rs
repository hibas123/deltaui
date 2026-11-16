//! The shapes of the screen around the content: camera cutouts (holes, notches) and rounded
//! display corners, plus the layout helpers an edge-to-edge top bar needs.
//!
//! [`WindowHandle::safe_area`](crate::WindowHandle::safe_area) is a single inset. It can't say that
//! a camera sits in the *middle* of the top edge (a status line can use both sides of it) or in a
//! corner, and it says nothing about the rounded corners that clip content near them. All sizes
//! here are logical px.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! # let (y_of_the_text, width) = (20.0, 400.0);
//! use deltaui::geometry::{self, Edges};
//!
//! let cuts = geometry::top_cutouts(&geometry::cutouts(), 40.0);       // (left, right) spans
//! let radii = geometry::corner_radii();
//! let edges = Edges::new(radii, y_of_the_text);                       // room at the corners
//! let free = geometry::free_segments(width, &cuts, edges.sides(8.0, 24.0), 10.0, 52.0);
//! # }; }
//! ```
//!
//! `cutouts()` and `corner_radii()` read the system on Android 9+ / 12+ (nothing before, and on
//! the other platforms); in tests and on the desktop [`set_fake`] sets what they return.
//!
//! # Gotchas found on a device
//!
//! 1. **The reported cutout can be a loose box.** The OnePlus 9 Pro reports `Rect(0, 0 - 220,
//!    128)` for a round hole whose lens sits at the *bottom* of that box, with wide empty margins
//!    left and right; a Pixel reports a tight box. [`lens_center_y`] estimates where the lens is
//!    (a circle ending at the box's bottom when the box touches the top edge).
//! 2. **A layer next to the cutout must be pinned to the top left of the `zstack`.** `zstack`
//!    centers its children and a layer completely outside the padded area is not painted, so a
//!    bar in the safe-area strip needs `align_self(UnitPoint::TOP_LEFT)`, a height of
//!    `safe.top + bar_height` and `translate(-safe.left, -safe.top)` (the root pads its content by
//!    the safe area).

use std::cell::RefCell;

/// A rectangle in logical px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CutoutRect {
    /// Left edge.
    pub left: f64,
    /// Top edge.
    pub top: f64,
    /// Right edge.
    pub right: f64,
    /// Bottom edge.
    pub bottom: f64,
}

/// The radii of the four display corners (logical px; 0 is square).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CornerRadii {
    /// Top left.
    pub top_left: f64,
    /// Top right.
    pub top_right: f64,
    /// Bottom right.
    pub bottom_right: f64,
    /// Bottom left.
    pub bottom_left: f64,
}

thread_local! {
    static FAKE: RefCell<(Vec<CutoutRect>, CornerRadii)> = RefCell::default();
}

/// Sets what [`cutouts`] and [`corner_radii`] return where there is no system to ask (the
/// desktop, tests). On Android the real values win.
pub fn set_fake(cutouts: Vec<CutoutRect>, radii: CornerRadii) {
    FAKE.with_borrow_mut(|f| *f = (cutouts, radii));
}

/// The display cutouts in logical px (camera holes, notches, sensor housings).
pub fn cutouts() -> Vec<CutoutRect> {
    #[cfg(target_os = "android")]
    {
        use crate::android::calls::class;
        let flat = class("dev.hibas.deltaui.DeltauiGeometry")
            .call_strings("cutouts", ())
            .unwrap_or_default();
        flat.as_chunks::<4>()
            .0
            .iter()
            .filter_map(|c| {
                Some(CutoutRect {
                    left: c[0].parse().ok()?,
                    top: c[1].parse().ok()?,
                    right: c[2].parse().ok()?,
                    bottom: c[3].parse().ok()?,
                })
            })
            .collect()
    }
    #[cfg(not(target_os = "android"))]
    FAKE.with_borrow(|f| f.0.clone())
}

/// The radii of the rounded display corners in logical px (Android 12+, else 0).
pub fn corner_radii() -> CornerRadii {
    #[cfg(target_os = "android")]
    {
        use crate::android::calls::class;
        let v = class("dev.hibas.deltaui.DeltauiGeometry")
            .call_strings("corners", ())
            .unwrap_or_default();
        let at = |i: usize| v.get(i).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        CornerRadii {
            top_left: at(0),
            top_right: at(1),
            bottom_right: at(2),
            bottom_left: at(3),
        }
    }
    #[cfg(not(target_os = "android"))]
    FAKE.with_borrow(|f| f.1)
}

/// The cutouts that touch the top band (`top < band_height`), as `(left, right)`, left to right.
pub fn top_cutouts(rects: &[CutoutRect], band_height: f64) -> Vec<(f64, f64)> {
    let mut v: Vec<(f64, f64)> = rects
        .iter()
        .filter(|r| r.top < band_height && r.right > r.left)
        .map(|r| (r.left, r.right))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

/// The stretches of `[left_edge, width - right_edge]` that the `cuts` (see [`top_cutouts`])
/// leave free, with `around` px of air next to each cut, left to right, without the ones
/// narrower than `min_width`.
pub fn free_segments(
    width: f64,
    cuts: &[(f64, f64)],
    (left_edge, right_edge): (f64, f64),
    around: f64,
    min_width: f64,
) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut from = left_edge;
    for &(l, r) in cuts {
        out.push((from, l - around));
        from = from.max(r + around);
    }
    out.push((from, width - right_edge));
    out.retain(|(a, b)| b - a >= min_width);
    out
}

/// How far a corner of `radius` rounds into the screen at `y` from the top (same unit).
pub fn corner_inset(radius: f64, y: f64) -> f64 {
    if radius <= 0.0 || y >= radius {
        return 0.0;
    }
    let dy = radius - y.max(0.0);
    radius - (radius * radius - dy * dy).sqrt()
}

/// How much of a loose cutout box's height the lens takes (see [`lens_center_y`]).
const LENS_OF_BOX: f64 = 0.70;

/// The vertical middle of the lens in the cutout box `rect`: the line a status text sits on, so
/// it lines up with the camera.
///
/// Some phones (OnePlus) report a loose box starting at the screen's top edge while the lens
/// sits at the box's bottom; for such a box the lens is taken as a circle ending at the box's
/// bottom, with 70% of its height. A box floating below the edge (Pixel) hugs the lens, so its
/// middle is used.
pub fn lens_center_y(rect: &CutoutRect) -> f64 {
    if rect.top <= 0.5 {
        rect.bottom - (rect.bottom - rect.top) * LENS_OF_BOX / 2.0
    } else {
        (rect.top + rect.bottom) / 2.0
    }
}

/// [`lens_center_y`] averaged over the cutouts in the top band, or `band_height / 2` without one.
pub fn top_center_y(rects: &[CutoutRect], band_height: f64) -> f64 {
    let mids: Vec<f64> = rects
        .iter()
        .filter(|r| r.top < band_height && r.right > r.left)
        .map(lens_center_y)
        .collect();
    if mids.is_empty() {
        band_height / 2.0
    } else {
        mids.iter().sum::<f64>() / mids.len() as f64
    }
}

/// The room a rounded corner takes at the height of some content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edges {
    /// What the top left corner takes at that height.
    pub left: f64,
    /// What the top right corner takes at that height.
    pub right: f64,
}

impl Edges {
    /// The inset of the top corners of `radii` at the height `y` (logical px from the top), the
    /// top of the content that must stay clear of the curve.
    pub fn new(radii: CornerRadii, y: f64) -> Self {
        Self {
            left: corner_inset(radii.top_left, y),
            right: corner_inset(radii.top_right, y),
        }
    }

    /// The free room at the left and right edge for content that wants at least `margin_left`
    /// and `margin_right`, and `air` px of clearance from the curve.
    pub fn sides(self, air: f64, margin: f64) -> (f64, f64) {
        (margin.max(self.left + air), margin.max(self.right + air))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: f64, top: f64, right: f64, bottom: f64) -> CutoutRect {
        CutoutRect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn corner_inset_follows_the_circle() {
        assert!((corner_inset(40.0, 8.0) - 16.0).abs() < 1e-9);
        assert_eq!(corner_inset(40.0, 40.0), 0.0);
        assert_eq!(corner_inset(0.0, 5.0), 0.0);
        assert!((corner_inset(40.0, 0.0) - 40.0).abs() < 1e-9);
    }

    #[test]
    fn free_segments_leave_room_around_the_cutouts() {
        // A camera in the middle of a 400 px bar.
        let segs = free_segments(400.0, &[(180.0, 220.0)], (10.0, 20.0), 10.0, 50.0);
        assert_eq!(segs, vec![(10.0, 170.0), (230.0, 380.0)]);
        // A camera in the corner leaves one side; narrow remainders are dropped.
        let segs = free_segments(400.0, &[(0.0, 30.0)], (10.0, 20.0), 10.0, 50.0);
        assert_eq!(segs, vec![(40.0, 380.0)]);
        // No cutout: the whole bar.
        assert_eq!(
            free_segments(400.0, &[], (10.0, 20.0), 10.0, 50.0),
            vec![(10.0, 380.0)]
        );
    }

    #[test]
    fn top_cutouts_keep_those_in_the_band_in_order() {
        let rects = [
            rect(300.0, 0.0, 340.0, 30.0),
            rect(10.0, 0.0, 50.0, 30.0),
            rect(0.0, 500.0, 5.0, 520.0),
        ];
        assert_eq!(
            top_cutouts(&rects, 40.0),
            vec![(10.0, 50.0), (300.0, 340.0)]
        );
    }

    #[test]
    fn the_lens_of_a_loose_box_sits_low() {
        // A box from the top edge (OnePlus): the lens is the lower 70%.
        assert!((lens_center_y(&rect(0.0, 0.0, 110.0, 64.0)) - 41.6).abs() < 1e-9);
        // A box below the edge (Pixel) is the lens: its middle.
        assert!((lens_center_y(&rect(0.0, 10.0, 20.0, 30.0)) - 20.0).abs() < 1e-9);
        assert_eq!(top_center_y(&[], 40.0), 20.0);
    }

    #[test]
    fn edges_take_the_corner_or_the_margin() {
        let radii = CornerRadii {
            top_left: 40.0,
            top_right: 0.0,
            ..CornerRadii::default()
        };
        let (l, r) = Edges::new(radii, 8.0).sides(12.0, 16.0);
        assert!((l - 28.0).abs() < 1e-9);
        assert_eq!(r, 16.0);
    }

    #[test]
    fn fakes_are_what_the_desktop_reports() {
        set_fake(
            vec![rect(1.0, 2.0, 3.0, 4.0)],
            CornerRadii {
                top_left: 5.0,
                ..Default::default()
            },
        );
        #[cfg(not(target_os = "android"))]
        {
            assert_eq!(cutouts().len(), 1);
            assert_eq!(corner_radii().top_left, 5.0);
        }
        set_fake(Vec::new(), CornerRadii::default());
    }
}
