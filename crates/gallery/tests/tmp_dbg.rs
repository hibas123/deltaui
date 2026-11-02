use deltaui::persist::persisted;
use deltaui::testing::Harness;
fn walk(h: &Harness, id: deltaui::NodeId, depth: usize, w: f64) {
    let r = h.rect_of(id);
    if depth >= 8 && depth < 13 && r.width() > 0.0 && r.y0 < 700.0 && r.y0 > 170.0 {
        eprintln!("DBG {}{:?} {:.0}..{:.0} y{:.0} w={:.0} {:?}", "  ".repeat(depth), id, r.x0, r.x1, r.y0, r.width(), h.texts(id).join("|").chars().take(30).collect::<String>());
    }
    for c in h.widget(id).children() { walk(h, c.id(), depth + 1, w); }
}
#[test]
fn t() {
    let page = std::env::var("PAGE").unwrap();
    let saved = persisted("page", String::new());
    saved.set(page);
    let mut h = Harness::with_size(320, 1500, gallery::app);
    h.pump();
    h.animate(100);
    walk(&h, h.layer_roots()[0], 0, 320.0);
    let id = h.all_nodes().into_iter().find(|n| format!("{:?}", n).contains("4294968659")).unwrap();
    eprintln!("STYLE {}", h.debug_style(id));
}
