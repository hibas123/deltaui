use std::cell::RefCell;
use std::rc::Rc;

use masonry::core::render_text;
use masonry::imaging::record::Scene;
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Rect, RoundedRect, Stroke, Vec2};
use masonry::peniko::{Brush, Color};
use taffy::prelude::*;
use taffy::Style;

use crate::text::{Fonts, TextLeaf};

/// What a node looks like. Layout lives in the Taffy style.
#[derive(Clone, Default)]
pub struct Visual {
    pub bg: Option<Color>,
    pub hover_bg: Option<Color>,
    pub border: Option<(f64, Color)>,
    pub radius: f64,
    /// A bar filled from the left to this fraction (progress bars): paint only, no layout.
    pub fill: Option<(f32, Color)>,
}

pub type DrawFn = Rc<dyn Fn(&mut Painter<'_>, masonry::kurbo::Size)>;

pub(crate) enum Ctx {
    Text(TextLeaf),
    /// A leaf that draws itself (charts, sparklines); its size comes from the style.
    Canvas(DrawFn),
    /// A leaf with a fixed size (an icon, a swatch).
    Fixed(f32, f32),
}

struct Node {
    visual: Visual,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    /// The node's own drawing in its local coordinates; rebuilt when it, or its size, changes.
    scene: Option<(Scene, (f32, f32))>,
    clip: bool,
    scroll: f64,
    on_click: Option<Rc<dyn Fn()>>,
}

/// Counters, for tests and benchmarks.
#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    pub layouts: usize,
    pub scene_builds: usize,
    pub scene_appends: usize,
    pub culled: usize,
}

pub struct Tree {
    taffy: TaffyTree<Ctx>,
    nodes: Vec<Option<Node>>,
    root: Option<NodeId>,
    fonts: Fonts,
    size: (f32, f32),
    pub background: Color,
    pub text_color: Color,
    hovered: Option<NodeId>,
    pressed: Option<NodeId>,
    pub stats: Stats,
}

thread_local! {
    static TREE: RefCell<Option<Rc<RefCell<Tree>>>> = const { RefCell::new(None) };
}

/// Installs `tree` as the current tree of this thread (what the signal bindings write to).
pub fn install(tree: Tree) -> Rc<RefCell<Tree>> {
    let rc = Rc::new(RefCell::new(tree));
    TREE.with(|t| *t.borrow_mut() = Some(rc.clone()));
    rc
}

/// Runs `f` on the current tree.
pub fn with_tree<R>(f: impl FnOnce(&mut Tree) -> R) -> R {
    let rc = TREE.with(|t| t.borrow().clone()).expect("no tree installed");
    let mut tree = rc.borrow_mut();
    f(&mut tree)
}

/// Taffy's ids are slotmap keys: the slot is the low 32 bits, the generation sits above.
fn ix(id: NodeId) -> usize {
    (u64::from(id) & 0xffff_ffff) as usize
}

impl Tree {
    pub fn new(font: Option<&'static [u8]>, family: Option<&'static str>) -> Self {
        let mut taffy = TaffyTree::new();
        taffy.enable_rounding();
        Self {
            taffy,
            nodes: Vec::new(),
            root: None,
            fonts: Fonts::new(font, family),
            size: (0.0, 0.0),
            background: Color::from_rgb8(24, 26, 32),
            text_color: Color::from_rgb8(225, 228, 235),
            hovered: None,
            pressed: None,
            stats: Stats::default(),
        }
    }

    fn node(&mut self, id: NodeId) -> &mut Node {
        self.nodes[ix(id)].as_mut().expect("live node")
    }

    fn add(&mut self, id: NodeId, kids: &[NodeId]) -> NodeId {
        if self.nodes.len() <= ix(id) {
            self.nodes.resize_with(ix(id) + 1, || None);
        }
        self.nodes[ix(id)] = Some(Node {
            visual: Visual::default(),
            parent: None,
            children: kids.to_vec(),
            scene: None,
            clip: false,
            scroll: 0.0,
            on_click: None,
        });
        for k in kids {
            self.node(*k).parent = Some(id);
        }
        id
    }

