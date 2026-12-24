# Platforms

Linux on Wayland, Android and the web are the main targets; Windows comes next, X11 and macOS
after it. The README in the repository has a table of what is checked where.

## Desktop

```rust,no_run
# use deltaui::prelude::*;
# fn app() -> impl View { text("") }
fn main() {
    App::new("My app").size(800.0, 600.0).run(app).unwrap();
}
```

The desktop draws with Vello's `vello_gpu` on wgpu, or with a CPU rasterizer where no GPU is usable.
`App::renderer(Renderer::Cpu)` chooses the CPU (a "software rendering" setting), and
`DELTAUI_RENDERER=cpu|gpu` overrides it.

- `App::app_id("org.example.Editor")` sets the Wayland app ID and X11 class of all windows: the
  name of the app's `.desktop` file without the extension, so the desktop shows its icon and name.
- `App::transparent(true)` lets what is behind the window show through where colors have alpha
  (the amount comes from the alpha of the theme's `background`); it is fixed when the window is
  created. `.blur(true)` blurs it (`use_window().set_blur(on)` switches later) on Windows 11
  (acrylic), KDE Plasma and macOS; Hyprland blurs transparent windows itself when its own blur is on.

## The web

The same `main` runs in the browser; build it with [trunk](https://trunkrs.dev):

```sh
trunk serve --open
trunk build --release --cargo-profile web
```

- Build with WebAssembly SIMD (`-C target-feature=+simd128`, as `crates/gallery/.cargo/config.toml`
  does): the rasterizer is much slower without it.
- The `web-gpu` feature (on by default) draws with WebGPU, `web-webgl` adds WebGL2 for browsers
  without WebGPU. Both fall back to the CPU rasterizer.
- If the browser takes the GPU away, the CPU rasterizer draws at once and the GPU is started again
  on a fresh canvas after 0.25, 1, 3, 10 and 30 seconds. `?gpu=webgpu|webgl|off` in the address
  picks the renderer. The web canvas cannot be transparent.
- Page zoom changes the device pixel ratio and the app follows it. The browser's own keys (zoom,
  reload, developer tools) are not swallowed; Ctrl+wheel goes to the app only where a widget uses it.
- Only bundled fonts exist on the web (Roboto). Register yours with `App::font(..)`.
- `deltaui::net` uses `fetch`, persisted state goes to `localStorage`.
- A hidden browser field mirrors the focused text field (its text and selection), so phones'
  keyboards predict and correct words, and their Backspace works. Fields with an `autofill` hint
  and passwords each get a field of their own in a hidden `<form>`, which the browser's password
  manager fills and offers to save.

## Android

The app is a `cdylib` with an `android_main` entry point, packaged with Gradle around
`GameActivity`:

```rust,ignore
#[unsafe(no_mangle)]
fn android_main(app: deltaui::android::AndroidApp) {
    deltaui::android::init(app);
    deltaui::App::new("My app").run(my_app).unwrap();
}
```

The activity is `dev.hibas.deltaui.DeltauiActivity` (in `crates/deltaui/android/java`, shipped
inside the crate), which adds the soft keyboard's connection to deltaui's text fields (the
keyboard sees the field's text, selection and the word being composed, and gets the field's kind:
digits, e-mail, password, multi-line), the document pickers, notifications and incoming shares; the
manifest names it with the library to load (`android.app.lib_name`), so an app needs no Java of
its own. The app template (`templates/app`, see [Getting started](getting-started.md)) has the
Gradle project and an `android/build.sh [--release|--aab] [--install]` that finds the Java part in
the deltaui crate; `android/build.sh` in the repository does the same for the gallery.

Release builds shrink the Java side with R8 (`isMinifyEnabled = true`). Rust calls deltaui's Java
classes by name through JNI, which R8 can't see, so the app's release build type needs deltaui's
rules, `android/proguard-rules.pro` next to its Java part. The template adds them; a Gradle setup
of your own adds them too:

```kotlin
proguardFiles(
    getDefaultProguardFile("proguard-android-optimize.txt"),
    "<the deltaui crate>/android/proguard-rules.pro",
    "proguard-rules.pro",
)
```

Without them the release build fails where Rust calls into Java. `permission::try_request` (and
`camera::scan_code`, as `CameraError::Failed`) reports that as an error, with the reason.

**Opening and sharing files.** `open_with_default(name, mime, bytes)` (and `open_path_with_default`,
`share_file`) hands a file to another app through a content URI. deltaui ships the read-only
provider, `dev.hibas.deltaui.DeltauiFiles` (no AndroidX needed, it serves only
`<cache>/deltaui-open`), but only the app's manifest can declare it; the template and the gallery
have it. Add it inside `<application>`; the authority comes from your `applicationId`, so apps
don't collide:

```xml
<provider
    android:name="dev.hibas.deltaui.DeltauiFiles"
    android:authorities="${applicationId}.deltaui.fileprovider"
    android:exported="false"
    android:grantUriPermissions="true" />
```

Without it the call returns `OpenError::Io`. When opening, programs and scripts (`exe`, `sh`, `apk`, ...) are
refused with `OpenError::Blocked` on every platform; see `deltaui::is_blocked_name`. `share_file` refuses no type.

- Touch: dragging scrolls with a fling, `scroll(..).pull_to_refresh(..)`, swipe-to-open drawers,
  long press for context menus, text selection handles.
- System: `follow_system_theme()`, `follow_system_font_scale()`, `haptic(..)`,
  `use_window().safe_area()`, the Back button acting as Escape.
- `notify(..)` shows a notification after `request_notification_permission().await`, and
  `on_incoming(..)` receives what other apps share (`incoming_subject()` in its handler tells the
  subject that came with it, such as the title of a shared page).

## Platform errors

Functions that can fail for platform reasons return `Result<_, deltaui::Error>`:

```rust,no_run
# use deltaui::prelude::*;
use deltaui::{Notification, notify};

# fn main() {
spawn_local(async {
    match notify(Notification::new("Backup finished")) {
        Ok(()) => {}
        Err(deltaui::Error::Unsupported) => {}      // this platform has no notifications
        Err(e) => eprintln!("{e}"),
    }
});
# }
```
