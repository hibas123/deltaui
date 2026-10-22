//! Layout.

use super::*;

pub fn layout() -> impl View {
    let tab = signal(0usize);
    let tab_button = move |i: usize, label: &'static str| {
        ui! {
            button(label,
                on_click: move || tab.set(i),
                style: move |s| s.when(tab.get() == i, primary_style),
            )
        }
    };
    let swatch = |c: Color, label: &'static str| {
        ui! {
            container {
                style { padding: 14.0, background: c, rounded_large },
                text(label, style: { color: theme().on_accent }),
            }
        }
    };
    ui! {
        page("Layout", "Rows, columns, grids, overlays, tabs and split panes.") {
            column {
                row {
                    tab_button(0, "Grid"),
                    tab_button(1, "Overlay"),
                    tab_button(2, "Split"),
                },
                switcher(move || tab.get()) {
                    card {
                        uniform_grid(3, 2, style: { gap: 8.0, width: cap(480.0) })
                            .cell(0, 0, swatch(rgb(59, 130, 246), "1"))
                            .cell(1, 0, swatch(rgb(16, 185, 129), "2"))
                            .cell(2, 0, swatch(rgb(245, 158, 11), "3"))
                            .span(0, 1, 2, 1, swatch(rgb(239, 68, 68), "4 (spans two columns)"))
                            .cell(2, 1, swatch(rgb(139, 92, 246), "5"))
                    },
                    card {
                        zstack {
                            container {
                                style {
                                    size: (cap(240.0), 120.0),
                                    background: theme().control,
                                    rounded_large,
                                },
                                empty(),
                            },
                            badge("new", align_self: UnitPoint::TOP_RIGHT),
                            text("zstack: layered children", align_self: UnitPoint::CENTER),
                            text("bottom left",
                                align_self: UnitPoint::BOTTOM_LEFT,
                                style: { padding: 8.0 },
                            ),
                        }
                    },
                    card {
                        split(
                            ui! { center { text("Drag the divider →") } },
                            ui! { center { text("Right pane") } },
                            style: { size: (cap(480.0), 160.0) },
                        )
                        .fraction(0.4)
                    },
                },
                collapsible("Details (collapsible)", collapsed: true) {
                    text("Collapsible sections keep their content alive."),
                },
                divider(),
                row(align: Align::Center) {
                    spinner(),
                    text("A spinner, a divider above and selectable text below.").wrap().flex(1.0),
                },
                selectable_text("You can select and copy this text."),
            }
        }
    }
}
