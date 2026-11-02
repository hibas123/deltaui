//! The percentage text of a progress bar changes color where the fill ends.

use next_core::masonry::widgets::Label;
use next_core::prelude::*;
use next_core::testing::Harness;
use masonry::properties::ContentColor;

fn near(pixel: &image::Rgba<u8>, color: Color) -> bool {
    let c = color.to_rgba8();
    let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).abs();
    d(pixel[0], c.r) < 40 && d(pixel[1], c.g) < 40 && d(pixel[2], c.b) < 40
}

use next_core::masonry::peniko::Color;

#[test]
fn both_labels_get_the_colors_that_read_on_their_background() {
    set_theme(Theme::cybercore());
    let h = Harness::with_size(300, 50, || progress(|| Some(0.8)));
    let t = Theme::cybercore();
    let colors: Vec<_> = h
        .find_all::<Label>()
        .into_iter()
        .filter(|id| {
            h.widget(*id)
                .downcast::<Label>()
                .is_some_and(|l| l.inner().text().as_ref() == "80%")
        })
        .map(|id| h.inherited_property::<ContentColor>(id))
        .collect();
    assert_eq!(
        colors,
        vec![
            ContentColor::new(t.text_on(t.control)),
            ContentColor::new(t.text_on(t.accent))
        ]
    );
    set_theme(Theme::dark());
}

#[test]
fn the_text_changes_color_at_the_fill_edge() {
    set_theme(Theme::cybercore());
    let t = Theme::cybercore();
    let (light, dark) = (t.text_on(t.control), t.text_on(t.accent));
    // Exactly half: the edge runs through the middle of the text.
    let mut h = Harness::with_size(300, 50, || progress(|| Some(0.5)));
    let label = h.find_text("50%").unwrap();
    let rect = {
        let w = h.widget(label);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    let image = h.render();
    let (mut dark_left, mut light_left, mut light_right) = (0, 0, 0);
    let middle = (rect.x0 + rect.x1) / 2.0;
    for y in rect.y0 as u32..rect.y1 as u32 {
        for x in rect.x0 as u32..rect.x1 as u32 {
            let pixel = image.get_pixel(x, y);
            let left = f64::from(x) + 0.5 < middle;
            match (near(pixel, dark), near(pixel, light), left) {
                (true, _, true) => dark_left += 1,
                (_, true, true) => light_left += 1,
                // (The dark track looks like dark text: only light letters count here.)
                (_, true, false) => light_right += 1,
                _ => {}
            }
        }
    }
    // Dark letters on the cyan to the left of the middle, light ones on the track to the right.
    assert!(
        dark_left > 10 && light_right > 10,
        "{dark_left} {light_right}"
    );
    assert_eq!(light_left, 0, "light text over the fill");
    set_theme(Theme::dark());
}

#[test]
fn text_on_picks_a_readable_color() {
    let t = Theme::cybercore();
    assert_eq!(t.text_on(t.accent), t.on_accent);
    assert_eq!(t.text_on(t.background), t.text);
    // Neither of the theme's two reads on mid gray: black or white is chosen.
    let gray = rgb(128, 128, 128);
    let theme = Theme {
        text: rgb(140, 140, 140),
        on_accent: rgb(120, 120, 120),
        ..Theme::dark()
    };
    assert!(theme.text_on(gray) == Color::BLACK);
}

/// With `SNAPSHOT_DIR` set, saves bars at several values (to look at the color change).
#[test]
fn snapshot_of_several_values() {
    let Ok(dir) = std::env::var("SNAPSHOT_DIR") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for theme in [Theme::cybercore(), Theme::dark()] {
        let name = if theme.is_dark && theme.accent == Theme::cybercore().accent {
            "cyber"
        } else {
            "dark"
        };
        set_theme(theme);
        let mut h = Harness::with_size(220, 260, || {
            column(
                [0.3, 0.47, 0.5, 0.53, 1.0]
                    .into_iter()
                    .map(|v| progress(move || Some(v)).into_any())
                    .collect::<Vec<_>>(),
            )
            .style(|s| s.padding(8.0).gap(8.0))
        });
        h.render()
            .save(format!("{dir}/progress_{name}.png"))
            .unwrap();
    }
    set_theme(Theme::dark());
}
