# deltaui: open limits and features found while building the Cyberpunk Launcher

Handover document: each item can be given to someone as a self-contained fix/feature task.
Everything that deltaui fixed or added since 0.0.15 (L1–L27 of the earlier version of this file, and
L28, L37, L38, L39 with 0.0.23: ellipsis scroll extent, `search_field().on_close()`/`autofocus()`,
`flex_equal`; the startup trace and the GPU pipeline cache with 0.0.24:
placeholder, opacity/transform, glow, lifecycle, JNI access, system bars, fonts, safe area,
`cybercore_with`, destroy/cover/transparent-window fixes, ...) has been removed; this file only
lists what is still open or new.

- **Checked against:** `deltaui` **0.0.24** (crates.io source) and on a OnePlus 9 Pro
  (LE2123, Android 14, 1440x3216, camera hole top left). The Pixel (camera hole centered) was
  only tested by the user. Items marked VERIFIED were reproduced on the device or in the
  headless harness.
- **File references** are relative to the launcher repo, except in "Not a limit" at the end, which
  names files of the `deltaui` crate itself.
- **Type:** `Bug` = broken behavior, `Feature` = missing capability, `Extract` = code the launcher
  wrote that is generic and would be better maintained in deltaui (or a companion crate).
- **Priority** is relative to the launcher: P1 blocks a feature or needs a hack, P2 is a
  workaround with a cost, P3 is polish.

| ID | Title | Type | Priority | Status |
|----|-------|------|----------|--------|
| L29 | Screen geometry: camera cutouts and rounded corners as an API | Extract | P2 | DONE, unreleased (`screen-geometry`) |
| L30 | Typed Java calls from Rust, and a build-time signature check | Extract | P2 | DONE, unreleased (`android-jni`) |
| L31 | A permission helper: check, request, react to the answer | Extract | P2 | DONE, unreleased (`permission`) |
| L32 | Show the last frame as the cover while the surface is gone | Extract | P3 | DONE, unreleased (`set_cover_last_frame`) |
| L33 | An "external event becomes a signal" bridge from any thread / from Java | Extract | P2 | DONE, unreleased (`bridge`) |
| L34 | Android status values (battery, network, Wi-Fi/SIM signal, storage, RAM) | Extract | P3 | STAYS in the launcher (too app-specific for a feature) |
| L35 | Notification listener and media session access | Extract | P3 | STAYS in the launcher (too app-specific for a feature) |
| L36 | Fuzzy, accent-folding text matching for lists | Extract | P3 | VERIFIED (unit tests) |
| L41 | A public way to press a button without taking the focus (`keep_focus`) | Feature | P1 | DONE in deltaui 0.0.32: `.keep_focus()` |
| L42 | A "new intent" / Home-pressed event for the launcher activity | Feature | P1 | DONE in deltaui 0.0.32: `on_new_intent`, `on_home_pressed`, `on_user_leave_hint`; VERIFIED (device) |
| L43 | Startup: background work for the first frame (lazy fonts, async JNI, icon preload) | Feature | P2 | DONE in deltaui 0.0.33 |
| L44 | Ranked search results in a grouped (letter-header) list | Extract | P3 | DONE in deltaui 0.0.32: `fuzzy`, `grouped_list` |
| L40 | App icon to a one-color silhouette (themed icon) on the Java side | Extract | P3 | STAYS in the launcher (too app-specific for a feature) |

---

## L29 — Screen geometry: camera cutouts and rounded corners as an API

**Type:** extract · **Priority:** P2 · **Status:** VERIFIED (OnePlus 9 Pro)

**What it should do.** Give apps that draw edge to edge the shapes they need to lay out around a
phone's physical features, next to `Window::safe_area()`:

```rust
let w = deltaui::window();                 // sketch
w.cutouts()       // Vec<Rect> in logical px: each camera hole / notch / sensor housing
w.corner_radii()  // CornerRadii { top_left, top_right, bottom_right, bottom_left } in logical px
```

plus the pure helpers a top bar needs: how far a rounded corner reaches into the screen at a given
height, and the free stretches of a bar left over by the cutouts.

**Why in deltaui.** `safe_area()` is a single inset. It cannot say that a camera sits in the *middle*
of the top edge (the status line can use both sides of it) or in a corner, and it says nothing about
the rounded display corners that clip content near the corners. Every edge-to-edge app (status bars,
HUDs, games, launchers) hits this, and the Android calls are version dependent (API 28 for
`DisplayCutout`, API 31 for `RoundedCorner`), which is exactly what a UI library should hide.

**Today (launcher).** Java, in `MainActivity.java`:

