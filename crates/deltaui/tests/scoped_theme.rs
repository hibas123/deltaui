//! MIS-11: a theme for part of the app, and the high-contrast themes.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{AnyView, themed};

fn bg_name() -> impl View {
    text(move || {
        if theme().background == Theme::dark().background {
            "dark"
        } else if theme().background == Theme::light().background {
            "light"
        } else {
            "other"
        }
    })
}

#[test]
fn a_part_of_the_app_has_its_own_theme() {
    set_theme(Theme::light());
    let h = Harness::with_size(400, 200, || {
        row((
            bg_name(),
            themed(|_| Theme::dark(), column((bg_name(), bg_name()))),
            bg_name(),
        ))
    });
    assert_eq!(h.find_texts("light").len(), 2, "outside");
    assert_eq!(h.find_texts("dark").len(), 2, "inside");
    set_theme(Theme::dark());
}

#[test]
fn a_scope_follows_the_theme_around_it() {
    set_theme(Theme::light());
    let red = rgb(220, 38, 38);
    let mut h = Harness::with_size(400, 200, move || {
        themed(
            move |t| t.clone().with_accent(red),
            column((
                bg_name(),
                text(move || {
                    if theme().accent == red {
                        "red accent"
                    } else {
                        "other accent"
                    }
                }),
            )),
        )
    });
    assert!(h.find_text("light").is_some());
    assert!(h.find_text("red accent").is_some());
    set_theme(Theme::dark());
    h.pump();
    assert!(h.find_text("dark").is_some(), "the outer theme changed");
    assert!(
        h.find_text("red accent").is_some(),
        "the scope's change stays"
    );
}

#[test]
fn the_scope_is_painted_in_its_theme() {
    set_theme(Theme::light());
    let mut h = Harness::with_size(200, 100, || {
        row((
            container(empty()).style(|s| s.size(100.0, 100.0)),
            themed(|_| Theme::dark(), switch(signal(false))).style(|s| s.size(100.0, 100.0)),
        ))
        .style(|s| s.gap(0.0).padding(0.0))
    });
    let img = h.render();
    let px = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        Color::from_rgba8(p[0], p[1], p[2], 255)
    };
    assert_eq!(px(50, 95), Theme::light().background, "the app");
    assert_eq!(
        px(195, 95),
        Theme::dark().background,
        "the scope's background"
    );
    set_theme(Theme::dark());
}

#[test]
fn dialogs_opened_inside_take_the_scope() {
    set_theme(Theme::light());
    let open = signal(true);
    let h = Harness::with_size(400, 300, move || {
        themed(
            |_| Theme::dark(),
            column((text("page"), modal(open, || column(bg_name())))),
        )
    });
    assert!(h.find_text("dark").is_some());
    assert!(h.find_text("light").is_none());
    set_theme(Theme::dark());
}

#[test]
fn high_contrast_follows_the_system() {
    let shown = signal(String::new());
    let mut h = Harness::new(move || {
        deltaui::follow_system_theme();
        effect(move || {
            let t = theme();
            shown.set(format!("{} {}", t.is_dark, t.border_width()));
        });
        text("")
    });
    deltaui::prefers_high_contrast().set(true);
    h.set_system_dark(true);
    assert_eq!(shown.get_untracked(), "true 2");
    assert_eq!(
        theme_untracked().background,
        Theme::high_contrast_dark().background
    );
    h.set_system_dark(false);
    assert_eq!(
        theme_untracked().background,
        Theme::high_contrast_light().background
    );
    deltaui::prefers_high_contrast().set(false);
    h.pump();
    assert_eq!(theme_untracked().background, Theme::light().background);
    set_theme(Theme::dark());
}

fn theme_untracked() -> Theme {
    deltaui::reactive::untrack(theme)
}

#[test]
fn custom_drawing_reads_the_scope_and_repaints_with_it() {
    use deltaui::kurbo::Rect;
    set_theme(Theme::light());
    let red = rgb(220, 38, 38);
    let green = rgb(22, 163, 74);
    let accent = signal(red);
    let draw = || {
        canvas(|p, size| p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), theme().accent))
            .style(|s| s.size(100.0, 100.0))
    };
    let mut h = Harness::with_size(200, 100, move || {
        row((
            draw(),
            themed(move |t| t.clone().with_accent(accent.get()), draw()),
        ))
        .style(|s| s.gap(0.0).padding(0.0))
    });
    let at = |h: &mut Harness, x: u32| {
        let p = h.render().get_pixel(x, 50).0;
        Color::from_rgba8(p[0], p[1], p[2], 255)
    };
    assert_eq!(
        at(&mut h, 50),
        Theme::light().accent,
        "outside: the app's accent"
    );
    assert_eq!(at(&mut h, 150), red, "inside: the scope's");
    accent.set(green);
    assert_eq!(
        at(&mut h, 150),
        green,
        "drawn again when the scope's theme changes"
    );
    assert_eq!(at(&mut h, 50), Theme::light().accent);
    set_theme(Theme::dark());
}

/// A widget given its content as an argument takes the scope the widget is in, not the one of
/// the place where the arguments are evaluated: `themed(f, scroll(content))` evaluates
/// `scroll(content)` before `themed` exists.
#[test]
fn the_content_of_a_widget_takes_the_scope_the_widget_is_in() {
    set_theme(Theme::light());
    type Make = Box<dyn Fn() -> AnyView>;
    let cases: Vec<(&str, Make)> = vec![
        ("scroll", Box::new(|| scroll(bg_name()).into_any())),
        ("card", Box::new(|| card(bg_name()).into_any())),
        ("button", Box::new(|| button(bg_name()).into_any())),
        (
            "collapsible",
            Box::new(|| collapsible("Title", bg_name()).into_any()),
        ),
        ("badged", Box::new(|| badged(bg_name()).into_any())),
        ("container", Box::new(|| container(bg_name()).into_any())),
        ("center", Box::new(|| center(bg_name()).into_any())),
        (
            "place",
            Box::new(|| place(UnitPoint::TOP_LEFT, bg_name()).into_any()),
        ),
        ("split", Box::new(|| split(bg_name(), bg_name()).into_any())),
        ("row", Box::new(|| row((bg_name(), bg_name())).into_any())),
    ];
    for (name, make) in cases {
        let h = Harness::with_size(400, 200, move || themed(|_| Theme::dark(), make()));
        assert!(
            h.find_text("light").is_none() && h.find_text("dark").is_some(),
            "{name}: the content is outside the scope"
        );
    }
    set_theme(Theme::dark());
}
