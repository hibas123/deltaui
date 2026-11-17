//! Audit measurements against the headless harness. Run: `cargo run --release -- <case>|all`.
//! Every case prints one line per metric; nothing here touches the library source.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use deltaui::low_level::{Stats, with_tree};
use deltaui::prelude::*;
use deltaui::testing::Harness;

struct Counting;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(l.size(), Relaxed);
        LIVE.fetch_add(l.size(), Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(new, Relaxed);
        LIVE.fetch_add(new, Relaxed);
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.realloc(p, l, new) }
    }
}

#[global_allocator]
static A: Counting = Counting;

#[derive(Clone, Copy)]
struct Snap {
    t: Instant,
    allocs: usize,
    bytes: usize,
    stats: Stats,
}

fn snap() -> Snap {
    Snap {
        t: Instant::now(),
        allocs: ALLOCS.load(Relaxed),
        bytes: BYTES.load(Relaxed),
        stats: with_tree(|t| t.stats),
    }
}

fn report(name: &str, s: Snap) {
    let now = snap();
    println!(
        "{name:<58} {:>9.3} ms | allocs {:>8} ({:>10} B) | layouts {:>3} scene_builds {:>6} appends {:>6} culled {:>6}",
        now.t.duration_since(s.t).as_secs_f64() * 1000.0,
        now.allocs - s.allocs,
        now.bytes - s.bytes,
        now.stats.layouts - s.stats.layouts,
        now.stats.scene_builds - s.stats.scene_builds,
        now.stats.scene_appends - s.stats.scene_appends,
        now.stats.culled - s.stats.culled,
    );
}

/// One frame as the desktop host does it: settle (layout + hooks), then build the window scene.
fn frame(h: &mut Harness) {
    h.pump();
    let win = h.window();
    // As the hosts do: one scene per window, refilled every frame.
    SCENE.with_borrow_mut(|scene| {
        with_tree(|t| t.frame_into(win, 1.0, scene));
        std::hint::black_box(&scene);
    });
}

thread_local! {
    static SCENE: std::cell::RefCell<deltaui::imaging::record::Scene> = Default::default();
}

fn live() -> usize {
    LIVE.load(Relaxed)
}

// ---------------------------------------------------------------------------------------------

/// Mount cost and memory per node; cost of a frame in which nothing changed.
fn mount(n: usize) {
    let before = live();
    let s = snap();
    let mut h = Harness::with_size(800, 600, move || {
        scroll(column(
            (0..n)
                .map(|i| row((text(format!("row {i}")), button("ok"))))
                .collect::<Vec<_>>(),
        ))
    });
    report(&format!("mount {n} rows (row+text+button)"), s);
    let nodes = with_tree(|t| t.node_count());
    println!(
        "    nodes {nodes}, live heap after mount {} KB => {} B/node",
        (live() - before) / 1024,
        (live() - before) / nodes.max(1)
    );
    let s = snap();
    frame(&mut h);
    report("  first frame (layout + all visible scenes)", s);
    let s = snap();
    frame(&mut h);
    report("  second frame, nothing changed", s);
    let s = snap();
    for _ in 0..100 {
        frame(&mut h);
    }
    report("  100 frames, nothing changed", s);
}

/// One signal → one text: what a single write costs in a big tree.
fn single_write(n: usize) {
    let mut sig = None;
    let mut h = Harness::with_size(800, 600, || {
        let count = signal(0u32);
        sig = Some(count);
        column((
            text(move || format!("count {}", count.get())),
            scroll(column(
                (0..n)
                    .map(|i| row((text(format!("row {i}")), button("ok"))))
                    .collect::<Vec<_>>(),
            )),
        ))
    });
    let count = sig.unwrap();
    frame(&mut h);
    frame(&mut h);
    let s = snap();
    count.set(1);
    frame(&mut h);
    report(&format!("1 text changes among {n} rows: write + frame"), s);
    // Same length text: does the layout still run?
    let s = snap();
    count.set(2);
    frame(&mut h);
    report("  again (same width text)", s);
    let s = snap();
    count.set(2);
    frame(&mut h);
    report("  set() to the same value", s);
}

