//! Running on Android.
//!
//! The app is a `cdylib` with an `android_main` entry point that hands the activity to
//! deltaui and then runs the app as usual:
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! #[unsafe(no_mangle)]
//! fn android_main(app: deltaui::android::AndroidApp) {
//!     deltaui::android::init(app);
//!     deltaui::App::new("My app").run(my_app).unwrap();
//! }
//! # }; }
//! ```
//!
//! # Gradle setup
//!
//! The Java side has to match the Rust side, and both fail only on a device:
//!
//! - **`androidx.games:games-activity:4.4.0`** (4.0.0 also works). `android-activity` 0.6
//!   registers the native methods of that GameActivity generation; with `2.0.x` the
//!   app aborts at start with `RegisterNatives failed for GameActivity`.
//! - **`androidx.appcompat:appcompat`** and an activity theme that descends from
//!   `Theme.AppCompat` (`Theme.AppCompat.DayNight.NoActionBar`). A platform theme such as
//!   `android:Theme.Material.NoActionBar` throws `You need to use a Theme.AppCompat theme`.
//! - **`android:windowLayoutInDisplayCutoutMode` = `shortEdges`** in the theme (a `values-v28`
//!   resource folder, Android 9+). Without it the system letterboxes the camera cutout with a black
//!   bar and [`safe_area`](crate::WindowHandle::safe_area)`().top` stays 0.
//! - **No window animations and no translucent window** (`windowIsTranslucent` and
//!   `windowShowWallpaper` false) unless the app is [transparent](crate::App::transparent).
//!
//! While the app is in the background Android destroys the surface; `DeltauiActivity` covers it
//! with an opaque view (the theme background, or [`set_cover_color`]) until the first frame after returning is
//! presented, so the wallpaper does not flash through.
//!
//! `android/` in this repository (the gallery) is a complete working setup: `build.gradle.kts`,
//! the manifest and `res/values*/themes.xml`.
//!
//! # Insets and the keyboard
//!
//! [`safe_area`](crate::WindowHandle::safe_area) contains the system bars, the cutout **and the
//! soft keyboard**, and the window's root already pads its content by it. Do not pad a page by
//! `safe_area().bottom` again: the keyboard would count twice.
//!
//! The Java side is an activity that extends `dev.hibas.deltaui.DeltauiActivity` (in
//! `crates/deltaui/android/java`; add that folder to the Gradle `sourceSets`): it is a
//! `GameActivity` that also holds the soft keyboard's editor (deltaui's own `InputConnection`,
//! `DeltauiEditor`) and shows the system's document pickers. The app needs it: without it the
//! soft keyboard doesn't type into deltaui's fields.

#[cfg(feature = "android-jni")]
pub mod calls;

pub use android_activity::AndroidApp;
/// The `jni` crate deltaui is built with, so [`with_activity`] callbacks use the same version.
pub use jni;

/// The activity. A static: file reads and clipboard access also run on other threads.
static APP: std::sync::Mutex<Option<AndroidApp>> = std::sync::Mutex::new(None);

/// Hands the activity to deltaui. Call this first in `android_main`, before `App::run`.
pub fn init(app: AndroidApp) {
    START.get_or_init(std::time::Instant::now);
    *APP.lock().unwrap_or_else(|e| e.into_inner()) = Some(app);
    mark("init");
    crate::gpu::prewarm();
}

static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Logs a startup phase with the time since [`init`] (logcat tag `deltaui`, `startup ...`).
pub(crate) fn mark(phase: &str) {
    if let Some(start) = START.get() {
        log(&format!(
            "startup {:>6.1} ms  {phase}",
            start.elapsed().as_secs_f64() * 1000.0
        ));
    }
}

