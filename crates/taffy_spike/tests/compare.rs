//! Same UI in Masonry (through deltaui's headless harness) and in Taffy (text measured with Parley).
use std::time::Instant;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use masonry::kurbo::Rect as KRect;
use masonry::parley::fontique::Blob;
use masonry::parley::style::StyleProperty;
use masonry::parley::FontFamily;
use masonry::parley::{FontContext, LayoutContext};
use std::sync::Arc;
use taffy::prelude::*;
use taffy::Style;

const PARAGRAPH: &str = "Taffy is a layout engine; this paragraph is long enough to wrap onto several lines \
when the main column is narrower than its natural width, which is what we want to compare.";

// ---------- Parley measuring ----------
struct Text {
    fcx: FontContext,
    lcx: LayoutContext<()>,
    calls: usize,
    shapes: usize,
    break_ns: u128,
    shape_ns: u128,
    measure_ns: u128,
    hits: usize,
    cache: bool,
}
impl Text {
    fn new() -> Self {
        let mut fcx = FontContext::new();
        fcx.collection.register_fonts(Blob::new(Arc::new(masonry::testing::ROBOTO)), None);
        Self { fcx, lcx: LayoutContext::new(), calls: 0, shapes: 0, break_ns: 0, shape_ns: 0, measure_ns: 0, hits: 0, cache: false }
    }
    /// Shapes once per leaf (cached in the leaf), only line breaking is redone per measure.
    fn measure(&mut self, leaf: &mut Leaf, max_width: Option<f32>) -> (f32, f32) {
        self.calls += 1;
        let t_all = Instant::now();
        let r = self.measure_inner(leaf, max_width);
        self.measure_ns += t_all.elapsed().as_nanos();
        r
    }
    fn measure_inner(&mut self, leaf: &mut Leaf, max_width: Option<f32>) -> (f32, f32) {
        if leaf.layout.is_none() {
            let ts = Instant::now();
            self.shapes += 1;
            let mut b = self.lcx.ranged_builder(&mut self.fcx, &leaf.text, 1.0, true);
            b.push_default(StyleProperty::FontSize(15.0));
            b.push_default(FontFamily::named("Roboto"));
            leaf.layout = Some(b.build(&leaf.text));
            self.shape_ns += ts.elapsed().as_nanos();
        }
        if self.cache {
            if let Some((w, r)) = leaf.last { if w == max_width { self.hits += 1; return r; } }
        }
        let t0 = Instant::now();
        let l = leaf.layout.as_mut().unwrap();
        l.break_all_lines(max_width);
        let r = (l.full_width().ceil(), l.height().ceil());
        self.break_ns += t0.elapsed().as_nanos();
        leaf.last = Some((max_width, r));
        r
    }
}

// ---------- Taffy tree ----------
struct Leaf {
    text: String,
    layout: Option<masonry::parley::Layout<()>>,
    last: Option<(Option<f32>, (f32, f32))>,
}
type Tree = TaffyTree<Leaf>;

fn leaf(t: &mut Tree, s: &str) -> NodeId {
    t.new_leaf_with_context(Style::default(), Leaf { text: s.into(), layout: None, last: None }).unwrap()
}
fn pad(p: f32) -> taffy::Rect<LengthPercentage> {
    taffy::Rect { left: length(p), right: length(p), top: length(p), bottom: length(p) }
}
// deltaui's `container(..)` + padding
fn boxed(t: &mut Tree, p: f32, children: &[NodeId], grow: f32) -> NodeId {
    t.new_with_children(
        Style { display: Display::Flex, flex_direction: FlexDirection::Column, align_items: AlignItems::FLEX_START,
                padding: pad(p), flex_grow: grow, flex_shrink: 1.0, ..Default::default() },
        children,
    ).unwrap()
}
fn compute(t: &mut Tree, root: NodeId, text: &mut Text, w: f32, h: f32) {
    t.compute_layout_with_measure(root, Size { width: AvailableSpace::Definite(w), height: AvailableSpace::Definite(h) },
        |inputs, _id, ctx, style| {
            taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, |known, avail| {
                let Some(ctx) = ctx else { return Size::ZERO };
                let max_w = known.width.or(match avail.width {
                    AvailableSpace::Definite(w) => Some(w),
                    AvailableSpace::MinContent => Some(0.0),
                    AvailableSpace::MaxContent => None,
                });
                let (w, h) = text.measure(ctx, max_w);
                Size { width: known.width.unwrap_or(w), height: known.height.unwrap_or(h) }
            })
        }).unwrap();
}
fn abs_rect(t: &Tree, root: NodeId, target: NodeId) -> KRect {
    fn walk(t: &Tree, n: NodeId, target: NodeId, ox: f64, oy: f64) -> Option<KRect> {
        let l = t.layout(n).unwrap();
        let (x, y) = (ox + l.location.x as f64, oy + l.location.y as f64);
        if n == target { return Some(KRect::new(x, y, x + l.size.width as f64, y + l.size.height as f64)); }
        t.children(n).unwrap().into_iter().find_map(|c| walk(t, c, target, x, y))
    }
    walk(t, root, target, 0.0, 0.0).unwrap()
}