```java
public String[] launcherCutouts() {            // left, top, right, bottom in px per cutout
    ArrayList<String> out = new ArrayList<String>();
    if (android.os.Build.VERSION.SDK_INT >= 28) {
        android.view.WindowInsets insets = getWindow().getDecorView().getRootWindowInsets();
        android.view.DisplayCutout cutout = insets == null ? null : insets.getDisplayCutout();
        if (cutout != null) {
            for (android.graphics.Rect r : cutout.getBoundingRects()) {
                out.add(String.valueOf(r.left));  out.add(String.valueOf(r.top));
                out.add(String.valueOf(r.right)); out.add(String.valueOf(r.bottom));
            }
        }
    }
    return out.toArray(new String[0]);
}

public String[] launcherCorners() {            // radii in px, 0 = square (or before Android 12)
    int left = 0, right = 0;
    if (android.os.Build.VERSION.SDK_INT >= 31) {
        android.view.WindowInsets insets = getWindow().getDecorView().getRootWindowInsets();
        if (insets != null) {
            android.view.RoundedCorner l = insets.getRoundedCorner(android.view.RoundedCorner.POSITION_TOP_LEFT);
            android.view.RoundedCorner r = insets.getRoundedCorner(android.view.RoundedCorner.POSITION_TOP_RIGHT);
            if (l != null) left = l.getRadius();
            if (r != null) right = r.getRadius();
        }
    }
    return new String[] { String.valueOf(left), String.valueOf(right) };
}
```

Rust, in `src/cutout.rs` (pure, unit tested; this is the part that would move as is):

```rust
/// The stretches of `[left_edge, width - right_edge]` that the cutouts leave free (with `AROUND`
/// of air next to them), left to right, without the ones too narrow to use.
pub fn free_segments(width: f64, cuts: &[(f64, f64)], (left_edge, right_edge): (f64, f64)) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut from = left_edge;
    for &(l, r) in cuts {
        out.push((from, l - AROUND));
        from = from.max(r + AROUND);
    }
    out.push((from, width - right_edge));
    out.retain(|(a, b)| b - a >= MIN_WIDTH);
    out
}

/// How far a corner of `radius` rounds into the screen at `y` from the top (same unit).
pub fn corner_inset(radius: f64, y: f64) -> f64 {
    if radius <= 0.0 || y >= radius { return 0.0; }
    let dy = radius - y.max(0.0);
    radius - (radius * radius - dy * dy).sqrt()
}
```

**Gotchas that the API should absorb (found on the device).**

1. **The reported cutout can be a loose box.** The OnePlus 9 Pro reports `Rect(0, 0 - 220, 128)`
   for a round hole whose lens is a circle at the *bottom* of that box, with wide empty margins left
   and right and none at the bottom (`dumpsys display`: `cutoutSpec={M -720,0 L -720,128 L -500,128 L -500,0 Z}`,
   so even `DisplayCutout.getCutoutPath()` is that rectangle). A Pixel reports a tight box. The
   launcher guesses the lens for boxes touching the top edge: a circle ending at the box's bottom
   with 70% of its height (the user confirmed that centers a status line on the real lens):

   ```rust
   // src/cutout.rs: the line the top bar centers on
   if top <= 0.5 { bottom - (bottom - top) * LENS_OF_BOX / 2.0 } else { (top + bottom) / 2.0 }
   ```

   deltaui could do this estimate itself, or at least document it. The launcher has a terminal toggle
   (`cutout on`) that draws the reported boxes in red, which was the only way to see this.

2. **A layer next to the cutout must be pinned to the top left of the `zstack`.** `zstack` centers
   its children, and a layer that lies completely outside the padded area is not painted, so a bar
   in the safe-area strip needs `align_self(UnitPoint::TOP_LEFT)`, a height of `safe.top + 24`, and
   `translate(-safe.left, -safe.top)` (the root pads its content by the safe area). Without the
   pin, the row was centered in a layer taller than the strip and sat ~20 px off the camera.
   A documented `overlay_top()` / "edge-to-edge layer" helper would remove this trial and error.

**Acceptance.** `window().cutouts()` and `corner_radii()` return logical px on Android >= 12
(empty / zero before, and on desktop); a headless harness setter for both (the harness has no
safe-area setter today, so the launcher tests the layout through functions that take explicit
rects).

---

## L30 — Typed Java calls from Rust, and a build-time signature check

**Type:** extract · **Priority:** P2 · **Status:** VERIFIED

**What it should do.** `deltaui::android::with_activity` hands out a `JNIEnv` and the activity;
every call then needs a method name, a hand-written JNI descriptor and manual conversion. Add typed
shortcuts for the shapes that cover almost all calls, and a check that the descriptors exist.