/// Hover: how many scenes are rebuilt when the pointer moves between plain rows.
fn hover(n: usize) {
    let mut h = Harness::with_size(800, 600, move || {
        scroll(column(
            (0..n)
                .map(|i| {
                    container(row((text(format!("row {i}")), button("ok"))))
                        .style(|s| s.padding(4.0))
                })
                .collect::<Vec<_>>(),
        ))
    });
    frame(&mut h);
    h.mouse_move((300.0, 10.0));
    frame(&mut h);
    let s = snap();
    for i in 0..50 {
        h.mouse_move((300.0, 12.0 + (i as f64) * 9.0));
        frame(&mut h);
    }
    report(
        &format!("50 mouse moves over plain rows ({n} rows) + frames"),
        s,
    );
    let s = snap();
    for i in 0..50 {
        h.mouse_move((300.5 + (i % 2) as f64, 200.0));
    }
    report("  50 mouse moves inside one row, no frame", s);
}

/// Keyed list operations.
fn list_ops(n: usize) {
    let mut sig = None;
    let mut h = Harness::with_size(400, 300, || {
        let items = signal((0..n).collect::<Vec<usize>>());
        sig = Some(items);
        scroll(for_each(
            move || items.get(),
            |i| *i,
            |i| text(format!("item {i}")),
        ))
    });
    let items = sig.unwrap();
    frame(&mut h);
    let s = snap();
    items.update(|l| l.push(n));
    frame(&mut h);
    report(&format!("for_each {n}: append one + frame"), s);
    let s = snap();
    items.update(|l| l.insert(0, n + 1));
    frame(&mut h);
    report("  prepend one + frame", s);
    let s = snap();
    items.update(|l| {
        let last = l.pop().unwrap();
        l.insert(0, last);
    });
    frame(&mut h);
    report("  move last to front + frame", s);
    let s = snap();
    items.update(|l| {
        let first = l.remove(0);
        l.push(first);
    });
    frame(&mut h);
    report("  move first to end + frame", s);
    let s = snap();
    items.update(|l| l.reverse());
    frame(&mut h);
    report("  reverse + frame", s);
    let s = snap();
    items.update(|l| {
        l.remove(l.len() / 2);
    });
    frame(&mut h);
    report("  remove one in the middle + frame", s);
    let s = snap();
    items.update(|_| {});
    frame(&mut h);
    report("  update() without a change + frame", s);
}

/// Wrapped paragraphs: layout cost on resize (line breaking per measure call).
fn wrapped_text(n: usize) {
    let lorem = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor \
                 incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud \
                 exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat.";
    let s = snap();
    let mut h = Harness::with_size(800, 600, move || {
        scroll(column(
            (0..n)
                .map(|i| text(format!("{i} {lorem}")).wrap())
                .collect::<Vec<_>>(),
        ))
    });
    frame(&mut h);
    report(&format!("{n} wrapped paragraphs: mount + first frame"), s);
    let s = snap();
    h.resize(790, 600);
    frame(&mut h);
    report("  resize by 10 px + frame", s);
    let s = snap();
    for w in 0..20 {
        h.resize(780 - w * 5, 600);
        frame(&mut h);
    }
    report("  20 resize steps + frames", s);
}