struct TaffyDash { tree: Tree, root: NodeId, named: Vec<(String, NodeId)> }

fn taffy_dashboard() -> TaffyDash {
    let mut t = Tree::new();
    let mut named = vec![];
    let mut mk = |t: &mut Tree, s: &str| { let n = leaf(t, s); named.push((s.to_string(), n)); n };
    // sidebar: column, Start aligned, gap 4, padding 8, width 200
    let items: Vec<_> = (0..10).map(|i| mk(&mut t, &format!("Item {i}"))).collect();
    let sidebar = t.new_with_children(Style { display: Display::Flex, flex_direction: FlexDirection::Column,
        align_items: AlignItems::FLEX_START, gap: Size { width: length(0.0), height: length(4.0) },
        padding: pad(8.0), size: Size { width: length(208.0), height: auto() }, flex_shrink: 0.0, ..Default::default() }, &items).unwrap();
    // cards row
    let cards: Vec<_> = (0..4).map(|i| {
        let a = mk(&mut t, &format!("Card {i}")); let b = mk(&mut t, &format!("{}", 1000 * (i + 1)));
        boxed(&mut t, 12.0, &[a, b], 1.0)
    }).collect();
    let cards_row = t.new_with_children(Style { display: Display::Flex, flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER, align_self: Some(AlignSelf::STRETCH), gap: Size { width: length(12.0), height: length(0.0) }, ..Default::default() }, &cards).unwrap();
    let para = mk(&mut t, PARAGRAPH);
    // grid 3 x 2
    let cells: Vec<_> = (0..6).map(|i| { let a = mk(&mut t, &format!("Cell {i}")); { let b = boxed(&mut t, 10.0, &[a], 0.0); let mut st = t.style(b).unwrap().clone(); st.align_items = AlignItems::STRETCH; t.set_style(b, st).unwrap(); b } }).collect();
    let grid = t.new_with_children(Style { display: Display::Grid, align_self: Some(AlignSelf::STRETCH),
        grid_template_columns: vec![fr(1.0), fr(1.0), fr(1.0)], grid_template_rows: vec![auto(), auto()],
        gap: Size { width: length(8.0), height: length(8.0) }, ..Default::default() }, &cells).unwrap();
    let main = t.new_with_children(Style { display: Display::Flex, flex_direction: FlexDirection::Column,
        align_items: AlignItems::FLEX_START, gap: Size { width: length(0.0), height: length(12.0) },
        padding: pad(16.0), flex_grow: 1.0, flex_shrink: 1.0, min_size: Size { width: length(0.0), height: auto() }, ..Default::default() },
        &[cards_row, para, grid]).unwrap();
    let root = t.new_with_children(Style { display: Display::Flex, flex_direction: FlexDirection::Row,
        align_items: AlignItems::FLEX_START, size: Size { width: percent(1.0), height: auto() }, ..Default::default() }, &[sidebar, main]).unwrap();
    TaffyDash { tree: t, root, named }
}

