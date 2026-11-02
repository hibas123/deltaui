//! Images the GPU renderer can't take as they are: its atlas textures are 4096 px, and it
//! panics on a larger image (a 50 megapixel photo crashed the Android app).

use next_core::prelude::*;
use next_core::testing::Harness;
use next_core::{ImageSource, MAX_IMAGE_SIDE};

fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
    let mut bytes = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

#[test]
fn a_decoded_photo_is_scaled_down_to_the_limit() {
    let photo = ImageSource::decode(&png(6144, 600)).unwrap();
    assert_eq!(photo.size(), (MAX_IMAGE_SIDE, 391));
    let tall = ImageSource::decode(&png(300, 8160)).unwrap();
    assert_eq!(tall.size(), (147, MAX_IMAGE_SIDE));
}

#[test]
fn an_image_within_the_limit_keeps_its_size() {
    let small = ImageSource::decode(&png(MAX_IMAGE_SIDE, 10)).unwrap();
    assert_eq!(small.size(), (MAX_IMAGE_SIDE, 10));
}

#[test]
fn raw_pixels_over_the_limit_are_scaled_down_too() {
    let (w, h) = (9000, 20);
    let pixels = vec![255u8; (w * h * 4) as usize];
    let image = ImageSource::from_rgba8(w, h, pixels);
    assert_eq!(image.size(), (MAX_IMAGE_SIDE, 9));
}

#[test]
fn a_huge_svg_is_drawn_without_a_huge_raster() {
    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 2">
        <rect width="100" height="2" fill="#c81e1e"/></svg>"##;
    // 4500 px wide: more than the renderer takes as one image.
    let mut h = Harness::with_size(4600, 120, || {
        container(next_core::svg(SVG).style(|s| s.size(4500.0, 90.0)))
            .style(|s| s.background(rgb(255, 255, 255)))
    });
    let image = h.render();
    // The far end of the SVG is filled, so it was scaled up, not cut off.
    for x in [100, 2250, 4400] {
        let pixel = image.get_pixel(x, 45);
        assert!(pixel[0] > 150 && pixel[1] < 80, "at {x}: {pixel:?}");
    }
}
