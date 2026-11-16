//! Reading QR codes from images (feature `qr`). Pure Rust, so it works on every platform
//! including the browser. To scan with the camera, see [`camera::scan_code`](crate::camera).
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! # let (width, height, pixels) = (2_u32, 2_u32, vec![0_u8; 16]);
//! let texts: Vec<String> = deltaui::qr::decode_rgba(width, height, &pixels);
//! # }; }
//! ```

/// The texts of all QR codes found in an RGBA8 image (4 bytes per pixel, row by row). Empty when
/// there is none, or when one can't be read (too blurred, cut off).
pub fn decode_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<String> {
    if rgba.len() < (width as usize) * (height as usize) * 4 {
        return Vec::new();
    }
    decode_luma_with(width, height, |x, y| {
        let i = (y * width as usize + x) * 4;
        // Rec. 601 luma, integer arithmetic.
        ((u32::from(rgba[i]) * 77 + u32::from(rgba[i + 1]) * 150 + u32::from(rgba[i + 2]) * 29)
            >> 8) as u8
    })
}

/// Like [`decode_rgba`], for an 8-bit grey image (one byte per pixel), e.g. the Y plane of a
/// camera frame.
pub fn decode_luma(width: u32, height: u32, luma: &[u8]) -> Vec<String> {
    if luma.len() < (width as usize) * (height as usize) {
        return Vec::new();
    }
    decode_luma_with(width, height, |x, y| luma[y * width as usize + x])
}

fn decode_luma_with(width: u32, height: u32, pixel: impl Fn(usize, usize) -> u8) -> Vec<String> {
    if width < 21 || height < 21 {
        return Vec::new();
    }
    let mut image =
        rqrr::PreparedImage::prepare_from_greyscale(width as usize, height as usize, pixel);
    image
        .detect_grids()
        .into_iter()
        .filter_map(|grid| grid.decode().ok())
        .map(|(_, content)| content)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str, scale: u32) -> (u32, u32, Vec<u8>) {
        let code = qrcode::QrCode::new(text.as_bytes()).unwrap();
        let modules = code.width() as u32;
        let quiet = 4;
        let side = (modules + 2 * quiet) * scale;
        let mut rgba = vec![255u8; (side * side * 4) as usize];
        for y in 0..side {
            for x in 0..side {
                let (mx, my) = (x / scale, y / scale);
                if mx >= quiet && my >= quiet && mx < modules + quiet && my < modules + quiet {
                    let dark =
                        code[((mx - quiet) as usize, (my - quiet) as usize)] == qrcode::Color::Dark;
                    if dark {
                        let i = ((y * side + x) * 4) as usize;
                        rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
                    }
                }
            }
        }
        (side, side, rgba)
    }

    #[test]
    fn reads_a_code() {
        let (w, h, rgba) = code("https://example.org/pair?token=abc123", 6);
        assert_eq!(
            decode_rgba(w, h, &rgba),
            vec!["https://example.org/pair?token=abc123".to_string()]
        );
    }

    #[test]
    fn reads_the_grey_plane_and_finds_nothing_in_noise() {
        let (w, h, rgba) = code("hello", 4);
        let luma: Vec<u8> = rgba.chunks(4).map(|p| p[0]).collect();
        assert_eq!(decode_luma(w, h, &luma), vec!["hello".to_string()]);
        let grey = vec![128u8; 200 * 200];
        assert!(decode_luma(200, 200, &grey).is_empty());
        assert!(decode_luma(10, 10, &[0; 100]).is_empty());
        assert!(decode_rgba(100, 100, &[0; 10]).is_empty());
    }
}