    pub fn container(&mut self, style: Style, kids: &[NodeId]) -> NodeId {
        let id = self.taffy.new_with_children(style, kids).unwrap();
        self.add(id, kids)
    }

    pub fn text(&mut self, text: String, wrap: bool) -> NodeId {
        let leaf = TextLeaf::new(text, 15.0, self.text_color, wrap);
        let id = self.taffy.new_leaf_with_context(Style::default(), Ctx::Text(leaf)).unwrap();
        self.add(id, &[])
    }

    pub fn fixed(&mut self, w: f32, h: f32) -> NodeId {
        let id = self.taffy.new_leaf_with_context(Style::default(), Ctx::Fixed(w, h)).unwrap();
        self.add(id, &[])
    }

    pub fn canvas(&mut self, w: f32, h: f32, draw: DrawFn) -> NodeId {
        let style = Style { size: Size { width: length(w), height: length(h) }, flex_shrink: 0.0, ..Default::default() };
        let id = self.taffy.new_leaf_with_context(style, Ctx::Canvas(draw)).unwrap();
        self.add(id, &[])
    }

    /// Redraws a node (a canvas whose data changed). Paint only.
    pub fn invalidate(&mut self, id: NodeId) {
        self.node(id).scene = None;
    }

    pub fn set_fill(&mut self, id: NodeId, fraction: f32, color: Color) {
        self.visual_mut(id, |v| v.fill = Some((fraction.clamp(0.0, 1.0), color)));
    }

    pub fn set_text_size(&mut self, id: NodeId, size: f32) {
        if let Some(Ctx::Text(leaf)) = self.taffy.get_node_context_mut(id) {
            if leaf.size == size {
                return;
            }
            leaf.size = size;
            leaf.invalidate();
        } else {
            return;
        }
        self.taffy.mark_dirty(id).unwrap();
        self.node(id).scene = None;
    }

    pub fn set_root(&mut self, id: NodeId) {
        self.root = Some(id);
    }

    // ---- Setters: each marks only what the change affects.

    pub fn style_mut(&mut self, id: NodeId, f: impl FnOnce(&mut Style)) {
        let mut s = self.taffy.style(id).unwrap().clone();
        f(&mut s);
        if &s != self.taffy.style(id).unwrap() {
            self.taffy.set_style(id, s).unwrap(); // marks layout dirty up the chain
        }
    }

    pub fn visual_mut(&mut self, id: NodeId, f: impl FnOnce(&mut Visual)) {
        let n = self.node(id);
        let mut v = n.visual.clone();
        f(&mut v);
        if v.bg != n.visual.bg || v.border != n.visual.border || v.radius != n.visual.radius || v.fill != n.visual.fill || v.hover_bg != n.visual.hover_bg {
            n.visual = v;
            n.scene = None; // paint only
        }
    }

    pub fn set_text(&mut self, id: NodeId, text: String) {
        if let Some(Ctx::Text(leaf)) = self.taffy.get_node_context_mut(id) {
            if leaf.text == text {
                return;
            }
            leaf.text = text;
            leaf.invalidate();
        } else {
            return;
        }
        self.taffy.mark_dirty(id).unwrap();
        self.node(id).scene = None;
    }

    pub fn set_text_color(&mut self, id: NodeId, color: Color) {
        if let Some(Ctx::Text(leaf)) = self.taffy.get_node_context_mut(id) {
            if leaf.color != color {
                leaf.color = color; // no relayout: color is not part of the shaped layout
                self.node(id).scene = None;
            }
        }
    }

    pub fn set_displayed(&mut self, id: NodeId, shown: bool) {
        self.style_mut(id, |s| s.display = if shown { Display::Flex } else { Display::None });
    }

    pub fn set_clip(&mut self, id: NodeId, scroll: bool) {
        self.node(id).clip = true;
        if scroll {
            self.style_mut(id, |s| s.overflow = taffy::Point { x: taffy::Overflow::Hidden, y: taffy::Overflow::Scroll });
        }
    }

