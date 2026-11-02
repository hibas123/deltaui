//! The layout features not covered by compare.rs: scrolling, stacking, wrapping text in flex,
//! percent sizes, custom leaves, measure-then-decide rows.
mod common;
use common::*;
use deltaui::prelude::*;
use deltaui::testing::Harness;
use taffy::prelude::*;
use taffy::Style;

const LONG: &str = "A wrapping line of text that is long enough to need several lines in a narrow row next to an icon.";

fn find(h: &Harness, s: &str) -> masonry::kurbo::Rect { extent(h, h.find_text(s).unwrap_or_else(|| panic!("no {s}"))) }

#[test]
fn s1_scroll_with_fill_width_content() {
    let mut h = Harness::with_size(800, 300, || {
        scroll(column((
            text("short"),
            row((container(text("A")).flex(1.0), container(text("B")).flex(1.0))).style(|s| s.gap(10.0)),
            column((0..30).map(|i| text(format!("line {i}"))).collect::<Vec<_>>()),
        )).style(|s| s.fill_width()))
    });
    h.pump();
    let mut f = Fonts::new();
    let mut t = Tree::new();
    let short = ttext(&mut t, "short");
    let a_t = ttext(&mut t, "A"); let b_t = ttext(&mut t, "B");
    let a = node(&mut t, Style { flex_grow: 1.0, flex_basis: auto(), align_items: AlignItems::STRETCH, ..tcol(0.0) }, &[a_t]);
    let b = node(&mut t, Style { flex_grow: 1.0, flex_basis: auto(), align_items: AlignItems::STRETCH, ..tcol(0.0) }, &[b_t]);
    let r = node(&mut t, Style { align_self: Some(AlignItems::STRETCH), ..trow(10.0) }, &[a, b]);
    let lines: Vec<_> = (0..30).map(|i| ttext(&mut t, &format!("line {i}"))).collect();
    let last = *lines.last().unwrap();
    let ls = node(&mut t, tcol(8.0), &lines);
    // content: stretches to the viewport width, never shrinks vertically
    let content = node(&mut t, Style { align_self: Some(AlignItems::STRETCH), flex_shrink: 0.0, ..tcol(8.0) }, &[short, r, ls]);
    let viewport = node(&mut t, Style { overflow: taffy::Point { x: taffy::Overflow::Hidden, y: taffy::Overflow::Scroll },
        flex_grow: 1.0, min_size: Size { width: auto(), height: length(0.0) }, align_self: Some(AlignItems::STRETCH), ..tcol(0.0) }, &[content]);
    let root = node(&mut t, Style { size: Size { width: length(800.0), height: length(300.0) }, ..tcol(0.0) }, &[viewport]);
    compute(&mut t, root, &mut f, 800.0, 300.0);
    let mut worst = 0.0f64;
    for (l, id) in [("A", a_t), ("B", b_t), ("line 29", last)] {
        worst = worst.max(cmp("scroll", l, find(&h, l), abs(&t, root, id)));
    }
    let vp = t.layout(viewport).unwrap();
    println!("[scroll] viewport {}x{}, scrollable overflow {:?} (scroll_width/height: {}/{})", vp.size.width, vp.size.height,
        vp.scrollable_overflow_rect, vp.scroll_width(), vp.scroll_height());
    assert!(worst <= 1.0, "scroll content positions differ by {worst}");
}

#[test]
fn s2_scroll_max_height() {
    for lines in [2usize, 10] {
        let mut h = Harness::with_size(400, 400, move || {
            column((
                scroll(column((0..lines).map(|i| text(format!("row {i}"))).collect::<Vec<_>>())).max_height(100.0),
                text("below"),
            ))
        });
        h.pump();
        let mut f = Fonts::new();
        let mut t = Tree::new();
        let rows: Vec<_> = (0..lines).map(|i| ttext(&mut t, &format!("row {i}"))).collect();
        let content = node(&mut t, Style { flex_shrink: 0.0, ..tcol(8.0) }, &rows);
        let vp = node(&mut t, Style { overflow: taffy::Point { x: taffy::Overflow::Hidden, y: taffy::Overflow::Scroll },
            max_size: Size { width: auto(), height: length(100.0) }, align_self: Some(AlignItems::STRETCH), ..tcol(0.0) }, &[content]);
        let below = ttext(&mut t, "below");
        let root = node(&mut t, Style { size: Size { width: length(400.0), height: length(400.0) }, ..tcol(8.0) }, &[vp, below]);
        compute(&mut t, root, &mut f, 400.0, 400.0);
        let d = cmp(&format!("scroll max_height, {lines} rows"), "below", find(&h, "below"), abs(&t, root, below));
        println!("[scroll max_height, {lines} rows] viewport height {}", t.layout(vp).unwrap().size.height);
        assert!(d <= 1.0);
    }
}

