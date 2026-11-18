//! A loaded image stays inside the box it was given, however large the picture.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{Fit, ImageSource};

#[test]
fn a_large_async_image_stays_in_its_box() {
    let mut id = None;
    let mut h = Harness::with_size(600, 600, || {
        let big = ImageSource::from_rgba8(1600, 900, vec![200; 1600 * 900 * 4]);
        let img = image_async(move || async move { Ok(big) })
            .fit(Fit::Cover)
            .style(|s| s.size(240.0, 160.0))
            .build();
        id = Some(img.id());
        column((text("above"), img, text("below")))
    });
    h.animate(50);
    let id = id.unwrap();
    let r = h.rect_of(id);
    assert_eq!((r.width(), r.height()), (240.0, 160.0));
    // Nothing of the image inside reaches beyond it.
    let below = h.rect_of(h.find_text("below").unwrap());
    assert!(
        below.y0 >= r.y1,
        "the next row starts below the image: {below:?} {r:?}"
    );
    let img = h.render();
    assert_eq!(
        img.get_pixel(400, 100).0[0],
        img.get_pixel(590, 590).0[0],
        "no image right of the box"
    );
}

#[test]
fn a_portrait_image_in_a_card_stays_in_its_box() {
    let mut id = None;
    let mut h = Harness::with_size(600, 600, || {
        let tall = ImageSource::from_rgba8(
            900,
            1600,
            (0..900 * 1600)
                .flat_map(|i| [255, (i % 255) as u8, 60, 255])
                .collect(),
        );
        let img = image_async(move || async move { Ok(tall) })
            .fit(Fit::Cover)
            .style(|s| s.size(240.0, 160.0).rounded_large())
            .build();
        id = Some(img.id());
        column((
            card(column((button("Choose a picture…"), img)).style(|s| s.gap(8.0))),
            text("below"),
        ))
    });
    h.animate(50);
    let id = id.unwrap();
    let r = h.rect_of(id);
    let below = h.rect_of(h.find_text("below").unwrap());
    assert_eq!((r.width(), r.height()), (240.0, 160.0));
    assert!(below.y0 >= r.y1);
    // The image itself has the box's size, so the fit centres the picture in it.
    for i in h.find_role(deltaui::accesskit::Role::Image) {
        assert_eq!(h.rect_of(i), r);
    }
    // The picture draws inside the box only: below it is the card's background.
    let img = h.render();
    let under = img.get_pixel((r.x0 + 40.0) as u32, (r.y1 + 30.0) as u32).0;
    assert!(under[0] < 100, "the picture runs out of its box: {under:?}");
}

#[test]
fn the_image_viewer_shows_its_picture() {
    let mut h = Harness::with_size(400, 300, || {
        let red = ImageSource::from_rgba8(40, 30, [250, 20, 20, 255].repeat(40 * 30));
        image_viewer(move || red.clone()).style(|s| s.size(300.0, 200.0))
    });
    h.animate(50);
    let img = h.render();
    // The middle of the viewer (above its toolbar) is the picture.
    let p = img.get_pixel(150, 60).0;
    assert!(p[0] > 200 && p[1] < 60, "the picture shows: {p:?}");
}
