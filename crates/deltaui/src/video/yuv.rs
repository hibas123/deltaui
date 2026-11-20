//! YUV 4:2:0 to RGBA, for the decoders that hand over planes (Android's `ImageReader`).
//! Plain integer code; the planes are read with their own strides, and the chroma planes may be
//! separate (pixel stride 1) or interleaved (pixel stride 2, NV12/NV21 as Android shows them).

/// One plane: its bytes, the distance between rows, and between neighbouring samples.
pub(crate) struct Plane<'a> {
    pub data: &'a [u8],
    pub row_stride: usize,
    pub pixel_stride: usize,
}

/// Converts limited-range YCbCr (what video uses) to opaque RGBA8. Pictures 720 lines and
/// taller are taken as BT.709, smaller ones as BT.601: the rule players follow when a stream
/// does not say. `None` when the planes are too short for `width` x `height`.
pub(crate) fn yuv420_to_rgba(
    width: usize,
    height: usize,
    y: &Plane<'_>,
    u: &Plane<'_>,
    v: &Plane<'_>,
) -> Option<Vec<u8>> {
    if width == 0 || height == 0 {
        return None;
    }
    let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
    let reaches = |p: &Plane<'_>, w: usize, h: usize| {
        p.data.len() > (h - 1) * p.row_stride + (w - 1) * p.pixel_stride
    };
    if !(reaches(y, width, height) && reaches(u, cw, ch) && reaches(v, cw, ch)) {
        return None;
    }
    // Fixed point, 8 fractional bits: the coefficients of R, G (from U and from V) and B.
    let (rv, gu, gv, bu) = if height >= 720 {
        (459, 55, 136, 541)
    } else {
        (409, 100, 208, 516)
    };
    let mut out = vec![0u8; width * height * 4];
    for row in 0..height {
        let y_row = &y.data[row * y.row_stride..];
        let c_row = (row / 2) * u.row_stride;
        let c_row_v = (row / 2) * v.row_stride;
        let line = &mut out[row * width * 4..(row + 1) * width * 4];
        for (col, px) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let yy = 298 * (i32::from(y_row[col * y.pixel_stride]) - 16);
            let ui = i32::from(u.data[c_row + (col / 2) * u.pixel_stride]) - 128;
            let vi = i32::from(v.data[c_row_v + (col / 2) * v.pixel_stride]) - 128;
            px[0] = ((yy + rv * vi + 128) >> 8).clamp(0, 255) as u8;
            px[1] = ((yy - gu * ui - gv * vi + 128) >> 8).clamp(0, 255) as u8;
            px[2] = ((yy + bu * ui + 128) >> 8).clamp(0, 255) as u8;
            px[3] = 255;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(width: usize, height: usize, y: u8, u: u8, v: u8, interleaved: bool) -> Vec<u8> {
        let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
        let yp = vec![y; width * height];
        let (up, vp, ups, vps);
        if interleaved {
            // One buffer UVUV..: u at 0, v at 1, both with pixel stride 2.
            let mut uv = Vec::new();
            for _ in 0..cw * ch {
                uv.push(u);
                uv.push(v);
            }
            let r = convert(width, height, &yp, &uv, &uv[1..], 2, cw * 2);
            return r.unwrap();
        }
        up = vec![u; cw * ch];
        vp = vec![v; cw * ch];
        ups = 1;
        vps = 1;
        let _ = (ups, vps);
        convert(width, height, &yp, &up, &vp, 1, cw).unwrap()
    }

    fn convert(
        w: usize,
        h: usize,
        y: &[u8],
        u: &[u8],
        v: &[u8],
        chroma_pixel: usize,
        chroma_row: usize,
    ) -> Option<Vec<u8>> {
        yuv420_to_rgba(
            w,
            h,
            &Plane {
                data: y,
                row_stride: w,
                pixel_stride: 1,
            },
            &Plane {
                data: u,
                row_stride: chroma_row,
                pixel_stride: chroma_pixel,
            },
            &Plane {
                data: v,
                row_stride: chroma_row,
                pixel_stride: chroma_pixel,
            },
        )
    }

    #[test]
    fn black_grey_and_white() {
        // Limited range: Y 16 is black, 235 is white, 126 is the middle.
        assert_eq!(&flat(4, 4, 16, 128, 128, false)[..4], &[0, 0, 0, 255]);
        let white = &flat(4, 4, 235, 128, 128, false)[..4];
        assert!(white[..3].iter().all(|c| *c >= 254), "{white:?}");
        let grey = &flat(4, 4, 126, 128, 128, false)[..4];
        assert!(
            grey[..3].iter().all(|c| (126..=129).contains(c)),
            "{grey:?}"
        );
    }

    #[test]
    fn red_has_more_red_than_blue() {
        // High V is red, high U is blue.
        let red = &flat(2, 2, 81, 90, 240, false)[..4];
        assert!(red[0] > 200 && red[1] < 40 && red[2] < 40, "{red:?}");
        let blue = &flat(2, 2, 41, 240, 110, false)[..4];
        assert!(blue[2] > 200 && blue[0] < 40, "{blue:?}");
    }

    #[test]
    fn interleaved_chroma_matches_planar() {
        let a = flat(6, 4, 100, 90, 170, false);
        let b = flat(6, 4, 100, 90, 170, true);
        assert_eq!(a, b);
    }

    #[test]
    fn odd_sizes_and_short_planes() {
        assert_eq!(flat(5, 3, 100, 128, 128, false).len(), 5 * 3 * 4);
        assert!(convert(4, 4, &[0; 16], &[0; 3], &[0; 4], 1, 2).is_none());
        assert!(convert(0, 4, &[], &[], &[], 1, 1).is_none());
    }

    #[test]
    fn rows_use_their_own_stride() {
        // 2x2 luma with a stride of 8 (padding the converter must skip).
        let mut y = vec![0u8; 16];
        y[0] = 235;
        y[1] = 235;
        y[8] = 16;
        y[9] = 16;
        let out = yuv420_to_rgba(
            2,
            2,
            &Plane {
                data: &y,
                row_stride: 8,
                pixel_stride: 1,
            },
            &Plane {
                data: &[128],
                row_stride: 1,
                pixel_stride: 1,
            },
            &Plane {
                data: &[128],
                row_stride: 1,
                pixel_stride: 1,
            },
        )
        .unwrap();
        assert!(out[0] >= 254 && out[4] >= 254);
        assert_eq!((out[8], out[12]), (0, 0));
    }
}