**Why in deltaui.** The launcher has about 25 such calls. Each one repeats ten lines of boilerplate, and a
typo in a descriptor is only found as a crash at runtime. The helpers are generic, and the check
turns that class of crash into a build failure.

**Today (launcher).** The repeated shape, from `src/sys.rs`:

```rust
pub fn calendar_granted() -> bool {
    with_activity(|env, activity| env.call_method(activity, "launcherHasCalendar", "()Z", &[])?.z())
        .unwrap_or(false)
}

pub fn info() -> SysInfo {
    with_activity(|env, activity| {
        let a = env
            .call_method(activity, "launcherSystemInfo", "()[Ljava/lang/String;", &[])?
            .l()?;
        strings(env, a)          // JObjectArray -> Vec<String>, in src/apps.rs
    })
    .and_then(|v| SysInfo::parse(&v))
    .unwrap_or_default()
}
```

Sketch of the typed API:

```rust
use deltaui::android::activity;
let granted: bool         = activity().call_bool("launcherHasCalendar", ())?;
let rows:    Vec<String>  = activity().call_strings("launcherSystemInfo", ())?;
let png:     Vec<u8>      = activity().call_bytes("launcherIcon", (pkg, 96))?;   // args: &str, i32, bool, ...
activity().call_void("launcherRequestCalendar", ())?;
```

The descriptor is derived from the argument and return types. Returning flat `String[]` records
(`kind, slot, level, detail, name, ...`) and parsing them in Rust (`Signals::parse`,
`chunks_exact(5)`) is the pattern that kept the Java side simple; `call_strings` plus
`chunks_exact` documents it.

**The signature check.** `scripts/check_jni.py` greps every `call_method(activity, "name", "sig")`
and `Java_..._nativeX` in `src/*.rs`, runs `javap -s -p` on the compiled activity and compares:

```python
rust = "".join(open(p).read() for p in glob.glob("src/*.rs"))
wanted = set(re.findall(r'call_method\(\s*activity,\s*"(\w+)",\s*"([^"]+)"', rust))
...
for name, sig in sorted(wanted):
    ok = java.get(name) == sig            # java: method name -> descriptor from javap
    print("OK  " if ok else "FAIL", name, sig, "" if ok else f"(java has: {java.get(name)})")
```

It runs in CI after the APK build. As a `cargo xtask` (or a `deltaui-android` build step) it would
protect every deltaui Android app; with typed calls the descriptor is generated and the only thing
left to check is that the method exists.

**Acceptance.** A typed call to a missing or differently typed Java method fails `cargo xtask
check-jni` (or compiles with a clear message), not at runtime.

---

## L31 — A permission helper: check, request, react to the answer

**Type:** extract · **Priority:** P2 · **Status:** VERIFIED (device: calendar, phone state, notification access)

**What it should do.**

```rust
use deltaui::android::permission::{Permission, granted, request};
let phone = Signal::new(granted(Permission::ReadPhoneState));   // current state
request(Permission::ReadPhoneState, move |ok| phone.set(ok));   // system dialog, answer arrives here
```

with the answer also delivered when the activity comes back (`on_resume`), and a `Special` kind for
the permissions that are not runtime dialogs (notification-listener access opens a settings screen
and has no result callback; the launcher polls on resume).

**Why in deltaui.** Every app that reads calendar, phone state, location, contacts, media or the
camera does the same dance, in Java and Rust on both sides. The launcher has it three times
(calendar, phone state, notification access) with the same shape: a `has` method, a `request`
method, a manifest entry, a UI that shows "GRANT" while it is missing and re-reads when the user
comes back. The result must also reach the UI as a signal, or the "GRANT" row stays.

**Today (launcher).** Java (`MainActivity.java`), identical for READ_CALENDAR and READ_PHONE_STATE:

```java
public boolean launcherHasPhone() {
    return checkSelfPermission(android.Manifest.permission.READ_PHONE_STATE)
            == PackageManager.PERMISSION_GRANTED;
}

/** Shows the system permission dialog for the phone state (the SIMs' signal and network). */
public void launcherRequestPhone() {
    requestPermissions(new String[] { android.Manifest.permission.READ_PHONE_STATE }, 8);
}
```

Rust (`src/sys.rs`), and the UI that asks (`src/cutout.rs`, `src/ui.rs`):

```rust
pub fn request_phone() {
    with_activity(|env, activity| { env.call_method(activity, "launcherRequestPhone", "()V", &[])?; Ok(()) });
}

// top bar: the SIMs need the permission, so the bar offers it instead of showing nothing
if !s.phone_access {
    items.push(
        button(row((icon(BARS[0], true), label("?"))).align(Align::Center).style(|s| s.gap(3.0)))
            .label("Allow phone state for the SIM signal")
            .on_click(crate::sys::request_phone)
            .build(),
    );
}
```

