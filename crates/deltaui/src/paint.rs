//! Painting: each node draws itself into a cached scene; the window scene is those scenes
//! appended with the right translation. Off-screen nodes are skipped.

use masonry::core::{
    paint_accent_bar, paint_background, paint_border, paint_box_shadow, paint_corner_marks, render_text,
};
use masonry::imaging::record::Scene;
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Rect, Size as KSize, Vec2};
use masonry::peniko::{Brush, Color};
use taffy::prelude::*;

use crate::style::{Style, Variant};
use crate::tree::*;

const VARIANT_ORDER: [Variant; 4] = [Variant::Hovered, Variant::Focused, Variant::Pressed, Variant::Disabled];

impl Tree {
    /// The style of a node with the variants of its current state laid over it.
    pub(crate) fn resolved_style(&self, id: NodeId) -> Style {
        let n = self.node(id);
        if n.style.variants.is_empty() {
            return n.style.clone();
        }
        let disabled = self.is_disabled(id);
        let mut s = n.style.clone();
        s.variants.clear();
        for v in VARIANT_ORDER {
            if v.active_in(n, disabled) {
                if let Some((_, over)) = n.style.variants.iter().find(|(x, _)| *x == v) {
                    s = s.merged(over);
                }
            }
        }
        s
    }

    /// The text color a node inherits: the closest ancestor (or the node itself) that sets one.
    pub fn inherited_color(&self, id: NodeId) -> Color {
        let mut cur = Some(id);
        while let Some(i) = cur {
            let n = self.node(i);
            let mut color = n.style.color.map(|c| c.color);
            if !n.style.variants.is_empty() {
                let disabled = self.is_disabled(i);
                for v in VARIANT_ORDER {
                    if v.active_in(n, disabled) {
                        if let Some(c) = n.style.variants.iter().find(|(x, _)| *x == v).and_then(|(_, s)| s.color) {
                            color = Some(c.color);
                        }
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
        self.layout(win);
        let (w, h) = self.win(win).size;
        let bg = self.win(win).background;
        let mut out = Scene::new();
        Painter::new(&mut out).fill_rect(Rect::new(0.0, 0.0, w as f64, h as f64), bg);
        let clip = Rect::new(0.0, 0.0, w as f64, h as f64);
        let root = self.win(win).root;
        self.paint(root, Vec2::ZERO, clip, &mut out);
        let layers: Vec<_> = self.win(win).layers.iter().map(|l| (l.root, l.pos)).collect();
        for (root, pos) in layers {
            self.paint(root, Vec2::new(pos.0 as f64, pos.1 as f64), clip, &mut out);
        }
        out
    }

    fn paint(&mut self, id: NodeId, origin: Vec2, clip: Rect, out: &mut Scene) {
        if !self.node(id).shown {
            return;
        }
        let l = *self.taffy.layout(id).unwrap();
        let abs = Rect::from_origin_size(
            (origin.x + l.location.x as f64, origin.y + l.location.y as f64),
            (l.size.width as f64, l.size.height as f64),
        );
        let glow = if self.node(id).style.shadow.is_some() { 60.0 } else { 0.0 };
        let visible = abs.x1 + glow > clip.x0 && abs.x0 - glow < clip.x1 && abs.y1 + glow > clip.y0 && abs.y0 - glow < clip.y1;
        let clips = self.node(id).clip;
        if !visible {
            self.stats.culled += 1;
            if clips {
                return; // the children are inside this box, so they are outside the clip as well
            }
        }
        let child_clip = if clips {
            Painter::new(&mut *out).push_fill_clip(abs);
            Rect::new(abs.x0.max(clip.x0), abs.y0.max(clip.y0), abs.x1.min(clip.x1), abs.y1.min(clip.y1))
        } else {
            clip
        };
        if visible {
            self.ensure_scene(id, (l.size.width, l.size.height));
            let scene = &self.node(id).scene.as_ref().unwrap().0;
            out.append_transformed(scene, Affine::translate((abs.x0, abs.y0)));
            self.stats.scene_appends += 1;
        }
        let scroll = self.node(id).scroll;
        let child_origin = Vec2::new(abs.x0 - scroll.0, abs.y0 - scroll.1);
        for i in 0..self.node(id).children.len() {
            let c = self.node(id).children[i];
            self.paint(c, child_origin, child_clip, out);
        }
        if clips {
            if visible && self.taffy.style(id).map(|s| s.overflow.y == taffy::Overflow::Scroll || s.overflow.x == taffy::Overflow::Scroll).unwrap_or(false) {
                self.paint_scrollbars(id, abs, out);
            }
            Painter::new(&mut *out).pop_clip();
        }
    }

    fn paint_scrollbars(&mut self, id: NodeId, abs: Rect, out: &mut Scene) {
        let (mx, my) = self.scroll_max(id);
        let (sx, sy) = self.node(id).scroll;
        let thumb = Color::from_rgba8(160, 165, 180, 110);
        let mut p = Painter::new(out);
        if my > 0.5 {
            let view = abs.height();
            let total = view + my;
            let len = (view * view / total).max(24.0).min(view);
            let y = abs.y0 + (view - len) * (sy / my);
            p.fill(masonry::kurbo::RoundedRect::new(abs.x1 - 7.0, y, abs.x1 - 3.0, y + len, 2.0), thumb).draw();
        }
        if mx > 0.5 {
            let view = abs.width();
            let total = view + mx;
            let len = (view * view / total).max(24.0).min(view);
            let x = abs.x0 + (view - len) * (sx / mx);
            p.fill(masonry::kurbo::RoundedRect::new(x, abs.y1 - 7.0, x + len, abs.y1 - 3.0, 2.0), thumb).draw();
        }
    }

    fn ensure_scene(&mut self, id: NodeId, size: (f32, f32)) {
        if matches!(&self.node(id).scene, Some((_, s)) if *s == size) {
            return;
        }
        self.stats.scene_builds += 1;
        let style = self.resolved_style(id);
        let inherited = self.inherited_color(id);
        let inherits = matches!(self.taffy.get_node_context(id), Some(Ctx::Custom(c)) if c.inherit);
        let state_of = if inherits { self.node(id).parent.unwrap_or(id) } else { id };
        let state = {
            let n = self.node(state_of);
            PaintState { hovered: n.hot, pressed: n.active, focused: n.focus_within && !n.focus_hidden, disabled: self.is_disabled(state_of), color: inherited, scale: self.window_of(id).map_or(1.0, |w| self.window_scale(w)) }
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
            if let Some(bg) = &style.background {
                paint_background(&mut p.as_dyn(), bbox, bg, &width, &radius);
            }
            if let Some(color) = style.border_color {
                paint_border(&mut p.as_dyn(), bbox, &color, &width, &radius);
            }
            if let Some(bar) = &style.accent_bar {
                paint_accent_bar(&mut p.as_dyn(), bbox, bar, &radius);
            }
            if let Some(marks) = &style.corner_marks {
                paint_corner_marks(&mut p.as_dyn(), bbox, marks);
            }
            let lay = *self.taffy.layout(id).unwrap();
            let (ix0, iy0) = (lay.border.left + lay.padding.left, lay.border.top + lay.padding.top);
            let inner_w = (size.0 - ix0 - lay.border.right - lay.padding.right).max(0.0);
            match self.taffy.get_node_context_mut(id) {
                Some(Ctx::Text(t)) => {
                    let color = t.color.unwrap_or(inherited);
                    let layout = t.layout_for(inner_w);
                    render_text(&mut p, Affine::translate((ix0 as f64, iy0 as f64)), layout, &[Brush::Solid(color)], false);
                }
                Some(Ctx::Custom(c)) => {
                    if let Some(draw) = c.draw.clone() {
                        draw(&mut p.as_dyn(), KSize::new(size.0 as f64, size.1 as f64), state);
                    }
                }
                None => {}
            }
        }
        // Not `node_mut`: building a scene is not a change that needs another frame.
        self.nodes[ix(id)].as_mut().unwrap().scene = Some((scene, size));
    }
}
