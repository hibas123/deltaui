//! Which part of the window differs between two frames, from their scenes.
//!
//! The GPU renderer draws a frame into a texture that keeps the last one; with the rectangles
//! that changed it draws only those (see `render::gpu`). The scenes are what is compared, not
//! the tree: whatever made a pixel different (a state, a layout shift, a scroll, an animation)
//! shows as a draw command that is not in the other frame, so nothing has to be told which
//! node changed, and a change that the tree does not know of can't be missed.
//!
//! Every draw is a cell: its payload, the clips and groups it is drawn in, and the box it
//! covers on the device. A cell of the new frame that has no equal in the old one, and one of
//! the old frame that has none in the new one, is damage (its box); so is a cell that is
//! drawn in a different order than the cells around it. What the rectangles cover is drawn
//! again from the whole scene, so a draw that is the same but lies over or under a damaged
//! one is part of the picture there.
//!
//! The boxes err on the large side (glyphs, strokes); a frame whose changes can't be bounded
//! (a mask, a filter) or that changes more than half of the window is drawn whole.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use imaging::record::{Clip, Command, Draw, Geometry, Scene};
use kurbo::{Affine, BezPath, PathEl, Rect, Shape};

/// More rectangles than this are merged (the cheapest merge first).
const MAX_RECTS: usize = 8;
/// Rectangles this close are one.
const MERGE_GAP: f64 = 12.0;
/// Changes that cover more of the window than this are drawn as a whole frame.
const MAX_SHARE: f64 = 0.5;
/// The grid over the window that many changed rectangles are gathered in, per side. No more than
/// its cells ever reach [`merge`], which compares every pair again and again: a frame that moves
/// thousands of small things (the grid behind a panned canvas) would take seconds.
const GATHER: usize = 8;

/// One draw of a scene.
struct Cell {
    /// The command (index into `Scene::commands`).
    command: usize,
    /// What it covers on the device, cut by the clips it is drawn in.
    bounds: Rect,
    /// Payload (coarsely), enclosing clips and groups, box.
    key: u64,
}

/// The cells of a scene.
struct Cells {
    cells: Vec<Cell>,
    /// A mask or a filter: the changes can't be bounded.
    unbounded: bool,
}

/// A fast hasher for what is compared here (floats' bits, small numbers): the standard one
/// (SipHash) is built against hostile input and cost a twentieth of the frame's CPU time. The
/// hash only picks candidates; equal keys are compared in full.
#[derive(Default)]
struct Fx(u64);

impl Fx {
    const K: u64 = 0xf135_7aea_2e62_a9c5;

    #[inline]
    fn add(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(Self::K);
    }
}

impl Hasher for Fx {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            self.add(u64::from_le_bytes(*w));
        }
        for b in rest {
            self.add(u64::from(*b));
        }
    }

    #[inline]
    fn write_u8(&mut self, v: u8) {
        self.add(u64::from(v));
    }

    #[inline]
    fn write_u32(&mut self, v: u32) {
        self.add(u64::from(v));
    }

    #[inline]
    fn write_u64(&mut self, v: u64) {
        self.add(v);
    }

    #[inline]
    fn write_usize(&mut self, v: usize) {
        self.add(v as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        // The last multiplication leaves the entropy in the high bits.
        self.0 ^ (self.0 >> 32)
    }
}

fn mix(h: &mut impl Hasher, v: f64) {
    h.write_u64(v.to_bits());
}

fn hash_affine(h: &mut impl Hasher, t: &Affine) {
    for c in t.as_coeffs() {
        mix(h, c);
    }
}

fn hash_path(h: &mut impl Hasher, path: &BezPath) {
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) => {
                h.write_u8(0);
                mix(h, p.x);
                mix(h, p.y);
            }
            PathEl::LineTo(p) => {
                h.write_u8(1);
                mix(h, p.x);
                mix(h, p.y);
            }
            PathEl::QuadTo(a, b) => {
                h.write_u8(2);
                for p in [a, b] {
                    mix(h, p.x);
                    mix(h, p.y);
                }
            }
            PathEl::CurveTo(a, b, c) => {
                h.write_u8(3);
                for p in [a, b, c] {
                    mix(h, p.x);
                    mix(h, p.y);
                }
            }
            PathEl::ClosePath => h.write_u8(4),
        }
    }
}

