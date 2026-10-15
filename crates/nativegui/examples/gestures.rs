//! Tap, long press, drag and pinch on any view.
//!
//! `cargo run -p nativegui --example gestures`

use nativegui::masonry::kurbo::{Rect, Vec2};
use nativegui::prelude::*;

fn app() -> impl View {
    let offset = signal(Vec2::ZERO);
    let zoom = signal(1.0f64);
    let log = signal(String::from(
        "Try: drag, pinch / Ctrl+wheel, double-tap, long press",
    ));

    // Any view can take gestures; the handlers are written like the other arguments.
    let board = ui! {
        canvas(
            move |p, size| {
                let t = theme();
                p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), t.input_background);
                let (o, z) = (offset.get(), zoom.get());
                let square = Rect::from_center_size(
                    (size.width / 2.0 + o.x, size.height / 2.0 + o.y),
                    (60.0 * z, 60.0 * z),
                );
                p.fill(square.to_rounded_rect(8.0), t.accent).draw();
            },
            style: { size: (420.0, 260.0) },
            on_drag: move |d| offset.update(|o| *o += d.delta),
            on_pinch: move |p| zoom.update(|z| *z = (*z * p.scale).clamp(0.25, 6.0)),
            on_tap: move |t| {
                if t.count == 2 {
                    batch(|| {
                        offset.set(Vec2::ZERO);
                        zoom.set(1.0);
                    });
                    log.set("double tap: reset".into());
                }
            },
            on_long_press: move |at| log.set(format!("long press at {:.0}, {:.0}", at.x, at.y)),
        )
    };

    ui! {
        column {
            style { padding: 20.0, gap: 10.0 },
            board,
            text("{log}"),
        }
    }
}

fn main() {
    App::new("Gestures").size(460.0, 340.0).run(app).unwrap();
}
