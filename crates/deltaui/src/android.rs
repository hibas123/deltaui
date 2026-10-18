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
            // The on-screen keyboard counts too: the app's content stays above it.
            let ime = env.call_static_method(&types, "ime", "()I", &[])?.i()?;
            let rect = env
                .call_method(
                    &insets,
                    "getInsets",
                    "(I)Landroid/graphics/Insets;",
                    &[JValue::Int(bars | cutout | ime)],
                )?
                .l()?;
            let mut get = |name: &str| env.get_field(&rect, name, "I")?.i();
            Ok(Some((
                get("left")?,
                get("top")?,
                get("right")?,
                get("bottom")?,
            )))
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

/// Runs `f` with a JNI environment and the activity (the `Context`); JNI errors are cleared.
fn with_activity<T>(
    app: &AndroidApp,
    f: impl FnOnce(&mut jni::JNIEnv<'_>, &jni::objects::JObject<'_>) -> jni::errors::Result<T>,
) -> Option<T> {
    use jni::JavaVM;
    use jni::objects::JObject;

    // SAFETY: both pointers come from the live `AndroidApp`; the activity reference is
    // borrowed (`JObject` doesn't delete it).
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let mut env = vm.attach_current_thread().ok()?;
    let result = f(&mut env, &activity);
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result.ok()
}

/// The activity's `ClipboardManager`. Java creates it with a `Handler`, which needs a
/// `Looper` on the calling thread: our thread has none, so one is prepared.
fn clipboard_manager<'a>(
    env: &mut jni::JNIEnv<'a>,
    activity: &jni::objects::JObject<'_>,
) -> jni::errors::Result<jni::objects::JObject<'a>> {
    use jni::objects::JValue;

    let looper = env
        .call_static_method(
            "android/os/Looper",
            "myLooper",
            "()Landroid/os/Looper;",
            &[],
        )?
        .l()?;
    if looper.is_null() {
        env.call_static_method("android/os/Looper", "prepare", "()V", &[])?;
    }
    let name = env.new_string("clipboard")?;
    env.call_method(
        activity,
        "getSystemService",
        "(Ljava/lang/String;)Ljava/lang/Object;",
        &[JValue::Object(&name)],
    )?
    .l()
}

/// Puts text on the system clipboard.
pub(crate) fn clipboard_write(app: &AndroidApp, text: &str) -> bool {
    use jni::objects::JValue;

    with_activity(app, |env, activity| {
        let manager = clipboard_manager(env, activity)?;
        let label = env.new_string("text")?;
        let content = env.new_string(text)?;
        let clip = env
            .call_static_method(
                "android/content/ClipData",
                "newPlainText",
                "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;",
                &[JValue::Object(&label), JValue::Object(&content)],
            )?
            .l()?;
        env.call_method(
            &manager,
            "setPrimaryClip",
            "(Landroid/content/ClipData;)V",
            &[JValue::Object(&clip)],
        )?;
        Ok(())
    })
    .is_some()
}

/// The text on the system clipboard, if there is any (Android lets only the focused app read it).
pub(crate) fn clipboard_read(app: &AndroidApp) -> Option<String> {
    use jni::objects::{JString, JValue};

    with_activity(app, |env, activity| {
        let manager = clipboard_manager(env, activity)?;
        let clip = env
            .call_method(
                &manager,
                "getPrimaryClip",
                "()Landroid/content/ClipData;",
                &[],
            )?
            .l()?;
        if clip.is_null() || env.call_method(&clip, "getItemCount", "()I", &[])?.i()? == 0 {
            return Ok(None);
        }
        let item = env
            .call_method(
                &clip,
                "getItemAt",
                "(I)Landroid/content/ClipData$Item;",
                &[JValue::Int(0)],
            )?
            .l()?;
        let text = env
            .call_method(
                &item,
                "coerceToText",
                "(Landroid/content/Context;)Ljava/lang/CharSequence;",
                &[JValue::Object(activity)],
            )?
            .l()?;
        if text.is_null() {
            return Ok(None);
        }
        let string = env
            .call_method(&text, "toString", "()Ljava/lang/String;", &[])?
            .l()?;
        let string: String = env.get_string(&JString::from(string))?.into();
        Ok(Some(string).filter(|t| !t.is_empty()))
    })
    .flatten()
}

/// Tells the on-screen keyboard whether the focused field is multi-line: Enter then inserts a
/// newline instead of acting as "done".
///
/// The keyboard reads this when it starts a new input session, which may have happened already
/// (it is shown as the field gains focus), so a change restarts it. That flickers once when the
/// kind of field changes, and not at all between fields of the same kind.
pub(crate) fn set_ime_multiline(multiline: bool) {
    use std::sync::atomic::{AtomicBool, Ordering};

    use masonry_winit::winit::platform::android::activity::input::{
        ImeOptions, InputType, TextInputAction,
    };

    static MULTILINE: AtomicBool = AtomicBool::new(false);
    if MULTILINE.swap(multiline, Ordering::Relaxed) == multiline {
        return;
    }
    let Some(app) = app() else {
        return;
    };
    let (input_type, action, options) = if multiline {
        (
            InputType::TYPE_CLASS_TEXT | InputType::TYPE_TEXT_FLAG_MULTI_LINE,
            TextInputAction::Unspecified,
            // What Android's own `EditText` sets for several lines: Enter is a newline.
            ImeOptions::IME_FLAG_NO_ENTER_ACTION,
        )
    } else {
        (
            InputType::TYPE_CLASS_TEXT,
            TextInputAction::Done,
            ImeOptions::empty(),
        )
    };
    app.set_ime_editor_info(input_type, action, options);
    if multiline {
        // Only when going to a multi-line field: the keyboard is already up for it.
        app.hide_soft_input(true);
        app.show_soft_input(true);
    }
}
