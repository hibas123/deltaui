//! Painting: each node draws itself into a cached scene; the window scene is those scenes
//! appended with the right translation. Off-screen nodes are skipped.

use crate::paint_util::{
    paint_accent_bar, paint_background, paint_background_sides, paint_border, paint_border_sides,
    paint_box_shadow, paint_corner_marks, render_text,
};
use imaging::Painter;
use imaging::record::Scene;
use kurbo::{Affine, Rect, Size as KSize, Vec2};
use peniko::{Brush, Color};
use taffy::prelude::*;

use crate::raster_cache::{Capture, TilePass};
use crate::style::{Style, Variant};
use crate::tree::*;

const VARIANT_ORDER: [Variant; 4] = [
    Variant::Hovered,
    Variant::Focused,
    Variant::Pressed,
    Variant::Disabled,
];

/// Moves a custom drawing's origin to the nearest whole device pixel, so that the edges it puts
/// on device pixels with [`PaintState::scale`] land there. Layout rounds to whole logical pixels,
/// which are half a device pixel off at a scale of 1.5: two backgrounds that meet there each
/// cover half of the pixel row between them, and the window shows through as a dark line.
/// Rotated or skewed drawings stay where they are.
fn on_device_pixel(at: Affine) -> Affine {
    let [a, b, c, d, x, y] = at.as_coeffs();
    if b != 0.0 || c != 0.0 {
        return at;
    }
    // Halves go up whatever the sign: a tile holds the content shifted by whole pixels, and
    // `round` (away from zero) would round a half the other way once the shift made it negative.
    Affine::new([a, b, c, d, (x + 0.5).floor(), (y + 0.5).floor()])
}

fn layout_rect(origin: Vec2, l: &taffy::Layout) -> Rect {
    Rect::from_origin_size(
        (
            origin.x + l.location.x as f64,
            origin.y + l.location.y as f64,
        ),
        (l.size.width as f64, l.size.height as f64),
    )
}

impl Tree {
    /// The style of a node with the variants of its current state laid over it.
    pub(crate) fn resolved_style(&self, id: NodeId) -> Style {
        let n = self.node(id);
        if n.style.variants.is_empty() {
            return Style::clone(&n.style);
        }
        let disabled = self.is_disabled(id);
        let mut s = Style::clone(&n.style);
        s.variants.clear();
        for v in VARIANT_ORDER {
            if v.active_in(n, disabled)
                && let Some((_, over)) = n.style.variants.iter().find(|(x, _)| *x == v)
            {
                s = s.merged(over);
            }
        }
        s
    }

    /// The opacity and transform (about the center of `rect`, in the space `rect` is in) of a
    /// node, if it has any.
    fn layer_of(&self, id: NodeId, rect: Rect) -> (f32, Option<Affine>) {
        let n = self.node(id);
        if n.motion.is_some() {
            let style = self.displayed_style(id);
            return (style.opacity.unwrap_or(1.0), style.layer_transform(rect));
        }
        let layered = n.style.has_layer() || n.style.variants.iter().any(|(_, s)| s.has_layer());
        if !layered {
            return (1.0, None);
        }
        let style = self.resolved_style(id);
        (style.opacity.unwrap_or(1.0), style.layer_transform(rect))
    }

    /// The transform a node's `translate`, `scale` and `rotate` give it, if any.
    pub(crate) fn layer_transform_of(&self, id: NodeId, rect: Rect) -> Option<Affine> {
        self.layer_of(id, rect).1
    }

    /// The text color a node inherits: the closest ancestor (or the node itself) that sets one.
    pub fn inherited_color(&self, id: NodeId) -> Color {
        let mut cur = Some(id);
        while let Some(i) = cur {
            let n = self.node(i);
            let mut color = n.style.color.map(|c| c.color);
            if n.motion.is_some() {
                color = self.displayed_style(i).color.map(|c| c.color);
            } else if !n.style.variants.is_empty() {
                let disabled = self.is_disabled(i);
                for v in VARIANT_ORDER {
                    if v.active_in(n, disabled)
                        && let Some(c) = n
                            .style
                            .variants
                            .iter()
                            .find(|(x, _)| *x == v)
                            .and_then(|(_, s)| s.color)
                    {
                        color = Some(c.color);
                    }
                }
            }
            if let Some(c) = color {
                return c;
            }
            cur = n.parent;
        }
        if self.is_disabled(id) {
            return self.disabled_text_color;
        }
        self.text_color
    }

