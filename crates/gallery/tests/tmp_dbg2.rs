use deltaui::prelude::*;
use deltaui::testing::Harness;
fn w(h: &Harness, label: &str) {
    let ids = h.find_texts(label);
    eprintln!("RES {label}: {:?}", ids.iter().map(|i| h.rect_of(*i).width()).collect::<Vec<_>>());
}
#[test]
fn t() {
    for variant in 0..4 {
        let mut h = Harness::with_size(320, 400, move || {
            let inner = match variant {
                0 => text_input(signal(String::new())).into_any(),
                1 => text_area(signal(String::new())).into_any(),
                2 => text("a b c d e f g h i j k l m n o p q r s t u v w x y z a b c d e f g h i j k l m n o p q r s").wrap().into_any(),
                _ => slider(signal(0.4), 0.0..=1.0).into_any(),
            };
            scroll(column((container(inner).style(|s| s.padding(10.0)), text("marker"))).style(|s| s.padding(12.0)))
        });
        h.pump();
        let id = h.all_nodes().into_iter().find(|n| h.find_texts("marker").first() == Some(n)).unwrap();
        // the container is the marker's previous sibling: report widths of all nodes at x0=12
        let mut ws = vec![];
        for n in h.all_nodes() { let r = h.rect_of(n); if (r.x0 - 12.0).abs() < 0.5 && r.width() > 0.0 && r.y0 < 80.0 { ws.push(r.width()); } }
        eprintln!("RES variant {variant}: {:?} marker={:?}", ws, id);
    }
}
