//! Camera on Android through the NDK Camera2 C API: no Java, no extra Gradle dependency.
//!
//! One `AImageReader` (YUV_420_888, 640x480) is the target of a repeating preview request; its
//! listener converts every image to an upright RGBA [`Frame`] and calls `on_frame`.

use std::ffi::{CStr, c_int, c_void};
use std::ptr;

use ndk_sys::*;

use super::{CameraError, Facing, Frame};

// `ndk-sys` links neither the camera library nor (without its `media` feature) the image reader.
#[link(name = "camera2ndk")]
#[link(name = "mediandk")]
unsafe extern "C" {}

/// The picture size aimed at: the supported YUV size with the pixel count closest to this.
const WANTED_PIXELS: i64 = 640 * 480;
const FORMAT_YUV_420_888: i32 = 0x23;
const TAG_LENS_FACING: u32 = acamera_metadata_tag::ACAMERA_LENS_FACING.0;
const TAG_STREAM_CONFIGURATIONS: u32 =
    acamera_metadata_tag::ACAMERA_SCALER_AVAILABLE_STREAM_CONFIGURATIONS.0;
const TAG_SENSOR_ORIENTATION: u32 = acamera_metadata_tag::ACAMERA_SENSOR_ORIENTATION.0;

type OnFrame = Box<dyn Fn(Frame) + Send + Sync>;

/// What the image listener needs; leaked into the C callbacks, freed on drop.
struct Context {
    on_frame: OnFrame,
    /// Degrees clockwise to turn the sensor's picture upright (0, 90, 180, 270).
    rotation: i32,
    mirror: bool,
}

pub(super) struct Handle {
    manager: *mut ACameraManager,
    device: *mut ACameraDevice,
    reader: *mut AImageReader,
    container: *mut ACaptureSessionOutputContainer,
    output: *mut ACaptureSessionOutput,
    target: *mut ACameraOutputTarget,
    request: *mut ACaptureRequest,
    session: *mut ACameraCaptureSession,
    context: *mut Context,
}

pub(super) fn open(facing: Facing, on_frame: OnFrame) -> Result<Handle, CameraError> {
    unsafe { open_inner(facing, on_frame) }
}

fn failed(what: &str, status: impl std::fmt::Debug) -> CameraError {
    CameraError::Failed(format!("{what}: {status:?}"))
}

unsafe fn open_inner(facing: Facing, on_frame: OnFrame) -> Result<Handle, CameraError> {
    unsafe {
        let mut handle = Handle {
            manager: ACameraManager_create(),
            device: ptr::null_mut(),
            reader: ptr::null_mut(),
            container: ptr::null_mut(),
            output: ptr::null_mut(),
            target: ptr::null_mut(),
            request: ptr::null_mut(),
            session: ptr::null_mut(),
            context: ptr::null_mut(),
        };
        // From here on `handle`'s Drop releases whatever was created when an `?` leaves early.
        let (id, rotation, mirror, (width, height)) = pick_camera(handle.manager, facing)?;

        handle.context = Box::into_raw(Box::new(Context {
            on_frame,
            rotation,
            mirror,
        }));

        let status = AImageReader_new(width, height, FORMAT_YUV_420_888, 2, &mut handle.reader);
        if status != media_status_t::AMEDIA_OK {
            return Err(failed("image reader", status));
        }
        let mut listener = AImageReader_ImageListener {
            context: handle.context.cast(),
            onImageAvailable: Some(on_image),
        };
        AImageReader_setImageListener(handle.reader, &mut listener);
        let mut window: *mut ANativeWindow = ptr::null_mut();
        AImageReader_getWindow(handle.reader, &mut window);

        let mut device_callbacks = ACameraDevice_StateCallbacks {
            context: ptr::null_mut(),
            onDisconnected: Some(on_disconnected),
            onError: Some(on_error),
        };
        let status = ACameraManager_openCamera(
            handle.manager,
            id.as_ptr(),
            &mut device_callbacks,
            &mut handle.device,
        );
        match status {
            camera_status_t::ACAMERA_OK => {}
            camera_status_t::ACAMERA_ERROR_PERMISSION_DENIED => {
                return Err(CameraError::PermissionDenied);
            }
            camera_status_t::ACAMERA_ERROR_CAMERA_IN_USE
            | camera_status_t::ACAMERA_ERROR_MAX_CAMERA_IN_USE => {
                return Err(CameraError::NoCamera);
            }
            other => return Err(failed("open camera", other)),
        }

        ACaptureSessionOutputContainer_create(&mut handle.container);
        ACaptureSessionOutput_create(window, &mut handle.output);
        ACaptureSessionOutputContainer_add(handle.container, handle.output);
        let session_callbacks = ACameraCaptureSession_stateCallbacks {
            context: ptr::null_mut(),
            onClosed: Some(on_session_state),
            onReady: Some(on_session_state),
            onActive: Some(on_session_state),
        };
        let status = ACameraDevice_createCaptureSession(
            handle.device,
            handle.container,
            &session_callbacks,
            &mut handle.session,
        );
        if status != camera_status_t::ACAMERA_OK {
            return Err(failed("capture session", status));
        }

        let status = ACameraDevice_createCaptureRequest(
            handle.device,
            ACameraDevice_request_template::TEMPLATE_PREVIEW,
            &mut handle.request,
        );
        if status != camera_status_t::ACAMERA_OK {
            return Err(failed("capture request", status));
        }
        ACameraOutputTarget_create(window, &mut handle.target);
        ACaptureRequest_addTarget(handle.request, handle.target);
        let mut requests = [handle.request];
        let status = ACameraCaptureSession_setRepeatingRequest(
            handle.session,
            ptr::null_mut(),
            1,
            requests.as_mut_ptr(),
            ptr::null_mut(),
        );
        if status != camera_status_t::ACAMERA_OK {
            return Err(failed("start preview", status));
        }
        Ok(handle)
    }
}