/// A long text area: what the caret blink (scene invalidation) and one typed key cost.
fn text_area_long(lines: usize) {
    let mut sig = None;
    let mut h = Harness::with_size(800, 600, || {
        let value = signal(
            (0..lines)
                .map(|i| format!("line {i}: the quick brown fox jumps over the lazy dog"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        sig = Some(value);
        text_area(value).style(|s| s.fill_width().height(500.0))
    });
    frame(&mut h);
    let input = h.inputs()[0];
    h.focus(input);
    frame(&mut h);
    let s = snap();
    h.animate(600); // one caret blink
    frame(&mut h);
    report(&format!("text_area {lines} lines: caret blink + frame"), s);
    let s = snap();
    h.type_text("x");
    frame(&mut h);
    report("  type one character + frame", s);
    let s = snap();
    h.press_key(NamedKey::ArrowLeft);
    frame(&mut h);
    report("  arrow left + frame", s);
}

/// Theme switch with many nodes.
fn theme_switch(n: usize) {
    let mut h = Harness::with_size(800, 600, move || {
        scroll(column(
            (0..n)
                .map(|i| row((text(format!("row {i}")), button("ok"))))
                .collect::<Vec<_>>(),
        ))
    });
    frame(&mut h);
    let s = snap();
    set_theme(Theme::light());
    frame(&mut h);
    report(&format!("theme switch dark→light with {n} rows + frame"), s);
    set_theme(Theme::dark());
    frame(&mut h);
}

/// The accessibility tree as built on every frame while a screen reader is active.
fn a11y(n: usize) {
    let mut count = None;
    let mut h = Harness::with_size(800, 600, || {
        let c = signal(0u32);
        count = Some(c);
        column((
            text(move || format!("count {}", c.get())),
            scroll(column(
                (0..n)
                    .map(|i| row((text(format!("row {i}")), button("ok"))))
                    .collect::<Vec<_>>(),
            )),
        ))
    });
    let count = count.unwrap();
    frame(&mut h);
    let s = snap();
    let update = h.accessibility_tree();
    report(
        &format!(
            "accessibility tree for {n} rows ({} nodes)",
            update.nodes.len()
        ),
        s,
    );
    // What a running screen reader gets after each frame.
    let s = snap();
    let update = h.accessibility_changes();
    report(
        &format!(
            "  update, nothing changed ({} nodes sent)",
            update.nodes.len()
        ),
        s,
    );
    count.set(1);
    frame(&mut h);
    let s = snap();
    let update = h.accessibility_changes();
    report(
        &format!(
            "  update, one text changed ({} nodes sent)",
            update.nodes.len()
        ),
        s,
    );
}

/// The reactive core alone.
fn reactive(n: usize) {
    use deltaui::reactive::{Owner, create_root};
    let before = live();
    let s = snap();
    let (signals, owner): (Vec<Signal<u32>>, Owner) =
        create_root(|| (0..n).map(|i| signal(i as u32)).collect());
    report(&format!("create {n} signals"), s);
    println!("    {} B per signal", (live() - before) / n);
    owner.dispose();
    drop(signals);

    let before = live();
    let ((src, hits), owner) = create_root(|| {
        let src = signal(0u32);
        let hits = std::rc::Rc::new(std::cell::Cell::new(0usize));
        for _ in 0..n {
            let hits = hits.clone();
            effect(move || {
                src.get();
                hits.set(hits.get() + 1);
            });
        }
        (src, hits)
    });
    println!("    {} B per effect (1 source)", (live() - before) / n);
    let s = snap();
    src.set(1);
    report(&format!("one write → {n} effects ({} runs)", hits.get()), s);
    owner.dispose();

    // A memo chain: is propagation recursive?
    for depth in [1_000usize, 10_000, 50_000] {
        let ok = std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let ((src, last), owner) = create_root(|| {
                    let src = signal(0u64);
                    let mut last = memo(move || src.get());
                    for _ in 0..depth {
                        let prev = last;
                        last = memo(move || prev.get() + 1);
                    }
                    (src, last)
                });
                src.set(1);
                let v = last.get();
                owner.dispose();
                v
            })
            .unwrap()
            .join();
        println!(
            "    memo chain depth {depth} on an 8 MB stack: {}",
            if ok.is_ok() { "ok" } else { "CRASH" }
        );
    }
}

/// Nodes that are built but never mounted: are they freed?
fn leaks() {
    let mut sig = None;
    let mut h = Harness::with_size(400, 300, || {
        let page = signal(0usize);
        sig = Some(page);
        dynamic(
            move || page.get(),
            |p| {
                column(
                    (0..200)
                        .map(|i| row((text(format!("page {p} row {i}")), button("ok"))))
                        .collect::<Vec<_>>(),
                )
            },
        )
    });
    let page = sig.unwrap();
    frame(&mut h);
    let (n0, l0) = (with_tree(|t| t.node_count()), live());
    for i in 1..=200 {
        page.set(i);
        frame(&mut h);
    }
    let (n1, l1) = (with_tree(|t| t.node_count()), live());
    println!(
        "dynamic page swapped 200x: nodes {n0} → {n1}, live heap {} KB → {} KB",
        l0 / 1024,
        l1 / 1024
    );

    // A view that is built and dropped without being put into the tree.
    let n0 = with_tree(|t| t.node_count());
    for _ in 0..1000 {
        let e = deltaui::View::build(row((text("orphan"), button("x"))));
        std::hint::black_box(e);
    }
    let n1 = with_tree(|t| t.node_count());
    println!("1000 views built and dropped unmounted: nodes {n0} → {n1}");
    drop(h);
    let n2 = with_tree(|t| t.node_count());
    println!("after the harness is dropped: nodes {n2}");
}

/// Memory and build time per widget kind.
fn mem(n: usize) {
    fn one<V: View>(name: &str, n: usize, make: impl Fn(usize) -> V + 'static) {
        let before = live();
        let (a0, b0) = (ALLOCS.load(Relaxed), BYTES.load(Relaxed));
        let nodes0 = with_tree(|t| t.node_count());
        let t0 = Instant::now();
        let mut h = Harness::with_size(800, 600, move || {
            scroll(column((0..n).map(&make).collect::<Vec<_>>()))
        });
        let build = t0.elapsed();
        frame(&mut h);
        let nodes = with_tree(|t| t.node_count()) - nodes0;
        println!(
            "{name:<34} {:>6.1} us/item build | {:>6} B live/item | {:>4} allocs/item, {:>7} B allocated/item | {:.1} nodes/item",
            build.as_secs_f64() * 1e6 / n as f64,
            (live() - before) / n,
            (ALLOCS.load(Relaxed) - a0) / n,
            (BYTES.load(Relaxed) - b0) / n,
            nodes as f64 / n as f64,
        );
    }
    one("empty container", n, |_| container(empty()));
    one("text (static)", n, |i| text(format!("row {i}")));
    one("text (reactive closure)", n, |i| {
        let s = signal(i);
        text(move || format!("row {}", s.get()))
    });
    one("button", n, |_| button("ok"));
    one("checkbox", n, |_| checkbox(signal(false), "check"));
    one("text_input", n, |_| text_input(signal(String::new())));
    one("slider", n, |_| slider(signal(0.5), 0.0..=1.0));
    one("card(text)", n, |i| card(text(format!("row {i}"))));
    one("show(false) (nothing rendered)", n, |_| {
        show(|| false, || text("x"))
    });
}

/// Hover over buttons: scenes rebuilt per hover change.
fn hover_buttons() {
    let mut h = Harness::with_size(800, 600, move || {
        scroll(column(
            (0..200)
                .map(|i| {
                    card(row((
                        text(format!("row {i}")),
                        text("some more text in the card"),
                        button("ok"),
                    )))
                })
                .collect::<Vec<_>>(),
        ))
    });
    frame(&mut h);
    let buttons = h.find_role(deltaui::accesskit::Role::Button);
    let visible: Vec<_> = buttons.iter().take(8).copied().collect();
    h.hover(visible[0]);
    frame(&mut h);
    let s = snap();
    for b in &visible[1..] {
        h.hover(*b);
        frame(&mut h);
    }
    report("7 hover changes button→button (inside cards) + frames", s);
    // The text inside the card, which has no hover style at all.
    let texts = h.find_texts("some more text in the card");
    let s = snap();
    for t in texts.iter().take(7) {
        h.mouse_move(h.center_of(*t));
        frame(&mut h);
    }
    report("7 pointer moves card→card over plain text + frames", s);
}

/// Does the heap grow when a `dynamic` page is swapped again and again?
fn leak_growth() {
    let mut sig = None;
    let mut h = Harness::with_size(400, 300, || {
        let page = signal(0usize);
        sig = Some(page);
        dynamic(
            move || page.get(),
            |p| {
                column(
                    (0..200)
                        .map(|i| row((text(format!("page {p} row {i}")), button("ok"))))
                        .collect::<Vec<_>>(),
                )
            },
        )
    });
    let page = sig.unwrap();
    frame(&mut h);
    let mut i = 0;
    for target in [100usize, 200, 400, 800, 1600, 3200] {
        while i < target {
            i += 1;
            page.set(i);
            frame(&mut h);
        }
        println!(
            "after {target:>5} swaps: nodes {}, live heap {} KB",
            with_tree(|t| t.node_count()),
            live() / 1024
        );
    }
}

/// The text area's scene rebuild alone (what a caret blink triggers), without waiting.
fn textarea_blink(lines: usize) {
    let mut h = Harness::with_size(800, 600, || {
        let value = signal(
            (0..lines)
                .map(|i| format!("line {i}: the quick brown fox jumps over the lazy dog"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        text_area(value).style(|s| s.fill_width().height(500.0))
    });
    frame(&mut h);
    let input = h.inputs()[0];
    h.focus(input);
    frame(&mut h);
    let all = h.all_nodes();
    let s = snap();
    for _ in 0..10 {
        with_tree(|t| {
            for id in &all {
                t.invalidate(*id);
            }
        });
        frame(&mut h);
    }
    report(
        &format!("text_area {lines} lines: 10 repaints (as a caret blink does)"),
        s,
    );
}

/// HiDPI: the hosts copy the whole window scene through `append_transformed` when scale != 1.
fn scale_copy() {
    use deltaui::imaging::record::Scene;
    use deltaui::kurbo::Affine;
    let mut h = Harness::with_size(1920, 1080, move || {
        scroll(column(
            (0..400)
                .map(|i| {
                    card(row((
                        text(format!("row {i}")),
                        text("some more text in the card to have glyphs"),
                        button("ok"),
                        checkbox(signal(false), "check"),
                    )))
                })
                .collect::<Vec<_>>(),
        ))
    });
    frame(&mut h);
    let win = h.window();
    let n = 200;
    let t0 = Instant::now();
    for _ in 0..n {
        let scene = with_tree(|t| t.frame(win));
        std::hint::black_box(&scene);
    }
    let build = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
    let logical = with_tree(|t| t.frame(win));
    let (a0, b0) = (ALLOCS.load(Relaxed), BYTES.load(Relaxed));
    let t0 = Instant::now();
    for _ in 0..n {
        let mut s = Scene::new();
        s.append_transformed(&logical, Affine::scale(2.0));
        std::hint::black_box(&s);
    }
    let copy = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
    println!(
        "1920x1080 window of cards: frame() {build:.3} ms; extra scale copy {copy:.3} ms (+{:.0}%), {} allocs, {} KB per copy",
        copy / build * 100.0,
        (ALLOCS.load(Relaxed) - a0) / n,
        (BYTES.load(Relaxed) - b0) / n / 1024
    );
}

fn main() {
    let case = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    let all = case == "all";
    let run = |name: &str| all || case == name;
    if run("mount") {
        mount(1_000);
        mount(10_000);
    }
    if run("write") {
        single_write(100);
        single_write(10_000);
    }
    if run("hover") {
        hover(1_000);
    }
    if run("list") {
        list_ops(1_000);
        list_ops(5_000);
    }
    if run("wrap") {
        wrapped_text(500);
    }
    if run("textarea") {
        text_area_long(200);
        text_area_long(5_000);
    }
    if run("theme") {
        theme_switch(2_000);
    }
    if run("a11y") {
        a11y(2_000);
    }
    if run("reactive") {
        reactive(100_000);
    }
    if run("sizes") {
        println!(
            "size_of Style {} B, taffy::Style {} B, Theme {} B, Handlers {} B, Spec {} B, TextStyle {} B",
            std::mem::size_of::<deltaui::Style>(),
            std::mem::size_of::<deltaui::taffy::Style>(),
            std::mem::size_of::<Theme>(),
            std::mem::size_of::<deltaui::low_level::Handlers>(),
            std::mem::size_of::<deltaui::low_level::Spec>(),
            std::mem::size_of::<deltaui::low_level::TextStyle>()
        );
    }
    if run("mem") {
        mem(2_000);
    }
    if run("hoverb") {
        hover_buttons();
    }
    if run("growth") {
        leak_growth();
    }
    if run("blink") {
        textarea_blink(200);
        textarea_blink(1_000);
        textarea_blink(5_000);
    }
    if run("scale") {
        scale_copy();
    }
    if run("leaks") {
        leaks();
    }
}