    pub fn set_on_click(&mut self, id: NodeId, f: Rc<dyn Fn()>) {
        self.node(id).on_click = Some(f);
    }

    pub fn style_of(&self, id: NodeId) -> &Style {
        self.taffy.style(id).unwrap()
    }

    /// Whether `id` is shown (not `display: none`).
    pub fn displayed(&self, id: NodeId) -> bool {
        self.taffy.style(id).unwrap().display != Display::None
    }

    // ---- Frame

    pub fn layout_if_needed(&mut self, width: f32, height: f32) {
        let root = self.root.expect("root");
        if self.size == (width, height) && !self.taffy.dirty(root).unwrap() {
            return;
        }
        self.size = (width, height);
        self.stats.layouts += 1;
        let fonts = &mut self.fonts;
        self.taffy
            .compute_layout_with_measure(
                root,
                Size { width: AvailableSpace::Definite(width), height: AvailableSpace::Definite(height) },
                |inputs, _id, ctx, style| {
                    taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, |known, avail| {
                        let max_w = known.width.or(match avail.width {
                            AvailableSpace::Definite(w) => Some(w),
                            AvailableSpace::MinContent => Some(0.0),
                            AvailableSpace::MaxContent => None,
                        });
                        let (w, h) = match ctx {
                            Some(Ctx::Text(t)) => t.measure(fonts, max_w),
                            Some(Ctx::Fixed(w, h)) => (*w, *h),
                            Some(Ctx::Canvas(_)) => (0.0, 0.0),
                            None => (0.0, 0.0),
                        };
                        Size { width: known.width.unwrap_or(w), height: known.height.unwrap_or(h) }
                    })
                },
            )
            .unwrap();
    }

    /// Lays out (if needed) and paints the window into a scene.
    pub fn frame(&mut self, width: u32, height: u32) -> Scene {
        self.layout_if_needed(width as f32, height as f32);
        let mut out = Scene::new();
        Painter::new(&mut out).fill_rect(Rect::new(0.0, 0.0, width as f64, height as f64), self.background);
        let clip = Rect::new(0.0, 0.0, width as f64, height as f64);
        self.paint(self.root.unwrap(), Vec2::ZERO, clip, &mut out);
        out
    }

    fn paint(&mut self, id: NodeId, origin: Vec2, clip: Rect, out: &mut Scene) {
        if self.taffy.style(id).unwrap().display == Display::None {
            return;
        }
        let l = *self.taffy.layout(id).unwrap();
        let abs = Rect::from_origin_size(
            (origin.x + l.location.x as f64, origin.y + l.location.y as f64),
            (l.size.width as f64, l.size.height as f64),
        );
        let visible = abs.x1 > clip.x0 && abs.x0 < clip.x1 && abs.y1 > clip.y0 && abs.y0 < clip.y1;
        let clips = self.nodes[ix(id)].as_ref().unwrap().clip;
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
            let scene = &self.nodes[ix(id)].as_ref().unwrap().scene.as_ref().unwrap().0;
            out.append_transformed(scene, Affine::translate((abs.x0, abs.y0)));
            self.stats.scene_appends += 1;
        }
        let scroll = self.nodes[ix(id)].as_ref().unwrap().scroll;
        let child_origin = Vec2::new(abs.x0, abs.y0 - scroll);
        for i in 0..self.nodes[ix(id)].as_ref().unwrap().children.len() {
            let c = self.nodes[ix(id)].as_ref().unwrap().children[i];
            self.paint(c, child_origin, child_clip, out);
        }
        if clips {
            Painter::new(&mut *out).pop_clip();
        }
    }

    fn ensure_scene(&mut self, id: NodeId, size: (f32, f32)) {
        let node = self.nodes[ix(id)].as_mut().unwrap();
        if matches!(&node.scene, Some((_, s)) if *s == size) {
            return;
        }
        self.stats.scene_builds += 1;
        let hot = self.hovered == Some(id) || self.pressed == Some(id);
        let v = node.visual.clone();
        let mut scene = Scene::new();
        {
            let mut p = Painter::new(&mut scene);
            let shape = RoundedRect::new(0.0, 0.0, size.0 as f64, size.1 as f64, v.radius);
            let bg = if hot { v.hover_bg.or(v.bg) } else { v.bg };
            if let Some(bg) = bg {
                p.fill(shape, bg).draw();
            }
            if let Some((frac, color)) = v.fill {
                let w = size.0 as f64 * frac as f64;
                if w > 0.0 {
                    p.fill(RoundedRect::new(0.0, 0.0, w, size.1 as f64, v.radius), color).draw();
                }
            }
            if let Some((w, c)) = v.border {
                let inset = RoundedRect::new(w / 2.0, w / 2.0, size.0 as f64 - w / 2.0, size.1 as f64 - w / 2.0, (v.radius - w / 2.0).max(0.0));
                p.stroke(inset, &Stroke::new(w), c).draw();
            }
            match self.taffy.get_node_context_mut(id) {
                Some(Ctx::Text(t)) => {
                    let color = t.color;
                    let layout = t.layout_for(&mut self.fonts, size.0);
                    render_text(&mut p, Affine::IDENTITY, layout, &[Brush::Solid(color)], false);
                }
                Some(Ctx::Canvas(draw)) => {
                    let draw = draw.clone();
                    draw(&mut p.as_dyn(), masonry::kurbo::Size::new(size.0 as f64, size.1 as f64));
                }
                _ => {}
            }
        }
        node.scene = Some((scene, size));
    }

    // ---- Input

    /// The deepest node under (x, y), with its ancestors' scroll offsets and clips applied.
    pub fn hit(&self, x: f64, y: f64) -> Option<NodeId> {
        self.hit_node(self.root?, Vec2::ZERO, x, y)
    }

    fn hit_node(&self, id: NodeId, origin: Vec2, x: f64, y: f64) -> Option<NodeId> {
        if self.taffy.style(id).unwrap().display == Display::None {
            return None;
        }
        let l = self.taffy.layout(id).unwrap();
        let (x0, y0) = (origin.x + l.location.x as f64, origin.y + l.location.y as f64);
        let inside = x >= x0 && x < x0 + l.size.width as f64 && y >= y0 && y < y0 + l.size.height as f64;
        let n = self.nodes[ix(id)].as_ref().unwrap();
        if n.clip && !inside {
            return None;
        }
        let child_origin = Vec2::new(x0, y0 - n.scroll);
        for c in n.children.iter().rev() {
            if let Some(hit) = self.hit_node(*c, child_origin, x, y) {
                return Some(hit);
            }
        }
        inside.then_some(id)
    }

    fn clickable(&self, mut id: Option<NodeId>) -> Option<NodeId> {
        while let Some(i) = id {
            let n = self.nodes[ix(i)].as_ref()?;
            if n.on_click.is_some() {
                return Some(i);
            }
            id = n.parent;
        }
        None
    }

    fn set_hot(&mut self, hovered: Option<NodeId>, pressed: Option<NodeId>) {
        for id in [self.hovered, self.pressed, hovered, pressed].into_iter().flatten() {
            if (self.hovered != hovered || self.pressed != pressed) && self.nodes[ix(id)].is_some() {
                self.node(id).scene = None;
            }
        }
        self.hovered = hovered;
        self.pressed = pressed;
    }

    pub fn pointer_move(&mut self, x: f64, y: f64) {
        let target = self.clickable(self.hit(x, y));
        self.set_hot(target, self.pressed);
    }

    pub fn pointer_down(&mut self, x: f64, y: f64) {
        let target = self.clickable(self.hit(x, y));
        self.set_hot(target, target);
    }

    /// Ends a press; returns the click handler to call once the tree is no longer borrowed.
    pub fn pointer_up(&mut self, x: f64, y: f64) -> Option<Rc<dyn Fn()>> {
        let target = self.clickable(self.hit(x, y));
        let clicked = target.filter(|t| Some(*t) == self.pressed);
        self.set_hot(target, None);
        clicked.and_then(|t| self.node(t).on_click.clone())
    }

    /// Scrolls the nearest scroll area under the pointer. Moves no scene: only the translation.
    pub fn wheel(&mut self, x: f64, y: f64, dy: f64) -> bool {
        let mut cur = self.hit(x, y);
        while let Some(id) = cur {
            let l = *self.taffy.layout(id).unwrap();
            let scrolls = self.taffy.style(id).unwrap().overflow.y == taffy::Overflow::Scroll;
            if scrolls {
                let max = l.scroll_height() as f64;
                let n = self.node(id);
                let new = (n.scroll + dy).clamp(0.0, max.max(0.0));
                let moved = new != n.scroll;
                n.scroll = new;
                return moved;
            }
            cur = self.nodes[ix(id)].as_ref().unwrap().parent;
        }
        false
    }

    /// The window rectangle of a node (scroll offsets applied).
    pub fn rect_of(&self, id: NodeId) -> Rect {
        let mut chain = vec![id];
        while let Some(p) = self.nodes[ix(*chain.last().unwrap())].as_ref().unwrap().parent {
            chain.push(p);
        }
        let (mut x, mut y) = (0.0, 0.0);
        for (i, n) in chain.iter().rev().enumerate() {
            let l = self.taffy.layout(*n).unwrap();
            x += l.location.x as f64;
            y += l.location.y as f64;
            if i + 1 < chain.len() {
                y -= self.nodes[ix(*n)].as_ref().unwrap().scroll;
            }
        }
        let l = self.taffy.layout(id).unwrap();
        Rect::from_origin_size((x, y), (l.size.width as f64, l.size.height as f64))
    }

    pub fn node_count(&self) -> usize {
        self.taffy.total_node_count()
    }
}