#[test]
fn s3_zstack_and_absolute() {
    let mut h = Harness::with_size(500, 300, || {
        zstack((
            container(empty()).style(|s| s.size(240.0, 120.0)),
            text("new").align_self(UnitPoint::TOP_RIGHT),
            text("center").align_self(UnitPoint::CENTER),
            text("bottom left").align_self(UnitPoint::BOTTOM_LEFT),
        )).style(|s| s)
    });
    h.pump();
    let mut f = Fonts::new();
    let mut t = Tree::new();
    let bg = fixed(&mut t, 240.0, 120.0);
    let (n, c, bl) = (ttext(&mut t, "new"), ttext(&mut t, "center"), ttext(&mut t, "bottom left"));
    let place = |st: &mut Style, j: AlignItems, a: AlignItems| { st.justify_self = Some(j); st.align_self = Some(a); };
    let mut s = Style::default(); place(&mut s, AlignItems::END, AlignItems::START); t.set_style(n, s).unwrap();
    let mut s = Style::default(); place(&mut s, AlignItems::CENTER, AlignItems::CENTER); t.set_style(c, s).unwrap();
    let mut s = Style::default(); place(&mut s, AlignItems::START, AlignItems::END); t.set_style(bl, s).unwrap();
    let mut s = Style::default(); place(&mut s, AlignItems::CENTER, AlignItems::CENTER); t.set_style(bg, s).unwrap();
    // ZStack as a one-cell grid: every child in cell (1,1), the cell sized by the largest child
    let stack = node(&mut t, Style { display: Display::Grid, flex_grow: 1.0, align_self: Some(AlignItems::STRETCH), grid_template_columns: vec![auto()], grid_template_rows: vec![auto()], ..Default::default() }, &[bg, n, c, bl]);
    for id in [bg, n, c, bl] {
        let mut s = t.style(id).unwrap().clone();
        s.grid_row = Line { start: line(1), end: taffy::style_helpers::span(1) }; s.grid_column = Line { start: line(1), end: taffy::style_helpers::span(1) };
        t.set_style(id, s).unwrap();
    }
    let root = node(&mut t, Style { size: Size { width: length(500.0), height: length(300.0) }, align_items: AlignItems::FLEX_START, ..tcol(0.0) }, &[stack]);
    compute(&mut t, root, &mut f, 500.0, 300.0);
    let mut worst = 0.0f64;
    for (l, id) in [("new", n), ("center", c), ("bottom left", bl)] { worst = worst.max(cmp("zstack", l, find(&h, l), abs(&t, root, id))); }
    // Place / overlay: an absolutely positioned child with insets
    let mut t2 = Tree::new();
    let child = fixed(&mut t2, 50.0, 20.0);
    let mut s = t2.style(child).unwrap().clone();
    s.position = Position::Absolute; s.inset = taffy::Rect { left: auto(), top: auto(), right: length(10.0), bottom: length(10.0) };
    t2.set_style(child, s).unwrap();
    let parent = node(&mut t2, Style { position: Position::Relative, size: Size { width: length(200.0), height: length(100.0) }, ..Default::default() }, &[child]);
    let outer = node(&mut t2, Style { size: Size { width: length(400.0), height: length(400.0) }, ..tcol(0.0) }, &[parent]);
    compute(&mut t2, outer, &mut f, 400.0, 400.0);
    let r = abs(&t2, outer, child);
    println!("[absolute] child at ({}, {}) {}x{}, expected (140, 70)", r.x0, r.y0, r.width(), r.height());
    assert!((r.x0 - 140.0).abs() < 0.5 && (r.y0 - 70.0).abs() < 0.5);
    assert!(worst <= 1.0, "zstack deviates by {worst}");
}

