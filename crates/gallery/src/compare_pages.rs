//! The pages of benchmarks/html_compare, shared by the Wasm build (`html_bench`) and the native
//! one (`native_compare`), so every implementation shows the same content.

// The native pages use what the Wasm ones do not (and the other way round).
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use deltaui::prelude::*;

pub(crate) const LIVE_TICKS_PER_SECOND: f64 = 30.0;
pub(crate) const SCROLL_SPEED: f64 = 900.0;
pub(crate) const SCROLL_RANGE: f64 = 1800.0;

pub(crate) fn inventory_row(i: usize) -> impl View {
    let stock = (i * 17) % 100;
    let category = ["Accessories", "Office", "Hardware", "Supplies"][i % 4];
    let status = if stock < 25 { "Low stock" } else { "In stock" };
    container(
        row((
            center(text(format!("{:02}", i % 100)).font_size(13.0).bold()).style(|s| {
                s.size(38.0, 38.0)
                    .radius(9.0)
                    .background(rgb(219, 234, 254))
                    .color(rgb(29, 78, 216))
            }),
            column((
                text(format!("Item {:04}", i + 1)).font_size(15.0).bold(),
                text(format!("{category} · SKU-{:05}", 10000 + i)).font_size(12.0),
                container(empty().style(move |s| {
                    s.size(stock as f64, 4.0)
                        .background(rgb(37, 99, 235))
                        .radius(2.0)
                }))
                .style(|s| {
                    s.size(100.0, 4.0)
                        .background(rgb(226, 232, 240))
                        .radius(2.0)
                }),
            ))
            .flex(1.0)
            .style(|s| s.gap(3.0)),
            container(text(status).font_size(12.0)).style(move |s| {
                s.padding_xy(7.0, 3.0)
                    .radius(10.0)
                    .background(if stock < 25 {
                        rgb(254, 243, 199)
                    } else {
                        rgb(220, 252, 231)
                    })
            }),
        ))
        .align(Align::Center)
        .style(|s| {
            s.gap(10.0)
                .height(72.0)
                .fill_width()
                .padding_xy(10.0, 0.0)
                .radius(10.0)
                .border(1.0, rgb(226, 232, 240))
                .background(Color::WHITE)
        }),
    )
    .style(|s| {
        s.height(80.0)
            .fill_width()
            .padding_each(4.0, 12.0, 4.0, 12.0)
    })
}

pub(crate) fn message_row(i: usize) -> impl View {
    let name = ["Ada", "Grace", "Linus", "Alan"][i % 4];
    row((
        center(text(name[..1].to_owned()).font_size(13.0).bold()).style(|s| {
            s.size(32.0, 32.0)
                .radius(16.0)
                .background(rgb(219, 234, 254))
        }),
        column((
            text(format!("{name} · Conversation {}", i + 1))
                .font_size(14.0)
                .bold(),
            text("The latest update is ready to review.").font_size(12.0),
        ))
        .flex(1.0)
        .style(|s| s.gap(3.0)),
        text(format!("{:02}:{:02}", i % 24, (i * 7) % 60)).font_size(12.0),
    ))
    .align(Align::Center)
    .style(|s| {
        s.height(56.0)
            .fill_width()
            .gap(10.0)
            .padding_xy(12.0, 0.0)
            .border_each(0.0, 0.0, 1.0, 0.0, rgb(226, 232, 240))
            .background(Color::WHITE)
    })
}

pub(crate) fn form_section(index: usize) -> impl View {
    container(form_card(index)).style(|s| {
        s.height(200.0)
            .fill_width()
            .padding_each(4.0, 12.0, 4.0, 12.0)
    })
}

pub(crate) fn form_card(index: usize) -> impl View {
    let account = index + 1;
    let name = signal(format!("User {account:02}"));
    let email = signal(format!("u{account:02}@example.com"));
    let role = signal(index % 3);
    let volume = signal(((index * 17) % 101) as f64);
    let notified = signal(index.is_multiple_of(2));

    column((
        text(format!("Account {account:02}")).font_size(15.0).bold(),
        uniform_grid(2, 2)
            .cell(
                0,
                0,
                field("Name", text_input(name).style(|s| s.height(32.0))),
            )
            .cell(
                1,
                0,
                field(
                    "Email",
                    text_input(email)
                        .kind(InputKind::Email)
                        .style(|s| s.height(32.0)),
                ),
            )
            .cell(
                0,
                1,
                field(
                    "Role",
                    dropdown(role, DropdownOption::indexed(["Viewer", "Editor", "Admin"]))
                        .style(|s| s.height(32.0)),
                ),
            )
            .cell(
                1,
                1,
                field(
                    "Volume",
                    slider(volume, 0.0..=100.0)
                        .step(1.0)
                        .style(|s| s.height(32.0)),
                ),
            )
            .style(|s| s.height(112.0).gap(8.0).fill_width()),
        checkbox(notified, "Email notifications"),
    ))
    .style(|s| {
        s.height(192.0)
            .fill_width()
            .padding(10.0)
            .gap(8.0)
            .radius(10.0)
            .border(1.0, rgb(226, 232, 240))
            .background(Color::WHITE)
    })
}

