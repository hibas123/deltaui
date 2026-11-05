#![cfg(feature = "chart")]
use deltaui::testing::Harness;
use deltaui::*;

#[test]
fn charts_render_and_hover() {
    let mut h = Harness::with_size(520, 640, || {
        column((
            bar_chart(|| {
                ChartData::new(["Mon", "Tue", "Wed"])
                    .series(series("in", [3.0, 5.0, 2.0]))
                    .series(series("out", [1.0, 2.0, 4.0]))
            })
            .stacked(),
            line_chart(|| {
                ChartData::new(["a", "b", "c", "d"]).series(series("x", [1.0, 4.0, 2.0, 5.0]))
            })
            .area(),
            row((
                donut_chart(|| {
                    ChartData::new(["Rust", "Go", "C"]).series(series("share", [5.0, 3.0, 2.0]))
                }),
                sparkline(|| vec![1.0, 3.0, 2.0, 5.0]),
            )),
        ))
        .style(|s| s.gap(10.0))
    });
    h.render();
    h.mouse_move((100.0, 100.0));
    h.pump();
    snapshot_to(&mut h, "chart");
}

fn snapshot_to(h: &mut Harness, name: &str) {
    if let Ok(dir) = std::env::var("SNAPSHOT_DIR") {
        h.render().save(format!("{dir}/{name}.png")).unwrap();
    }
}