#[test]
fn s4_wrapping_text_next_to_fixed_icon() {
    for width in [260u32, 520] {
        let mut h = Harness::with_size(width, 300, || {
            column((row((container(empty()).style(|s| s.size(20.0, 20.0)), text(LONG).wrap().flex(1.0))).style(|s| s.gap(8.0)), text("after")))
                .style(|s| s.padding(12.0).fill_width())
        });
        h.pump();
        let mut f = Fonts::new();
        let mut t = Tree::new();
        let icon = fixed(&mut t, 20.0, 20.0);
        let long = ttext(&mut t, LONG);
        let mut ls = t.style(long).unwrap().clone(); ls.flex_grow = 1.0; ls.flex_basis = length(0.0); ls.min_size.width = length(0.0); t.set_style(long, ls).unwrap();
        let r = node(&mut t, Style { align_self: Some(AlignItems::STRETCH), ..trow(8.0) }, &[icon, long]);
        let after = ttext(&mut t, "after");
        let root = node(&mut t, Style { size: Size { width: length(width as f32), height: auto() }, padding: pad(12.0), ..tcol(8.0) }, &[r, after]);
        compute(&mut t, root, &mut f, width as f32, 300.0);
        let a = cmp(&format!("wrap in row, {width}px"), "after", find(&h, "after"), abs(&t, root, after));
        let b = cmp(&format!("wrap in row, {width}px"), "text", find(&h, LONG), abs(&t, root, long));
        assert!(a <= 1.0 && b <= 1.5, "deviation {a} / {b}");
    }
}

#[test]
fn s5_ratio_width_and_custom_leaf() {
    let mut h = Harness::with_size(800, 300, || {
        column((container(text("half")).style(|s| s.width_ratio(0.5)), text("x"))).style(|s| s.fill_width())
    });
    h.pump();
    let mut f = Fonts::new();
    let mut t = Tree::new();
    let half_t = ttext(&mut t, "half");
    let half = node(&mut t, Style { size: Size { width: percent(0.5), height: auto() }, align_items: AlignItems::STRETCH, ..tcol(0.0) }, &[half_t]);
    let x = ttext(&mut t, "x");
    // custom leaf whose height follows its width (an image, a chart)
    let img = t.new_leaf_with_context(Style { align_self: Some(AlignItems::STRETCH), ..Default::default() }, Ctx::Ratio(0.5)).unwrap();
    let root = node(&mut t, Style { size: Size { width: length(800.0), height: auto() }, ..tcol(0.0) }, &[half, x, img]);
    compute(&mut t, root, &mut f, 800.0, 300.0);
    let d = cmp("ratio", "half text", find(&h, "half"), abs(&t, root, half_t));
    let w = t.layout(half).unwrap().size.width;
    let r = abs(&t, root, img);
    println!("[ratio] half width {w} (expect 400); custom ratio leaf stretches to {}x{} (expect 800x400)", r.width(), r.height());
    assert!(d <= 1.0 && (w - 400.0).abs() < 0.5 && (r.height() - 400.0).abs() < 0.5);
}

#[test]
fn s6_overflow_row_measure_then_decide() {
    let mut f = Fonts::new();
    let mut t = Tree::new();
    let items: Vec<_> = (0..10).map(|i| { let n = ttext(&mut t, &format!("Item number {i}")); node(&mut t, Style { padding: pad(6.0), flex_shrink: 0.0, ..tcol(0.0) }, &[n]) }).collect();
    let more = ttext(&mut t, "+9 more");
    let row_id = node(&mut t, Style { size: Size { width: length(400.0), height: auto() }, ..trow(4.0) }, &[items.clone(), vec![more]].concat());
    let start = std::time::Instant::now();
    compute(&mut t, row_id, &mut f, 400.0, 100.0);
    // pass 2: hide what doesn't fit (leaving room for the "+N more" label), show the label only if something is hidden
    let room = 400.0 - t.layout(more).unwrap().size.width - 4.0;
    let mut hidden = 0;
    for it in &items {
        let l = t.layout(*it).unwrap();
        if l.location.x + l.size.width > room {
            let mut s = t.style(*it).unwrap().clone(); s.display = Display::None; t.set_style(*it, s).unwrap(); hidden += 1;
        }
    }
    compute(&mut t, row_id, &mut f, 400.0, 100.0);
    println!("[overflow row] two passes in {:?}: {hidden} of 10 items hidden, '+N more' placed at x={}", start.elapsed(), t.layout(more).unwrap().location.x);
    assert!(hidden > 0 && hidden < 10);
}