A real user report showed why the answer must be a signal and the state must be visible: on a Pixel
the signal group of the top bar was simply empty until the permission was granted, and nothing said
why.

**Acceptance.** One call requests the permission and the app gets the answer as a signal on every
path (dialog, settings screen, back from another app); the manifest entry is the only other step.

---

## L32 — Show the last frame as the cover while the surface is gone

**Type:** extract · **Priority:** P3 · **Status:** VERIFIED (device)

**What it should do.** `DeltauiActivity` (0.0.20) covers the empty surface with a plain view while
another app is in front and the first frame after returning is still being drawn. Let it paint the
*last frame* on that cover (opt in, `App::cover_last_frame(true)`) so the closing animation of the
app being left shows the app, not a flat color.

**Why in deltaui.** The cover already lives in `DeltauiActivity`; this only fills it with a bitmap.
It needs `PixelCopy` of the `SurfaceView` in `onPause` and nothing app specific, but the launcher
had to subclass the activity and reach into `content`'s children to do it (the cover is "the last
child of the content", found by class).

**Today (launcher).**

```java
private android.graphics.Bitmap lastFrame;

@Override
protected void onPause() { snapshotSurface(); super.onPause(); }

private void snapshotSurface() {
    if (android.os.Build.VERSION.SDK_INT < 24 || mSurfaceView == null
            || !mSurfaceView.getHolder().getSurface().isValid()) return;
    int w = mSurfaceView.getWidth(), h = mSurfaceView.getHeight();
    if (w <= 0 || h <= 0) return;
    final android.graphics.Bitmap bitmap = android.graphics.Bitmap.createBitmap(w, h, android.graphics.Bitmap.Config.ARGB_8888);
    android.view.PixelCopy.request(mSurfaceView, bitmap, result -> {
        if (result == android.view.PixelCopy.SUCCESS) lastFrame = bitmap;
    }, handler);
}

@Override
public void surfaceDestroyed(android.view.SurfaceHolder holder) {
    super.surfaceDestroyed(holder);    // adds the cover as the last child of the content
    android.view.ViewGroup content = findViewById(android.R.id.content);
    android.view.View top = content.getChildAt(content.getChildCount() - 1);
    if (lastFrame != null && top != null && top.getClass() == android.view.View.class) {
        top.setBackground(new android.graphics.drawable.BitmapDrawable(getResources(), lastFrame));
    }
}
```

**Acceptance.** With the option on, leaving the app and coming back (or returning via the recents
animation) shows the previous frame until the first new one is drawn; off by default.

---

## L33 — An "external event becomes a signal" bridge from any thread / from Java

**Type:** extract · **Priority:** P2 · **Status:** VERIFIED (`src/bridge.rs`, used for package and notification changes)

**What it should do.** A tiny, documented helper to turn events that arrive on other threads (a Java
`BroadcastReceiver`, a `NotificationListenerService`, a worker thread) into a `Signal<u32>` tick the
UI can depend on; plus the JNI entry point for the "Java calls Rust" half.

**Why in deltaui.** `RemoteSetter` and `UiDispatcher` exist, but the glue is left to each app and it
has two traps: there can be several UI instances (the headless tests create many side by side), and
an event may arrive before the UI exists or after it is gone. The launcher's version handles both:

```rust
struct Channel {
    count: AtomicU32,
    setters: Mutex<Vec<RemoteSetter<u32>>>,
}
impl Channel {
    fn install(&self, tick: Signal<u32>) { self.setters.lock().unwrap().push(tick.remote_setter()); }
    fn fire(&self) {
        let n = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        // Setting a signal that no longer exists is ignored.
        for setter in self.setters.lock().unwrap().iter() { setter.set(n); }
    }
}
static PACKAGES: Channel = Channel::new();
pub fn notify_packages_changed() { PACKAGES.fire(); }   // any thread; ignored until the UI exists

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hibas_cyberpunklauncher_MainActivity_nativePackagesChanged(
    _env: deltaui::android::jni::JNIEnv, _class: deltaui::android::jni::objects::JClass) {
    notify_packages_changed();
}
```

Sketch:

```rust
let apps_changed: Signal<u32> = deltaui::external_signal("packages");   // UI thread: gets a tick
deltaui::emit("packages");                                              // any thread, no-op if no UI
```

with a one-line Java counterpart (`DeltauiBridge.emit("packages")`) so the app does not need its own
`no_mangle` JNI function and the activity's package name in a symbol. The `NotifService` shows the
other caveat that the helper must cover: the service can run before the Rust library is loaded, so
the native call is guarded:

