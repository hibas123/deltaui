//! SVG icons and images: the vector renderer is checked against resvg's reference output.

use deltaui::SvgSource;
use deltaui::prelude::*;
use deltaui::testing::Harness;
use resvg::{tiny_skia, usvg};

const SIZE: u32 = 96;

fn snapshot_dir() -> String {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Our rendering of `svg` at SIZE×SIZE on white.
fn ours(svg: &'static str) -> image::RgbaImage {
    let mut h = Harness::with_size(SIZE + 40, SIZE + 40, move || {
        container(center(
            deltaui::svg(svg).style(|s| s.size(SIZE as f64, SIZE as f64)),
        ))
        .style(|s| s.background(rgb(255, 255, 255)))
    });
    let id = h.svgs()[0];
    let origin = {
        let w = h.widget(id);
        w.ctx().window_transform() * kurbo::Point::ORIGIN
    };
    let full = h.render();
    image::imageops::crop_imm(&full, origin.x as u32, origin.y as u32, SIZE, SIZE).to_image()
}

/// resvg's rendering of `svg` at SIZE×SIZE on white.
fn reference(svg: &str) -> image::RgbaImage {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap();
    let mut pixmap = tiny_skia::Pixmap::new(SIZE, SIZE).unwrap();
    pixmap.fill(tiny_skia::Color::WHITE);
    let size = tree.size();
    let scale = (SIZE as f32 / size.width()).min(SIZE as f32 / size.height());
    let (w, h) = (size.width() * scale, size.height() * scale);
    let transform = tiny_skia::Transform::from_scale(scale, scale)
        .post_translate((SIZE as f32 - w) / 2.0, (SIZE as f32 - h) / 2.0);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // Composited on opaque white, so premultiplied equals straight alpha.
    image::RgbaImage::from_vec(SIZE, SIZE, pixmap.data().to_vec()).unwrap()
}

/// Mean absolute channel difference (0–255) and the share of clearly different pixels.
fn difference(a: &image::RgbaImage, b: &image::RgbaImage) -> (f64, f64) {
    let mut total = 0u64;
    let mut different = 0u64;
    for (pa, pb) in a.pixels().zip(b.pixels()) {
        let d: u32 = (0..3).map(|i| pa[i].abs_diff(pb[i]) as u32).sum();
        total += d as u64;
        if d > 3 * 48 {
            different += 1;
        }
    }
    let n = (a.width() * a.height()) as f64;
    (total as f64 / (n * 3.0), different as f64 / n)
}

fn check(name: &str, svg: &'static str) {
    assert!(
        SvgSource::parse(svg).unwrap().is_vector(),
        "{name} should be drawn as vectors"
    );
    let (a, b) = (ours(svg), reference(svg));
    let dir = snapshot_dir();
    a.save(format!("{dir}/svg_{name}_ours.png")).unwrap();
    b.save(format!("{dir}/svg_{name}_resvg.png")).unwrap();
    let (mean, share) = difference(&a, &b);
    // Anti-aliasing differs a little at edges; anything structural shows up as large areas.
    assert!(
        mean < 4.0 && share < 0.02,
        "{name}: mean difference {mean:.2}, {:.1}% pixels differ",
        share * 100.0
    );
}

#[test]
fn stroked_icon_like_lucide() {
    check(
        "stroke",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"
            fill="none" stroke="#1d4ed8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z"/>
            <polyline points="17 21 17 13 7 13 7 21"/><polyline points="7 3 7 8 15 8"/></svg>"##,
    );
}

#[test]
fn filled_paths_transforms_and_even_odd() {
    check(
        "fill",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48">
            <g transform="translate(24 24) rotate(30) scale(1.2)">
              <rect x="-10" y="-6" width="20" height="12" fill="#dc2626"/>
            </g>
            <path fill-rule="evenodd" fill="#16a34a"
              d="M4 4h16v16H4z M8 8h8v8H8z"/>
            <circle cx="36" cy="36" r="8" fill="#9333ea" fill-opacity="0.5"/>
            <circle cx="36" cy="12" r="7" fill="none" stroke="#0891b2" stroke-width="3"
              stroke-dasharray="4 3"/></svg>"##,
    );
}

#[test]
fn gradients() {
    check(
        "gradient",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <defs>
              <linearGradient id="l" x1="0" y1="0" x2="1" y2="1">
                <stop offset="0" stop-color="#f59e0b"/><stop offset="1" stop-color="#7c3aed"/>
              </linearGradient>
              <radialGradient id="r" cx="0.5" cy="0.5" r="0.5" fx="0.35" fy="0.35">
                <stop offset="0" stop-color="#ffffff"/><stop offset="1" stop-color="#0ea5e9"/>
              </radialGradient>
            </defs>
            <rect x="5" y="5" width="55" height="40" rx="6" fill="url(#l)"/>
            <circle cx="65" cy="65" r="30" fill="url(#r)"/></svg>"##,
    );
}

#[test]
fn clips_and_group_opacity() {
    check(
        "clip",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
            <defs><clipPath id="c"><circle cx="32" cy="32" r="20"/></clipPath></defs>
            <g clip-path="url(#c)" transform="translate(4 0)">
              <rect x="0" y="0" width="32" height="64" fill="#ef4444"/>
              <rect x="32" y="0" width="32" height="64" fill="#3b82f6"/>
            </g>
            <g opacity="0.5"><rect x="4" y="44" width="40" height="16" fill="#111827"/>
              <rect x="24" y="44" width="36" height="16" fill="#111827"/></g></svg>"##,
    );
}

/// Pixels of the widget `id`'s area in a render.
fn area(h: &mut Harness, id: deltaui::NodeId) -> image::RgbaImage {
    let rect = {
        let w = h.widget(id);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    let full = h.render();
    image::imageops::crop_imm(
        &full,
        rect.x0 as u32,
        rect.y0 as u32,
        rect.width() as u32,
        rect.height() as u32,
    )
    .to_image()
}

/// The most saturated color in an image (the icon's ink).
fn ink(img: &image::RgbaImage) -> [u8; 3] {
    let p = img
        .pixels()
        .max_by_key(|p| {
            let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
            r.max(g).max(b) - r.min(g).min(b)
        })
        .unwrap();
    [p[0], p[1], p[2]]
}

const LUCIDE_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;
const MATERIAL_HOME: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M10 20v-6h4v6h5v-8h3L12 3 2 12h3v8z"/></svg>"#;

#[test]
fn icons_take_the_text_color() {
    let mut h = Harness::with_size(200, 80, || {
        row((
            svg_icon(LUCIDE_CHECK).style(|s| s.color(rgb(220, 30, 30)).size(48.0, 48.0)),
            svg_icon(MATERIAL_HOME).style(|s| s.color(rgb(30, 160, 60)).size(48.0, 48.0)),
        ))
        .style(|s| s.padding(8.0).gap(8.0))
    });
    let icons = h.icons();
    let check = area(&mut h, icons[0]);
    let home = area(&mut h, icons[1]);
    check
        .save(format!("{}/svg_icon_check.png", snapshot_dir()))
        .unwrap();
    let [r, g, b] = ink(&check);
    assert!(
        r > 180 && g < 80 && b < 80,
        "currentColor takes the text color: {r},{g},{b}"
    );
    // Material icons have no color at all (default black fill): they take it too.
    let [r, g, b] = ink(&home);
    assert!(
        g > 120 && r < 80 && b < 100,
        "default black takes the text color: {r},{g},{b}"
    );
}

#[test]
fn icons_follow_inherited_color_and_theme() {
    let mut state = None;
    let mut h = Harness::with_size(240, 80, || {
        let danger = signal(false);
        state = Some(danger);
        button(row((
            svg_icon(LUCIDE_CHECK).style(|s| s.size(32.0, 32.0)),
            text("Done"),
        )))
        .style(move |s| s.when(danger.get(), |s| s.color(rgb(230, 20, 20))))
    });
    let icon = h.icons()[0];
    let before = ink(&area(&mut h, icon));
    state.unwrap().set(true);
    h.pump();
    let [r, g, b] = ink(&area(&mut h, icon));
    assert!(
        r > 180 && g < 80 && b < 80,
        "inherits the button's color: {r},{g},{b} (was {before:?})"
    );
}

#[test]
fn multicolor_svgs_keep_their_colors() {
    const FLAG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 20"><rect width="10" height="20" fill="#0055a4"/><rect x="10" width="10" height="20" fill="#ffffff"/><rect x="20" width="10" height="20" fill="#ef4135"/></svg>"##;
    let mut h = Harness::with_size(200, 120, || {
        center(
            deltaui::svg(FLAG)
                .width(150.0)
                .style(|s| s.color(rgb(0, 255, 0))),
        )
    });
    let id = h.svgs()[0];
    let img = area(&mut h, id);
    assert_eq!((img.width(), img.height()), (150, 100), "aspect ratio kept");
    let p = img.get_pixel(5, 50);
    assert!(p[2] > 120 && p[1] < 120, "blue stays blue: {p:?}");
    let p = img.get_pixel(145, 50);
    assert!(p[0] > 200 && p[1] < 100, "red stays red: {p:?}");
}

#[test]
fn natural_size_and_invalid_input() {
    let mut h = Harness::with_size(200, 120, || {
        column((
            deltaui::svg(MATERIAL_HOME),
            deltaui::svg("<svg not really"),
            svg_icon("garbage"),
        ))
    });
    let svgs = h.svgs();
    let size = h.widget(svgs[0]).ctx().border_box().size();
    assert_eq!((size.width, size.height), (24.0, 24.0), "view box size");
    h.render();
    assert!(SvgSource::parse("<svg not really").is_err());
}

#[test]
fn unsupported_features_fall_back_to_pixels() {
    const BLUR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40"><defs><filter id="b"><feGaussianBlur stdDeviation="2"/></filter></defs><circle cx="20" cy="20" r="12" fill="#2563eb" filter="url(#b)"/></svg>"##;
    let source = SvgSource::parse(BLUR).unwrap();
    assert!(!source.is_vector());
    let mut h = Harness::with_size(120, 120, || {
        center(deltaui::svg(BLUR).style(|s| s.size(80.0, 80.0)))
    });
    let id = h.svgs()[0];
    let img = area(&mut h, id);
    let center = img.get_pixel(40, 40);
    assert!(
        center[2] > 150 && center[0] < 120,
        "blurred circle drawn: {center:?}"
    );
}

const WIDE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="100"><rect width="400" height="100" fill="red"/></svg>"#;

/// An SVG wider than the room shrinks to fit (aspect ratio kept), like `image`; `.width(..)` and
/// `.height(..)` still win; icons keep their size.
#[test]
fn a_wide_svg_shrinks_to_the_width_on_offer() {
    let h = Harness::with_size(200, 400, || {
        column((
            svg(SvgSource::from(WIDE)).alt("natural"),
            svg(SvgSource::from(WIDE)).width(300.0).alt("fixed width"),
            svg(SvgSource::from(WIDE)).height(20.0).alt("fixed height"),
            svg_icon(SvgSource::from(WIDE)),
        ))
    });
    let images = h.find_role(accesskit::Role::Image);
    let size = |h: &Harness, i: usize| {
        let r = h.rect_of(images[i]);
        (r.width().round(), r.height().round())
    };
    assert_eq!(size(&h, 0), (200.0, 50.0), "shrunk to the window");
    assert_eq!(size(&h, 1), (300.0, 75.0), ".width wins");
    assert_eq!(size(&h, 2), (80.0, 20.0), ".height wins");
    let icon = h.rect_of(h.find_tag("icon")[0]);
    assert_eq!(
        (icon.width().round(), icon.height().round()),
        (16.0, 16.0),
        "icons keep their size"
    );
}
