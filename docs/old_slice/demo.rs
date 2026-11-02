//! The demo page of the window example: tabs with a grid, a zstack and a split, and below them
//! a long scrolling list of cards (the benchmark page's shape).

use deltaui_reactive::{Signal, signal};
use masonry::peniko::Color;
use taffy::prelude::*;

use crate::build::*;

const LOREM: &str = "Wrapped text next to a swatch: it takes the remaining width and breaks into lines when the window is narrow.";
const NAMES: [&str; 3] = ["Grid", "Overlay", "Split"];

fn c(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb8(r, g, b)
}

pub fn tabs_page(tab: Signal<usize>) -> N {
    let tabs = row((0..3).map(|i| button(NAMES[i], move || tab.set(i)).bg_fn(move || if tab.get() == i { c(59, 90, 200) } else { c(52, 58, 72) })).collect::<Vec<_>>());
    let sw = [(c(59, 130, 246), "1"), (c(16, 185, 129), "2"), (c(245, 158, 11), "3"), (c(239, 68, 68), "4 (spans two columns)"), (c(139, 92, 246), "5")];
    let cell = |i: usize| boxed(label(sw[i].1)).pad(14.0).bg(sw[i].0);
    let grid_tab = boxed(grid(3, [(0, 0, 1, 1, cell(0)), (1, 0, 1, 1, cell(1)), (2, 0, 1, 1, cell(2)), (0, 1, 2, 1, cell(3)), (2, 1, 1, 1, cell(4))]).width(480.0));
    let overlay = boxed(zstack([
        (spacer(240.0, 120.0).bg(c(40, 46, 60)), AlignItems::CENTER, AlignItems::CENTER),
        (label("new"), AlignItems::END, AlignItems::START),
        (label("zstack: layered children"), AlignItems::CENTER, AlignItems::CENTER),
        (boxed(label("bottom left")).pad(8.0), AlignItems::START, AlignItems::END),
    ]));
    let split = row([
        boxed(label("Left pane")).grow(4.0).style(|s| s.flex_basis = length(0.0)),
        boxed(label("Right pane")).grow(6.0).style(|s| s.flex_basis = length(0.0)),
    ])
    .fill_width();
    let content = col([
        grid_tab.show_if(move || tab.get() == 0),
        overlay.show_if(move || tab.get() == 1),
        boxed(split).show_if(move || tab.get() == 2),
    ]);
    col([
        tabs,
        boxed(content).pad(14.0).bg(c(33, 37, 46)).radius(8.0),
        row([spacer(20.0, 20.0).bg(c(59, 130, 246)), paragraph(LOREM).grow(1.0).style(|s| s.flex_basis = length(0.0))]).align_self(AlignItems::STRETCH),
    ])
    .pad(16.0)
}

/// `rows` rows of four cards; the first card of row 2 shows `ticker` if given.
pub fn card_list(rows: usize, ticker: Option<Signal<u32>>) -> N {
    let rows: Vec<N> = (0..rows)
        .map(|r| {
            row((0..4)
                .map(|k| {
                    let name = label(format!("Name {r}-{k}"));
                    let num = match ticker {
                        Some(s) if r == 2 && k == 0 => label("").text_fn(move || format!("tick {}", s.get())),
                        _ => label(format!("{}", r * k)),
                    };
                    boxed(col([name, num])).pad(12.0).radius(6.0).bg(c(33, 37, 46)).border(1.0, c(58, 64, 80)).grow(1.0)
                })
                .collect::<Vec<_>>())
        })
        .collect();
    scroll(col(rows).pad(8.0).align(AlignItems::STRETCH))
}

/// The whole demo: the tabs on top, the card list filling the rest.
pub fn demo(rows: usize) -> (N, Signal<u32>) {
    let tab = signal(0usize);
    let ticker = signal(0u32);
    let root = col([tabs_page(tab), card_list(rows, Some(ticker))]).align(AlignItems::STRETCH).gap(0.0);
    (root, ticker)
}