/// The id of the camera that faces `facing` (else the first one), with how its picture has to be
/// turned, and whether to mirror it.
unsafe fn pick_camera(
    manager: *mut ACameraManager,
    facing: Facing,
) -> Result<(std::ffi::CString, i32, bool, (i32, i32)), CameraError> {
    unsafe {
        let mut list: *mut ACameraIdList = ptr::null_mut();
        let status = ACameraManager_getCameraIdList(manager, &mut list);
        if status != camera_status_t::ACAMERA_OK || list.is_null() {
            return Err(failed("camera list", status));
        }
        let wanted = match facing {
            Facing::Back => acamera_metadata_enum_acamera_lens_facing::ACAMERA_LENS_FACING_BACK.0,
            Facing::Front => acamera_metadata_enum_acamera_lens_facing::ACAMERA_LENS_FACING_FRONT.0,
        };
        let mut found: Option<(std::ffi::CString, i32, bool, (i32, i32))> = None;
        for i in 0..(*list).numCameras as usize {
            let id = CStr::from_ptr(*(*list).cameraIds.add(i));
            let mut metadata: *mut ACameraMetadata = ptr::null_mut();
            if ACameraManager_getCameraCharacteristics(manager, id.as_ptr(), &mut metadata)
                != camera_status_t::ACAMERA_OK
            {
                continue;
            }
            let mut entry = std::mem::zeroed::<ACameraMetadata_const_entry>();
            let lens = (ACameraMetadata_getConstEntry(metadata, TAG_LENS_FACING, &mut entry)
                == camera_status_t::ACAMERA_OK
                && entry.count > 0)
                .then(|| u32::from(*entry.data.u8_));
            let orientation =
                if ACameraMetadata_getConstEntry(metadata, TAG_SENSOR_ORIENTATION, &mut entry)
                    == camera_status_t::ACAMERA_OK
                    && entry.count > 0
                {
                    *entry.data.i32_
                } else {
                    0
                };
            let size = best_size(metadata);
            ACameraMetadata_free(metadata);
            let matches = lens == Some(wanted);
            if matches || found.is_none() {
                found = Some((
                    id.to_owned(),
                    orientation,
                    facing == Facing::Front && matches,
                    size,
                ));
            }
            if matches {
                break;
            }
        }
        ACameraManager_deleteCameraIdList(list);
        found.ok_or(CameraError::NoCamera)
    }
}

