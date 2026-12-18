//! The preview scenes render headlessly, and look like their theme.

use deltaui::Theme;
use theme_studio::preview::{Options, Scene, render};

fn mean_color(img: &image::RgbaImage) -> [f64; 3] {
    let mut sum = [0.0; 3];
    for p in img.pixels() {
        for (total, channel) in sum.iter_mut().zip(p.0) {
            *total += f64::from(channel);
        }
    }
    let n = f64::from(img.width() * img.height());
    sum.map(|v| v / n)
}

#[test]
fn every_scene_renders_in_both_modes() {
    let dir = std::env::var("SNAPSHOT_DIR").ok();
    for scene in Scene::ALL {
        let dark = render(
            &Theme::dark(),
            &Options {
                scene,
                ..Options::default()
            },
        )
        .unwrap();
        let light = render(
            &Theme::light(),
            &Options {
                scene,
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!((dark.width(), dark.height()), scene.size());
        // A dark theme is dark and a light one is light, in every scene.
        let (d, l) = (mean_color(&dark), mean_color(&light));
        assert!(d[0] < 100.0 && l[0] > 150.0, "{scene:?}: {d:?} {l:?}");
        if let Some(dir) = &dir {
            std::fs::create_dir_all(dir).unwrap();
            dark.save(format!("{dir}/{}-dark.png", scene.name()))
                .unwrap();
            light
                .save(format!("{dir}/{}-light.png", scene.name()))
                .unwrap();
        }
    }
}