```java
private static void changed() {
    try { MainActivity.notifyNotificationsChanged(); }
    catch (UnsatisfiedLinkError e) { /* Rust not loaded yet: it reads the list when it starts */ }
}
```

**Acceptance.** `emit` from a non-UI thread (and from Java before the library is loaded) updates a
signal once the UI exists, without a panic, and works for several UI instances in one process.

---

## L34 — Android status values (battery, network, Wi-Fi/SIM signal, storage, RAM)

**Type:** extract (companion crate, e.g. `deltaui-android-sys`) · **Priority:** P3 · **Status:** VERIFIED

**What it should do.** Typed, signal-friendly readers for the values every dashboard, launcher or
status widget shows, with the version handling and the permission fallbacks done once:

```rust
let s = deltaui_android_sys::status();   // battery %, charging, network (WIFI/MOBILE/VPN/OFFLINE), storage, RAM
let sig = deltaui_android_sys::signals(); // wifi: Option<{ level 0-4, dbm }>, sims: Vec<{ slot, level, generation, operator }>, phone_access: bool
```

**Why a companion crate and not the core.** These need manifest permissions
(`ACCESS_NETWORK_STATE`, `ACCESS_WIFI_STATE`, `READ_PHONE_STATE`), so they should not be forced on
every deltaui app. They are also fiddly enough that every app gets them slightly wrong: the code
below holds the lessons.

**Today (launcher).** `launcherSignals()` in `MainActivity.java` returns flat records of five
strings (`kind, slot, level, detail, name`), parsed by `Signals::parse` in `src/sys.rs`. The
non-obvious parts:

```java
// Wi-Fi: level 0-4 from the RSSI, only while a non-VPN Wi-Fi network exists
int rssi = wm.getConnectionInfo().getRssi();
if (rssi > -127) record(out, "wifi", 0, WifiManager.calculateSignalLevel(rssi, 5), String.valueOf(rssi), "");

// Per SIM (needs READ_PHONE_STATE), including dual SIM
TelephonyManager tm = base.createForSubscriptionId(info.getSubscriptionId());
int level = ss != null ? ss.getLevel() : 0;                    // SignalStrength, API 28
int type = tm.getDataNetworkType();
if (type == TelephonyManager.NETWORK_TYPE_UNKNOWN) type = tm.getVoiceNetworkType();
String gen = generation(type);                                 // NR->5G, LTE->4G, HSPA/UMTS->3G, EDGE/GPRS/GSM->2G
// 5G in non-standalone mode reports LTE as the network type; a 5G signal next to it gives it away.
if (ss != null && Build.VERSION.SDK_INT >= 29)
    for (CellSignalStrength c : ss.getCellSignalStrengths())
        if (c instanceof CellSignalStrengthNr && c.getDbm() != Integer.MAX_VALUE) gen = "5G";
```

```rust
// src/sys.rs: what the UI works with (no JNI types)
pub struct Signals { pub wifi: Option<WifiLink>, pub sims: Vec<Sim>, pub phone_access: bool }
pub struct Sim { pub slot: u8, pub level: u8, pub generation: String, pub operator: String }
```

What is **not** available to apps, and worth stating in the docs of such a crate (the launcher tried
a CPU row first): `/proc/stat` and `/proc/loadavg` are blocked since Android 8 (EACCES), GPU sysfs
(`kgsl`, `/sys/kernel/gpu`) is denied, `HardwarePropertiesManager.getCpuUsages` is restricted;
`PowerManager.getThermalHeadroom` (API 30) and the API 36 `SystemHealthManager.getCpuHeadroom` only
estimate headroom. Only cpufreq files are readable.

**Not verified.** The SIM branch (the OnePlus has no SIM) and the NSA-5G heuristic are untested on a
real SIM; the user's Pixel has SIMs.

**Acceptance.** `signals()` returns Wi-Fi level/dBm, one entry per active SIM, and `phone_access:
false` (not an error) while the permission is missing; a fake implementation for desktop/tests.

---

## L35 — Notification listener and media session access

**Type:** extract (companion crate) · **Priority:** P3 · **Status:** VERIFIED (device)

**What it should do.** A `NotificationListenerService` that reports every change to Rust (via the
L33 bridge) and exposes the active notifications and the current media session ("now playing",
play/pause/next/previous), including the one-time access grant (settings screen, no result callback).

**Why a companion crate.** It needs a service and a manifest entry, plus the special access the user
grants in the system settings; any dashboard, launcher or lock-screen style app wants exactly this.
The pieces are generic and small:

