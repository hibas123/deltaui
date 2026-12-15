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
    batch(|| {
        for j in 0..24 {
            let i = (tick * 7 + j) % tiles.len();
            tiles[i].set((i * 13 + tick * 3) % 100);
        }
    });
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
