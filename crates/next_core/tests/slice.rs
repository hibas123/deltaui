//! The slice against Masonry: the same page in both, geometry compared; signals, input, scroll.
use std::time::Instant;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui_reactive::{Owner, signal};
use masonry::imaging::ImageRenderer as _;
use masonry::kurbo::Rect;
use masonry::peniko::Color;
use next_core as nc;
use taffy::prelude::*;

const LOREM: &str = "Wrapped text next to a spinner: it takes the remaining width and breaks into lines when the window is narrow.";
const NAMES: [&str; 3] = ["Grid", "Overlay", "Split"];

fn c(r: u8, g: u8, b: u8) -> Color { Color::from_rgb8(r, g, b) }
fn swatches() -> [(Color, &'static str); 5] {
    [(c(59, 130, 246), "1"), (c(16, 185, 129), "2"), (c(245, 158, 11), "3"), (c(239, 68, 68), "4 (spans two columns)"), (c(139, 92, 246), "5")]
}

// ---------------------------------------------------------------- the new core
fn new_tree() -> std::rc::Rc<std::cell::RefCell<nc::Tree>> {
    nc::install(nc::Tree::new(Some(masonry::testing::ROBOTO), Some("Roboto")))
}

fn new_page(tab: deltaui_reactive::Signal<usize>) -> nc::N {
    use nc::*;
    let tabs = row((0..3).map(|i| button(NAMES[i], move || tab.set(i)).bg_fn(move || if tab.get() == i { c(59, 90, 200) } else { c(52, 58, 72) })).collect::<Vec<_>>());
    let sw = swatches();
    let cell = |i: usize| boxed(label(sw[i].1)).pad(14.0).bg(sw[i].0);
    let grid_tab = boxed(
        grid(3, [(0, 0, 1, 1, cell(0)), (1, 0, 1, 1, cell(1)), (2, 0, 1, 1, cell(2)), (0, 1, 2, 1, cell(3)), (2, 1, 1, 1, cell(4))]).width(480.0),
    );
    let overlay = boxed(zstack([
        (spacer(240.0, 120.0).bg(c(40, 46, 60)), AlignItems::CENTER, AlignItems::CENTER),
        (label("new"), AlignItems::END, AlignItems::START),
        (label("zstack: layered children"), AlignItems::CENTER, AlignItems::CENTER),
        (boxed(label("bottom left")).pad(8.0), AlignItems::START, AlignItems::END),
    ]));
    let split = row([boxed(label("Left pane")).grow(4.0).style(|s| s.flex_basis = length(0.0)), boxed(label("Right pane")).grow(6.0).style(|s| s.flex_basis = length(0.0))]).fill_width();
    let content = col([
        grid_tab.show_if(move || tab.get() == 0),
        overlay.show_if(move || tab.get() == 1),
        boxed(split).show_if(move || tab.get() == 2),
    ]);
    let body = col([
        tabs,
        boxed(content).pad(14.0).bg(c(33, 37, 46)).radius(8.0),
        spacer(0.0, 1.0).fill_width().bg(c(70, 76, 90)),
        row([spacer(20.0, 20.0).bg(c(59, 130, 246)), paragraph(LOREM).grow(1.0).style(|s| s.flex_basis = length(0.0))]).align_self(AlignItems::STRETCH),
        label("You can select and copy this text."),
    ]);
    boxed(body).pad(16.0).fill_width()
}

fn new_window(w: u32, h: u32) -> (std::rc::Rc<std::cell::RefCell<nc::Tree>>, Owner, deltaui_reactive::Signal<usize>) {
    let tree = new_tree();
    let owner = Owner::new_root();
    let tab = owner.with(|| signal(0usize));
    let root = owner.with(|| new_page(tab));
    nc::with_tree(|t| { t.set_root(root.0); t.style_mut(root.0, |s| s.size = Size { width: length(w as f32), height: auto() }); });
    let _ = h;
    (tree, owner, tab)
}

fn raster(scene: &mut masonry::imaging::record::Scene, w: u32, h: u32, r: &mut imaging_vello_cpu::VelloCpuRenderer) -> image::RgbaImage {
    let img = r.render_source(scene, w, h).expect("render");
    image::RgbaImage::from_vec(img.width, img.height, img.data).unwrap()
}

fn click_at(x: f64, y: f64) {
    nc::with_tree(|t| t.pointer_move(x, y));
    nc::with_tree(|t| t.pointer_down(x, y));
    if let Some(f) = nc::with_tree(|t| t.pointer_up(x, y)) { f(); }
}

// ---------------------------------------------------------------- Masonry reference
fn masonry_page(tab: Signal<usize>) -> impl View {
    let sw = swatches();
    let cell = move |i: usize| container(text(sw[i].1)).style(move |s| s.padding(14.0).background(sw[i].0));
    let grid_tab = move || uniform_grid(3, 2).cell(0, 0, cell(0)).cell(1, 0, cell(1)).cell(2, 0, cell(2)).span(0, 1, 2, 1, cell(3)).cell(2, 1, cell(4))
        .style(|s| s.gap(8.0).width(480.0));
    let overlay = move || zstack((
        container(empty()).style(|s| s.size(240.0, 120.0)),
        text("new").align_self(UnitPoint::TOP_RIGHT),
        text("zstack: layered children").align_self(UnitPoint::CENTER),
        container(text("bottom left")).style(|s| s.padding(8.0)).align_self(UnitPoint::BOTTOM_LEFT),
    ));
    let split = move || split(container(text("Left pane")), container(text("Right pane"))).fraction(0.4);
    let tabs = row((0..3).map(|i| button(NAMES[i]).on_click(move || tab.set(i))).collect::<Vec<_>>());
    column((
        tabs,
        container(column((
            show(move || tab.get() == 0, grid_tab),
            show(move || tab.get() == 1, overlay),
            show(move || tab.get() == 2, split),
        ))).style(|s| s.padding(14.0)),
        divider(),
        row((container(empty()).style(|s| s.size(20.0, 20.0)), text(LOREM).wrap().flex(1.0))),
        text("You can select and copy this text."),
    )).style(|s| s.padding(16.0).fill_width())
}

fn mrect(h: &Harness, label: &str) -> Rect {
    let id = h.find_text(label).unwrap_or_else(|| panic!("masonry: no {label}"));
    let w = h.widget(id);
    w.ctx().window_transform().transform_rect_bbox(w.ctx().border_box())
}

fn find_new(label: &str) -> Rect {
    // The first text node with this string; the tests use unique labels.
    nc::with_tree(|t| t.find_text(label).map(|n| t.rect_of(n))).unwrap_or_else(|| panic!("next: no {label}"))
}

#[test]
fn page_geometry_matches_masonry_and_tabs_switch() {
    let dir = std::env::var("SNAPSHOT_DIR").unwrap_or_else(|_| env!("CARGO_TARGET_TMPDIR").into());
    let (w, h) = (700u32, 420u32);
    let mut hm = Harness::with_size(w, h, move || { let tab = signal(0usize); masonry_page(tab) });
    hm.pump();
    let (_tree, _owner, _tab) = new_window(w, h);
    nc::with_tree(|t| t.layout_if_needed(w as f32, h as f32));

    // Positions relative to the first swatch, so the different button heights of the two themes
    // do not matter; x is absolute.
    let rel = |name: &str, m: Rect, n: Rect, anchor_m: Rect, anchor_n: Rect| {
        let dm = (m.x0, m.y0 - anchor_m.y0, m.width(), m.height());
        let dn = (n.x0, n.y0 - anchor_n.y0, n.width(), n.height());
        let d = (dm.0 - dn.0).abs().max((dm.1 - dn.1).abs()).max((dm.2 - dn.2).abs());
        println!("[{}] {:<26} masonry {:?}  next {:?}", if d <= 1.5 { "ok  " } else { "DIFF" }, name, dm, dn);
        d
    };
    let mut worst = 0.0f64;
    let (am, an) = (mrect(&hm, "1"), find_new("1"));
    for l in ["1", "2", "3", "4 (spans two columns)", "5", LOREM, "You can select and copy this text."] {
        worst = worst.max(rel(&format!("grid tab: {}", &l[..l.len().min(20)]), mrect(&hm, l), find_new(l), am, an));
    }

    // click the Overlay tab in both
    hm.click_text("Overlay");
    hm.pump();
    let b = nc::with_tree(|t| t.find_text("Overlay").map(|n| t.rect_of(n))).unwrap();
    click_at(b.center().x, b.center().y);
    nc::with_tree(|t| t.layout_if_needed(w as f32, h as f32));
    let (am, an) = (mrect(&hm, "zstack: layered children"), find_new("zstack: layered children"));
    for l in ["new", "zstack: layered children", "bottom left"] {
        worst = worst.max(rel(&format!("overlay tab: {l}"), mrect(&hm, l), find_new(l), am, an));
    }
    assert!(worst <= 1.5, "geometry differs by {worst}px");

    // images for a visual comparison
    let mut r = imaging_vello_cpu::VelloCpuRenderer::new(1, 1);
    let mut scene = nc::with_tree(|t| t.frame(w, h));
    raster(&mut scene, w, h, &mut r).save(format!("{dir}/next_overlay.png")).unwrap();
    hm.render().save(format!("{dir}/masonry_overlay.png")).unwrap();
    click_at(b.center().x - 120.0, b.center().y); // the "Grid" tab
    let mut scene = nc::with_tree(|t| t.frame(w, h));
    raster(&mut scene, w, h, &mut r).save(format!("{dir}/next_grid.png")).unwrap();
    println!("images in {dir}");
}

#[test]
fn signals_mark_only_what_changed() {
    let tree = new_tree();
    let owner = Owner::new_root();
    let (count, hot) = owner.with(|| (signal(0u32), signal(false)));
    let (counter, other) = owner.with(|| {
        let counter = nc::label("").text_fn(move || format!("Count: {}", count.get()));
        let other = nc::label("static");
        let tinted = nc::spacer(40.0, 20.0).bg_fn(move || if hot.get() { c(200, 0, 0) } else { c(0, 120, 0) });
        let root = nc::col([counter, other, tinted]);
        nc::with_tree(|t| { t.set_root(root.0); t.style_mut(root.0, |s| s.size = Size { width: length(300.0), height: auto() }); });
        (counter, other)
    });
    let _ = (&tree, other);
    let frame = || { nc::with_tree(|t| { t.frame(300, 200); t.stats }) };
    let s0 = frame();
    let s1 = frame();
    assert_eq!((s1.layouts, s1.scene_builds), (s0.layouts, s0.scene_builds), "an untouched frame does nothing");
    count.set(1);
    let s2 = frame();
    println!("text change:  layouts +{}, scene builds +{}", s2.layouts - s1.layouts, s2.scene_builds - s1.scene_builds);
    assert_eq!(s2.layouts - s1.layouts, 1);
    assert_eq!(s2.scene_builds - s1.scene_builds, 1, "only the changed label is redrawn");
    hot.set(true);
    let s3 = frame();
    println!("paint-only:   layouts +{}, scene builds +{}", s3.layouts - s2.layouts, s3.scene_builds - s2.scene_builds);
    assert_eq!(s3.layouts, s2.layouts, "a color change needs no layout");
    assert_eq!(s3.scene_builds - s2.scene_builds, 1);
    count.set(1); // same value: signals do not notify
    hot.set(true);
    assert_eq!(frame().scene_builds, s3.scene_builds);
    assert_eq!(nc::with_tree(|t| t.text_of(counter.0)), "Count: 1");
}

fn big_page(rows: usize, text_sig: Option<deltaui_reactive::Signal<u32>>) -> nc::N {
    use nc::*;
    let rows: Vec<N> = (0..rows).map(|r| {
        row((0..4).map(|k| {
            let name = label(format!("Name {r}-{k}"));
            let num = if r == rows_marker() && k == 0 && text_sig.is_some() {
                let s = text_sig.unwrap();
                label("").text_fn(move || format!("changed {}", s.get()))
            } else { label(format!("{}", r * k)) };
            boxed(col([name, num])).pad(12.0).radius(6.0).bg(c(33, 37, 46)).border(1.0, c(58, 64, 80)).grow(1.0)
        }).collect::<Vec<_>>())
    }).collect();
    let content = col(rows).pad(8.0).align(AlignItems::STRETCH);
    scroll(content)
}
fn rows_marker() -> usize { 2 }

#[test]
fn benchmark_scroll_and_update() {
    let (w, h) = (1000u32, 700u32);
    let reps = 50u32;
    let mut r = imaging_vello_cpu::VelloCpuRenderer::new(1, 1);

    // --- new core
    let _tree = new_tree();
    let owner = Owner::new_root();
    let sig = owner.with(|| signal(0u32));
    let root = owner.with(|| big_page(100, Some(sig)));
    nc::with_tree(|t| { t.set_root(root.0); t.style_mut(root.0, |s| s.size = Size { width: length(w as f32), height: length(h as f32) }); });
    let n_nodes = nc::with_tree(|t| t.node_count());
    let t0 = Instant::now();
    let mut scene = nc::with_tree(|t| t.frame(w, h));
    let first = t0.elapsed();
    let t0 = Instant::now();
    let _ = raster(&mut scene, w, h, &mut r);
    let first_raster = t0.elapsed();

    let (mut s_scene, mut s_total) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    for i in 0..reps {
        nc::with_tree(|t| t.wheel(500.0, 300.0, 7.0 + (i % 3) as f64));
        let t0 = Instant::now();
        let mut scene = nc::with_tree(|t| t.frame(w, h));
        s_scene += t0.elapsed();
        let _ = raster(&mut scene, w, h, &mut r);
        s_total += t0.elapsed();
    }
    nc::with_tree(|t| t.wheel(500.0, 300.0, -100000.0)); // back to the top, where the changing label is
    let _ = nc::with_tree(|t| t.frame(w, h));
    let before = nc::with_tree(|t| t.stats);
    let (mut u_scene, mut u_total) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    for i in 0..reps {
        sig.set(i + 1);
        let t0 = Instant::now();
        let mut scene = nc::with_tree(|t| t.frame(w, h));
        u_scene += t0.elapsed();
        let _ = raster(&mut scene, w, h, &mut r);
        u_total += t0.elapsed();
    }
    let after = nc::with_tree(|t| t.stats);
    println!("NEXT  ({n_nodes} nodes) first frame: scene {first:?} + raster {first_raster:?}");
    println!("NEXT  scroll frame:       scene {:?}, scene+raster {:?}   (layouts {}, scene builds {})", s_scene / reps, s_total / reps, before.layouts, before.scene_builds);
    println!("NEXT  one text change:    scene {:?}, scene+raster {:?}   (layouts +{}, scene builds +{} per change)", u_scene / reps, u_total / reps,
        (after.layouts - before.layouts) / reps as usize, (after.scene_builds - before.scene_builds) / reps as usize);
    println!("NEXT  culled {} / appended {} nodes over the run", after.culled, after.scene_appends);

    // --- Masonry
    let sig_cell = std::rc::Rc::new(std::cell::Cell::new(None));
    let sc = sig_cell.clone();
    let t0 = Instant::now();
    let mut hm = Harness::with_size(w, h, move || {
        let s = signal(0u32);
        sc.set(Some(s));
        let rows = (0..100usize).map(|r| {
            row((0..4).map(|k| {
                let num = if r == 2 && k == 0 { text(move || format!("changed {}", s.get())) } else { text(format!("{}", r * k)) };
                container(column((text(format!("Name {r}-{k}")), num)))
                    .style(|s| s.padding(12.0).background(c(33, 37, 46)).border(1.0, c(58, 64, 80)).rounded())
                    .flex(1.0)
            }).collect::<Vec<_>>())
        }).collect::<Vec<_>>();
        scroll(column(rows).style(|s| s.padding(8.0).fill_width()))
    });
    hm.pump();
    let _ = hm.render();
    let m_first = t0.elapsed();
    let t0 = Instant::now();
    for i in 0..reps { hm.scroll_wheel(0.0, -(7.0 + (i % 3) as f64)); hm.pump(); let _ = hm.render(); }
    let m_scroll = t0.elapsed() / reps;
    let s = sig_cell.get().unwrap();
    hm.scroll_wheel(0.0, 100000.0); hm.pump(); let _ = hm.render();
    let t0 = Instant::now();
    for i in 0..reps { s.set(i + 1); hm.pump(); let _ = hm.render(); }
    let m_update = t0.elapsed() / reps;
    println!("MASONRY first frame (build+layout+render): {m_first:?}");
    println!("MASONRY scroll frame, scene+raster:        {m_scroll:?}");
    println!("MASONRY one text change, scene+raster:     {m_update:?}");
}

#[test]
fn bench_page_renders_and_updates_live() {
    use std::time::{Duration, Instant};
    let dir = std::env::var("SNAPSHOT_DIR").unwrap_or_else(|_| env!("CARGO_TARGET_TMPDIR").into());
    let (w, h) = (1000u32, 760u32);
    let _tree = new_tree();
    let owner = Owner::new_root();
    let page = owner.with(|| nc::bench::BenchPage::new(true));
    nc::with_tree(|t| { t.set_root(page.root.0); t.style_mut(page.root.0, |s| s.size = Size { width: length(w as f32), height: length(h as f32) }); });
    // the list learns its viewport height from the first layout: sync, lay out, sync again
    nc::sync_virtual();
    let _ = nc::with_tree(|t| t.frame(w, h));
    nc::sync_virtual();
    let mut r = imaging_vello_cpu::VelloCpuRenderer::new(1, 1);
    let mut scene = nc::with_tree(|t| t.frame(w, h));
    raster(&mut scene, w, h, &mut r).save(format!("{dir}/next_bench_0.png")).unwrap();
    let rows_before = nc::with_tree(|t| t.node_count());
    let s0 = nc::with_tree(|t| t.stats);

    // 120 ticks of live data (16 ms apart): everything changes, nothing may panic or leak nodes
    let t0 = Instant::now();
    for i in 0..120u64 {
        let (ran, _) = page.tick(t0 + Duration::from_millis(16 * i));
        assert!(ran);
        nc::sync_virtual();
        let mut scene = nc::with_tree(|t| t.frame(w, h));
        if i == 119 { raster(&mut scene, w, h, &mut r).save(format!("{dir}/next_bench_1.png")).unwrap(); }
    }
    let s1 = nc::with_tree(|t| t.stats);
    println!("nodes {} -> {}; per tick: layouts {:.2}, scene builds {:.0}, appends {:.0}, culled {:.0}",
        rows_before, nc::with_tree(|t| t.node_count()),
        (s1.layouts - s0.layouts) as f64 / 120.0, (s1.scene_builds - s0.scene_builds) as f64 / 120.0,
        (s1.scene_appends - s0.scene_appends) as f64 / 120.0, (s1.culled - s0.culled) as f64 / 120.0);
    assert_eq!(nc::with_tree(|t| t.node_count()), rows_before, "live updates must not create or leak nodes");

    // scroll the people list: rows are built and dropped as it moves
    let before = nc::with_tree(|t| t.node_count());
    let (cx, cy) = (500.0, 600.0);
    for _ in 0..40 {
        nc::with_tree(|t| t.wheel(cx, cy, 60.0));
        nc::sync_virtual();
        let _ = nc::with_tree(|t| t.frame(w, h));
    }
    println!("nodes after scrolling the page: {before} -> {}", nc::with_tree(|t| t.node_count()));
}