pub(crate) fn app() -> Option<AndroidApp> {
    APP.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Set when the window insets may have changed; [`take_insets_changed`] reads and clears it.
static INSETS_STALE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The insets have to be read again: the window was resized, got focus, the configuration
/// changed, or the activity reported new insets (`DeltauiActivity.onApplyWindowInsets`).
pub(crate) fn insets_changed() {
    INSETS_STALE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the insets have to be read again (and from now on not, until the next change).
pub(crate) fn take_insets_changed() -> bool {
    INSETS_STALE.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// What [`system_insets`] needs from the platform that never changes while the process runs.
struct InsetsQuery {
    sdk: i32,
    /// `WindowInsets.Type.systemBars() | displayCutout() | ime()` (API 30+).
    types: i32,
}

static INSETS_QUERY: std::sync::OnceLock<InsetsQuery> = std::sync::OnceLock::new();

fn insets_query(env: &mut jni::JNIEnv<'_>) -> jni::errors::Result<&'static InsetsQuery> {
    if let Some(query) = INSETS_QUERY.get() {
        return Ok(query);
    }
    let sdk = env
        .get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
        .i()?;
    let mut types = 0;
    if sdk >= 30 {
        let class = env.find_class("android/view/WindowInsets$Type")?;
        for name in ["systemBars", "displayCutout", "ime"] {
            // The on-screen keyboard counts too: the app's content stays above it.
            types |= env.call_static_method(&class, name, "()I", &[])?.i()?;
        }
    }
    Ok(INSETS_QUERY.get_or_init(|| InsetsQuery { sdk, types }))
}

/// The system bars' and cutouts' size in physical px as `(left, top, right, bottom)`, from the
/// activity's `WindowInsets`. `None` while the window isn't attached yet. Costs about ten JNI
/// calls: only call it after [`take_insets_changed`] said so.
pub(crate) fn system_insets(app: &AndroidApp) -> Option<(i32, i32, i32, i32)> {
    use jni::objects::JValue;

    // Via `with_activity`: the locals the queries create must die with a frame, not pile up on
    // the attached thread.
    with_app_activity(app, |env, activity| {
        let query = insets_query(env)?;
        let window = env
            .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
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
        // API 30+: the insets of the system bars, display cutout and keyboard together.
        if query.sdk >= 30 {
            let rect = env
                .call_method(
                    &insets,
                    "getInsets",
                    "(I)Landroid/graphics/Insets;",
                    &[JValue::Int(query.types)],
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
    })
    .flatten()
}

/// Reads the system's dark mode and font size setting from the activity's `Configuration`
/// and reports them (see [`crate::system`]). Called at start and whenever the configuration
/// changes.
pub(crate) fn refresh_system_settings() {
    let Some(app) = app() else {
        return;
    };
    let settings = with_app_activity(&app, |env, activity| {
        let resources = env
            .call_method(
                activity,
                "getResources",
                "()Landroid/content/res/Resources;",
                &[],
            )?
            .l()?;
        let config = env
            .call_method(
                &resources,
                "getConfiguration",
                "()Landroid/content/res/Configuration;",
                &[],
            )?
            .l()?;
        let ui_mode = env.get_field(&config, "uiMode", "I")?.i()?;
        let font_scale = env.get_field(&config, "fontScale", "F")?.f()?;
        // UI_MODE_NIGHT_MASK = 0x30, UI_MODE_NIGHT_YES = 0x20.
        Ok(((ui_mode & 0x30) == 0x20, f64::from(font_scale)))
    });
    if let Some((dark, scale)) = settings {
        crate::system::report_dark(dark);
        crate::system::report_font_scale(scale);
    }
}

/// Dark icons on the system bars (`light`: the app is light) or light ones.
pub(crate) fn set_system_bars_light(light: bool) {
    let Some(app) = app() else {
        return;
    };
    with_app_activity(&app, |env, activity| {
        env.call_method(
            activity,
            "deltauiSystemBarsLight",
            "(Z)V",
            &[jni::objects::JValue::Bool(light.into())],
        )?;
        Ok(())
    });
}

/// Makes the activity's window translucent (and shows the system wallpaper behind it) for a
/// [transparent](crate::App::transparent) app. Has to run before the surface exists.
pub(crate) fn set_window_transparent(transparent: bool) {
    let Some(app) = app() else {
        return;
    };
    with_app_activity(&app, |env, activity| {
        env.call_method(
            activity,
            "deltauiTransparent",
            "(ZZ)V",
            &[
                jni::objects::JValue::Bool(transparent.into()),
                jni::objects::JValue::Bool(transparent.into()),
            ],
        )?;
        Ok(())
    });
}

/// What the app asked for, to apply it again after a resume.
static BARS: std::sync::Mutex<Option<(bool, bool)>> = std::sync::Mutex::new(None);

/// Applies the app's wish for the system bars again (Android resets it with the window).
static COVER_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn cover_pending() -> bool {
    COVER_PENDING.load(std::sync::atomic::Ordering::Relaxed)
}

/// The surface was (re)created: the next presented frame lifts the activity's cover.
pub(crate) fn arm_cover() {
    COVER_PENDING.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Called after every presented frame; the first one after [`arm_cover`] tells the activity it
/// can remove the cover it put over the empty surface.
pub(crate) fn frame_presented() {
    if !COVER_PENDING.swap(false, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    mark("frame: presented");
    let Some(app) = app() else {
        return;
    };
    with_app_activity(&app, |env, activity| {
        env.call_method(activity, "deltauiFirstFramePresented", "()V", &[])?;
        Ok(())
    });
}

/// The color (`0xAARRGGBB`) of the cover that hides the empty surface while the app is in the
/// background and until its first frame after returning. Default black. The activity puts the
/// cover up when Android destroys the surface, so the wallpaper does not flash through.
pub fn set_cover_color(argb: u32) {
    COVER_COLOR_CHOSEN.store(true, std::sync::atomic::Ordering::Relaxed);
    apply_cover_color(argb);
}

/// Set by [`set_cover_color`]: the app's choice wins over the theme's background.
static COVER_COLOR_CHOSEN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// The theme's background as the cover color, as long as the app did not choose one.
pub(crate) fn set_default_cover_color(argb: u32) {
    if !COVER_COLOR_CHOSEN.load(std::sync::atomic::Ordering::Relaxed) {
        apply_cover_color(argb);
    }
}

fn apply_cover_color(argb: u32) {
    let Some(app) = app() else {
        return;
    };
    with_app_activity(&app, |env, activity| {
        env.call_method(
            activity,
            "deltauiCoverColor",
            "(I)V",
            &[jni::objects::JValue::Int(argb as i32)],
        )?;
        Ok(())
    });
}

/// With `on`, the cover that hides the empty surface in the background shows the app's last
/// frame instead of a flat color (see [`set_cover_color`]), so the closing animation of the app
/// being left shows the app. Off by default.
pub fn set_cover_last_frame(on: bool) {
    let Some(app) = app() else {
        return;
    };
    with_app_activity(&app, |env, activity| {
        env.call_method(
            activity,
            "deltauiCoverLastFrame",
            "(Z)V",
            &[jni::objects::JValue::Bool(u8::from(on))],
        )?;
        Ok(())
    });
}

pub(crate) fn restore_system_bars() {
    let wish = *BARS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((status, navigation)) = wish {
        set_system_bars_visible(status, navigation);
    }
}

/// Shows or hides the status and navigation bars. Hidden bars come back transiently with an
/// edge swipe.
pub(crate) fn set_system_bars_visible(status: bool, navigation: bool) {
    *BARS.lock().unwrap_or_else(|e| e.into_inner()) = Some((status, navigation));
    let Some(app) = app() else {
        return;
    };
    with_app_activity(&app, |env, activity| {
        env.call_method(
            activity,
            "deltauiSystemBarsVisible",
            "(ZZ)V",
            &[
                jni::objects::JValue::Bool(status.into()),
                jni::objects::JValue::Bool(navigation.into()),
            ],
        )?;
        Ok(())
    });
}

/// Asks for the display's highest refresh rate (`true`: something is moving) or for no
/// preference (`false`: the system picks, usually a lower rate that saves power).
pub(crate) fn set_high_refresh(high: bool) {
    let Some(app) = app() else {
        return;
    };
    with_app_activity(&app, |env, activity| {
        env.call_method(
            activity,
            "deltauiHighRefresh",
            "(Z)V",
            &[jni::objects::JValue::Bool(high.into())],
        )?;
        Ok(())
    });
}

/// Whether notifications may be shown; `None` if the activity isn't reachable.
pub(crate) fn notifications_allowed() -> Option<bool> {
    let app = app()?;
    with_app_activity(&app, |env, activity| {
        env.call_method(activity, "deltauiNotificationsAllowed", "()Z", &[])?
            .z()
    })
}

/// Shows the permission prompt for notifications and waits for the answer.
pub(crate) async fn ask_notifications() -> bool {
    let Some(app) = app() else {
        return false;
    };
    let started = with_app_activity(&app, |env, activity| {
        env.call_method(activity, "deltauiAskNotifications", "()V", &[])?;
        Ok(())
    });
    if started.is_none() {
        return false;
    }
    loop {
        deltaui_reactive::sleep(std::time::Duration::from_millis(150)).await;
        let answer = with_app_activity(&app, |env, activity| {
            let class = env.get_object_class(activity)?;
            env.call_static_method(&class, "deltauiTakeNotificationAnswer", "()I", &[])?
                .i()
        });
        match answer {
            Some(1) => return true,
            Some(0) | None => return false,
            _ => {}
        }
    }
}

/// Shows (or replaces) notification `id`.
pub(crate) fn notify(id: i32, title: &str, body: &str) -> bool {
    use jni::objects::JValue;

    let Some(app) = app() else {
        return false;
    };
    with_app_activity(&app, |env, activity| {
        let title = env.new_string(title)?;
        let body = env.new_string(body)?;
        env.call_method(
            activity,
            "deltauiNotify",
            "(ILjava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Int(id),
                JValue::Object(&title),
                JValue::Object(&body),
            ],
        )?;
        Ok(())
    })
    .is_some()
}

/// Removes notification `id`.
pub(crate) fn cancel_notification(id: i32) {
    let Some(app) = app() else {
        return;
    };
    with_app_activity(&app, |env, activity| {
        env.call_method(
            activity,
            "deltauiCancelNotification",
            "(I)V",
            &[jni::objects::JValue::Int(id)],
        )?;
        Ok(())
    });
}

/// Keeps the system's Back gesture off (part of) a screen edge while a drawer opens by a swipe
/// from there.
pub(crate) fn exclude_gesture_edge(right: bool, enable: bool) {
    let Some(app) = app() else {
        return;
    };
    with_app_activity(&app, |env, activity| {
        env.call_method(
            activity,
            "deltauiExcludeEdge",
            "(ZZ)V",
            &[
                jni::objects::JValue::Bool(right.into()),
                jni::objects::JValue::Bool(enable.into()),
            ],
        )?;
        Ok(())
    });
}

/// `View.performHapticFeedback(constant)` on the activity's decor view.
pub(crate) fn haptic(constant: i32) {
    let Some(app) = app() else {
        return;
    };
    with_app_activity(&app, |env, activity| {
        let window = env
            .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
            .l()?;
        let view = env
            .call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?
            .l()?;
        env.call_method(
            &view,
            "performHapticFeedback",
            "(I)Z",
            &[jni::objects::JValue::Int(constant)],
        )?;
        Ok(())
    });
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

/// Opens `url` with the system (an `ACTION_VIEW` intent): the browser for `https:` links, the
/// matching app for others. Returns whether the intent was started. This is what
/// [`open_url`](crate::open_url) does on Android.
pub fn open_url(url: &str) -> bool {
    use jni::objects::JValue;

    with_activity(|env, activity| {
        let uri_class = env.find_class("android/net/Uri")?;
        let jurl = env.new_string(url)?;
        let uri = env
            .call_static_method(
                uri_class,
                "parse",
                "(Ljava/lang/String;)Landroid/net/Uri;",
                &[JValue::Object(&jurl)],
            )?
            .l()?;
        let action = env.new_string("android.intent.action.VIEW")?;
        let intent = env.new_object(
            "android/content/Intent",
            "(Ljava/lang/String;Landroid/net/Uri;)V",
            &[JValue::Object(&action), JValue::Object(&uri)],
        )?;
        env.call_method(
            activity,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[JValue::Object(&intent)],
        )?;
        Ok(())
    })
    .is_some()
}

/// Runs `f` with a JNI environment and the activity (the `Context`), for Android APIs deltaui
/// doesn't wrap (PackageManager, battery, ...). `None` before [`init`], or when `f` fails; JNI
/// errors and pending exceptions are cleared.
///
/// `f` runs inside a local reference frame, so objects it creates are freed afterwards and
/// calling this in a loop doesn't leak. The result must be owned data, never a Java reference.
pub fn with_activity<T>(
    f: impl FnOnce(&mut jni::JNIEnv<'_>, &jni::objects::JObject<'_>) -> jni::errors::Result<T>,
) -> Option<T> {
    with_app_activity(&app()?, f)
}

/// Closes the app's task, the activity and its entry in the recent apps, so that the system
/// does not start it again when the process dies right after (it would, for a process that
/// ends with its activity open). For an app that cannot go on, after a panic.
pub(crate) fn abandon_task() {
    with_activity(|env, activity| {
        env.call_method(activity, "finishAndRemoveTask", "()V", &[])?;
        Ok(())
    });
}

/// Runs `f` like [`with_activity`], but on a thread of its own, and delivers the result as a
/// signal: `None` until it is done (and when it fails, see [`with_activity`]). For Android calls
/// that take long enough to delay the first frame or a scroll, like asking the
/// `PackageManager` for every app and its label.
///
/// Call it on the UI thread. The signal belongs to the current component.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let apps: Signal<Option<Vec<String>>> = deltaui::android::spawn_jni(|env, activity| {
///     // ... JNI calls ..., returning owned data
///     Ok(vec![])
/// });
/// # }; }
/// ```
pub fn spawn_jni<T: Send + 'static>(
    f: impl FnOnce(&mut jni::JNIEnv<'_>, &jni::objects::JObject<'_>) -> jni::errors::Result<T>
    + Send
    + 'static,
) -> deltaui_reactive::Signal<Option<T>> {
    let result = deltaui_reactive::signal(None);
    let setter = result.remote_setter();
    if let Err(e) = std::thread::Builder::new().spawn(move || {
        if let Some(value) = with_activity(f) {
            setter.set(Some(value));
        }
    }) {
        tracing::warn!("could not start JNI thread: {e}");
    }
    result
}

/// Like [`spawn_jni`], as a future: `None` when the call failed (see [`with_activity`]).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let apps = deltaui::android::jni_async(|env, activity| Ok(list_apps(env, activity))).await;
/// # }; }
/// ```
pub fn jni_async<T: Send + 'static>(
    f: impl FnOnce(&mut jni::JNIEnv<'_>, &jni::objects::JObject<'_>) -> jni::errors::Result<T>
    + Send
    + 'static,
) -> impl std::future::Future<Output = Option<T>> {
    let task = deltaui_reactive::try_unblock(move || with_activity(f));
    async move { task.await.unwrap_or_default() }
}

pub(crate) fn with_app_activity<T>(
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
    // The thread stays attached for the whole process, so locals created by `f` (returned
    // objects, classes, strings) would otherwise leak every call and eventually overflow
    // the JVM's local reference table. `T` must not carry references into the Java heap.
    if env.push_local_frame(32).is_err() {
        return None;
    }
    let result = f(&mut env, &activity);
    // SAFETY: `f` only returns owned data (never a local reference), so nothing created
    // inside the frame is used after it is popped.
    let frame_ok = unsafe { env.pop_local_frame(&JObject::null()) }.is_ok();
    if result.is_err() || !frame_ok {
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

    with_app_activity(app, |env, activity| {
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

    with_app_activity(app, |env, activity| {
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

/// The soft keyboard's `EditorInfo.inputType` and `imeOptions` for a kind of field: digits for a
/// number, `@` for an e-mail address, Enter as a newline in a multi-line field, no predictions
/// for a password, and which letters to capitalize.
pub(crate) fn editor_info(keyboard: crate::ime::Keyboard) -> (i32, i32) {
    use crate::ime::{Capitalize, InputKind};
    use android_activity::input::InputType;

    // `EditorInfo`'s action constants and flags.
    const IME_ACTION_SEARCH: i32 = 3;
    const IME_ACTION_DONE: i32 = 6;
    const IME_FLAG_NO_PERSONALIZED_LEARNING: i32 = 0x0100_0000;
    const IME_FLAG_NO_ENTER_ACTION: i32 = 0x4000_0000;

    if keyboard.custom {
        // What terminals ask for: keyboards then send characters as they are typed, without
        // composing, correcting or suggesting words. What is typed may be a password (a
        // terminal doesn't say), so the keyboard is also asked to learn nothing from it.
        let input_type = InputType::TYPE_CLASS_TEXT
            | InputType::TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
            | InputType::TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        return (
            input_type.bits() as i32,
            IME_FLAG_NO_ENTER_ACTION | IME_FLAG_NO_PERSONALIZED_LEARNING,
        );
    }

    let mut input_type = match keyboard.kind {
        InputKind::Number => InputType::TYPE_CLASS_NUMBER | InputType::TYPE_NUMBER_FLAG_SIGNED,
        InputKind::Decimal => {
            InputType::TYPE_CLASS_NUMBER
                | InputType::TYPE_NUMBER_FLAG_SIGNED
                | InputType::TYPE_NUMBER_FLAG_DECIMAL
        }
        InputKind::Phone => InputType::TYPE_CLASS_PHONE,
        _ => InputType::TYPE_CLASS_TEXT,
    };
    if input_type.contains(InputType::TYPE_CLASS_TEXT) {
        input_type |= if keyboard.password {
            InputType::TYPE_TEXT_VARIATION_PASSWORD
        } else {
            match keyboard.kind {
                // Gboard corrects and capitalizes words however much it is asked not to. Only
                // for this kind, which terminals and code editors ask for too, it doesn't.
                _ if keyboard.code => InputType::TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
                InputKind::Email => InputType::TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
                InputKind::Url => InputType::TYPE_TEXT_VARIATION_URI,
                _ => InputType::TYPE_TEXT_VARIATION_NORMAL,
            }
        };
        input_type |= match keyboard.capitalize {
            Capitalize::None => InputType::empty(),
            Capitalize::Sentences => InputType::TYPE_TEXT_FLAG_CAP_SENTENCES,
            Capitalize::Words => InputType::TYPE_TEXT_FLAG_CAP_WORDS,
            Capitalize::Characters => InputType::TYPE_TEXT_FLAG_CAP_CHARACTERS,
        };
        if keyboard.multiline {
            input_type |= InputType::TYPE_TEXT_FLAG_MULTI_LINE;
        }
        if !keyboard.password {
            input_type |= if keyboard.autocorrect {
                InputType::TYPE_TEXT_FLAG_AUTO_CORRECT
            } else {
                InputType::TYPE_TEXT_FLAG_NO_SUGGESTIONS
            };
        }
    }
    let mut options = if keyboard.multiline {
        // What Android's own `EditText` sets for several lines: Enter is a newline.
        IME_FLAG_NO_ENTER_ACTION
    } else if keyboard.kind == InputKind::Search {
        IME_ACTION_SEARCH
    } else {
        IME_ACTION_DONE
    };
    if !keyboard.learning {
        options |= IME_FLAG_NO_PERSONALIZED_LEARNING;
    }
    (input_type.bits() as i32, options)
}

/// A text field took (`Some`, with its kind) or lost the focus: the host starts or ends the
/// keyboard's session on its next turn.
pub(crate) fn set_ime_active(keyboard: Option<crate::ime::Keyboard>) {
    *IME_WANTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(keyboard);
}

static IME_WANTED: std::sync::Mutex<Option<Option<crate::ime::Keyboard>>> =
    std::sync::Mutex::new(None);

/// What [`set_ime_active`] asked for since the last call.
pub(crate) fn take_ime_wanted() -> Option<Option<crate::ime::Keyboard>> {
    IME_WANTED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// What the keyboard did, from `DeltauiEditor` (on the UI thread).
pub(crate) enum ImeEvent {
    /// The keyboard's copy of the field is now `text`, with the selection and the composing
    /// region (UTF-16 offsets; the region -1 when none).
    /// `number`: the text sent to it that it changed (see `ime_sync`).
    Changed {
        number: i32,
        text: String,
        selection: (i32, i32),
        composing: (i32, i32),
    },
    /// An editor action (Done, Go, Search, ...): they all submit.
    Action,
    /// A context-menu action (`android.R.id.cut`, `copy`, `paste`).
    Menu(i32),
    /// For a custom view: text was typed.
    Commit(String),
    /// For a custom view: the word being composed (empty: none).
    Compose(String),
    /// For a custom view: delete this many characters before and after the caret.
    Delete { before: i32, after: i32 },
}

static IME_EVENTS: std::sync::Mutex<Vec<ImeEvent>> = std::sync::Mutex::new(Vec::new());

/// What the keyboard did since the last call.
pub(crate) fn take_ime_events() -> Vec<ImeEvent> {
    std::mem::take(&mut *IME_EVENTS.lock().unwrap_or_else(|e| e.into_inner()))
}

fn push_ime_event(event: ImeEvent) {
    IME_EVENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(event);
    // Wakes the loop: the host takes the events on its next turn.
    if let Some(dispatcher) = DISPATCHER.lock().ok().and_then(|d| d.clone()) {
        dispatcher.dispatch(|| {});
    }
}

extern "system" fn ime_changed(
    mut env: jni::JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    number: jni::sys::jint,
    text: jni::objects::JString<'_>,
    sel_start: jni::sys::jint,
    sel_end: jni::sys::jint,
    compose_start: jni::sys::jint,
    compose_end: jni::sys::jint,
) {
    let text: String = env.get_string(&text).map(Into::into).unwrap_or_default();
    push_ime_event(ImeEvent::Changed {
        number,
        text,
        selection: (sel_start, sel_end),
        composing: (compose_start, compose_end),
    });
}

extern "system" fn ime_raw(
    mut env: jni::JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    kind: jni::sys::jint,
    text: jni::objects::JString<'_>,
    before: jni::sys::jint,
    after: jni::sys::jint,
) {
    let text: String = env.get_string(&text).map(Into::into).unwrap_or_default();
    push_ime_event(match kind {
        0 => ImeEvent::Commit(text),
        1 => ImeEvent::Compose(text),
        _ => ImeEvent::Delete { before, after },
    });
}

extern "system" fn ime_action(
    _env: jni::JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    kind: jni::sys::jint,
    id: jni::sys::jint,
) {
    push_ime_event(if kind == 0 {
        ImeEvent::Action
    } else {
        ImeEvent::Menu(id)
    });
}

/// Starts the keyboard's session for a text field with this text and selection (UTF-16
/// offsets).
pub(crate) fn editor_start(
    number: i32,
    text: &str,
    selection: (i32, i32),
    keyboard: crate::ime::Keyboard,
) {
    use jni::objects::JValue;
    let (input_type, options) = editor_info(keyboard);
    with_activity(|env, activity| {
        let text = env.new_string(text)?;
        env.call_method(
            activity,
            "deltauiEditorStart",
            "(ILjava/lang/String;IIII)V",
            &[
                JValue::Int(number),
                JValue::Object(&text),
                JValue::Int(selection.0),
                JValue::Int(selection.1),
                JValue::Int(input_type),
                JValue::Int(options),
            ],
        )?;
        Ok(())
    });
}

/// Starts a keyboard session for a custom view that takes typed text.
pub(crate) fn editor_start_raw(keyboard: crate::ime::Keyboard) {
    use jni::objects::JValue;
    let (input_type, options) = editor_info(keyboard);
    with_activity(|env, activity| {
        env.call_method(
            activity,
            "deltauiEditorStartRaw",
            "(II)V",
            &[JValue::Int(input_type), JValue::Int(options)],
        )?;
        Ok(())
    });
}

/// Ends the keyboard's session: it goes away.
pub(crate) fn editor_stop() {
    with_activity(|env, activity| {
        env.call_method(activity, "deltauiEditorStop", "()V", &[])?;
        Ok(())
    });
}

/// The focused field changed on its own; `restart`: the keyboard starts over.
pub(crate) fn editor_update(number: i32, text: &str, selection: (i32, i32), restart: bool) {
    use jni::objects::JValue;
    with_activity(|env, activity| {
        let text = env.new_string(text)?;
        env.call_method(
            activity,
            "deltauiEditorUpdate",
            "(ILjava/lang/String;IIZ)V",
            &[
                JValue::Int(number),
                JValue::Object(&text),
                JValue::Int(selection.0),
                JValue::Int(selection.1),
                JValue::Bool(restart.into()),
            ],
        )?;
        Ok(())
    });
}

/// The focused field takes another kind of text now. It counts from the next
/// [`editor_update`] that restarts the keyboard.
pub(crate) fn editor_type(keyboard: crate::ime::Keyboard) {
    use jni::objects::JValue;
    let (input_type, options) = editor_info(keyboard);
    with_activity(|env, activity| {
        env.call_method(
            activity,
            "deltauiEditorType",
            "(II)V",
            &[JValue::Int(input_type), JValue::Int(options)],
        )?;
        Ok(())
    });
}

/// Shows the keyboard again for the field it edits.
pub(crate) fn editor_show() {
    with_activity(|env, activity| {
        env.call_method(activity, "deltauiEditorShow", "()V", &[])?;
        Ok(())
    });
}

/// Where the caret is, in window pixels.
pub(crate) fn editor_caret(x: f32, top: f32, bottom: f32) {
    use jni::objects::JValue;
    with_activity(|env, activity| {
        env.call_method(
            activity,
            "deltauiEditorCaret",
            "(FFF)V",
            &[JValue::Float(x), JValue::Float(top), JValue::Float(bottom)],
        )?;
        Ok(())
    });
}

// --- MARK: System document pickers (Storage Access Framework)

/// What to ask the system's document picker.
pub(crate) enum DocumentRequest {
    /// Choose one or several existing documents.
    Open {
        multiple: bool,
        extensions: Vec<String>,
    },
    /// Choose where to create a new document.
    Create {
        name: String,
        extensions: Vec<String>,
    },
}

/// A Java `String[]`.
fn string_array<'a>(
    env: &mut jni::JNIEnv<'a>,
    items: &[String],
) -> jni::errors::Result<jni::objects::JObjectArray<'a>> {
    use jni::objects::JObject;

    let array = env.new_object_array(items.len() as i32, "java/lang/String", JObject::null())?;
    for (i, item) in items.iter().enumerate() {
        let item = env.new_string(item)?;
        env.set_object_array_element(&array, i as i32, item)?;
    }
    Ok(array)
}

/// Shows the system's document picker and waits for the answer: the URIs the person chose
/// (empty if they cancelled). `Err` if the app's activity can't show pickers (it must extend
/// `dev.hibas.deltaui.DeltauiActivity`).
pub(crate) async fn pick_documents(request: DocumentRequest) -> Result<Vec<String>, ()> {
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::time::Duration;

    use jni::objects::JValue;

    static NEXT: AtomicI32 = AtomicI32::new(0);
    // Request codes must fit 16 bits.
    let id = 1000 + NEXT.fetch_add(1, Ordering::Relaxed) % 1000;
    let app = app().ok_or(())?;
    with_app_activity(&app, |env, activity| {
        match &request {
            DocumentRequest::Open {
                multiple,
                extensions,
            } => {
                let extensions = string_array(env, extensions)?;
                env.call_method(
                    activity,
                    "deltauiOpen",
                    "(IZ[Ljava/lang/String;)V",
                    &[
                        JValue::Int(id),
                        JValue::Bool(*multiple as u8),
                        JValue::Object(&extensions),
                    ],
                )?;
            }
            DocumentRequest::Create { name, extensions } => {
                let name = env.new_string(name)?;
                let extensions = string_array(env, extensions)?;
                env.call_method(
                    activity,
                    "deltauiCreate",
                    "(ILjava/lang/String;[Ljava/lang/String;)V",
                    &[
                        JValue::Int(id),
                        JValue::Object(&name),
                        JValue::Object(&extensions),
                    ],
                )?;
            }
        }
        Ok(())
    })
    .ok_or(())?;

    // The answer arrives in the activity (`onActivityResult`); look for it now and then.
    loop {
        deltaui_reactive::sleep(Duration::from_millis(150)).await;
        if let Some((answered, uris)) = take_document_result(&app)
            && answered == id
        {
            return Ok(uris);
        }
    }
}

static DISPATCHER: std::sync::Mutex<Option<deltaui_reactive::UiDispatcher>> =
    std::sync::Mutex::new(None);

/// The activity calls this (from its UI thread) when a share or "open with" arrived while the
/// app was running.
extern "system" fn incoming_arrived(_env: jni::JNIEnv<'_>, _class: jni::objects::JClass<'_>) {
    let dispatcher = DISPATCHER.lock().ok().and_then(|d| d.clone());
    if let Some(dispatcher) = dispatcher {
        dispatcher.dispatch(deliver_incoming);
    }
}

/// The activity calls this (from its UI thread) when lifecycle events are waiting: a new intent
/// (Home pressed while running, ...) or "the user is leaving".
extern "system" fn event_arrived(_env: jni::JNIEnv<'_>, _class: jni::objects::JClass<'_>) {
    let dispatcher = DISPATCHER.lock().ok().and_then(|d| d.clone());
    if let Some(dispatcher) = dispatcher {
        dispatcher.dispatch(deliver_events);
    }
}

/// Hands the activity's lifecycle events to [`crate::intent`].
fn deliver_events() {
    use jni::objects::{JObjectArray, JString};

    let Some(app) = app() else {
        return;
    };
    let items: Vec<String> = with_app_activity(&app, |env, activity| {
        let class = env.get_object_class(activity)?;
        let answer = env
            .call_static_method(&class, "deltauiTakeEvents", "()[Ljava/lang/String;", &[])?
            .l()?;
        if answer.is_null() {
            return Ok(Vec::new());
        }
        let answer = JObjectArray::from(answer);
        let len = env.get_array_length(&answer)?;
        let mut items = Vec::new();
        for i in 0..len {
            let item = env.get_object_array_element(&answer, i)?;
            items.push(String::from(env.get_string(&JString::from(item))?));
        }
        Ok(items)
    })
    .unwrap_or_default();
    for event in items.chunks(4) {
        let [kind, a, b, c] = event else { continue };
        match kind.as_str() {
            "intent" => crate::intent::deliver_new_intent(crate::intent::parse(a, b, c)),
            "leave" => crate::intent::deliver_user_leave_hint(),
            "insets" => insets_changed(),
            #[cfg(feature = "permission")]
            "permission" => crate::permission::deliver(a, b == "1"),
            _ => {}
        }
    }
}

/// Lets the activity tell us when something arrives (called on the app's thread at startup).
pub(crate) fn register_incoming_callback() {
    use jni::NativeMethod;

    let Some(app) = app() else {
        return;
    };
    *DISPATCHER.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(deltaui_reactive::UiDispatcher::current());
    with_app_activity(&app, |env, activity| {
        let mut class = env.get_object_class(activity)?;
        // The method belongs to `DeltauiActivity`; the app's activity extends it.
        loop {
            let result = env.register_native_methods(
                &class,
                &[
                    NativeMethod {
                        name: "deltauiIncomingArrived".into(),
                        sig: "()V".into(),
                        fn_ptr: incoming_arrived as *mut std::ffi::c_void,
                    },
                    NativeMethod {
                        name: "deltauiEventArrived".into(),
                        sig: "()V".into(),
                        fn_ptr: event_arrived as *mut std::ffi::c_void,
                    },
                    NativeMethod {
                        name: "deltauiImeChanged".into(),
                        sig: "(ILjava/lang/String;IIII)V".into(),
                        fn_ptr: ime_changed as *mut std::ffi::c_void,
                    },
                    NativeMethod {
                        name: "deltauiImeRaw".into(),
                        sig: "(ILjava/lang/String;II)V".into(),
                        fn_ptr: ime_raw as *mut std::ffi::c_void,
                    },
                    NativeMethod {
                        name: "deltauiImeAction".into(),
                        sig: "(II)V".into(),
                        fn_ptr: ime_action as *mut std::ffi::c_void,
                    },
                ],
            );
            if result.is_ok() {
                return Ok(());
            }
            let _ = env.exception_clear();
            match env.get_superclass(&class)? {
                Some(parent) => class = parent,
                None => return Ok(()),
            }
        }
    });
}

/// Hands what other apps sent (share sheet, "open with") to [`crate::incoming`]. Called when the
/// app starts and whenever its window gets focus again.
pub(crate) fn deliver_incoming() {
    use jni::objects::{JObjectArray, JString};

    let Some(app) = app() else {
        return;
    };
    let items: Vec<String> = with_app_activity(&app, |env, activity| {
        let class = env.get_object_class(activity)?;
        let answer = env
            .call_static_method(&class, "deltauiTakeIncoming", "()[Ljava/lang/String;", &[])?
            .l()?;
        if answer.is_null() {
            return Ok(Vec::new());
        }
        let answer = JObjectArray::from(answer);
        let len = env.get_array_length(&answer)?;
        let mut items = Vec::new();
        for i in 0..len {
            let item = env.get_object_array_element(&answer, i)?;
            items.push(String::from(env.get_string(&JString::from(item))?));
        }
        Ok(items)
    })
    .unwrap_or_default();
    use crate::incoming::{Incoming, deliver};
    let mut files = Vec::new();
    // Each thing sent begins with its subject, which may be empty.
    let mut subject = None;
    for pair in items.chunks(2) {
        let [kind, value] = pair else { continue };
        match kind.as_str() {
            "subject" => {
                if !files.is_empty() {
                    deliver(Incoming::Files(std::mem::take(&mut files)), subject);
                }
                subject = Some(value.trim().to_owned()).filter(|s| !s.is_empty());
            }
            "file" => files.push(crate::files::DroppedFile::from_uri(value.clone())),
            "url" => deliver(Incoming::Url(value.clone()), subject.clone()),
            _ => deliver(Incoming::Text(value.clone()), subject.clone()),
        }
    }
    if !files.is_empty() {
        deliver(Incoming::Files(files), subject);
    }
}

/// The picker's answer (request id, chosen URIs), if there is one.
fn take_document_result(app: &AndroidApp) -> Option<(i32, Vec<String>)> {
    use jni::objects::{JObjectArray, JString};

    with_app_activity(app, |env, activity| {
        let class = env.get_object_class(activity)?;
        let answer = env
            .call_static_method(&class, "deltauiTakeResult", "()[Ljava/lang/String;", &[])?
            .l()?;
        if answer.is_null() {
            return Ok(None);
        }
        let answer = JObjectArray::from(answer);
        let len = env.get_array_length(&answer)?;
        let mut items = Vec::new();
        for i in 0..len {
            let item = env.get_object_array_element(&answer, i)?;
            items.push(String::from(env.get_string(&JString::from(item))?));
        }
        let mut items = items.into_iter();
        let id = items.next().and_then(|s| s.parse().ok()).unwrap_or(-1);
        let chosen = items.next().as_deref() == Some("1");
        Ok(Some((
            id,
            if chosen { items.collect() } else { Vec::new() },
        )))
    })
    .flatten()
}

/// The display name of a `content://` document.
pub(crate) fn uri_name(uri: &str) -> Option<String> {
    use jni::objects::{JString, JValue};

    let app = app()?;
    with_app_activity(&app, |env, activity| {
        let uri = env.new_string(uri)?;
        let name = env
            .call_method(
                activity,
                "deltauiName",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&uri)],
            )?
            .l()?;
        Ok(String::from(env.get_string(&JString::from(name))?))
    })
}

/// All bytes of a `content://` document.
pub(crate) fn uri_read(uri: &str) -> Result<Vec<u8>, String> {
    use jni::objects::{JByteArray, JValue};

    let app = app().ok_or("no activity")?;
    with_app_activity(&app, |env, activity| {
        let uri = env.new_string(uri)?;
        let bytes = env
            .call_method(
                activity,
                "deltauiRead",
                "(Ljava/lang/String;)[B",
                &[JValue::Object(&uri)],
            )?
            .l()?;
        env.convert_byte_array(JByteArray::from(bytes))
    })
    .ok_or_else(|| "cannot read the document".to_owned())
}

/// Replaces the content of a `content://` document.
pub(crate) fn uri_write(uri: &str, bytes: &[u8]) -> bool {
    use jni::objects::JValue;

    let Some(app) = app() else {
        return false;
    };
    with_app_activity(&app, |env, activity| {
        let uri = env.new_string(uri)?;
        let data = env.byte_array_from_slice(bytes)?;
        env.call_method(
            activity,
            "deltauiWrite",
            "(Ljava/lang/String;[B)Z",
            &[JValue::Object(&uri), JValue::Object(&data)],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// The keyboard has to start over (the field committed the word it was composing): the host
/// does it with its next update of the keyboard.
pub(crate) fn restart_ime() {
    IME_RESTART.store(true, std::sync::atomic::Ordering::Relaxed);
}

static IME_RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether [`restart_ime`] was asked for since the last call.
pub(crate) fn take_ime_restart() -> bool {
    IME_RESTART.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// Writes a line to logcat (tag `deltaui`).
pub(crate) fn log(msg: &str) {
    crate::crash::note(msg);
    unsafe extern "C" {
        fn __android_log_write(
            prio: i32,
            tag: *const std::ffi::c_char,
            text: *const std::ffi::c_char,
        ) -> i32;
    }
    if let (Ok(tag), Ok(text)) = (
        std::ffi::CString::new("deltaui"),
        std::ffi::CString::new(msg),
    ) {
        unsafe {
            __android_log_write(4, tag.as_ptr(), text.as_ptr());
        }
    }
}
