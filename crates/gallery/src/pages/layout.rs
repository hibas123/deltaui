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
                // Wraps on a narrow phone, or with a wider font (DejaVu, a common default on
                // Linux).
                wrap(gap: 8.0) {
                    tab_button(0, "Grid"),
                    tab_button(1, "Overlay"),
                    tab_button(2, "Split"),
                    tab_button(3, "Shape"),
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
                    card { shape() },
                },
                collapsible("Details (collapsible)", collapsed: true) {
                    paragraph("Collapsible sections keep their content alive."),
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

/// Gradients, per-side borders, margins, height limits, aspect ratio and absolute placement.
fn shape() -> impl View {
    let t = theme();
    column((
        container(text("A gradient header").style(|s| s.color(Color::WHITE))).style(|s| {
            s.padding_xy(16.0, 12.0)
                .rounded_large()
                .linear_gradient(90.0, [hex(0x6366f1), hex(0xec4899)])
        }),
        row((
            text("Underlined").style(move |s| {
                s.padding_xy(4.0, 6.0)
                    .border_each(0.0, 0.0, 2.0, 0.0, t.accent)
            }),
            text("Left bar").style(move |s| {
                s.padding_xy(8.0, 6.0)
                    .background(t.control)
                    .border_each(0.0, 0.0, 0.0, 4.0, t.warning)
            }),
            text("Margin 12")
                .style(move |s| s.padding(6.0).background(t.control).margin_xy(12.0, 0.0)),
        ))
        .style(|s| s.gap(0.0)),
        // Side by side where there is room, one under the other on a phone.
        wrap((
            column((
                container(empty()).style(move |s| {
                    s.size(cap(200.0), 112.0)
                        .background(t.surface)
                        .border(1.0, t.border)
                        .rounded()
                }),
                badge("New").style(|s| s.absolute(Inset::new().top(8.0).right(8.0))),
                text("absolute").style(|s| s.absolute(Inset::new().left(10.0).bottom(8.0))),
            )),
            container(text("16 : 9").style(|s| s.color(Color::WHITE))).style(|s| {
                s.width(cap(160.0))
                    .aspect_ratio(16.0 / 9.0)
                    .linear_gradient(180.0, [hex(0x0ea5e9), hex(0x1e3a8a)])
                    .rounded()
                    .padding(8.0)
            }),
        ))
        .style(|s| s.gap(16.0)),
        scroll(column(
            (1..=12)
                .map(|i| text(format!("max_height(120): line {i}")))
                .collect::<Vec<_>>(),
        ))
        .style(move |s| {
            s.max_height(120.0)
                .background(t.control)
                .rounded()
                .padding(8.0)
        }),
    ))
    .style(|s| s.gap(14.0))
}
