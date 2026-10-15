//! Rows and columns, grids, overlays, split panes and scrolling.
//!
//! `cargo run -p nativegui --example layout`

use nativegui::prelude::*;

fn tile(label: &'static str, color: Color) -> impl View {
    center(text(label).style(|s| s.color(rgb(255, 255, 255))))
        .style(move |s| s.padding(12.0).background(color).radius(6.0))
}

fn app() -> impl View {
    let left = column((
        // Grid: one fixed and one flexible column, the last tile spans both.
        grid(
            [Track::Px(90.0), Track::Fr(1.0)],
            [Track::Auto, Track::Auto, Track::Auto],
        )
        .cell(0, 0, tile("A", hex(0x3b82f6)))
        .cell(1, 0, tile("B", hex(0x10b981)))
        .cell(0, 1, tile("C", hex(0xf59e0b)))
        .cell(1, 1, tile("D", hex(0x8b5cf6)))
        .span(0, 2, 2, 1, tile("E spans two columns", hex(0xef4444)))
        .style(|s| s.gap(6.0)),
        // Overlay: children on top of each other, positioned per child.
        zstack((
            container(empty())
                .style(|s| s.size(220.0, 90.0).background(theme().control).radius(8.0)),
            badge("3").align_self(UnitPoint::TOP_RIGHT),
            text("zstack").align_self(UnitPoint::CENTER),
        )),
        // Rows: `.flex(1.0)` grows, `spacer()` pushes apart.
        row((text("left"), spacer(), text("right"))).style(|s| s.fill_width()),
    ))
    .style(|s| s.gap(12.0).padding(12.0));

    let right = scroll(column(
        (0..40)
            .map(|i| text(format!("Line {i}")))
            .collect::<Vec<_>>(),
    ))
    .style(|s| s.padding(12.0));

    split(left, right)
        .fraction(0.65)
        .style(|s| s.fill_width().fill_height())
}

fn main() {
    App::new("Layout").size(640.0, 380.0).run(app).unwrap();
}