fn masonry_dashboard() -> impl View {
    let sidebar = column((0..10).map(|i| text(format!("Item {i}"))).collect::<Vec<_>>()).style(|s| s.gap(4.0).padding(8.0).width(200.0));
    let cards = row((0..4).map(|i| {
        container(column((text(format!("Card {i}")), text(format!("{}", 1000 * (i + 1)))))).style(|s| s.padding(12.0)).flex(1.0)
    }).collect::<Vec<_>>()).style(|s| s.gap(12.0));
    let mut g = uniform_grid(3, 2);
    for i in 0..6u16 { g = g.cell(i % 3, i / 3, container(text(format!("Cell {i}"))).style(|s| s.padding(10.0))); }
    let g = g.style(|s| s.gap(8.0));
    let main = column((cards, text(PARAGRAPH).wrap(), g)).style(|s| s.gap(12.0).padding(16.0)).flex(1.0);
    row((sidebar, main)).style(|s| s.fill_width())
}

fn extent(h: &Harness, id: masonry::core::WidgetId) -> KRect {
    let w = h.widget(id);
    w.ctx().window_transform().transform_rect_bbox(w.ctx().border_box())
}

#[test]
fn dashboard_positions_match() {
    let (w, hgt) = (1000u32, 700u32);
    let mut h = Harness::with_size(w, hgt, masonry_dashboard);
    h.pump();
    let mut text = Text::new();
    let mut d = taffy_dashboard();
    compute(&mut d.tree, d.root, &mut text, w as f32, hgt as f32);
    let (mut worst, mut n) = (0.0f64, 0);
    for (label, node) in &d.named {
        let Some(id) = h.find_text(label) else { println!("MISSING in masonry: {label}"); continue };
        let m = extent(&h, id);
        let t = abs_rect(&d.tree, d.root, *node);
        let dx = (m.x0 - t.x0).abs().max((m.y0 - t.y0).abs()).max((m.width() - t.width()).abs()).max((m.height() - t.height()).abs());
        worst = worst.max(dx); n += 1;
        if dx > 1.0 { println!("{label:>14}: masonry {m:?}\n{:>14}  taffy   {t:?}", ""); }
    }
    println!("compared {n} nodes, worst deviation {worst:.2}px");
}

// ---------- scale benchmark ----------
fn masonry_big(n: usize, sig: Signal<u32>) -> impl View {
    column((0..n).map(|r| {
        row((0..4).map(|c| {
            let num = if r == n / 4 && c == 0 { text(move || format!("changed {}", sig.get())) } else { text(format!("{}", r * c)) };
            container(column((text(format!("Name {r}-{c}")), num))).style(|s| s.padding(12.0)).flex(1.0)
        }).collect::<Vec<_>>())
            .style(|s| s.gap(8.0))
    }).collect::<Vec<_>>()).style(|s| s.gap(8.0).padding(8.0).fill_width())
}
fn collect(t: &Tree, n: NodeId) -> Vec<NodeId> {
    let mut v = vec![n];
    for c in t.children(n).unwrap() { v.extend(collect(t, c)); }
    v
}
fn taffy_big(n: usize) -> (Tree, NodeId, Vec<NodeId>) {
    let mut t = Tree::new();
    let mut leaves = vec![];
    let rows: Vec<_> = (0..n).map(|r| {
        let cs: Vec<_> = (0..4).map(|c| {
            let a = leaf(&mut t, &format!("Name {r}-{c}")); let b = leaf(&mut t, &format!("{}", r * c));
            leaves.push(b);
            boxed(&mut t, 12.0, &[a, b], 1.0)
        }).collect();
        t.new_with_children(Style { display: Display::Flex, flex_direction: FlexDirection::Row, align_items: AlignItems::CENTER,
            gap: Size { width: length(8.0), height: length(0.0) }, ..Default::default() }, &cs).unwrap()
    }).collect();
    let root = t.new_with_children(Style { display: Display::Flex, flex_direction: FlexDirection::Column, align_items: AlignItems::FLEX_START,
        gap: Size { width: length(0.0), height: length(8.0) }, padding: pad(8.0), size: Size { width: percent(1.0), height: auto() }, ..Default::default() }, &rows).unwrap();
    (t, root, leaves)
}