```java
public class NotifService extends NotificationListenerService {
    static volatile NotifService instance;      // null while the system has not bound it (or access is off)
    @Override public void onListenerConnected()    { instance = this; changed(); }
    @Override public void onListenerDisconnected() { instance = null; changed(); }
    @Override public void onNotificationPosted(StatusBarNotification sbn)  { changed(); }
    @Override public void onNotificationRemoved(StatusBarNotification sbn) { changed(); }
}
```

```java
// The playing session, else the first with metadata. The same access that lists notifications
// lets the app read the media sessions (MediaSessionManager.getActiveSessions(component)).
MediaSessionManager m = getSystemService(MediaSessionManager.class);
for (MediaController c : m.getActiveSessions(notifComponent())) {
    PlaybackState st = c.getPlaybackState();
    if (st != null && st.getState() == PlaybackState.STATE_PLAYING) return c;
    if (first == null && c.getMetadata() != null) first = c;
}
// controls: play, pause, toggle, next, prev  ->  c.getTransportControls().play() / .skipToNext() / ...
```

Rust side is a record parser (`src/notif.rs`: seven strings per notification, `key, package, app
label, title, text, post time, clearable`; media is `package, app label, title, artist, playing`).

**Acceptance.** `notifications()` / `media()` as signals that update on change, and
`media_control(Action::Next)`; `access_granted()` and `request_access()` open the settings screen.

---

## L36 — Fuzzy, accent-folding text matching for lists

**Type:** extract · **Priority:** P3 · **Status:** VERIFIED (unit tests in `src/apps.rs`)

**What it should do.** `deltaui::text::fold("Über") == "uber"` (case, accents, `ß -> ss`, ...) and a
ranked matcher usable by any filterable list or `search_field`:

```rust
deltaui::text::match_score("Play TV", "ptv")   // Some(300+...): letters in order, gaps allowed
deltaui::text::match_score("Signal", "sigmal") // Some(600): one wrong letter, for longer queries
deltaui::text::match_score("Signal", "xyz")    // None
```

**Why in deltaui.** `search_field` has `on_search`, but every app writes its own matching, and the
common first version (`contains`) fails real users: umlauts (`Ä` sorting and searching with `A`),
typos and "initials" searches. A good default takes about 60 lines and no dependencies:

```rust
/// How well `query` matches `label`, lower is better; `None` if it doesn't. Both are folded
/// (case, accents). In order of quality: a prefix of the name, the start of a word, anywhere in
/// the name, the letters in order with gaps (`ptv` finds `Play TV`), and, for longer queries,
/// one wrong or swapped letter (`sigmal`, `signla`).
pub fn match_score(label: &str, query: &str) -> Option<u32> {
    let (hay, q): (Vec<char>, Vec<char>) = (fold(label).chars().collect(), fold(query.trim()).chars().collect());
    ...
    // Exact substring: the earlier and the more word-like, the better.
    if let Some(pos) = (0..=hay.len() - q.len()).find(|&i| hay[i..i + q.len()] == q[..]) {
        let word_start = pos == 0 || !hay[pos - 1].is_alphanumeric();
        return Some(match (pos, word_start) { (0, _) => 0, (_, true) => 100 + pos as u32, _ => 200 + pos as u32 });
    }
    // letters in order, gaps allowed: 300 + gaps * 4 + first; one typo (len >= 4): 600 + pos
}
```

and the grouping/sorting half of the same need: the drawer files `Ä`, `Ö`, `Ü` under `A`, `O`,
`U` and digits/symbols under `#` using the same `fold`. With `ICU` on Android a locale-aware collator
would be better still; `fold` is the dependency-free fallback.

**Acceptance.** `fold`, `match_score` and `filter_ranked(items, query, |i| label)` in `deltaui`
(feature `text` is fine); `search_field(..).matcher(...)` optional.

---

## L41 — A public way to press a button without taking the focus

**Type:** feature · **Priority:** P1 · **Status:** DONE in deltaui 0.0.32: `view.keep_focus()` (any view, `ViewExt`). The launcher can drop its `keep_focus` helper in `src/term_ui.rs` once it updates. Not done: a click whose target moved between press and release is still lost.

**Problem.** In the terminal the RUN button sits next to a text field. A tap on a button moves the
focus to the button, the field loses it, the keyboard closes, the layout shifts (the input bar
moves down) and the tap, which was released on the new layout, no longer lands on the button:
the user has to tap twice and sees the screen jump. Every "send" / "search" / "toolbar acting
on a text field" button has this.