/// The supported YUV_420_888 output size closest to [`WANTED_PIXELS`] (640x480 if the camera does
/// not say).
unsafe fn best_size(metadata: *const ACameraMetadata) -> (i32, i32) {
    unsafe {
        let mut entry = std::mem::zeroed::<ACameraMetadata_const_entry>();
        if ACameraMetadata_getConstEntry(metadata, TAG_STREAM_CONFIGURATIONS, &mut entry)
            != camera_status_t::ACAMERA_OK
        {
            return (640, 480);
        }
        // (format, width, height, is_input) per configuration.
        let values = std::slice::from_raw_parts(entry.data.i32_, entry.count as usize);
        values
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|c| c[0] == FORMAT_YUV_420_888 && c[3] == 0)
            .map(|c| (c[1], c[2]))
            .min_by_key(|&(w, h)| (i64::from(w) * i64::from(h) - WANTED_PIXELS).abs())
            .unwrap_or((640, 480))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            if !self.session.is_null() {
                ACameraCaptureSession_stopRepeating(self.session);
                ACameraCaptureSession_close(self.session);
            }
            if !self.request.is_null() {
                ACaptureRequest_free(self.request);
            }
            if !self.target.is_null() {
                ACameraOutputTarget_free(self.target);
            }
            if !self.device.is_null() {
                ACameraDevice_close(self.device);
            }
            if !self.output.is_null() {
                ACaptureSessionOutput_free(self.output);
            }
            if !self.container.is_null() {
                ACaptureSessionOutputContainer_free(self.container);
            }
            // The reader last: no listener runs after it is deleted, so the context can go too.
            if !self.reader.is_null() {
                AImageReader_delete(self.reader);
            }
            if !self.context.is_null() {
                drop(Box::from_raw(self.context));
            }
            if !self.manager.is_null() {
                ACameraManager_delete(self.manager);
            }
        }
    }
}

unsafe extern "C" fn on_disconnected(_: *mut c_void, _: *mut ACameraDevice) {
    tracing::warn!("camera disconnected");
}

unsafe extern "C" fn on_error(_: *mut c_void, _: *mut ACameraDevice, error: c_int) {
    tracing::warn!("camera error {error}");
}

unsafe extern "C" fn on_session_state(_: *mut c_void, _: *mut ACameraCaptureSession) {}

unsafe extern "C" fn on_image(context: *mut c_void, reader: *mut AImageReader) {
    unsafe {
        let context = &*context.cast::<Context>();
        let mut image: *mut AImage = ptr::null_mut();
        if AImageReader_acquireLatestImage(reader, &mut image) != media_status_t::AMEDIA_OK
            || image.is_null()
        {
            return;
        }
        if let Some(frame) = convert(image, context.rotation, context.mirror) {
            (context.on_frame)(frame);
        }
        AImage_delete(image);
    }
}

/// YUV_420_888 to upright RGBA (BT.601, full range).
unsafe fn convert(image: *mut AImage, rotation: i32, mirror: bool) -> Option<Frame> {
    unsafe {
        let (mut width, mut height) = (0, 0);
        AImage_getWidth(image, &mut width);
        AImage_getHeight(image, &mut height);
        let plane = |index: c_int| -> Option<(&[u8], usize, usize)> {
            let (mut data, mut len, mut row, mut pixel) = (ptr::null_mut(), 0, 0, 0);
            if AImage_getPlaneData(image, index, &mut data, &mut len) != media_status_t::AMEDIA_OK
                || data.is_null()
            {
                return None;
            }
            AImage_getPlaneRowStride(image, index, &mut row);
            AImage_getPlanePixelStride(image, index, &mut pixel);
            Some((
                std::slice::from_raw_parts(data, len as usize),
                row as usize,
                pixel as usize,
            ))
        };
        let (y, y_row, y_px) = plane(0)?;
        let (u, u_row, u_px) = plane(1)?;
        let (v, v_row, v_px) = plane(2)?;
        let (w, h) = (width as usize, height as usize);
        let (out_w, out_h) = if rotation % 180 == 0 { (w, h) } else { (h, w) };
        let mut rgba = vec![255u8; out_w * out_h * 4];
        for sy in 0..h {
            for sx in 0..w {
                let luma = i32::from(*y.get(sy * y_row + sx * y_px)?);
                let (cx, cy) = (sx / 2, sy / 2);
                let cb = i32::from(*u.get(cy * u_row + cx * u_px)?) - 128;
                let cr = i32::from(*v.get(cy * v_row + cx * v_px)?) - 128;
                let r = (luma + ((359 * cr) >> 8)).clamp(0, 255) as u8;
                let g = (luma - ((88 * cb + 183 * cr) >> 8)).clamp(0, 255) as u8;
                let b = (luma + ((454 * cb) >> 8)).clamp(0, 255) as u8;
                // Where the pixel lands after turning the picture clockwise by `rotation`.
                let (mut dx, dy) = match rotation {
                    90 => (h - 1 - sy, sx),
                    180 => (w - 1 - sx, h - 1 - sy),
                    270 => (sy, w - 1 - sx),
                    _ => (sx, sy),
                };
                if mirror {
                    dx = out_w - 1 - dx;
                }
                let i = (dy * out_w + dx) * 4;
                rgba[i..i + 3].copy_from_slice(&[r, g, b]);
            }
        }
        Some(Frame {
            width: out_w as u32,
            height: out_h as u32,
            rgba,
        })
    }
}