#[test]
fn scale_benchmark() {
    let n = 100; // 100 rows x 4 cards x 3 nodes + rows = 1500 nodes
    let reps = 200;
    // Masonry: full relayout via resize, and one text change.
    let counter = std::rc::Rc::new(std::cell::Cell::new(None));
    let c2 = counter.clone();
    let t0 = Instant::now();
    let mut h = Harness::with_size(1000, 3000, move || {
        let s = signal(0u32);
        c2.set(Some(s));
        masonry_big(n, s)
    });
    h.pump();
    println!("masonry initial build+layout: {:?}", t0.elapsed());
    let t0 = Instant::now();
    for i in 0..reps { h.resize(1000 - (i % 2) * 40, 3000); h.pump(); }
    println!("masonry full relayout (resize): {:?} / pass", t0.elapsed() / reps);
    let s = counter.get().unwrap();
    let t0 = Instant::now();
    for i in 0..reps { s.set(i + 1); h.pump(); }
    println!("masonry one text change:        {:?} / change", t0.elapsed() / reps);
    println!("masonry label now reads: {:?}", h.find_text(&format!("changing {}", reps)).is_some());

    // Taffy
    let mut text = Text::new();
    let t0 = Instant::now();
    let (mut t, root, leaves) = taffy_big(n);
    println!("taffy build tree ({} nodes): {:?}", t.total_node_count(), t0.elapsed());
    let t0 = Instant::now();
    compute(&mut t, root, &mut text, 1000.0, 3000.0);
    println!("taffy initial layout: {:?} ({} measure calls, {} shapes)", t0.elapsed(), text.calls, text.shapes);
    let t0 = Instant::now();
    for i in 0..reps {
        compute(&mut t, root, &mut text, 1000.0 - (i % 2) as f32 * 40.0, 3000.0); }
    println!("taffy relayout, width changes (taffy caches kept): {:?} / pass", t0.elapsed() / reps as u32);
    let all = collect(&t, root);
    let t0 = Instant::now();
    for i in 0..reps {
        for n in &all { t.mark_dirty(*n).unwrap(); }
        compute(&mut t, root, &mut text, 1000.0 - (i % 2) as f32 * 40.0, 3000.0); }
    println!("taffy full relayout, all caches cleared (text stays shaped): {:?} / pass", t0.elapsed() / reps as u32);
    let c = text.calls;
    let t0 = Instant::now();
    for i in 0..reps {
        { let c = t.get_node_context_mut(leaves[100]).unwrap(); c.text = format!("changed {i}"); c.layout = None; }
        t.mark_dirty(leaves[100]).unwrap();
        compute(&mut t, root, &mut text, 1000.0, 3000.0);
    }
    println!("taffy one text change: {:?} / change ({} measures per change)", t0.elapsed() / reps as u32, (text.calls - c) / reps as usize);

    // One more breakdown: shaping vs measure vs taffy, for the text change and the full relayout.
    {
        text.cache = false;
        let all = collect(&t, root);
        let (m0, s0, b0) = (text.measure_ns, text.shape_ns, text.break_ns);
        let t0 = Instant::now();
        for i in 0..reps {
            for n in &all { t.mark_dirty(*n).unwrap(); }
            compute(&mut t, root, &mut text, 1000.0 - (i % 2) as f32 * 40.0, 3000.0);
        }
        let tot = t0.elapsed().as_nanos() as f64 / reps as f64;
        let m = (text.measure_ns - m0) as f64 / reps as f64;
        println!("BREAKDOWN full relayout {:.0}us = measure callbacks {:.0}us (shaping {:.0}us, breaking {:.0}us) + taffy {:.0}us",
            tot/1e3, m/1e3, (text.shape_ns - s0) as f64 / reps as f64 / 1e3, (text.break_ns - b0) as f64 / reps as f64 / 1e3, (tot - m)/1e3);
        let (m0, s0, b0) = (text.measure_ns, text.shape_ns, text.break_ns);
        let t0 = Instant::now();
        for i in 0..reps {
            { let c = t.get_node_context_mut(leaves[100]).unwrap(); c.text = format!("changed {i}y"); c.layout = None; c.last = None; }
            t.mark_dirty(leaves[100]).unwrap();
            compute(&mut t, root, &mut text, 1000.0, 3000.0);
        }
        let tot = t0.elapsed().as_nanos() as f64 / reps as f64;
        let m = (text.measure_ns - m0) as f64 / reps as f64;
        println!("BREAKDOWN text change {:.1}us = measure callbacks {:.1}us (shaping {:.1}us, breaking {:.1}us) + taffy {:.1}us",
            tot/1e3, m/1e3, (text.shape_ns - s0) as f64 / reps as f64 / 1e3, (text.break_ns - b0) as f64 / reps as f64 / 1e3, (tot - m)/1e3);
        // dirty ancestors of the changed leaf
        let mut n = leaves[100]; let mut depth = 0; while let Some(p) = t.parent(n) { n = p; depth += 1; }
        println!("changed leaf depth: {depth}; root children: {}", t.children(root).unwrap().len());
    }
    // Where does the time go? Re-run both scenarios counting time inside line breaking.
    for cache in [false, true] {
        text.cache = cache;
        let all = collect(&t, root);
        let (b0, c0, h0) = (text.break_ns, text.calls, text.hits);
        let t0 = Instant::now();
        for i in 0..reps {
            for n in &all { t.mark_dirty(*n).unwrap(); }
            compute(&mut t, root, &mut text, 1000.0 - (i % 2) as f32 * 40.0, 3000.0);
        }
        let tot = t0.elapsed().as_nanos() / reps as u128;
        println!("[width-cache={cache}] full relayout {:.0}us/pass: line breaking {:.0}us, {} measure calls, {} cache hits => taffy itself {:.0}us",
            tot as f64 / 1e3, (text.break_ns - b0) as f64 / reps as f64 / 1e3, (text.calls - c0) / reps as usize, (text.hits - h0) / reps as usize,
            (tot - (text.break_ns - b0) / reps as u128) as f64 / 1e3);
        let (b0, c0) = (text.break_ns, text.calls);
        let t0 = Instant::now();
        for i in 0..reps {
            { let c = t.get_node_context_mut(leaves[100]).unwrap(); c.text = format!("changed {i}x"); c.layout = None; c.last = None; }
            t.mark_dirty(leaves[100]).unwrap();
            compute(&mut t, root, &mut text, 1000.0, 3000.0);
        }
        let tot = t0.elapsed().as_nanos() / reps as u128;
        println!("[width-cache={cache}] one text change {:.1}us: line breaking {:.1}us, {} measure calls => rest {:.1}us",
            tot as f64 / 1e3, (text.break_ns - b0) as f64 / reps as f64 / 1e3, (text.calls - c0) / reps as usize,
            (tot - (text.break_ns - b0) / reps as u128) as f64 / 1e3);
    }
}

