//! The bundled icon set (feature `icons`): search it, click a tile to copy the constant's name.

use super::*;

pub fn icon_set() -> impl View {
    let query = signal(String::new());
    let tiles = move |q: String| {
        let q = q.trim().to_lowercase();
        let tiles: Vec<_> = deltaui::icons::ALL
            .iter()
            .filter(|(name, _)| q.is_empty() || name.contains(&q))
            .map(|(name, svg)| {
                let constant = name.to_uppercase().replace('-', "_");
                let copied = format!("icons::{constant}");
                button(ui! {
                    column(align: Align::Center) {
                        style { gap: 6.0, padding: 4.0 },
                        icon_sized(Icon::svg(*svg), 28.0),
                        caption(*name),
                    }
                })
                .ghost()
                .on_click(move || {
                    clipboard::write_text(&copied);
                    toast(format!("Copied {copied}"));
                })
                .into_any()
            })
            .collect();
        auto_grid(110.0, tiles).style(|s| s.gap(8.0))
    };
    scroll(ui! {
        column {
            style { fill_width, gap: 12.0, padding: 16.0 },
            heading(t("icons.title")),
            muted(t("icons.hint")),
            search_field(query).placeholder(t("icons.search")),
            dynamic(move || query.get(), tiles),
        }
    })
    .style(|s| s.fill_height())
}
