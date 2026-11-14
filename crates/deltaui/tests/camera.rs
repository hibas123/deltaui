//! The camera API where there is no camera (the desktop): the scanner reports it instead of
//! hanging, and `is_supported` says so.
#![cfg(feature = "camera")]

use deltaui::camera::{self, CameraError};
use deltaui::reactive::{Signal, spawn_local};
use deltaui::testing::Harness;

#[test]
fn the_desktop_has_no_camera_backend_yet() {
    assert!(!camera::is_supported());
    assert_eq!(
        camera::open(camera::Facing::Back, |_| {}).err(),
        Some(CameraError::Unsupported)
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
    assert_eq!(result.get(), Some(Err(CameraError::Unsupported)));
}
