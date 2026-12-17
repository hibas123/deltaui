//! Themes as data (`serde` feature): a theme written to JSON and read back is the same theme.
#![cfg(feature = "serde")]

use deltaui::theme_serde::ColorSpec;
use deltaui::*;

fn builtin() -> Vec<(&'static str, Theme)> {
    vec![
        ("dark", Theme::dark()),
        ("light", Theme::light()),
        ("high_contrast_dark", Theme::high_contrast_dark()),
        ("high_contrast_light", Theme::high_contrast_light()),
        ("cybercore", Theme::cybercore()),
    ]
}

#[test]
fn built_in_themes_round_trip() {
    for (name, theme) in builtin() {
        let back = Theme::from_json(&theme.to_json()).unwrap();
        // Colors are written with 8 bits per channel, so compare what the file holds.
        assert_eq!(theme.to_json(), back.to_json(), "{name}");
    }
}

#[test]
fn plain_themes_are_exactly_equal() {
    for theme in [Theme::dark(), Theme::light()] {
        assert_eq!(theme, Theme::from_json(&theme.to_json()).unwrap());
    }
}

#[test]
fn a_spec_is_an_overlay_on_its_base() {
    let t = Theme::from_json(
        r##"{ "base": "light", "colors": { "accent": "#10b981" }, "radius": 2,
              "shape": { "border_width": 2 } }"##,
    )
    .unwrap();
    assert_eq!(t.accent, rgb(16, 185, 129));
    assert_eq!(t.radius, 2.0);
    assert_eq!(t.shape.border_width, Some(2.0));
    // What is not listed is the base's.
    assert_eq!(t.background, Theme::light().background);
    assert!(!t.is_dark);
    assert_eq!(Theme::from_json("{}").unwrap(), Theme::dark());
}

#[test]
fn components_are_read() {
    let t = Theme::from_json(
        r##"{ "components": { "button": {
            "border_width": 1, "border_color": "#10b981", "radius": [0, 8, 0, 8],
            "hovered": { "background": "#10b981", "color": "#000" } } } }"##,
    )
    .unwrap();
    let want = Style::default()
        .border(1.0, rgb(16, 185, 129))
        .radius_each(0.0, 8.0, 0.0, 8.0)
        .when_hovered(|s| s.background(rgb(16, 185, 129)).color(rgb(0, 0, 0)));
    assert_eq!(t.components.button, want);
    // The others stay as the base has them.
    assert_eq!(t.components.card, Theme::dark().components.card);
}

#[test]
fn mistakes_are_errors() {
    for bad in [
        r#"{ "colour": {} }"#,
        r##"{ "colors": { "acent": "#fff" } }"##,
        r#"{ "colors": { "accent": "green" } }"#,
        r#"{ "base": "neon" }"#,
        r#"{ "components": { "buton": {} } }"#,
    ] {
        assert!(Theme::from_json(bad).is_err(), "{bad}");
    }
}

#[test]
fn color_forms() {
    let c = |s| ColorSpec::parse(s).map(|c| c.0.to_rgba8());
    assert_eq!(c("#fff"), c("#ffffff"));
    assert_eq!(c("10b981"), c("#10b981"));
    assert_eq!(c("#10b98180").unwrap().a, 0x80);
    assert_eq!(c("#f008").unwrap().a, 0x88);
    assert!(c("#12345").is_none() && c("#ggg").is_none() && c("é").is_none());
    assert_eq!(ColorSpec::parse("#10b98180").unwrap().to_hex(), "#10b98180");
}

#[test]
fn font_families_are_interned() {
    let a = Theme::from_json(r#"{ "font_family": "Inter" }"#).unwrap();
    let b = Theme::from_json(r#"{ "font_family": "Inter" }"#).unwrap();
    assert!(std::ptr::eq(a.font_family.unwrap(), b.font_family.unwrap()));
}

#[test]
fn base64_round_trip() {
    for (name, theme) in builtin() {
        let text = theme.to_base64();
        assert!(!text.contains(['\n', ' ']), "{name}: one line");
        let back = Theme::from_base64(&text).unwrap();
        assert_eq!(theme.to_json(), back.to_json(), "{name}");
        assert_eq!(
            Theme::from_encoded(&text).unwrap().to_json(),
            back.to_json()
        );
        assert_eq!(
            Theme::from_encoded(&theme.to_json()).unwrap().to_json(),
            back.to_json()
        );
    }
}

#[test]
fn base64_forms() {
    // `echo -n '{"radius":2}' | base64`, standard and URL-safe, padded or not, with line breaks.
    for text in [
        "eyJyYWRpdXMiOjJ9",
        "eyJyYWRpdXMiOjJ9\n",
        " eyJy\nYWRpdXMiOjJ9 ",
    ] {
        assert_eq!(Theme::from_base64(text).unwrap().radius, 2.0, "{text:?}");
    }
    // Lengths 1, 2 and 0 bytes modulo 3, with and without `=`.
    for (json, padded) in [
        ("{\"radius\":2}", "eyJyYWRpdXMiOjJ9"),
        ("{ \"radius\":2}", "eyAicmFkaXVzIjoyfQ=="),
        ("{  \"radius\":2}", "eyAgInJhZGl1cyI6Mn0="),
    ] {
        let unpadded = padded.trim_end_matches('=');
        assert_eq!(Theme::from_base64(padded).unwrap().radius, 2.0, "{json}");
        assert_eq!(Theme::from_base64(unpadded).unwrap().radius, 2.0, "{json}");
    }
}

#[test]
fn base64_errors() {
    use deltaui::theme_serde::ThemeDataError;
    assert!(matches!(
        Theme::from_base64("not base64!"),
        Err(ThemeDataError::Base64)
    ));
    assert!(matches!(
        Theme::from_base64("e"),
        Err(ThemeDataError::Base64)
    ));
    assert!(matches!(
        Theme::from_base64("eyJy=YWRp"),
        Err(ThemeDataError::Base64)
    ));
    // Valid base64 of `{"colour":1}`: the JSON is rejected, naming the key.
    let bad = Theme::from_base64("eyJjb2xvdXIiOjF9").unwrap_err();
    assert!(matches!(bad, ThemeDataError::Json(_)) && bad.to_string().contains("colour"));
}

#[test]
fn from_env_reads_either_form() {
    // Each test uses its own variable: the environment is shared by the whole process.
    // SAFETY: no other thread reads these variables.
    unsafe {
        std::env::set_var("DELTAUI_TEST_THEME_B64", Theme::light().to_base64());
        std::env::set_var("DELTAUI_TEST_THEME_JSON", r#"{ "radius": 3 }"#);
        std::env::set_var("DELTAUI_TEST_THEME_BAD", "%%%");
        std::env::set_var("DELTAUI_TEST_THEME_EMPTY", "  ");
    }
    assert_eq!(
        Theme::from_env("DELTAUI_TEST_THEME_B64")
            .unwrap()
            .unwrap()
            .to_json(),
        Theme::light().to_json()
    );
    assert_eq!(
        Theme::from_env("DELTAUI_TEST_THEME_JSON")
            .unwrap()
            .unwrap()
            .radius,
        3.0
    );
    assert!(Theme::from_env("DELTAUI_TEST_THEME_BAD").unwrap().is_err());
    assert!(Theme::from_env("DELTAUI_TEST_THEME_EMPTY").is_none());
    assert!(Theme::from_env("DELTAUI_TEST_THEME_UNSET").is_none());
}