pub(crate) fn live_tiles(tiles: &[Signal<usize>]) -> impl View {
    column(
        tiles
            .chunks(8)
            .enumerate()
            .map(|(r, values)| {
                row(values
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(c, value)| {
                        column((
                            text(format!("Metric {}", r * 8 + c + 1)).font_size(10.0),
                            text(move || format!("{:02}", value.get()))
                                .font_size(15.0)
                                .bold(),
                        ))
                        .flex(1.0)
                        .style(move |s| {
                            s.min_width(0.0)
                                .height(44.0)
                                .gap(1.0)
                                .padding_xy(3.0, 4.0)
                                .radius(6.0)
                                .background(if value.get() >= 50 {
                                    rgb(219, 234, 254)
                                } else {
                                    Color::WHITE
                                })
                        })
                    })
                    .collect::<Vec<_>>())
                .style(|s| s.fill_width().gap(4.0))
            })
            .collect::<Vec<_>>(),
    )
    .style(|s| s.padding(8.0).gap(4.0).fill_width())
}

/// The scroll offset of the benchmark trajectory `elapsed` seconds in: 900 px/s, reversing at the
/// ends of an 1,800 px path (the same as benchmarks/html_compare/drive.js).
pub(crate) fn scroll_target(elapsed: f64) -> f64 {
    let phase = (elapsed * SCROLL_SPEED) % (2.0 * SCROLL_RANGE);
    phase.min(2.0 * SCROLL_RANGE - phase).round()
}

/// The live tiles' update: 24 of them change per tick.
pub(crate) fn live_tick(tiles: &[Signal<usize>], tick: usize) {
    // A big grid (the heat map) changes a tenth of its cells, the tiles 24.
    let changing = if tiles.len() > 200 {
        tiles.len() / 10
    } else {
        24
    };
    batch(|| {
        for j in 0..changing {
            let i = (tick * 7 + j) % tiles.len();
            tiles[i].set((i * 13 + tick * 3) % 100);
        }
    });
}

/// The benchmark dashboard's chart: 8 series of 600 points, all moving with every tick. The
/// first signal counts the ticks.
pub(crate) fn live_chart(ticks: &[Signal<usize>]) -> impl View {
    let tick = ticks[0];
    let draw = move |p: &mut deltaui::draw::Painter<'_>, size: deltaui::kurbo::Size| {
        use deltaui::kurbo::{BezPath, Line, Point, Rect, Stroke};
        let t = tick.get() as f64;
        p.fill_rect(
            Rect::from_origin_size(Point::ZERO, size),
            rgb(255, 255, 255),
        );
        let thin = Stroke::new(1.0);
        for i in 1..10 {
            let y = size.height * f64::from(i) / 10.0;
            p.stroke(
                Line::new((0.0, y), (size.width, y)),
                &thin,
                rgb(226, 232, 240),
            )
            .draw();
        }
        let rect = Rect::from_origin_size(Point::ZERO, size).inset(-8.0);
        let line = Stroke::new(1.5);
        let colors = [
            rgb(0x4e, 0x79, 0xa7),
            rgb(0xf2, 0x8e, 0x2b),
            rgb(0xe1, 0x57, 0x59),
            rgb(0x76, 0xb7, 0xb2),
        ];
        const POINTS: usize = 600;
        for s in 0..8usize {
            let mut path = BezPath::new();
            let dx = rect.width() / (POINTS - 1) as f64;
            for i in 0..POINTS {
                let x = i as f64;
                let v = 0.5
                    + 0.3 * (x * 0.02 + s as f64 + t * 0.1).sin()
                    + 0.1 * (x * 0.31 + t * 0.7 + s as f64).sin()
                    + 0.05 * (x * 1.7 + t).sin();
                let pt = Point::new(rect.x0 + x * dx, rect.y1 - v * rect.height());
                if i == 0 {
                    path.move_to(pt);
                } else {
                    path.line_to(pt);
                }
            }
            p.stroke(path, &line, colors[s % colors.len()]).draw();
        }
    };
    container(deltaui::canvas(draw).style(|s| s.size(900.0, 240.0))).style(|s| s.padding(8.0))
}

