//! The "Languages" page: everything here is translated through catalogs.

use crate::cap;
use deltaui::i18n::{self, DateStyle};
use deltaui::prelude::*;

fn card(content: Children) -> impl View {
    ui! {
        container {
            style {
                padding: 16.0,
                radius: theme().radius_large(),
                background: theme().surface,
                border: (1.0, theme().border),
            },
            ..content,
        }
    }
}

pub fn languages() -> impl View {
    let name = signal(String::from("Ada"));
    let files = signal(1i64);
    let price = signal(1234.5f64);
    let date = signal(Some(Date::today()));
    let query = signal(String::new());
    let password = signal(String::new());
    let page = signal(2usize);
    let tags = signal(vec!["rust".to_string()]);

    let greeting = move || t("lang.greeting").arg("name", name.get()).get();
    let file_count = move || t("lang.files").count(files.get() as f64).get();
    let price_text = move || {
        t("lang.price")
            .arg("price", i18n::format_number(price.get(), 2))
            .get()
    };
    let today = move || date.get().unwrap_or_else(Date::today);
    let today_text = move || {
        t("lang.today")
            .arg("date", i18n::format_date(today(), DateStyle::Long))
            .get()
    };
    let short_date = move || i18n::format_date(today(), DateStyle::Short);
    let confirm_delete = move || {
        spawn_local(async move {
            let _ = confirm(t("lang.dialog_title").get())
                .detail(t("lang.dialog_detail").get())
                .danger()
                .await;
        });
    };

    ui! {
        column(align: Align::Start) {
            style { gap: 14.0, fill_width },
            text(t("lang.title")).font_size(26.0).bold(),
            text(t("lang.intro")).wrap().style(|s| s.color(theme().text_muted)),
            wrap(gap: 16.0) {
                card {
                    column {
                        style { gap: 10.0 },
                        text(t("lang.numbers")).bold().wrap(),
                        text_input(name, placeholder: t("lang.name"), style: { width: cap(280.0) }),
                        text(greeting).wrap(),
                        number_input(files, 0..=2_000_000, style: { width: cap(280.0) }),
                        text(file_count).wrap(),
                        slider(price, 0.0..=100_000.0, step: 0.5, style: { width: cap(280.0) }),
                        text(price_text).wrap(),
                        date_picker(date, style: { width: cap(280.0) }),
                        text(today_text).wrap(),
                        text(short_date, style: { color: theme().text_muted }).wrap(),
                    }
                },
                card {
                    column {
                        style { gap: 10.0 },
                        text(t("lang.library")).bold().wrap(),
                        text(t("lang.library_hint")).wrap().style(|s| s.color(theme().text_muted).width(cap(300.0))),
                        search_field(query, style: { width: cap(300.0) }),
                        password_input(password, style: { width: cap(300.0) }),
                        tag_input(tags, style: { width: cap(300.0) }),
                        pagination(page, || 12),
                        button(t("lang.open_dialog"), on_click: confirm_delete),
                        if i18n::is_rtl() { text(t("lang.rtl")) },
                        text(t("lang.missing")).wrap().style(|s| s.color(theme().text_muted).width(cap(300.0))),
                    }
                },
            },
        }
    }
}
