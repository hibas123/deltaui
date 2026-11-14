//! The camera API on a machine without a camera: the scanner reports it instead of hanging.
//! Linux has a backend that finds no device. Windows and macOS have backends too, but a machine
//! there usually has a camera (and the system may ask for permission): nothing to check.
#![cfg(feature = "camera")]

use deltaui::camera::{self, CameraError};
use deltaui::reactive::{Signal, spawn_local};
use deltaui::testing::Harness;

/// What opening the camera reports here, or `None` where this machine has a camera (a developer's
/// laptop): then there is nothing to check.
fn expected() -> Option<CameraError> {
    if cfg!(target_os = "linux") {
        let has_device = std::fs::read_dir("/dev")
            .map(|d| {
                d.flatten()
                    .any(|e| e.file_name().to_string_lossy().starts_with("video"))
            })
            .unwrap_or(false);
        (!has_device).then_some(CameraError::NoCamera)
    } else {
        None
    }
}

#[test]
fn without_a_camera_the_error_says_so() {
    assert!(camera::is_supported());
    let Some(expected) = expected() else { return };
    assert_eq!(
        camera::open(camera::Facing::Back, |_| {}).err(),
        Some(expected.clone())
    );
    let result = Signal::new(None::<Result<Option<String>, CameraError>>);
    let _h = Harness::with_size(200, 100, move || {
        spawn_local(async move { result.set(Some(camera::scan_code().await)) });
        deltaui::text("scanner")
    });
    // Give the task a few turns: permission is "granted" on the desktop, then opening fails.
    for _ in 0..5 {
        deltaui::reactive::run_tasks();
    }
    assert_eq!(result.get(), Some(Err(expected)));
}
