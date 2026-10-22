//! Canvas.

use super::*;

pub fn canvas() -> impl View {
    use deltaui::masonry::kurbo::{Circle, Point, Rect};
    let speed = signal(1.0);
    let t = signal(0.0f64);
    // Animate only while the page is visible: a hidden page shouldn't keep the app busy.
    interval_while(
        crate::page_visible(crate::Page::Canvas),
        Duration::from_millis(16),
        move || t.update(|t| *t += 0.016 * speed.get_untracked()),
    );
    let drawing = move |p: &mut deltaui::masonry::imaging::Painter<'_>,
                        size: deltaui::masonry::kurbo::Size| {
        let theme = theme();
        p.fill_rect(Rect::from_origin_size(Point::ZERO, size), theme.control);
        let t = t.get();
        let center = Point::new(size.width / 2.0, size.height / 2.0);
        for i in 0..12 {
            let angle = t + i as f64 * std::f64::consts::TAU / 12.0;
            let radius = size.height.min(size.width) * 0.35;
            let pos = Point::new(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            );
            let color = theme.accent.with_alpha(0.3 + 0.7 * (i as f32 / 12.0));
            p.fill(Circle::new(pos, 6.0 + i as f64), color).draw();
        }
    };
    ui! {
        page("Canvas", "Custom drawing re-runs when the signals it reads change (here: a timer).") {
            column {
                row(align: Align::Center) {
                    text("Speed"),
                    slider(speed, 0.0..=4.0, style: { width: cap(200.0) }),
                },
                card {
                    deltaui::canvas(drawing, style: { size: (cap(480.0), 300.0) })
                },
            }
        }
    }
}