/// The benchmark dashboard's heat map: a grid of small rounded cells, a tenth of them changing
/// colour with every tick.
pub(crate) fn live_heat(cells: &[Signal<usize>]) -> impl View {
    let columns = 56usize;
    let rows = cells.len().div_ceil(columns);
    let mut grid = uniform_grid(columns, rows);
    for (i, value) in cells.iter().copied().enumerate() {
        let cell = container(empty()).style(move |s| {
            let v = value.get() as f32 / 100.0;
            s.height(12.0)
                .radius(2.0)
                .background(rgb(37, 99, 235).with_alpha(0.1 + 0.9 * v))
        });
        grid = grid.cell((i % columns) as u16, (i / columns) as u16, cell);
    }
    grid.style(|s| s.width(900.0).gap(2.0))
}

/// A grid of 600 equal shapes (36 × 20 px, 4 px apart), redrawn with every tick, to time what
/// the renderer needs for one kind of shape: `rect`, `rrect` (rounded rectangle, radius 6),
/// `path` (the same rounded rectangle as a path), and the same three stroked (`s…`); `none`
/// draws only the background. The first signal counts the ticks.
pub(crate) fn live_shapes(kind: &str, ticks: &[Signal<usize>]) -> impl View + use<> {
    let tick = ticks[0];
    let kind = kind.to_owned();
    let draw = move |p: &mut deltaui::draw::Painter<'_>, size: deltaui::kurbo::Size| {
        use deltaui::kurbo::{Rect, RoundedRect, Shape, Stroke};
        let t = tick.get();
        p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), rgb(241, 245, 249));
        if kind == "none" {
            return;
        }
        let stroke = Stroke::new(1.0);
        for i in 0..600usize {
            let (x, y) = ((i % 30) as f64 * 40.0 + 4.0, (i / 30) as f64 * 24.0 + 4.0);
            let rect = Rect::new(x, y, x + 36.0, y + 20.0);
            let color = rgb(37, 99, 235).with_alpha(0.3 + 0.7 * (((i + t) % 10) as f32 / 10.0));
            let rounded = RoundedRect::from_rect(rect, 6.0);
            match kind.as_str() {
                "rect" => p.fill_rect(rect, color),
                "rrect" => p.fill(rounded, color).draw(),
                "path" => p.fill(rounded.to_path(0.1), color).draw(),
                "srect" => p.stroke(rect, &stroke, color).draw(),
                "srrect" => p.stroke(rounded, &stroke, color).draw(),
                "spath" => p.stroke(rounded.to_path(0.1), &stroke, color).draw(),
                other => panic!("unknown shape {other}"),
            }
        }
    };
    deltaui::canvas(draw).style(|s| s.size(1200.0, 600.0))
}

/// 40 rows of 4 labels (about 25 letters each, 4000 glyphs); their colour changes with every tick,
/// so every frame draws all of the text again. The first signal counts the ticks.
pub(crate) fn live_text(ticks: &[Signal<usize>]) -> impl View + use<> {
    let tick = ticks[0];
    column(
        (0..40)
            .map(|row| {
                deltaui::row(
                    (0..4)
                        .map(|col| {
                            text(format!("Label {row}.{col}: the quick brown fox"))
                                .font_size(13.0)
                                .style(move |s| {
                                    let v = ((row + col + tick.get()) % 5) as u8 * 20;
                                    s.color(rgb(20 + v, 30 + v, 60 + v)).width(290.0)
                                })
                                .into_any()
                        })
                        .collect::<Vec<_>>(),
                )
                .into_any()
            })
            .collect::<Vec<_>>(),
    )
    .style(|s| s.gap(2.0).padding(4.0))
}

/// Five form cards whose opacity and position change with every tick (a page transition, or
/// every card fading in and out), drawn live or, with `cached`, as snapshots that only move and
/// fade. The first signal counts the ticks.
pub(crate) fn live_cards(ticks: &[Signal<usize>], cached: bool) -> impl View + use<> {
    let tick = ticks[0];
    column(
        (0..5)
            .map(|i| {
                let card = container(form_card(i)).style(move |s| {
                    let t = tick.get() as f64 * 0.15 + i as f64;
                    s.height(200.0)
                        .fill_width()
                        .padding_each(4.0, 12.0, 4.0, 12.0)
                        .opacity((0.7 + 0.3 * t.sin()) as f32)
                        .translate(10.0 * (t * 0.7).cos(), 0.0)
                });
                if cached {
                    card.cached().into_any()
                } else {
                    card.into_any()
                }
            })
            .collect::<Vec<_>>(),
    )
}

/// `row` as a `.cached()` section when `on` (the same pixels: the page background behind it is the
/// same colour), so a benchmark can compare drawing live with drawing from a snapshot.
pub(crate) fn maybe_cached(row: impl View + 'static, on: bool) -> deltaui::AnyView {
    if on {
        container(row)
            .style(|s| s.fill_width().background(rgb(241, 245, 249)))
            .cached()
            .into_any()
    } else {
        row.into_any()
    }
}
