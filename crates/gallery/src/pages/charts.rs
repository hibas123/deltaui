//! Charts.

use super::*;

#[derive(Clone, PartialEq, Debug)]
struct ModelRow {
    name: &'static str,
    requests: u64,
    trend: Vec<f64>,
}

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn charts() -> impl View {
    // The same numbers drive every chart: change them and all of them follow.
    let shift = signal(0.0);
    let tokens = move || {
        let k = shift.get();
        let wave = |base: f64, phase: f64| {
            (0..7)
                .map(|i| base + (i as f64 * 0.9 + phase + k).sin().abs() * base)
                .collect::<Vec<f64>>()
        };
        ChartData::new(DAYS)
            .series(series("input", wave(2400.0, 0.0)))
            .series(series("output", wave(900.0, 1.0)))
            .series(series("cached", wave(500.0, 2.0)))
    };
    let share = move || {
        let k = shift.get();
        ChartData::new(["gpt", "claude", "llama", "other"]).series(series(
            "tokens",
            [
                3200.0 + k * 300.0,
                5400.0,
                1800.0 + (k * 2.0).sin().abs() * 900.0,
                600.0,
            ],
        ))
    };
    let models = move || {
        let k = shift.get();
        ["gpt", "claude", "llama"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| ModelRow {
                name,
                requests: 1200 + 700 * i as u64,
                trend: (0..12)
                    .map(|n| 10.0 + ((n as f64 + i as f64 * 2.0 + k) * 0.7).sin() * 6.0 + n as f64)
                    .collect(),
            })
            .collect::<Vec<_>>()
    };
    let content = column((
        row((
            text("Shift the data"),
            slider(shift, 0.0..=6.0).style(|s| s.width(cap(160.0))),
        ))
        .style(|s| s.gap(10.0)),
        card(
            column((
                text("Tokens per day").bold(),
                bar_chart(tokens)
                    .stacked()
                    .description("Tokens per day, by kind"),
            ))
            .style(|s| s.gap(8.0).fill_width()),
        ),
        card(
            column((
                text("The same as lines").bold(),
                line_chart(tokens).area().height(200.0),
            ))
            .style(|s| s.gap(8.0).fill_width()),
        ),
        wrap((
            card(
                column((text("Share per model").bold(), donut_chart(share)))
                    .style(|s| s.gap(8.0)),
            ),
            card(
                column((
                    text("Grouped bars").bold(),
                    bar_chart(tokens).height(200.0).legend(false),
                ))
                .style(|s| s.gap(8.0).width(cap(360.0))),
            ),
        ))
        .gap(14.0),
        card(
            column((
                text("Sparklines in a table").bold(),
                {
                    let mut table = table(models)
                        .column(table_column("Model", |m: &ModelRow| text(m.name)).width(80.0));
                    // A phone has no room for a column of numbers next to the trend.
                    if !compact() {
                        table = table.column(
                            table_column("Requests", |m: &ModelRow| text(m.requests.to_string()))
                                .width(100.0),
                        );
                    }
                    table
                        .column(table_column("Trend", |m: &ModelRow| {
                            sparkline({
                                let trend = m.trend.clone();
                                move || trend.clone()
                            })
                            .size(72.0, 28.0)
                            .area()
                        }))
                        .auto_height()
                },
            ))
            .style(|s| s.gap(8.0).fill_width()),
        ),
    ))
    .style(|s| s.gap(14.0).fill_width());
    page(
        "Charts",
        "Bars (stacked or grouped), lines, areas, donuts and sparklines from signals. Hover or use the arrow keys for details; click a legend entry to hide a series.",
        content,
    )
}