**Today.** `Tree::set_keep_focus` exists (used by `InteractFlags::keep_focus` and touch selection)
and is reachable as `deltaui::with_tree(...)`, but only through the raw tree. Helper in
`src/term_ui.rs` (`keep_focus`).

**Wanted.** `button(..).keep_focus()` (or `View::keep_focus()` for any interactive view), documented
next to `on_click`. Also worth considering: the pointer press should not be lost when the layout
changes between press and release (a click whose target moved should still count if the press
began on it).

---

## L42 — A "new intent" / Home-pressed event for the launcher activity

**Type:** feature · **Priority:** P1 · **Status:** DONE in deltaui 0.0.32, VERIFIED on the OnePlus 9 Pro: `on_new_intent(|&IntentInfo|)` (action, categories, string/number/bool extras), `on_home_pressed(f)`, `on_user_leave_hint(f)` (`src/intent.rs`; Java side in `DeltauiActivity`). Destroying a focused text field now hides the keyboard by itself, so the launcher's `InputMethodManager` call and its own `nativeHomePressed` bridge can go.

**Problem.** With `launchMode="singleTask"`, pressing Home while the launcher is already running
reaches the activity as `onNewIntent` with `CATEGORY_HOME`. A launcher has to react (go back to
its home page, close the drawer, drop the keyboard) and deltaui exposes neither `onNewIntent`
nor any equivalent: only `on_resume`, which also fires after coming back from other apps, where
the page should be kept.

**Today.** `MainActivity.onNewIntent` calls a native method; `src/bridge.rs` turns it into a signal.

**Also:** destroying the focused text field (the page changes) does not hide the keyboard; the launcher hides it from `onNewIntent` with `InputMethodManager`. deltaui should hide the IME when the focused field goes away and nothing else takes the focus.

**Wanted.** `deltaui::on_new_intent(|intent: &IntentInfo| ...)` with at least the action, the
categories and the extras, plus a convenience `deltaui::on_home_pressed(f)`. Same for
`onUserLeaveHint`.

---

## L43 — Startup: background work for the first frame

**Type:** feature · **Priority:** P2 · **Status:** DONE (all five points)

What the launcher found to cost time before the first frame, and what deltaui could offer:

1. **Registering fonts parses them on the UI thread: done (0.0.33).** `register_font_lazy(&["Orbitron"], || BYTES)`
   loads and parses the font when text first asks for one of its families (a named family, a
   rich text span, `set_default_family`, `set_monospace_family`). Until then it is not a glyph
   fallback either. The launcher can register the inactive font sets lazily instead of on switch.
2. **JNI calls block the UI thread: done (0.0.33).** `deltaui::android::spawn_jni(|env, activity| ..)
   -> Signal<Option<T>>` runs the call on a thread and delivers the result as a signal;
   `jni_async(..)` is the future form. Verified on the OnePlus 9 Pro.
3. **`spawn_local` runs on the UI thread: done (0.0.33).** `on_first_frame(f)` runs `f` after the first
   frame; `spawn_idle(future)` starts a task when the first frame is out and no frame is due, one
   idle task at a time (`idle().await` is the step marker for long work; `first_frame().await`
   is the future form). Verified on the OnePlus 9 Pro. The launcher's icon preload (one task per
   app) can use `spawn_idle`.
4. **The first frame itself: done with 0.0.25.** Measured with simpleperf on the OnePlus 9 Pro
   (Adreno, `kgsl`): the first render was not vello's CPU work, it was **GPU memory allocation**
   (`vkAllocateMemory` -> `ioctl_kgsl_sharedmem_alloc`, cost grows with the size of the allocation:
   a 128-256 MB block took 54 ms, 4-64 MB blocks 5-17 ms). What changed:
   - `MemoryHints::MemoryUsage` on Android (`DELTAUI_MEMORY_HINTS` overrides it).
   - A 2048x2048 image atlas on Android instead of 4096x4096 (`DELTAUI_ATLAS_SIZE` overrides it;
     `VelloHybridRenderer::new_with_options` in the imaging fork). The atlas has more layers so
     the total capacity stays the same, and an image larger than the atlas is shrunk to fit with a
     compensated paint transform instead of panicking.
   - Together with the pipeline cache, Vulkan first and the Java cover: first frame ~480 ms ->
     ~143 ms after `init`; the launcher measures 130-150 ms on 0.0.25.

   Checked and not a problem: the many small blocks of `MemoryUsage` do not make the number of
   kgsl mappings grow over a swipe session (138-139 MB mapped vs 206-207 MB with `Performance`,
   flat). Checked and rejected: compute Vello (`imaging_vello`) instead of Vello Hybrid. It renders
   correctly, but the first frame is 506-583 ms (renderer creation 440-520 ms, many pipelines, no
   pipeline cache) and memory and scroll CPU are no better, so Vello Hybrid stays. Still open
   here: a lower texture limit when the screen allows it (the slot, alpha and paint textures are
   sized by `max_texture_dimension_2d`, 8192). To profile again: add
   `<profileable android:shell="true"/>` to the manifest, build with
   `CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_DEBUG=line-tables-only` (keep a copy of
   the unstripped `.so`: gradle strips it in place), `app_profiler.py` from the NDK's `simpleperf`,
   then resolve the addresses of `report-sample --show-callchain` with `llvm-symbolizer`
   (simpleperf cannot match a Rust `.so` without a build id; DWARF unwinding stops at wgpu's
   `create_texture`).
