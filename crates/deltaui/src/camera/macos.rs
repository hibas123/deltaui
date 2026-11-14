//! Camera on macOS: AVFoundation. An `AVCaptureSession` with the default video device and an
//! `AVCaptureVideoDataOutput` that delivers 640x480 BGRA pictures to a delegate on a queue of its
//! own. A Mac has one camera that matters: `Facing::Back` and `Front` pick the default device,
//! `Front` is mirrored.
//!
//! The app needs `NSCameraUsageDescription` in its Info.plist (a bundled `.app`); a program started
//! from a terminal uses the terminal's permission. The first start shows the system's dialog;
//! frames start when it is granted.

use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput,
    AVCaptureOutput, AVCaptureSession, AVCaptureSessionPreset640x480, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSObject, NSObjectProtocol, NSString};

use super::bgra::bgrx_to_frame;
use super::{CameraError, Facing, Frame};

struct Ivars {
    on_frame: Box<dyn Fn(Frame) + Send + Sync>,
    mirror: bool,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the class has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = AllocAnyThread]
    #[name = "DeltauiCameraDelegate"]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Delegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn capture_output(
            &self,
            _output: &AVCaptureOutput,
            buffer: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            let ivars = self.ivars();
            // SAFETY: the pixel buffer is locked while its memory is read and unlocked after.
            let frame = unsafe {
                let Some(image) = buffer.image_buffer() else {
                    return;
                };
                let flags = CVPixelBufferLockFlags::ReadOnly;
                if CVPixelBufferLockBaseAddress(&image, flags) != 0 {
                    return;
                }
                let (width, height) = (
                    CVPixelBufferGetWidth(&image) as u32,
                    CVPixelBufferGetHeight(&image) as u32,
                );
                let stride = CVPixelBufferGetBytesPerRow(&image);
                let base = CVPixelBufferGetBaseAddress(&image) as *const u8;
                let frame = if base.is_null() {
                    None
                } else {
                    let bytes = std::slice::from_raw_parts(base, stride * height as usize);
                    bgrx_to_frame(bytes, width, height, stride, false, ivars.mirror)
                };
                CVPixelBufferUnlockBaseAddress(&image, flags);
                frame
            };
            if let Some(frame) = frame {
                (ivars.on_frame)(frame);
            }
        }
    }
);

pub(super) struct Handle {
    session: Retained<AVCaptureSession>,
    output: Retained<AVCaptureVideoDataOutput>,
    // Kept alive while the session delivers pictures.
    _delegate: Retained<Delegate>,
    _queue: DispatchRetained<DispatchQueue>,
}

pub(super) fn open(
    facing: Facing,
    on_frame: Box<dyn Fn(Frame) + Send + Sync>,
) -> Result<Handle, CameraError> {
    // SAFETY: plain Objective-C calls with objects that are alive for the call; the delegate and
    // queue are kept in the handle until the session stops.
    unsafe {
        let video = AVMediaTypeVideo.ok_or(CameraError::Unsupported)?;
        match AVCaptureDevice::authorizationStatusForMediaType(video) {
            AVAuthorizationStatus::Denied | AVAuthorizationStatus::Restricted => {
                return Err(CameraError::PermissionDenied);
            }
            _ => {}
        }
        let device =
            AVCaptureDevice::defaultDeviceWithMediaType(video).ok_or(CameraError::NoCamera)?;
        // Creating the input shows the permission dialog when it was not asked yet.
        let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device)
            .map_err(|e| CameraError::Failed(e.localizedDescription().to_string()))?;

        let session = AVCaptureSession::new();
        session.setSessionPreset(AVCaptureSessionPreset640x480);
        if !session.canAddInput(&input) {
            return Err(CameraError::Failed("the camera input was refused".into()));
        }
        session.addInput(&input);

        let output = AVCaptureVideoDataOutput::new();
        // BGRA pictures (the device's own format is usually YUV).
        let key: &NSString = &*(kCVPixelBufferPixelFormatTypeKey as *const _ as *const NSString);
        let format = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
        let settings: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(
            &[key],
            &[&*(&*format as *const NSNumber as *const AnyObject)],
        );
        output.setVideoSettings(Some(&settings));
        output.setAlwaysDiscardsLateVideoFrames(true);

        let delegate = Delegate::alloc().set_ivars(Ivars {
            on_frame,
            mirror: facing == Facing::Front,
        });
        let delegate: Retained<Delegate> = msg_send![super(delegate), init];
        let queue = DispatchQueue::new("deltaui.camera", None);
        output.setSampleBufferDelegate_queue(
            Some(ProtocolObject::from_ref(&*delegate)),
            Some(&queue),
        );
        if !session.canAddOutput(&output) {
            return Err(CameraError::Failed("the camera output was refused".into()));
        }
        session.addOutput(&output);
        session.startRunning();
        Ok(Handle {
            session,
            output,
            _delegate: delegate,
            _queue: queue,
        })
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the session and output are alive; after this no more pictures are delivered.
        unsafe {
            self.session.stopRunning();
            self.output.setSampleBufferDelegate_queue(None, None);
        }
    }
}
