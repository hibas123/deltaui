//! Custom drawing and animation: a canvas that redraws when signals change, and `tween`
//! for smooth transitions.
//!
//! `cargo run -p nativegui --example canvas`

use nativegui::masonry::kurbo::{Circle, Rect};
use nativegui::prelude::*;

fn app() -> impl View {
    let expanded = signal(false);
    // Animates smoothly between the two targets whenever `expanded` changes.
    let radius = tween(Duration::from_millis(350), Easing::EaseInOut, move || {
        if expanded.get() { 90.0 } else { 30.0 }
    });
    let spin = signal(0.0f64);
    interval(Duration::from_millis(16), move || {
        spin.update(|a| *a += 0.03)
    });

    let drawing = ui! {
        canvas(
            move |p, size| {
                let t = theme();
                p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), t.control);
                let center = (size.width / 2.0, size.height / 2.0);
                p.fill(Circle::new(center, radius.get()), t.accent).draw();
                let a = spin.get();
                let dot = (center.0 + 110.0 * a.cos(), center.1 + 110.0 * a.sin());
                p.fill(Circle::new(dot, 8.0), t.text).draw();
            },
            style: { size: (360.0, 260.0), radius: 8.0 },
        )
    };

    ui! {
        column(align: Align::Center) {
            style { padding: 20.0, gap: 12.0 },
            drawing,
            button(text(move || if expanded.get() { "Shrink" } else { "Grow" }),
                on_click: move || expanded.update(|e| *e = !*e),
            ),
        }
    }
}

fn main() {
    App::new("Canvas").size(400.0, 360.0).run(app).unwrap();
}
