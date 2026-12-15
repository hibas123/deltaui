//! A deterministic, virtualized inventory that exercises richer rows than the large-list demo.

use super::*;

const ITEM_COUNT: usize = 250;
const ICON_BOX: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M3 9h18v12H3zM2 3h20v6H2zM9 13h6"/></svg>"#;

pub fn inventory() -> impl View {
    let count = signal(ITEM_COUNT);
    let selected = signal(None::<usize>);
    let window = use_window();
    ui! {
        column {
            style { fill_width, gap: 8.0 },
            text(t("nav.inventory")).font_size(26.0).bold(),
            segmented(count, [(ITEM_COUNT, "250"), (10 * ITEM_COUNT, "2 500")]),
            virtual_list(count, move |index| inventory_row(index, selected))
                .style(move |s| s.fill_width().height((window.size().height - 180.0).max(200.0))),
        }
    }
}

/// The card, in a section that keeps its pixels while the list scrolls with `DELTAUI_CACHE=1`
/// (experiments: the same build with and without, see docs/performance.md).
fn inventory_row(index: usize, selected: Signal<Option<usize>>) -> deltaui::AnyView {
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let card = inventory_card(index, selected);
    if *CACHED.get_or_init(|| std::env::var("DELTAUI_CACHE").is_ok_and(|v| v == "1")) {
        container(card)
            .style(|s| s.fill_width().background(theme().background))
            .cached()
            .into_any()
    } else {
        card.into_any()
    }
}

fn inventory_card(index: usize, selected: Signal<Option<usize>>) -> impl View {
    // Derive everything from the index. Revisiting a row gives the same workload and data.
    let number = index + 1;
    let (name, category) = [
        ("Cordless drill", "Power tools"),
        ("Folding ladder", "Workshop"),
        ("Battery and charger kit for cordless tools", "Accessories"),
        ("Portable work light with adjustable stand", "Lighting"),
        ("Socket wrench set", "Hand tools"),
        ("Safety glasses", "Safety"),
    ][index % 6];
    let (status, status_color): (_, fn(&Theme) -> Color) = match index % 4 {
        0 => ("Available", |theme| theme.success),
        1 => ("On loan", |theme| theme.warning),
        2 => ("Reserved", |theme| theme.accent),
        _ => ("Maintenance", |theme| theme.danger),
    };
    let location = index % 17 + 1;
    let price = 12 + index * 13 % 375;

    ui! {
        column(style: { fill_width, padding_each: (0.0, 4.0, 8.0, 0.0) }) {
            button(on_click: move || selected.set(Some(index)), style: move |s| {
                s.fill_width()
                    .padding(10.0)
                    .radius(10.0)
                    .background(theme().surface)
                    .color(theme().text)
                    .border(1.0, if selected.get() == Some(index) { theme().accent } else { theme().border })
                    .when_hovered(|s| s.border_color(theme().accent))
            }) {
                row(align: Align::Center) {
                    style { fill_width, gap: 10.0 },
                    center(style: { size: (36.0, 36.0), radius: 8.0, background: theme().accent.with_alpha(0.14) }) {
                        svg_icon(ICON_BOX, style: { size: (18.0, 18.0), color: theme().accent })
                    },
                    column(flex: 1.0) {
                        style { min_width: 0.0, gap: 3.0 },
                        text(format!("{name} #{number}")).bold().max_lines(2),
                        text(format!("INV-{number:04} · {category} · Bin {location:02}"))
                            .font_xsmall().max_lines(2)
                            .style(|s| s.color(theme().text_muted)),
                        wrap(gap: 6.0) {
                            badge(status).style(move |s| {
                                let color = status_color(&theme());
                                s.color(color).background(color.with_alpha(0.14))
                            }),
                            text(format!("€{price}.90")).font_xsmall().bold()
                                .style(|s| s.color(theme().accent)),
                        },
                    },
                },
            },
        }
    }
}