5. **Release profile: done (README).** The README's Performance section now has "Build
   profiles for your app": dependencies optimized in dev builds, `lto = "fat"` and
   `codegen-units = 1` for release, and why `panic` stays `"unwind"` on Android.

---

## L44 — Ranked search results in a grouped list

**Type:** extract · **Priority:** P3 · **Status:** DONE in deltaui 0.0.32: `deltaui::fuzzy::{fold, match_score, rank, group_letter, group_by_letter}` (the matcher of L36) and `grouped_list(&handle, source, header, item)` with `Listing::for_query(items, query, label)` (grouped without a query, one ranked list with one), `GroupedListHandle::{letters, jump}` for a letter rail. The launcher can replace its `RANKED` special case and its own matcher.

**Problem.** The drawer groups apps by letter with a jump rail. A search ranks results (prefix,
word start, substring, fuzzy), but grouping puts them back in alphabetical order, so the best
match was not on top. The launcher now shows one flat list without letter headers and rail while
a query is active (`RANKED` in `src/drawer.rs`).

**Wanted.** A list widget that does this switch itself (`grouped_list(items, key, rank)`), and the
matcher from L36 as `deltaui::fuzzy::rank(query, items)`.

---

## L40 — App icon to a one-color silhouette (themed icon) on the Java side

**Type:** extract (companion crate, with L35/L34) · **Priority:** P3 · **Status:** VERIFIED (device)

**What it should do.** Given a package name, return a PNG of its launcher icon reduced to a single
color, so a themed UI can draw every app in its accent color: the system's *themed icon*
(`AdaptiveIconDrawable.getMonochrome()`, Android 13+) when the app has one, else the foreground
layer, flattened to alpha-only.

**Why in deltaui.** The icon APIs are awkward and each app gets edge cases wrong. The launcher
learned three that are not documented anywhere obvious:

```java
// Adaptive layers are 108dp with only the middle 72dp visible: draw them 1.5x so the
// visible part fills the bitmap.
int q = size / 4;
layer.setBounds(-q, -q, size + q, size + q);
layer.draw(canvas);
if (isBlank(bmp) && layer instanceof InsetDrawable) {
    // Some apps (Drive) wrap the vector in an InsetDrawable that draws nothing here while the
    // vector itself draws fine. The wrapper only insets it (about 96 of the 108dp), so the inner
    // drawable gets that share of the 1.5x size.
    Drawable inner = ((InsetDrawable) layer).getDrawable();
    ...
}
silhouette(bmp, argb, shapeOnly);   // every pixel gets argb's color, only the alpha keeps the picture
```

and the step after it: a themed layer or a sparse foreground keeps its alpha (the shape), but a
*mostly filled* picture (a logo on a colored tile) would become a solid blob, so there the alpha
follows how far each pixel's brightness is from the average (`silhouette`, `MainActivity.java`).
The launcher also keeps a hand-drawn glyph catalog for the apps whose icons look wrong as a
silhouette (`src/glyphs.rs`, about 300 package names; `glyphs` in the terminal shows them all), which is the app-specific part that
stays out of deltaui.

**Acceptance.** `deltaui_android_sys::app_icon_mono(package, size_px, rgb)` returns a PNG (or `None`)
with the same result as the launcher's; plus `app_icon(package, size_px)` for the colored icon.

---

## Not a limit (checked)

- **Back button:** on Android it arrives as `Escape` when nothing else wants it
  (`src/shortcuts.rs:235`), so "Back closes overlays" works with `on_key`.
- **Cross-thread UI updates:** `UiDispatcher`, `RemoteSetter`, `unblock` exist.
- **State persistence:** `persist` writes into the app's internal data dir on Android
  (`src/persist.rs:343-345`).
- **Custom monospace font:** `App::monospace_font` (`src/app.rs:82`).
- **Power:** windows redraw only on change (`src/frames.rs:13-17`); the high refresh rate is
  requested only while something moves (`src/android.rs:154`).
