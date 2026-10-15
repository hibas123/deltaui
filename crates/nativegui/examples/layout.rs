//! Rows and columns, grids, overlays, split panes and scrolling.
//!
//! `cargo run -p nativegui --example layout`

use nativegui::prelude::*;

fn tile(label: &'static str, color: Color) -> impl View {
    ui! {
        center {
            style { padding: 12.0, background: color, radius: 6.0 },
            text(label, style: { color: rgb(255, 255, 255) }),
        }
    }
}

fn app() -> impl View {
    let left = ui! {
        column {
            style { gap: 12.0, padding: 12.0 },
            // Grid: one fixed and one flexible column, the last tile spans both.
            grid(
                [Track::Px(90.0), Track::Fr(1.0)],
                [Track::Auto, Track::Auto, Track::Auto],
                style: { gap: 6.0 },
            )
            .cell(0, 0, tile("A", hex(0x3b82f6)))
            .cell(1, 0, tile("B", hex(0x10b981)))
            .cell(0, 1, tile("C", hex(0xf59e0b)))
            .cell(1, 1, tile("D", hex(0x8b5cf6)))
            .span(0, 2, 2, 1, tile("E spans two columns", hex(0xef4444))),
            // Overlay: children on top of each other, positioned per child.
            zstack {
                container {
                    style { size: (220.0, 90.0), background: theme().control, radius: 8.0 },
                    empty(),
                },
                badge("3", align_self: UnitPoint::TOP_RIGHT),
                text("zstack", align_self: UnitPoint::CENTER),
            },
            // Rows: `flex` grows, `spacer()` pushes apart.
            row {
                style { fill_width },
                text("left"),
                spacer(),
                text("right"),
            },
        }
    };

    let right = ui! {
        scroll {
            style { padding: 12.0 },
            column {
                for i in 0..40, key = *i {
                    text("Line {i}")
                },
            },
        }
    };

    ui! {
        split(left, right, style: { fill_width, fill_height }).fraction(0.65)
    }
}

fn main() {
    App::new("Layout").size(640.0, 380.0).run(app).unwrap();
}