fn hash_geometry(h: &mut impl Hasher, g: &Geometry) {
    match g {
        Geometry::Rect(r) => {
            h.write_u8(0);
            for v in [r.x0, r.y0, r.x1, r.y1] {
                mix(h, v);
            }
        }
        Geometry::RoundedRect(r) => {
            h.write_u8(1);
            let b = r.rect();
            for v in [b.x0, b.y0, b.x1, b.y1] {
                mix(h, v);
            }
            let radii = r.radii();
            for v in [
                radii.top_left,
                radii.top_right,
                radii.bottom_right,
                radii.bottom_left,
            ] {
                mix(h, v);
            }
        }
        Geometry::Path(p) => {
            h.write_u8(2);
            hash_path(h, p);
        }
    }
}

fn geometry_bounds(g: &Geometry) -> Rect {
    match g {
        Geometry::Rect(r) => *r,
        Geometry::RoundedRect(r) => r.rect(),
        Geometry::Path(p) => p.bounding_box(),
    }
}

/// The box of a clip on the device.
fn clip_bounds(clip: &Clip) -> Rect {
    match clip {
        Clip::Fill {
            transform, shape, ..
        } => transform.transform_rect_bbox(geometry_bounds(shape)),
        Clip::Stroke {
            transform,
            shape,
            stroke,
        } => {
            let grow = stroke.width * stroke.miter_limit.max(2.0);
            transform.transform_rect_bbox(geometry_bounds(shape).inflate(grow, grow))
        }
    }
}

fn hash_clip(h: &mut impl Hasher, clip: &Clip) {
    match clip {
        Clip::Fill {
            transform,
            shape,
            fill_rule,
        } => {
            h.write_u8(0);
            hash_affine(h, transform);
            hash_geometry(h, shape);
            h.write_u8(*fill_rule as u8);
        }
        Clip::Stroke {
            transform,
            shape,
            stroke,
        } => {
            h.write_u8(1);
            hash_affine(h, transform);
            hash_geometry(h, shape);
            mix(h, stroke.width);
        }
    }
}

/// The box a run of glyphs covers on the device, from the box of their origins (in the run's
/// space) and the size of the font; `extra` for what widens the ink (a stroke, emboldening, a
/// transform of each glyph). A glyph reaches above its baseline (accents, tall letters), below
/// it, and the last one past its origin.
pub(crate) fn glyphs_bounds(transform: &Affine, origins: Rect, em: f64, extra: f64) -> Rect {
    let local = Rect::new(
        origins.x0 - 0.7 * em - extra,
        origins.y0 - 1.6 * em - extra,
        origins.x1 + 1.6 * em + extra,
        origins.y1 + 0.7 * em + extra,
    );
    transform.transform_rect_bbox(local)
}

