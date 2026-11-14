//! 32-bit BGRA/BGRX pictures (Windows' RGB32, macOS' 32BGRA) to RGBA frames.

use super::Frame;

/// `data` holds `height` rows of `stride` bytes, each row starting with `width` pixels in the
/// order blue, green, red, (unused). `bottom_up`: the first row in memory is the bottom one
/// (a Windows DIB with a negative stride). The result is upright; `mirror` flips it left to right.
pub(super) fn bgrx_to_frame(
    data: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    bottom_up: bool,
    mirror: bool,
) -> Option<Frame> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || stride < w * 4 || data.len() < stride * (h - 1) + w * 4 {
        return None;
    }
    let mut rgba = vec![255u8; w * h * 4];
    for y in 0..h {
        let source = if bottom_up { h - 1 - y } else { y };
        let row = &data[source * stride..source * stride + w * 4];
        for x in 0..w {
            let px = &row[x * 4..x * 4 + 4];
            let x = if mirror { w - 1 - x } else { x };
            let o = (y * w + x) * 4;
            rgba[o] = px[2];
            rgba[o + 1] = px[1];
            rgba[o + 2] = px[0];
        }
    }
    Some(Frame {
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Two rows of two pixels, stride 12 (4 bytes of padding per row):
    // top: red, green; bottom: blue, white (as B, G, R, X).
    const DATA: [u8; 24] = [
        0, 0, 255, 0, 0, 255, 0, 0, 9, 9, 9, 9, // top row: red, green, padding
        255, 0, 0, 0, 255, 255, 255, 0, 9, 9, 9, 9, // bottom row: blue, white, padding
    ];

    #[test]
    fn top_down_with_padding() {
        let f = bgrx_to_frame(&DATA, 2, 2, 12, false, false).unwrap();
        assert_eq!(&f.rgba[..8], &[255, 0, 0, 255, 0, 255, 0, 255]);
        assert_eq!(&f.rgba[8..], &[0, 0, 255, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn bottom_up_flips_the_rows() {
        let f = bgrx_to_frame(&DATA, 2, 2, 12, true, false).unwrap();
        assert_eq!(&f.rgba[..4], &[0, 0, 255, 255], "blue is on top now");
        assert_eq!(&f.rgba[8..12], &[255, 0, 0, 255]);
    }

    #[test]
    fn mirroring_and_short_data() {
        let f = bgrx_to_frame(&DATA, 2, 2, 12, false, true).unwrap();
        assert_eq!(&f.rgba[..4], &[0, 255, 0, 255], "green first");
        assert!(bgrx_to_frame(&DATA[..10], 2, 2, 12, false, false).is_none());
        assert!(bgrx_to_frame(&DATA, 2, 2, 7, false, false).is_none());
    }
}
