//! Camera on Windows: Media Foundation. A source reader on the first video capture device
//! converts whatever the camera delivers (MJPEG, YUY2, NV12) to RGB32 near 640x480
//! (`MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING`), read synchronously on a thread of its own.
//! A laptop has one camera: `Facing::Back` and `Front` pick the same device, `Front` is
//! mirrored. When the user has turned the camera off in Windows' privacy settings, opening
//! fails with access denied.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaSource, IMFSourceReader,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_VERSION,
    MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromMediaSource,
    MFEnumDeviceSources, MFMediaType_Video, MFSTARTUP_FULL, MFShutdown, MFStartup,
    MFVideoFormat_RGB32,
};
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};

use super::bgra::bgrx_to_frame;
use super::{CameraError, Facing, Frame};

const WANT: (u32, u32) = (640, 480);

pub(super) struct Handle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

pub(super) fn open(
    facing: Facing,
    on_frame: Box<dyn Fn(Frame) + Send + Sync>,
) -> Result<Handle, CameraError> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let mirror = facing == Facing::Front;
    // The thread opens the device (COM and Media Foundation are per thread) and reports whether
    // that worked before `open` returns.
    let (tx, rx) = mpsc::channel::<Result<(), CameraError>>();
    let thread = std::thread::Builder::new()
        .name("camera".into())
        .spawn(move || {
            // SAFETY: COM and Media Foundation are initialized and shut down on this thread only,
            // and everything that uses them is dropped before that.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                    let _ = tx.send(Err(CameraError::Failed(e.to_string())));
                    CoUninitialize();
                    return;
                }
                match start(WANT) {
                    Ok((reader, stride, size)) => {
                        let _ = tx.send(Ok(()));
                        read_loop(&reader, stride, size, mirror, &flag, &*on_frame);
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                    }
                }
                let _ = MFShutdown();
                CoUninitialize();
            }
        })
        .map_err(|e| CameraError::Failed(e.to_string()))?;
    match rx.recv() {
        Ok(Ok(())) => Ok(Handle {
            stop,
            thread: Some(thread),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => Err(CameraError::Failed("the camera thread ended".into())),
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The reader on the first camera, set to RGB32; also the stride (negative: bottom-up) and size.
unsafe fn start(want: (u32, u32)) -> Result<(IMFSourceReader, i32, (u32, u32)), CameraError> {
    unsafe {
        let failed = |e: windows::core::Error| {
            if e.code() == E_ACCESSDENIED {
                CameraError::PermissionDenied
            } else {
                CameraError::Failed(e.to_string())
            }
        };
        // Find the cameras.
        let mut query: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut query, 1).map_err(failed)?;
        let query = query.ok_or(CameraError::NoCamera)?;
        query
            .SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
            .map_err(failed)?;
        let mut devices: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&query, &mut devices, &mut count).map_err(failed)?;
        let activates: Vec<Option<IMFActivate>> = (0..count as usize)
            .map(|i| std::ptr::read(devices.add(i)))
            .collect();
        CoTaskMemFree(Some(devices as *const _));
        let activate = activates
            .into_iter()
            .flatten()
            .next()
            .ok_or(CameraError::NoCamera)?;
        let source: IMFMediaSource = activate.ActivateObject().map_err(failed)?;

        // A reader that converts the camera's format.
        let mut options: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut options, 1).map_err(failed)?;
        let options = options.ok_or(CameraError::NoCamera)?;
        options
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .map_err(failed)?;
        let reader = MFCreateSourceReaderFromMediaSource(&source, &options).map_err(failed)?;

        let wanted = MFCreateMediaType().map_err(failed)?;
        wanted
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(failed)?;
        wanted
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(failed)?;
        wanted
            .SetUINT64(
                &MF_MT_FRAME_SIZE,
                (u64::from(want.0) << 32) | u64::from(want.1),
            )
            .map_err(failed)?;
        reader
            .SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &wanted)
            .map_err(failed)?;
        // What the reader settled on.
        let got = reader
            .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
            .map_err(failed)?;
        let size = got.GetUINT64(&MF_MT_FRAME_SIZE).map_err(failed)?;
        let (width, height) = ((size >> 32) as u32, size as u32);
        // A DWORD that holds a signed value; missing: top-down is not guaranteed, so assume
        // the usual bottom-up of RGB32.
        let stride = got
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map_or(-((width * 4) as i32), |s| s as i32);
        Ok((reader, stride, (width, height)))
    }
}

unsafe fn read_loop(
    reader: &IMFSourceReader,
    stride: i32,
    (width, height): (u32, u32),
    mirror: bool,
    stop: &AtomicBool,
    on_frame: &(dyn Fn(Frame) + Send + Sync),
) {
    unsafe {
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        while !stop.load(Ordering::Acquire) {
            let mut sample = None;
            let mut flags = 0u32;
            if reader
                .ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))
                .is_err()
            {
                return;
            }
            // MF_SOURCE_READERF_ENDOFSTREAM (2) or ERROR (1): the camera went away.
            if flags & 3 != 0 {
                return;
            }
            let Some(sample) = sample else { continue };
            let Ok(buffer) = sample.ConvertToContiguousBuffer() else {
                continue;
            };
            let (mut data, mut len) = (std::ptr::null_mut::<u8>(), 0u32);
            if buffer.Lock(&mut data, None, Some(&mut len)).is_err() {
                continue;
            }
            let bytes = std::slice::from_raw_parts(data, len as usize);
            let frame = bgrx_to_frame(
                bytes,
                width,
                height,
                stride.unsigned_abs() as usize,
                stride < 0,
                mirror,
            );
            let _ = buffer.Unlock();
            if let Some(frame) = frame {
                on_frame(frame);
            }
        }
    }
}
