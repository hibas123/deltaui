//! Camera on Linux: video4linux2 (`/dev/video*`) through the `v4l` crate, which talks to the
//! kernel with plain ioctls (no system library). The device delivers YUYV or MJPEG; both are
//! turned into RGBA here. A laptop has one camera: `Facing::Back` and `Front` pick the same
//! device, `Front` is shown mirrored like a selfie.
//!
//! The device is opened on its own thread, which owns the memory-mapped buffers, and ends when
//! the [`Handle`] is dropped.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use v4l::buffer::Type;
use v4l::io::mmap::Stream as MmapStream;
use v4l::io::traits::CaptureStream;
use v4l::video::Capture;
use v4l::{Device, FourCC};

use super::{CameraError, Facing, Frame};

/// The size asked for: plenty for a QR code, cheap to convert. The driver picks the nearest.
const WANT: (u32, u32) = (640, 480);

pub(super) struct Handle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Format {
    Yuyv,
    Mjpeg,
}

pub(super) fn open(
    facing: Facing,
    on_frame: Box<dyn Fn(Frame) + Send + Sync>,
) -> Result<Handle, CameraError> {
    let device = find_device().ok_or(CameraError::NoCamera)?;
    let (device, format, width, height) = configure(device)?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let mirror = facing == Facing::Front;
    let thread = std::thread::Builder::new()
        .name("camera".into())
        .spawn(move || capture(device, format, (width, height), mirror, &flag, &*on_frame))
        .map_err(|e| CameraError::Failed(e.to_string()))?;
    Ok(Handle {
        stop,
        thread: Some(thread),
    })
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The first `/dev/video*` that can capture (the others are metadata nodes or output devices).
fn find_device() -> Option<Device> {
    let mut nodes = v4l::context::enum_devices();
    nodes.sort_by_key(|n| n.index());
    nodes.into_iter().find_map(|node| {
        let device = Device::with_path(node.path()).ok()?;
        let caps = device.query_caps().ok()?;
        let capture = caps
            .capabilities
            .contains(v4l::capability::Flags::VIDEO_CAPTURE);
        let streams = caps
            .capabilities
            .contains(v4l::capability::Flags::STREAMING);
        // A capture node that also lists a format (metadata nodes list none).
        (capture && streams && device.enum_formats().is_ok_and(|f| !f.is_empty())).then_some(device)
    })
}

/// Asks for YUYV, else MJPEG, near 640x480; returns what the driver agreed to.
fn configure(device: Device) -> Result<(Device, Format, u32, u32), CameraError> {
    for (fourcc, format) in [(b"YUYV", Format::Yuyv), (b"MJPG", Format::Mjpeg)] {
        let wanted = v4l::Format::new(WANT.0, WANT.1, FourCC::new(fourcc));
        if let Ok(got) = device.set_format(&wanted)
            && got.fourcc == FourCC::new(fourcc)
        {
            return Ok((device, format, got.width, got.height));
        }
    }
    Err(CameraError::Failed(
        "the camera offers neither YUYV nor MJPEG".into(),
    ))
}

fn capture(
    device: Device,
    format: Format,
    (width, height): (u32, u32),
    mirror: bool,
    stop: &AtomicBool,
    on_frame: &(dyn Fn(Frame) + Send + Sync),
) {
    let mut stream = match MmapStream::with_buffers(&device, Type::VideoCapture, 4) {
        Ok(stream) => stream,
        Err(e) => {
            tracing::error!("camera: {e}");
            return;
        }
    };
    // Wake up now and then to see whether to stop.
    stream.set_timeout(Duration::from_millis(250));
    while !stop.load(Ordering::Acquire) {
        let Ok((data, meta)) = stream.next() else {
            continue;
        };
        let data = &data[..(meta.bytesused as usize).min(data.len())];
        let frame = match format {
            Format::Yuyv => yuyv_to_frame(data, width, height, mirror),
            Format::Mjpeg => mjpeg_to_frame(data, mirror),
        };
        if let Some(frame) = frame {
            on_frame(frame);
        }
    }
}

/// YUYV (4:2:2, two pixels per four bytes) to RGBA (BT.601, full range).
fn yuyv_to_frame(data: &[u8], width: u32, height: u32, mirror: bool) -> Option<Frame> {
    let (w, h) = (width as usize, height as usize);
    if w % 2 != 0 || data.len() < w * h * 2 {
        return None;
    }
    let mut rgba = vec![255u8; w * h * 4];
    for y in 0..h {
        for pair in 0..w / 2 {
            let i = (y * w + pair * 2) * 2;
            let (y0, cb, y1, cr) = (
                i32::from(data[i]),
                i32::from(data[i + 1]) - 128,
                i32::from(data[i + 2]),
                i32::from(data[i + 3]) - 128,
            );
            for (k, luma) in [y0, y1].into_iter().enumerate() {
                let x = pair * 2 + k;
                let x = if mirror { w - 1 - x } else { x };
                let o = (y * w + x) * 4;
                rgba[o] = (luma + ((359 * cr) >> 8)).clamp(0, 255) as u8;
                rgba[o + 1] = (luma - ((88 * cb + 183 * cr) >> 8)).clamp(0, 255) as u8;
                rgba[o + 2] = (luma + ((454 * cb) >> 8)).clamp(0, 255) as u8;
            }
        }
    }
    Some(Frame {
        width,
        height,
        rgba,
    })
}

/// A JPEG picture to RGBA. Cameras sometimes deliver a damaged frame: it is skipped.
fn mjpeg_to_frame(data: &[u8], mirror: bool) -> Option<Frame> {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;

    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let (w, h) = (usize::from(info.width), usize::from(info.height));
    if pixels.len() < w * h * 4 {
        return None;
    }
    let mut rgba = pixels;
    if mirror {
        for row in rgba.chunks_exact_mut(w * 4) {
            for x in 0..w / 2 {
                for c in 0..4 {
                    row.swap(x * 4 + c, (w - 1 - x) * 4 + c);
                }
            }
        }
    }
    Some(Frame {
        width: w as u32,
        height: h as u32,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuyv_gray_and_colors() {
        // Two pixels: neutral gray 100, then a strong red (Y 76, Cb 85, Cr 255).
        let gray = yuyv_to_frame(&[100, 128, 100, 128], 2, 1, false).unwrap();
        assert_eq!(&gray.rgba, &[100, 100, 100, 255, 100, 100, 100, 255]);
        let red = yuyv_to_frame(&[76, 85, 76, 255], 2, 1, false).unwrap();
        assert!(
            red.rgba[0] > 240 && red.rgba[1] < 20 && red.rgba[2] < 20,
            "{:?}",
            red.rgba
        );
    }

    #[test]
    fn yuyv_mirrors_and_rejects_short_data() {
        let f = yuyv_to_frame(&[0, 128, 255, 128], 2, 1, true).unwrap();
        assert_eq!(&f.rgba[..4], &[255, 255, 255, 255]);
        assert_eq!(&f.rgba[4..], &[0, 0, 0, 255]);
        assert!(yuyv_to_frame(&[1, 2, 3], 2, 1, false).is_none());
    }

    #[cfg(feature = "image-jpeg")]
    #[test]
    fn mjpeg_decodes_and_mirrors() {
        // 16x16, left half white, right half black.
        let mut pixels = Vec::new();
        for _y in 0..16 {
            for x in 0..16 {
                pixels.extend_from_slice(if x < 8 { &[255u8; 3] } else { &[0u8; 3] });
            }
        }
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95)
            .encode(&pixels, 16, 16, image::ExtendedColorType::Rgb8)
            .unwrap();
        let plain = mjpeg_to_frame(&jpeg, false).unwrap();
        assert_eq!((plain.width, plain.height), (16, 16));
        assert!(plain.rgba[0] > 240 && plain.rgba[15 * 4] < 15);
        let mirrored = mjpeg_to_frame(&jpeg, true).unwrap();
        assert!(mirrored.rgba[0] < 15 && mirrored.rgba[15 * 4] > 240);
    }

    #[test]
    fn broken_jpeg_is_skipped() {
        assert!(mjpeg_to_frame(&[0xff, 0xd8, 1, 2, 3], false).is_none());
    }
}