    /// Lays out (if needed) and paints the window into a scene in logical pixels.
    pub fn frame(&mut self, win: WinId) -> Scene {
        let mut out = Scene::new();
        self.frame_into(win, 1.0, &mut out);
        out
    }

    /// Lays out (if needed) and paints the window into `out`, scaled by `scale` (to physical
    /// pixels). `out` is cleared first and keeps its buffers: a host that passes the same scene
    /// every frame allocates nothing for it once it has grown.
    pub fn frame_into(&mut self, win: WinId, scale: f64, out: &mut Scene) {
        self.step_motion();
        self.layout(win);
        self.raster_cache.begin_frame(win);
        self.scroll_layers.begin_frame(win);
        out.clear();
        #[cfg(feature = "debug-overlay")]
        crate::debug::begin_frame();
        let (w, h) = self.win(win).size;
        let bg = self.win(win).background;
        let xf = Affine::scale(scale);
        Painter::new(&mut *out)
            .fill_rect(Rect::new(0.0, 0.0, w as f64 * scale, h as f64 * scale), bg);
        let clip = Rect::new(0.0, 0.0, w as f64, h as f64);
        let root = self.win(win).root;
        self.paint(root, Vec2::ZERO, (0.0, 0.0), clip, xf, out);
        self.paint_ghosts(win, false, out);
        for i in 0..self.win(win).layers.len() {
            let l = &self.win(win).layers[i];
            let (root, pos) = (l.root, l.pos);
            self.paint(
                root,
                Vec2::new(pos.0 as f64, pos.1 as f64),
                (0.0, 0.0),
                clip,
                xf,
                out,
            );
        }
        self.paint_ghosts(win, true, out);
        self.raster_cache.finish_frame(win);
        #[cfg(feature = "debug-overlay")]
        if crate::debug::on() {
            self.paint_debug_overlay(win, scale, out);
        }
        #[cfg(feature = "devtools")]
        if crate::devtools::highlights() {
            self.paint_devtools(win, scale, out);
        }
    }

    /// Paints `id` and below. `xf` is the transform of the ancestors (identity for most trees);
    /// positions and `clip` are the untransformed layout ones. `at`: where the parent sits,
    /// unrounded, from the layout root (see `Tree::rounded_at`).
    pub(crate) fn paint(
        &mut self,
        id: NodeId,
        origin: Vec2,
        at: (f64, f64),
        clip: Rect,
        xf: Affine,
        out: &mut Scene,
    ) {
        self.paint_node(id, origin, at, clip, xf, out, None);
    }