/// The box a draw covers on the device, and a hash of what it is (the rest is left to `==`).
fn draw_bounds(draw: &Draw, h: &mut impl Hasher) -> Rect {
    match draw {
        Draw::Fill {
            transform, shape, ..
        } => {
            h.write_u8(0);
            hash_affine(h, transform);
            hash_geometry(h, shape);
            transform.transform_rect_bbox(geometry_bounds(shape))
        }
        Draw::Stroke {
            transform,
            stroke,
            shape,
            ..
        } => {
            h.write_u8(1);
            hash_affine(h, transform);
            hash_geometry(h, shape);
            mix(h, stroke.width);
            // Joins and caps reach this far from the outline.
            let grow = stroke.width * stroke.miter_limit.max(2.0);
            transform.transform_rect_bbox(geometry_bounds(shape).inflate(grow, grow))
        }
        Draw::GlyphRun(run) => {
            h.write_u8(2);
            hash_affine(h, &run.transform);
            h.write_u32(run.glyphs.len() as u32);
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for g in &run.glyphs {
                h.write_u32(g.id);
                h.write_u32(g.x.to_bits());
                h.write_u32(g.y.to_bits());
                let (x, y) = (f64::from(g.x), f64::from(g.y));
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
            if run.glyphs.is_empty() {
                return Rect::ZERO;
            }
            h.write_u32(run.font_size.to_bits());
            let em = f64::from(run.font_size);
            let extra = if run.glyph_transform.is_some() {
                em
            } else {
                0.0
            } + run.font_embolden.x.max(run.font_embolden.y) * em
                + match &run.style {
                    imaging::GlyphStyle::Fill => 0.0,
                    imaging::GlyphStyle::Stroke(s) => s.width * s.miter_limit.max(2.0),
                };
            glyphs_bounds(&run.transform, Rect::new(x0, y0, x1, y1), em, extra)
        }
        Draw::BlurredRoundedRect(b) => {
            h.write_u8(3);
            hash_affine(h, &b.transform);
            for v in [b.rect.x0, b.rect.y0, b.rect.x1, b.rect.y1, b.std_dev] {
                mix(h, v);
            }
            let grow = 4.0 * b.std_dev + 2.0;
            b.transform.transform_rect_bbox(b.rect.inflate(grow, grow))
        }
    }
}

fn intersect(a: Rect, b: Rect) -> Rect {
    let r = Rect::new(
        a.x0.max(b.x0),
        a.y0.max(b.y0),
        a.x1.min(b.x1),
        a.y1.min(b.y1),
    );
    if r.x1 <= r.x0 || r.y1 <= r.y0 {
        Rect::ZERO
    } else {
        r
    }
}

impl Cells {
    fn of(scene: &Scene) -> Self {
        let mut cells = Vec::with_capacity(scene.commands().len());
        let mut unbounded = false;
        // The clips and groups around the command: the box they leave, and a hash of them.
        let mut stack: Vec<(Rect, u64)> = vec![(
            Rect::new(
                f64::MIN / 4.0,
                f64::MIN / 4.0,
                f64::MAX / 4.0,
                f64::MAX / 4.0,
            ),
            0,
        )];
        for (i, command) in scene.commands().iter().enumerate() {
            match command {
                Command::PushClip(id) => {
                    let clip = scene.clip(*id);
                    let (outer, ctx) = *stack.last().unwrap();
                    let mut h = Fx::default();
                    h.write_u64(ctx);
                    hash_clip(&mut h, clip);
                    stack.push((intersect(outer, clip_bounds(clip)), h.finish()));
                }
                Command::PushGroup(id) => {
                    let group = scene.group(*id);
                    if group.mask.is_some()
                        || !group.filters.is_empty()
                        || !group.backdrop_filters.is_empty()
                    {
                        unbounded = true;
                    }
                    let (mut outer, ctx) = *stack.last().unwrap();
                    let mut h = Fx::default();
                    h.write_u64(ctx);
                    h.write_u8(9);
                    h.write_u32(group.composite.alpha.to_bits());
                    h.write(format!("{:?}", group.composite.blend).as_bytes());
                    if let Some(clip) = &group.clip {
                        hash_clip(&mut h, clip);
                        outer = intersect(outer, clip_bounds(clip));
                    }
                    stack.push((outer, h.finish()));
                }
                Command::PopClip | Command::PopGroup => {
                    if stack.len() > 1 {
                        stack.pop();
                    }
                }
                Command::PushContext(_) | Command::PopContext => {}
                Command::Draw(id) => {
                    let draw = scene.draw_op(*id);
                    let (outer, ctx) = *stack.last().unwrap();
                    let mut h = Fx::default();
                    h.write_u64(ctx);
                    let bounds = intersect(outer, draw_bounds(draw, &mut h));
                    if bounds.is_zero_area() {
                        continue; // draws nothing
                    }
                    cells.push(Cell {
                        command: i,
                        bounds,
                        key: h.finish(),
                    });
                }
            }
        }
        Self { cells, unbounded }
    }
}

/// The context a cell is drawn in must be the same one for two cells to be equal: it is in the
/// key (a hash). The payload is compared in full.
fn same(old: (&Scene, &Cell), new: (&Scene, &Cell)) -> bool {
    old.1.key == new.1.key
        && match (
            &old.0.commands()[old.1.command],
            &new.0.commands()[new.1.command],
        ) {
            (Command::Draw(a), Command::Draw(b)) => old.0.draw_op(*a) == new.0.draw_op(*b),
            _ => false,
        }
}

/// What the last frame the renderer drew looks like, to compare the next one with.
#[derive(Default)]
pub(crate) struct Previous {
    scene: Option<(Scene, Cells, (u32, u32))>,
}

impl Previous {
    /// Forgets the last frame (the target no longer holds it).
    pub(crate) fn forget(&mut self) {
        self.scene = None;
    }

    /// Compares `scene` (of a window of `size` device pixels) with the last frame and keeps it
    /// as the new last one. `Some(rects)`: only these differ (device pixels, whole numbers,
    /// maybe none); `None`: draw the whole frame.
    pub(crate) fn diff(&mut self, scene: &Scene, size: (u32, u32)) -> Option<Vec<Rect>> {
        let cells = Cells::of(scene);
        let out = match &self.scene {
            Some((old, old_cells, old_size)) if *old_size == size && !cells.unbounded => {
                compare((old, old_cells), (scene, &cells), size)
            }
            _ => None,
        };
        // The frame is kept for the next one: a copy (the host reuses its scene).
        let keep = match self.scene.take() {
            Some((mut old, ..)) => {
                old.clone_from(scene);
                old
            }
            None => scene.clone(),
        };
        self.scene = Some((keep, cells, size));
        out
    }
}

fn compare(old: (&Scene, &Cells), new: (&Scene, &Cells), size: (u32, u32)) -> Option<Vec<Rect>> {
    // Which cell of the old frame each cell of the new one is.
    let mut by_key: HashMap<u64, Vec<usize>, BuildHasherDefault<Fx>> =
        HashMap::with_capacity_and_hasher(old.1.cells.len(), BuildHasherDefault::default());
    for (i, cell) in old.1.cells.iter().enumerate() {
        by_key.entry(cell.key).or_default().push(i);
    }
    let mut used = vec![false; old.1.cells.len()];
    let mut changed: Vec<Rect> = Vec::new();
    let mut last_old = None;
    for cell in &new.1.cells {
        let found = by_key.get_mut(&cell.key).and_then(|candidates| {
            let at = candidates
                .iter()
                .position(|i| !used[*i] && same((old.0, &old.1.cells[*i]), (new.0, cell)))?;
            Some(candidates.remove(at))
        });
        match found {
            Some(i) => {
                used[i] = true;
                // Drawn before something that it was drawn after: its place in the order changed.
                if last_old.is_some_and(|last| i < last) {
                    changed.push(cell.bounds);
                    changed.push(old.1.cells[i].bounds);
                } else {
                    last_old = Some(i);
                }
            }
            None => changed.push(cell.bounds),
        }
    }
    for (cell, used) in old.1.cells.iter().zip(&used) {
        if !used {
            changed.push(cell.bounds);
        }
    }
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    let window = Rect::new(0.0, 0.0, w, h);
    let mut rects: Vec<Rect> = changed
        .into_iter()
        .map(|r| intersect(r.inflate(1.0, 1.0), window))
        .filter(|r| !r.is_zero_area())
        .map(|r| Rect::new(r.x0.floor(), r.y0.floor(), r.x1.ceil(), r.y1.ceil()))
        .collect();
    gather(&mut rects, w, h);
    merge(&mut rects);
    let area: f64 = rects.iter().map(|r| r.area()).sum();
    (area <= MAX_SHARE * w * h).then_some(rects)
}

/// If there are more rectangles than the grid has cells, joins those whose middles are in the
/// same cell of a window of `w` × `h`: one pass, and what is close stays apart from what is far.
fn gather(rects: &mut Vec<Rect>, w: f64, h: f64) {
    if rects.len() <= GATHER * GATHER {
        return;
    }
    let along = |at: f64, of: f64| ((at / of * GATHER as f64) as usize).min(GATHER - 1);
    let mut cells = [None::<Rect>; GATHER * GATHER];
    for r in rects.iter() {
        let middle = r.center();
        let cell = &mut cells[along(middle.y, h) * GATHER + along(middle.x, w)];
        *cell = Some(cell.map_or(*r, |all| all.union(*r)));
    }
    rects.clear();
    rects.extend(cells.into_iter().flatten());
}

/// Joins rectangles that touch or are close, then the ones whose union costs least, until
/// there are few.
fn merge(rects: &mut Vec<Rect>) {
    let near = |a: &Rect, b: &Rect| {
        a.x0 - MERGE_GAP < b.x1
            && b.x0 - MERGE_GAP < a.x1
            && a.y0 - MERGE_GAP < b.y1
            && b.y0 - MERGE_GAP < a.y1
    };
    'again: loop {
        for i in 0..rects.len() {
            for j in i + 1..rects.len() {
                if near(&rects[i], &rects[j]) {
                    let b = rects.swap_remove(j);
                    rects[i] = rects[i].union(b);
                    continue 'again;
                }
            }
        }
        break;
    }
    while rects.len() > MAX_RECTS {
        let mut best = (f64::MAX, 0, 1);
        for i in 0..rects.len() {
            for j in i + 1..rects.len() {
                let growth = rects[i].union(rects[j]).area() - rects[i].area() - rects[j].area();
                if growth < best.0 {
                    best = (growth, i, j);
                }
            }
        }
        let b = rects.swap_remove(best.2);
        rects[best.1] = rects[best.1].union(b);
    }
    // A union can reach what is near it now.
    let mut i = 0;
    while i < rects.len() {
        if let Some(j) = (i + 1..rects.len()).find(|j| rects[i].intersect(rects[*j]).area() > 0.0) {
            let b = rects.swap_remove(j);
            rects[i] = rects[i].union(b);
        } else {
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use imaging::Painter;
    use peniko::Color;

    fn scene(f: impl FnOnce(&mut Painter<'_, Scene>)) -> Scene {
        let mut scene = Scene::new();
        f(&mut Painter::new(&mut scene));
        scene
    }

    fn rect(x: f64, y: f64, w: f64, h: f64, color: Color) -> impl Fn(&mut Painter<'_, Scene>) {
        move |p| p.fill_rect(Rect::new(x, y, x + w, y + h), color)
    }

    #[test]
    fn the_same_frame_has_no_damage() {
        let mut prev = Previous::default();
        let draw = |p: &mut Painter<'_, Scene>| {
            rect(0.0, 0.0, 400.0, 300.0, Color::WHITE)(p);
            rect(10.0, 10.0, 50.0, 20.0, Color::BLACK)(p);
        };
        assert!(prev.diff(&scene(draw), (400, 300)).is_none(), "first frame");
        assert_eq!(prev.diff(&scene(draw), (400, 300)), Some(vec![]));
    }

    #[test]
    fn a_changed_draw_is_the_damage() {
        let mut prev = Previous::default();
        let frame = |color| {
            scene(move |p| {
                rect(0.0, 0.0, 400.0, 300.0, Color::WHITE)(p);
                rect(10.0, 10.0, 50.0, 20.0, color)(p);
                rect(300.0, 250.0, 50.0, 20.0, Color::BLACK)(p);
            })
        };
        prev.diff(&frame(Color::BLACK), (400, 300));
        let rects = prev
            .diff(&frame(Color::from_rgb8(200, 0, 0)), (400, 300))
            .unwrap();
        assert_eq!(rects.len(), 1);
        let r = rects[0];
        assert!(
            r.x0 <= 10.0 && r.y0 <= 10.0 && r.x1 >= 60.0 && r.y1 >= 30.0,
            "{r:?}"
        );
        assert!(r.x1 < 100.0 && r.y1 < 100.0, "only that draw: {r:?}");
    }

    #[test]
    fn a_moved_draw_damages_both_places_and_far_ones_stay_apart() {
        let mut prev = Previous::default();
        let frame = |x| {
            scene(move |p| {
                rect(0.0, 0.0, 800.0, 600.0, Color::WHITE)(p);
                rect(x, 10.0, 40.0, 20.0, Color::BLACK)(p);
                rect(700.0, 500.0, 40.0, 20.0, Color::BLACK)(p);
            })
        };
        prev.diff(&frame(10.0), (800, 600));
        let rects = prev.diff(&frame(300.0), (800, 600)).unwrap();
        assert_eq!(rects.len(), 2, "{rects:?}");
    }

    #[test]
    fn the_clip_a_draw_is_in_counts() {
        let mut prev = Previous::default();
        let frame = |clipped: bool| {
            scene(move |p| {
                rect(0.0, 0.0, 400.0, 300.0, Color::WHITE)(p);
                if clipped {
                    p.push_fill_clip(Rect::new(0.0, 0.0, 100.0, 100.0));
                }
                rect(0.0, 0.0, 300.0, 100.0, Color::BLACK)(p);
                if clipped {
                    p.pop_clip();
                }
            })
        };
        prev.diff(&frame(false), (400, 300));
        let rects = prev.diff(&frame(true), (400, 300)).unwrap();
        // The part of the draw that the clip now cuts off.
        assert!(rects.iter().any(|r| r.x1 >= 300.0), "{rects:?}");
    }

    #[test]
    fn a_big_change_is_a_whole_frame() {
        let mut prev = Previous::default();
        let frame = |c| scene(move |p| rect(0.0, 0.0, 400.0, 300.0, c)(p));
        prev.diff(&frame(Color::WHITE), (400, 300));
        assert!(prev.diff(&frame(Color::BLACK), (400, 300)).is_none());
    }

    /// A grid of small dots, `cols` × `rows` of them `pitch` apart from `at`.
    fn dots(at: (f64, f64), cols: u32, rows: u32, pitch: f64, color: Color) -> Scene {
        scene(move |p| {
            rect(0.0, 0.0, 1920.0, 1080.0, Color::WHITE)(p);
            for i in 0..cols {
                for j in 0..rows {
                    let x = at.0 + f64::from(i) * pitch;
                    let y = at.1 + f64::from(j) * pitch;
                    rect(x, y, 2.0, 2.0, color)(p);
                }
            }
        })
    }

    #[test]
    fn thousands_of_moved_draws_are_a_whole_frame() {
        let mut prev = Previous::default();
        let frame = |shift| dots((shift, shift), 96, 54, 20.0, Color::BLACK);
        prev.diff(&frame(0.0), (1920, 1080));
        assert!(prev.diff(&frame(7.0), (1920, 1080)).is_none());
    }

    #[test]
    fn many_changes_in_a_small_area_stay_a_partial_redraw() {
        let mut prev = Previous::default();
        let frame = |color| dots((100.0, 100.0), 60, 40, 5.0, color);
        prev.diff(&frame(Color::BLACK), (1920, 1080));
        let rects = prev
            .diff(&frame(Color::from_rgb8(200, 0, 0)), (1920, 1080))
            .unwrap();
        assert!(rects.len() <= MAX_RECTS, "{rects:?}");
        for i in 0..60 {
            for j in 0..40 {
                let (x, y) = (101.0 + f64::from(i) * 5.0, 101.0 + f64::from(j) * 5.0);
                assert!(rects.iter().any(|r| r.contains((x, y))), "{x} {y}");
            }
        }
        let area: f64 = rects.iter().map(|r| r.area()).sum();
        assert!(area < 320.0 * 220.0, "{rects:?}");
    }

    #[test]
    fn a_new_size_is_a_whole_frame() {
        let mut prev = Previous::default();
        let draw = |p: &mut Painter<'_, Scene>| rect(0.0, 0.0, 10.0, 10.0, Color::BLACK)(p);
        prev.diff(&scene(draw), (400, 300));
        assert!(prev.diff(&scene(draw), (401, 300)).is_none());
    }
}

/// How a frame is drawn: into a texture of our own that keeps the last frame (and is then
/// copied to the window), or straight into the window; and all of it, or only what changed.
pub(crate) struct Plan {
    /// Drawn into the texture of our own.
    pub(crate) in_target: bool,
    /// Only these rectangles are drawn (the texture holds the last frame); else the whole frame.
    pub(crate) rects: Option<Vec<Rect>>,
}

/// The policy of partial redraws, the same for every renderer that has them (the native window
/// and the browser): it keeps the last frame to compare with and knows whether the texture of our
/// own holds it.
#[derive(Default)]
pub(crate) struct Presenter {
    previous: Previous,
    /// The texture holds the last frame (the one `previous` is).
    target_valid: bool,
    /// Frames in a row that changed little.
    small_streak: u32,
}

impl Presenter {
    /// The texture no longer holds the last frame (a new size, a lost surface, a failed frame).
    pub(crate) fn forget(&mut self) {
        self.previous.forget();
        self.target_valid = false;
    }

    /// Decides how to draw `scene` (of `size` device pixels). `partial`: partial redraws are on.
    /// `direct`: the renderer can draw into the window's own image; without it everything is
    /// drawn into the texture of our own and copied. Call [`drawn`](Self::drawn) afterwards.
    pub(crate) fn plan(
        &mut self,
        scene: &Scene,
        size: (u32, u32),
        partial: bool,
        direct: bool,
    ) -> Plan {
        let has_target = partial || !direct;
        let rects = if partial && has_target {
            self.previous.diff(scene, size)
        } else {
            None
        };
        // Into the texture when there is no other way, or when the frames change little: only
        // those are worth the copy. A frame that changes a lot (scrolling) goes into the window
        // directly, and the texture no longer holds the last frame then.
        if rects.is_some() {
            self.small_streak += 1;
        } else {
            self.small_streak = 0;
        }
        let in_target = has_target
            && (!direct || (rects.is_some() && (self.target_valid || self.small_streak >= 2)));
        // Only a texture that holds the last frame is drawn into partly.
        let rects = rects.filter(|_| in_target && self.target_valid);
        Plan { in_target, rects }
    }

    /// The frame planned last was drawn (`ok`), into the texture or not.
    pub(crate) fn drawn(&mut self, plan: &Plan, ok: bool) {
        if ok {
            self.target_valid = plan.in_target;
        } else {
            self.forget();
        }
    }

    pub(crate) fn target_valid(&self) -> bool {
        self.target_valid
    }

    pub(crate) fn small_streak(&self) -> u32 {
        self.small_streak
    }
}
