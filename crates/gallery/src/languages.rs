//! The "Languages" page: everything here is translated through catalogs.

use nativegui::i18n::{self, DateStyle};
use nativegui::prelude::*;

fn card(content: impl View) -> impl View {
    container(content).style(|s| {
        s.padding(16.0)
            .radius(theme().radius_large())
            .background(theme().surface)
            .border(1.0, theme().border)
    })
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

    column((
        text(t("lang.title")).font_size(26.0).bold(),
        text(t("lang.intro"))
            .wrap()
            .style(|s| s.color(theme().text_muted)),
        row((
            card(
                column((
                    text(t("lang.numbers")).bold(),
                    text_input(name)
                        .placeholder(t("lang.name"))
                        .style(|s| s.width(280.0)),
                    text(move || t("lang.greeting").arg("name", name.get()).get()),
                    number_input(files, 0..=2_000_000).style(|s| s.width(280.0)),
                    text(move || t("lang.files").count(files.get() as f64).get()),
                    slider(price, 0.0..=100_000.0)
                        .step(0.5)
                        .style(|s| s.width(280.0)),
                    text(move || {
                        t("lang.price")
                            .arg("price", i18n::format_number(price.get(), 2))
                            .get()
                    }),
                    date_picker(date).style(|s| s.width(280.0)),
                    text(move || {
                        let today = date.get().unwrap_or_else(Date::today);
                        t("lang.today")
                            .arg("date", i18n::format_date(today, DateStyle::Long))
                            .get()
                    }),
                    text(move || {
                        i18n::format_date(date.get().unwrap_or_else(Date::today), DateStyle::Short)
                    })
                    .style(|s| s.color(theme().text_muted)),
                ))
                .style(|s| s.gap(10.0)),
            ),
            card(
                column((
                    text(t("lang.library")).bold(),
                    text(t("lang.library_hint"))
                        .wrap()
                        .style(|s| s.color(theme().text_muted).width(300.0)),
                    search_field(query).style(|s| s.width(300.0)),
                    password_input(password).style(|s| s.width(300.0)),
                    tag_input(tags).style(|s| s.width(300.0)),
                    pagination(page, || 12),
                    button(t("lang.open_dialog")).on_click(move || {
                        spawn_local(async move {
                            let _ = confirm(t("lang.dialog_title").get())
                                .detail(t("lang.dialog_detail").get())
                                .danger()
                                .await;
                        });
                    }),
                    show(i18n::is_rtl, || text(t("lang.rtl"))),
                    text(t("lang.missing"))
                        .wrap()
                        .style(|s| s.color(theme().text_muted).width(300.0)),
                ))
                .style(|s| s.gap(10.0)),
            ),
        ))
        .align(Align::Start)
        .style(|s| s.gap(16.0)),
    ))
    .align(Align::Start)
    .style(|s| s.gap(14.0).fill_width())
}