    #[allow(clippy::too_many_arguments)] // A tile shares the normal painting path and geometry.
    pub(crate) fn paint_node(
        &mut self,
        id: NodeId,
        origin: Vec2,
        at: (f64, f64),
        clip: Rect,
        xf: Affine,
        out: &mut Scene,
        tile: Option<TilePass<'_>>,
    ) {
        let n = self.node(id);
        if !n.shown || tile.is_some_and(|tile| tile.rejected.get()) {
            return;
        }
        // Drawn live above the tiles of the scroll area being painted for.
        if let Some(area) = self.scroll_layers.skip_hot
            && self.scroll_layers.is_hot(area, id)
        {
            return;
        }
        // Off screen with everything below: decided on the unrounded box (a pixel to spare),
        // before rounding, since most nodes of a long list end here.
        if !n.ink_below && !n.style.draws_outside() {
            let u = self.taffy.unrounded_layout(id);
            let (x, y) = (
                origin.x + u.location.x as f64,
                origin.y + u.location.y as f64,
            );
            let o = u.scrollable_overflow_rect;
            let (bx, by) = (x + u.border.left as f64, y + u.border.top as f64);
            let reach = Rect::new(x, y, x + u.size.width as f64, y + u.size.height as f64)
                .union(Rect::new(
                    bx + o.left() as f64,
                    by + o.top() as f64,
                    bx + o.right() as f64,
                    by + o.bottom() as f64,
                ))
                .inflate(1.0, 1.0);
            if !(reach.x1 > clip.x0
                && reach.x0 < clip.x1
                && reach.y1 > clip.y0
                && reach.y0 < clip.y1)
            {
                if tile.is_none()
                    && n.cache_raster
                    && self
                        .raster_cache
                        .band
                        .is_some_and(|band| reach.overlaps(band))
                {
                    let l = self.rounded_at(id, at);
                    let bounds = layout_rect(origin, &l);
                    self.prepare_offscreen_section(id, origin, at, bounds, clip, xf);
                }
                self.stats.culled += 1;
                return;
            }
        }
        if let Some(tile) = tile {
            // A snapshot must not start or progress the subtree's motion.
            if n.motion.is_some() || n.style.exit.is_some() {
                tile.rejected.set(true);
                return;
            }
        } else if n.style.exit.is_some() {
            self.note_place(
                id,
                crate::motion::Place {
                    origin,
                    at,
                    clip,
                    xf,
                },
            );
        }
        let l = self.rounded_at(id, at);
        let abs = layout_rect(origin, &l);
        if let Some(tile) = tile
            && let Some(live_clip) = tile.live_clip
            && !self.node(id).painted
            && (!abs.intersect(live_clip).is_zero_area()
                || self.node(id).ink_below
                || self.node(id).style.draws_outside()
                || xf != Affine::scale(tile.scale))
        {
            // Nodes coming into view still get their first live paint. Unpainted siblings
            // beyond the viewport can be part of the snapshot without delaying its use.
            tile.rejected.set(true);
            return;
        }
        #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
        let mut fractional_quad = None;
        #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
        let mut quad_source =
            (tile.is_none() && self.node(id).cache_raster && self.raster_cache.collect_fractional)
                .then(|| {
                    (
                        out.commands().len(),
                        crate::render::QuadFallback::LiveSection,
                    )
                });

        if tile.is_none() && self.node(id).cache_raster {
            if abs.intersect(clip).is_zero_area() {
                self.prepare_offscreen_section(id, origin, at, abs, clip, xf);
            } else if let Some(capture) = Capture::new(self, id, origin, at, abs, clip, xf) {
                #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
                if let Some((_, kind)) = &mut quad_source
                    && !self.raster_cache.has_snapshot(capture)
                {
                    *kind = crate::render::QuadFallback::MissingSnapshot;
                }
                if capture.pixel_aligned() {
                    if self.paint_cached_section(capture, out) {
                        #[cfg(all(
                            target_arch = "wasm32",
                            feature = "web-gpu",
                            feature = "bench-raster"
                        ))]
                        if let Some((start, kind)) = quad_source {
                            self.raster_cache.source(start..out.commands().len(), kind);
                        }
                        return;
                    }
                } else {
                    self.raster_cache.counts.unaligned += 1;
                    #[cfg(all(
                        target_arch = "wasm32",
                        feature = "web-gpu",
                        feature = "bench-raster"
                    ))]
                    if self.raster_cache.paint_fractional_images
                        && self.paint_fractional_section(capture, out)
                    {
                        return;
                    }
                    #[cfg(all(
                        target_arch = "wasm32",
                        feature = "web-gpu",
                        feature = "bench-raster"
                    ))]
                    if self.raster_cache.collect_fractional {
                        fractional_quad = self.fractional_quad(capture, out.commands().len());
                    }
                    self.raster_cache.prepare(capture, None);
                }
            } else {
                self.raster_cache.counts.rejected += 1;
            }
        }
        let at = self.unrounded_below(at, id);
        let (opacity, own) = self.layer_of(id, abs);
        // A transformed subtree moves away from the layout positions: no culling in it.
        let (xf, clip) = match own {
            Some(own) => (xf * own, Rect::new(-1e9, -1e9, 1e9, 1e9)),
            None => (xf, clip),
        };
        let transformed = xf != Affine::IDENTITY;
        let glow =
            if self.node(id).style.shadow.is_some() || self.node(id).style.text_shadow.is_some() {
                60.0
            } else {
                0.0
            };
        let visible = abs.x1 + glow > clip.x0
            && abs.x0 - glow < clip.x1
            && abs.y1 + glow > clip.y0
            && abs.y0 - glow < clip.y1;
        let clips = self.node(id).clip;
        if !visible {
            self.stats.culled += 1;
            if clips {
                return; // the children are inside this box, so they are outside the clip as well
            }
            // The children may overflow this box: Taffy's overflow rectangle holds them (from
            // the padding box's corner), unless something below draws outside its own box.
            if !self.node(id).ink_below {
                let o = l.scrollable_overflow_rect;
                let (x, y) = (abs.x0 + l.border.left as f64, abs.y0 + l.border.top as f64);
                let below = Rect::new(
                    x + o.left() as f64,
                    y + o.top() as f64,
                    x + o.right() as f64,
                    y + o.bottom() as f64,
                );
                if !(below.x1 > clip.x0
                    && below.x0 < clip.x1
                    && below.y1 > clip.y0
                    && below.y0 < clip.y1)
                {
                    return;
                }
            }
        }
        let layered = opacity < 1.0;
        if layered {
            Painter::new(&mut *out).push_group(
                imaging::GroupRef::new()
                    .with_composite(imaging::Composite::new(Default::default(), opacity)),
            );
        }
        let child_clip = if clips {
            if transformed {
                Painter::new(&mut *out).push_fill_clip_transformed(abs, xf);
            } else {
                Painter::new(&mut *out).push_fill_clip(abs);
            }
            Rect::new(
                abs.x0.max(clip.x0),
                abs.y0.max(clip.y0),
                abs.x1.min(clip.x1),
                abs.y1.min(clip.y1),
            )
        } else {
            clip
        };
        if visible {
            let mut at = xf * Affine::translate((abs.x0, abs.y0));
            match self.taffy.get_node_context(id) {
                Some(Ctx::Frozen(scene)) => out.append_transformed(scene, on_device_pixel(at)),
                ctx => {
                    if matches!(ctx, Some(Ctx::Custom(_))) {
                        at = on_device_pixel(at);
                    }
                    self.ensure_scene(id, &l);
                    if let Some(scene) = &self.node(id).scene {
                        out.append_transformed(&scene.0, at);
                    }
                }
            }
            self.stats.scene_appends += 1;
            #[cfg(feature = "debug-overlay")]
            if crate::debug::on() {
                crate::debug::note_box(id, abs, xf);
            }
        }
        if tile.is_none() {
            self.after_paint_motion(id);
        }
        let scroll = self.node(id).scroll;
        // Scrolled content moves in whole device pixels, whatever the fling's sub-pixel progress.
        let (drawn_x, drawn_y) = crate::pixel_grid::scroll_offset(scroll, xf);
        let child_origin = Vec2::new(abs.x0 - drawn_x, abs.y0 - drawn_y);
        let scroll_area = clips && visible && self.is_scroll_area(id);
        let outer_band = self.raster_cache.band;
        if tile.is_none() && self.raster_cache.sections != 0 {
            self.raster_cache.band = if scroll_area && let Some(win) = self.window_of(id) {
                let viewport = child_clip;
                let extent = Vec2::new(l.scroll_width() as f64, l.scroll_height() as f64);
                Some(
                    self.raster_cache
                        .scroll_band(win, id, viewport, scroll.into(), extent),
                )
            } else if own.is_some() || self.node(id).cache_raster {
                // The band is in layout coordinates: a transformed subtree has left them, and
                // a section is drawn whole or not at all, so nothing in it is scrolling in.
                None
            } else {
                // Plain containers, clipping or not, keep the space of the scroll area around them.
                outer_band
            };
        }
        let tiles = if scroll_area
            && tile.is_none()
            && crate::scroll_layer::enabled()
            && let Some(scale) = crate::pixel_grid::uniform_scale(xf)
            && xf == Affine::scale(scale)
        {
            self.paint_scroll_layer(
                id,
                &crate::scroll_layer::LayerPaint {
                    abs,
                    // The content ends one scroll range below the box's own bottom.
                    content_height: l.scroll_height() as f64 + abs.height(),
                    drawn: (drawn_x, drawn_y),
                    at,
                    scale,
                },
                out,
            )
        } else {
            crate::scroll_layer::Layered::No
        };
        let from_tiles = !matches!(tiles, crate::scroll_layer::Layered::No);
        match tiles {
            crate::scroll_layer::Layered::All => {}
            crate::scroll_layer::Layered::No => {
                for i in 0..self.node(id).children.len() {
                    let c = self.node(id).children[i];
                    self.paint_node(c, child_origin, at, child_clip, xf, out, tile);
                }
            }
            // Tiles are drawn: what they lack is painted from the children, within its bands.
            crate::scroll_layer::Layered::Partial(bands) => {
                // The nodes drawn live are drawn below, once.
                let skipping = self.scroll_layers.skip_hot.replace(id);
                for (y0, y1) in bands {
                    let band = Rect::new(abs.x0, y0, abs.x1, y1);
                    Painter::new(&mut *out).push_fill_clip_transformed(band, xf);
                    let clip = Rect::new(
                        band.x0.max(child_clip.x0),
                        band.y0.max(child_clip.y0),
                        band.x1.min(child_clip.x1),
                        band.y1.min(child_clip.y1),
                    );
                    for i in 0..self.node(id).children.len() {
                        let c = self.node(id).children[i];
                        self.paint_node(c, child_origin, at, clip, xf, out, tile);
                    }
                    Painter::new(&mut *out).pop_clip();
                }
                self.scroll_layers.skip_hot = skipping;
            }
        }
        if from_tiles {
            self.paint_hot(id, child_origin, at, child_clip, xf, out);
        }
        self.raster_cache.band = outer_band;
        if clips {
            if scroll_area {
                #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
                let start = out.commands().len();
                self.paint_scrollbars(id, abs, xf, out);
                #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
                if tile.is_none() {
                    self.raster_cache.source(
                        start..out.commands().len(),
                        crate::render::QuadFallback::Scrollbar,
                    );
                }
            }
            Painter::new(&mut *out).pop_clip();
        }
        if layered {
            Painter::new(&mut *out).pop_group();
        }
        #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
        if let Some((start, kind)) = quad_source {
            self.raster_cache.source(start..out.commands().len(), kind);
        }
        #[cfg(all(target_arch = "wasm32", feature = "web-gpu", feature = "bench-raster"))]
        if let Some(mut quad) = fractional_quad {
            quad.commands.end = out.commands().len();
            if !quad.commands.is_empty() {
                self.raster_cache.fractional_quads.push(quad);
            }
        }
    }

    /// Draws the nodes of scroll area `area` that its tiles leave out (they keep changing) above
    /// them, where they are. `origin`, `at` and `clip` are those of the area's children.
    fn paint_hot(
        &mut self,
        area: NodeId,
        origin: Vec2,
        at: (f64, f64),
        clip: Rect,
        xf: Affine,
        out: &mut Scene,
    ) {
        for hot in self.scroll_layers.hot_of(area) {
            if !self.exists(hot) {
                continue;
            }
            // The way down from the area, as painting goes it.
            let mut path = Vec::new();
            let mut n = hot;
            while let Some(p) = self.node(n).parent {
                if p == area {
                    break;
                }
                path.push(p);
                n = p;
            }
            if self.node(n).parent != Some(area) {
                continue;
            }
            let (mut origin, mut at, mut clip) = (origin, at, clip);
            let mut shown = true;
            for n in path.into_iter().rev() {
                if !self.node(n).shown {
                    shown = false;
                    break;
                }
                let l = self.rounded_at(n, at);
                let abs = layout_rect(origin, &l);
                if self.node(n).clip {
                    clip = clip.intersect(abs);
                }
                let (dx, dy) = crate::pixel_grid::scroll_offset(self.node(n).scroll, xf);
                origin = Vec2::new(abs.x0 - dx, abs.y0 - dy);
                at = self.unrounded_below(at, n);
            }
            if !shown || clip.is_zero_area() {
                continue;
            }
            Painter::new(&mut *out).push_fill_clip_transformed(clip, xf);
            self.paint_node(hot, origin, at, clip, xf, out, None);
            Painter::new(&mut *out).pop_clip();
        }
    }

    /// The children of a scroll area, for its layer: `origin` is where its content starts.
    pub(crate) fn paint_children_for_layer(
        &mut self,
        id: NodeId,
        origin: Vec2,
        at: (f64, f64),
        clip: Rect,
        xf: Affine,
        out: &mut Scene,
    ) {
        for i in 0..self.node(id).children.len() {
            let c = self.node(id).children[i];
            self.paint_node(c, origin, at, clip, xf, out, None);
        }
    }

    fn prepare_offscreen_section(
        &mut self,
        id: NodeId,
        origin: Vec2,
        at: (f64, f64),
        abs: Rect,
        clip: Rect,
        xf: Affine,
    ) {
        if self
            .raster_cache
            .band
            .is_some_and(|band| !abs.intersect(band).is_zero_area())
            && let Some(capture) = Capture::new(self, id, origin, at, abs, clip, xf)
        {
            let dx = (abs.x0 - clip.x1).max(clip.x0 - abs.x1).max(0.0);
            let dy = (abs.y0 - clip.y1).max(clip.y0 - abs.y1).max(0.0);
            self.raster_cache.prepare(capture, Some(dx + dy));
        }
    }

    fn paint_scrollbars(&mut self, id: NodeId, abs: Rect, xf: Affine, out: &mut Scene) {
        let look = crate::scrollbar::Look::current();
        let dragged = self
            .bar_drag
            .map(|(node, vertical, _)| (node == id).then_some(vertical));
        let mut p = Painter::new(out);
        for vertical in [true, false] {
            if let Some(span) = self.bar_span(id, vertical, &look) {
                let active = dragged.flatten() == Some(vertical);
                look.paint(&mut p, xf, abs, vertical, span, active);
            }
        }
    }

    fn ensure_scene(&mut self, id: NodeId, lay: &taffy::Layout) {
        let size = (lay.size.width, lay.size.height);
        if matches!(&self.node(id).scene, Some(cached) if cached.1 == size) {
            return;
        }
        // Painted with the theme of the `themed` scope it was built in.
        let _scope = self
            .theme_of
            .get(&id)
            .map(|t| crate::theme::PaintScope::enter(*t));
        self.stats.scene_builds += 1;
        #[cfg(feature = "debug-overlay")]
        if crate::debug::on() {
            crate::debug::note_build(id);
        }
        let style = self.displayed_style(id);
        let inherited = self.inherited_color(id);
        let inherits = matches!(self.taffy.get_node_context(id), Some(Ctx::Custom(c)) if c.inherit);
        let state_of = if inherits {
            self.node(id).parent.unwrap_or(id)
        } else {
            id
        };
        let state = {
            let n = self.node(state_of);
            PaintState {
                hovered: n.hot,
                pressed: n.active,
                focused: n.focus_within && !n.focus_hidden,
                disabled: self.is_disabled(state_of),
                color: inherited,
                scale: self.window_of(id).map_or(1.0, |w| self.window_scale(w)),
            }
        };
        let mut scene = Scene::new();
        {
            let mut p = Painter::new(&mut scene);
            let bbox = Rect::new(0.0, 0.0, size.0 as f64, size.1 as f64);
            let radius = style.corner_radius.unwrap_or_default();
            let width = style.border_width.unwrap_or_default();
            if let Some(shadow) = style.shadow {
                paint_box_shadow(&mut p.as_dyn(), bbox, &shadow, &radius);
            }
            if let Some(sides) = style.border_sides {
                if let Some(bg) = &style.background {
                    paint_background_sides(&mut p.as_dyn(), bbox, bg, sides, &radius);
                }
                if let Some(color) = style.border_color {
                    paint_border_sides(&mut p.as_dyn(), bbox, &color, sides, &radius);
                }
            } else {
                if let Some(bg) = &style.background {
                    paint_background(&mut p.as_dyn(), bbox, bg, &width, &radius);
                }
                if let Some(color) = style.border_color {
                    paint_border(&mut p.as_dyn(), bbox, &color, &width, &radius);
                }
            }
            if let Some(bar) = &style.accent_bar {
                paint_accent_bar(&mut p.as_dyn(), bbox, bar, &radius);
            }
            if let Some(marks) = &style.corner_marks {
                paint_corner_marks(&mut p.as_dyn(), bbox, marks);
            }
            let (ix0, iy0) = (
                lay.border.left + lay.padding.left,
                lay.border.top + lay.padding.top,
            );
            let inner_w = (size.0 - ix0 - lay.border.right - lay.padding.right).max(0.0);
            match self.taffy.get_node_context_mut(id) {
                Some(Ctx::Text(t)) => {
                    let color = t.color.unwrap_or(inherited);
                    let layout = t.layout_for(inner_w);
                    let at = Affine::translate((ix0 as f64, iy0 as f64));
                    match style.text_shadow {
                        Some(shadow) if !crate::properties::blurred_shapes_supported() => {
                            // Vello Hybrid rejects filter groups and with them the whole frame:
                            // the glyphs again, spread around the offset with a weak alpha.
                            let r = (shadow.blur / 2.0).clamp(0.0, 3.0) as f64;
                            let (dx, dy) = (shadow.offset.0 as f64, shadow.offset.1 as f64);
                            let weak = shadow.color.multiply_alpha(0.22);
                            if r > 0.0 {
                                for (ox, oy) in [
                                    (-1.0, 0.0),
                                    (1.0, 0.0),
                                    (0.0, -1.0),
                                    (0.0, 1.0),
                                    (-0.7, -0.7),
                                    (0.7, -0.7),
                                    (-0.7, 0.7),
                                    (0.7, 0.7),
                                ] {
                                    let shift = Affine::translate((dx + ox * r, dy + oy * r));
                                    render_text(
                                        &mut p,
                                        shift * at,
                                        layout,
                                        &[Brush::Solid(weak)],
                                        false,
                                    );
                                }
                            }
                            let core = if r > 0.0 {
                                shadow.color.multiply_alpha(0.5)
                            } else {
                                shadow.color
                            };
                            render_text(
                                &mut p,
                                Affine::translate((dx, dy)) * at,
                                layout,
                                &[Brush::Solid(core)],
                                false,
                            );
                            render_text(&mut p, at, layout, &[Brush::Solid(color)], true);
                        }
                        Some(shadow) if shadow.offset == (0.0, 0.0) && shadow.blur > 0.0 => {
                            // A glow without a filter layer: a filter costs a dozen render passes
                            // per frame on a phone GPU, whatever its size. Copies of the glyphs on
                            // rings around the text, with Gaussian weights, add up to about the
                            // same halo; each copy is one quad from the glyph atlas.
                            let sigma = (shadow.blur as f64 / 2.0).max(0.5);
                            let base = shadow.color.components[3] as f64;
                            // (radius in sigmas, copies, share of the halo's total opacity)
                            let rings = [(0.8, 8usize, 0.30), (1.6, 12, 0.25), (2.4, 16, 0.12)];
                            for (k, (rr, count, w)) in rings.into_iter().enumerate() {
                                let radius = rr * sigma;
                                let alpha = (base * w / count as f64) as f32;
                                let _ = k;
                                for i in 0..count {
                                    let a = std::f64::consts::TAU
                                        * (i as f64 + 0.5 * (k % 2) as f64)
                                        / count as f64;
                                    let shift =
                                        Affine::translate((radius * a.cos(), radius * a.sin()));
                                    render_text(
                                        &mut p,
                                        shift * at,
                                        layout,
                                        &[Brush::Solid(shadow.color.multiply_alpha(
                                            alpha / shadow.color.components[3].max(0.001),
                                        ))],
                                        false,
                                    );
                                }
                            }
                            render_text(&mut p, at, layout, &[Brush::Solid(color)], true);
                        }
                        Some(shadow) => {
                            // The blur is the filter's standard deviation, which is half the radius.
                            let sigma = (shadow.blur / 2.0).max(0.0);
                            let filters = [imaging::Filter::DropShadow {
                                dx: f64::from(shadow.offset.0),
                                dy: f64::from(shadow.offset.1),
                                std_deviation_x: f64::from(sigma),
                                std_deviation_y: f64::from(sigma),
                                color: shadow.color,
                            }];
                            p.with_group(imaging::GroupRef::new().with_filters(&filters), |p| {
                                render_text(p, at, layout, &[Brush::Solid(color)], true);
                            });
                        }
                        None => render_text(&mut p, at, layout, &[Brush::Solid(color)], true),
                    }
                }
                Some(Ctx::Custom(c)) => {
                    if let Some(draw) = c.draw.clone() {
                        draw(
                            &mut p.as_dyn(),
                            KSize::new(size.0 as f64, size.1 as f64),
                            state,
                        );
                    }
                }
                Some(Ctx::Frozen(_)) | None => {}
            }
        }
        // Not `node_mut`: building a scene is not a change that needs another frame.
        self.nodes[ix(id)].as_mut().unwrap().scene = Some(Box::new((scene, size)));
    }
}