impl Tree {
    /// The first text node showing `s` (for tests).
    pub fn find_text(&self, s: &str) -> Option<NodeId> {
        let root = self.root?;
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if let Some(Ctx::Text(t)) = self.taffy.get_node_context(id) {
                if t.text == s {
                    return Some(id);
                }
            }
            stack.extend(self.nodes[ix(id)].as_ref()?.children.iter().rev());
        }
        None
    }

    pub fn text_of(&self, id: NodeId) -> String {
        match self.taffy.get_node_context(id) {
            Some(Ctx::Text(t)) => t.text.clone(),
            _ => String::new(),
        }
    }
}

impl Tree {
    pub fn root_id(&self) -> NodeId {
        self.root.expect("root")
    }
}

impl Tree {
    /// Adds `child` (a detached node) as the last child of `parent`.
    pub fn add_child(&mut self, parent: NodeId, child: NodeId) {
        self.taffy.add_child(parent, child).unwrap();
        self.node(parent).children.push(child);
        self.node(child).parent = Some(parent);
    }

    /// Removes a node and everything below it.
    pub fn remove_subtree(&mut self, id: NodeId) {
        let mut all = vec![id];
        let mut i = 0;
        while i < all.len() {
            all.extend(self.nodes[ix(all[i])].as_ref().unwrap().children.iter().copied());
            i += 1;
        }
        if let Some(p) = self.nodes[ix(id)].as_ref().unwrap().parent {
            self.node(p).children.retain(|c| *c != id);
        }
        if self.hovered.is_some_and(|h| all.contains(&h)) {
            self.hovered = None;
        }
        if self.pressed.is_some_and(|h| all.contains(&h)) {
            self.pressed = None;
        }
        // Taffy detaches the node from its parent; the descendants are removed one by one.
        for n in all.iter().rev() {
            let _ = self.taffy.remove(*n);
            self.nodes[ix(*n)] = None;
        }
    }

    /// (scroll offset, viewport height) of a scroll node.
    pub fn scroll_info(&self, id: NodeId) -> (f64, f64) {
        (self.nodes[ix(id)].as_ref().unwrap().scroll, self.taffy.layout(id).unwrap().size.height as f64)
    }
}