#[test]
fn scaling_and_fair_relayout() {
    let reps = 100u32;
    for n in [25usize, 100, 400] {
        // Taffy: one deep text change, and relayout with a new width each pass (no cache hits possible)
        let mut text = Text::new();
        let (mut t, root, leaves) = taffy_big(n);
        compute(&mut t, root, &mut text, 1000.0, 3000.0);
        let t0 = Instant::now();
        for i in 0..reps {
            { let c = t.get_node_context_mut(leaves[(n / 4) * 4]).unwrap(); c.text = format!("changed {i}"); c.layout = None; c.last = None; }
            t.mark_dirty(leaves[(n / 4) * 4]).unwrap();
            compute(&mut t, root, &mut text, 1000.0, 3000.0);
        }
        let change = t0.elapsed() / reps;
        let t0 = Instant::now();
        for i in 0..reps { compute(&mut t, root, &mut text, 1000.0 - i as f32 * 0.37, 3000.0 + i as f32); }
        let resize = t0.elapsed() / reps;

        // Masonry: same, unique width each pass
        let sig = std::rc::Rc::new(std::cell::Cell::new(None));
        let s2 = sig.clone();
        let mut h = Harness::with_size(1000, 3000, move || { let s = signal(0u32); s2.set(Some(s)); masonry_big(n, s) });
        h.pump();
        let s = sig.get().unwrap();
        let t0 = Instant::now();
        for i in 0..reps { s.set(i + 1); h.pump(); }
        let mchange = t0.elapsed() / reps;
        let t0 = Instant::now();
        for i in 0..reps { h.resize(1000 - i, 3000 + i); h.pump(); }
        let mresize = t0.elapsed() / reps;
        println!("rows={n:>3} (~{:>4} nodes)  text change: masonry {mchange:>8?} taffy {change:>8?} | resize, unique width: masonry {mresize:>8?} taffy {resize:>8?}",
            n * 13);
    }
}
