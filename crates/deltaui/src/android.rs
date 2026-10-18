//! Running on Android.
//!
//! The app is a `cdylib` with an `android_main` entry point that hands the activity to
//! deltaui and then runs the app as usual:
//!
//! ```ignore
//! #[unsafe(no_mangle)]
//! fn android_main(app: deltaui::android::AndroidApp) {
//!     deltaui::android::init(app);
//!     deltaui::App::new("My app").run(my_app).unwrap();
//! }
//! ```

use std::cell::RefCell;

pub use masonry_winit::winit::platform::android::activity::AndroidApp;

thread_local! {
    static APP: RefCell<Option<AndroidApp>> = const { RefCell::new(None) };
}

/// Hands the activity to deltaui. Call this first in `android_main`, before `App::run`.
pub fn init(app: AndroidApp) {
    APP.with(|a| *a.borrow_mut() = Some(app));
}

pub(crate) fn app() -> Option<AndroidApp> {
    APP.with(|a| a.borrow().clone())
}

/// The system bars' and cutouts' size in physical px as `(left, top, right, bottom)`, from the
/// activity's `WindowInsets`. `None` while the window isn't attached yet.
pub(crate) fn system_insets(app: &AndroidApp) -> Option<(i32, i32, i32, i32)> {
    use jni::JavaVM;
    use jni::objects::{JObject, JValue};

    // SAFETY: both pointers come from the live `AndroidApp`; the activity reference is
    // borrowed (`JObject` doesn't delete it).
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let mut env = vm.attach_current_thread().ok()?;

    let result = (|| -> jni::errors::Result<Option<(i32, i32, i32, i32)>> {
        let window = env
            .call_method(&activity, "getWindow", "()Landroid/view/Window;", &[])?
            .l()?;
        let decor = env
            .call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?
            .l()?;
        let insets = env
            .call_method(
                &decor,
                "getRootWindowInsets",
                "()Landroid/view/WindowInsets;",
                &[],
            )?
            .l()?;
        if insets.is_null() {
            return Ok(None);
        }
        // API 30+: the insets of the system bars and display cutout together.
        let sdk = env
            .get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
            .i()?;
        if sdk >= 30 {
            let types = env.find_class("android/view/WindowInsets$Type")?;
            let bars = env
                .call_static_method(&types, "systemBars", "()I", &[])?
                .i()?;
            let cutout = env
                .call_static_method(&types, "displayCutout", "()I", &[])?
                .i()?;
            let rect = env
                .call_method(
                    &insets,
                    "getInsets",
                    "(I)Landroid/graphics/Insets;",
                    &[JValue::Int(bars | cutout)],
                )?
                .l()?;
            let mut get = |name: &str| env.get_field(&rect, name, "I")?.i();
            Ok(Some((get("left")?, get("top")?, get("right")?, get("bottom")?)))
        } else {
            let mut get = |name: &str| env.call_method(&insets, name, "()I", &[])?.i();
            Ok(Some((
                get("getSystemWindowInsetLeft")?,
                get("getSystemWindowInsetTop")?,
                get("getSystemWindowInsetRight")?,
                get("getSystemWindowInsetBottom")?,
            )))
        }
    })();
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result.ok().flatten()
}

/// Moves the app's task to the background (what Back does at the root of an app).
pub(crate) fn move_to_background(app: &AndroidApp) {
    use jni::JavaVM;
    use jni::objects::{JObject, JValue};

    // SAFETY: as in `system_insets`.
    let Ok(vm) = (unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }) else {
        return;
    };
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let result = env.call_method(&activity, "moveTaskToBack", "(Z)Z", &[JValue::Bool(1)]);
    if result.is_err() {
        let _ = env.exception_clear();
    }
}
