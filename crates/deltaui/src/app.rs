use crate::Error;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::Theme;
use crate::view::View;

/// An application window (on the web: the page).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn counter() -> impl View { text("0") }
/// # fn main() -> Result<(), Box<dyn std::error::Error>> { let _ = {
/// App::new("Counter").size(400.0, 300.0).run(counter)?;
/// # }; Ok(()) }
/// ```
pub struct App {
    pub(crate) title: String,
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) app_id: Option<String>,
    pub(crate) size: (f64, f64),
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) mount: Option<String>,
    pub(crate) fonts: Vec<crate::text::FontData>,
    pub(crate) transparent: bool,
    pub(crate) blur: bool,
    pub(crate) renderer: Renderer,
    pub(crate) vsync: bool,
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) decorations: bool,
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) custom_decorations: bool,
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) fullscreen: bool,
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) icon: Option<crate::WindowIcon>,
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
    pub(crate) quit_on: QuitOn,
    pub(crate) crash_reports: bool,
}

/// When a desktop app ends ([`App::quit_on`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum QuitOn {
    /// When the main window is closed, even while other windows are open (the default).
    #[default]
    MainWindowClosed,
    /// When the last window is closed: the main window can be closed while a document window
    /// stays open.
    LastWindowClosed,
}

/// Which renderer draws the windows ([`App::renderer`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Renderer {
    /// What suits the platform: currently the GPU, and the CPU where no GPU can be used.
    #[default]
    Auto,
    /// The GPU (wgpu; WebGPU or WebGL on the web), and the CPU only where no GPU can be used.
    Gpu,
    /// The CPU rasterizer: slower, but independent of drivers (an app's "software rendering"
    /// switch).
    Cpu,
}

static RENDERER: AtomicU8 = AtomicU8::new(0);
static VSYNC: AtomicBool = AtomicBool::new(true);

/// The renderer to use: `DELTAUI_RENDERER=cpu|gpu` if set, else what the app chose.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn renderer() -> Renderer {
    #[cfg(not(target_arch = "wasm32"))]
    match std::env::var("DELTAUI_RENDERER").as_deref() {
        Ok("cpu") => return Renderer::Cpu,
        Ok("gpu") => return Renderer::Gpu,
        _ => {}
    }
    match RENDERER.load(Ordering::Relaxed) {
        1 => Renderer::Gpu,
        2 => Renderer::Cpu,
        _ => Renderer::Auto,
    }
}

/// Whether frames wait for the display's refresh: `DELTAUI_NOVSYNC` turns it off, else what
/// the app chose.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn vsync() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::var_os("DELTAUI_NOVSYNC").is_some() {
        return false;
    }
    VSYNC.load(Ordering::Relaxed)
}

impl App {
    /// Starts configuring an app whose (main) window has the given title.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            app_id: None,
            size: (800.0, 600.0),
            mount: None,
            fonts: Vec::new(),
            transparent: false,
            blur: false,
            renderer: Renderer::Auto,
            vsync: true,
            crash_reports: false,
            decorations: true,
            custom_decorations: false,
            fullscreen: false,
            icon: None,
            quit_on: QuitOn::MainWindowClosed,
        }
    }

    /// What the desktop knows the app as, on Linux and the BSDs: the Wayland app ID and the
    /// X11 window class of all its windows. Give it the name of the app's `.desktop` file
    /// without the ending (such as `org.example.Editor` for `org.example.Editor.desktop`),
    /// so that task bars and docks show the file's icon and name for the windows, and window
    /// rules can tell the app apart. Without it Wayland windows have no app ID.
    ///
    /// It does not change where the app's files are kept: that goes by the title. Ignored on
    /// other platforms.
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports)]
    /// # use deltaui::prelude::*;
    /// # use deltaui::*;
    /// # fn main() { let _ = {
    /// App::new("Editor").app_id("org.example.Editor")
    /// # }; }
    /// ```
    pub fn app_id(mut self, id: impl Into<String>) -> Self {
        self.app_id = Some(id.into());
        self
    }

    /// Whether the system draws the main window's title bar and borders (default: yes); see
    /// [`WindowOptions::decorations`](crate::WindowOptions::decorations).
    pub fn decorations(mut self, decorations: bool) -> Self {
        self.decorations = decorations;
        self
    }

    /// Draws the window's title bar and borders in the app's theme instead of the system's: the
    /// icon ([`icon`](Self::icon)) and the title, the minimize, maximize and close buttons, and
    /// borders to resize the window from. The windows of [`WindowOptions::custom_decorations`](crate::WindowOptions::custom_decorations)
    /// do the same. On Windows only; on Linux, macOS, the web and Android the system's
    /// decorations stay.
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports)]
    /// # use deltaui::prelude::*;
    /// # use deltaui::*;
    /// # fn main() { let _ = {
    /// App::new("Editor").custom_decorations(true)
    /// # }; }
    /// ```
    pub fn custom_decorations(mut self, custom: bool) -> Self {
        self.custom_decorations = custom;
        self
    }

    /// Opens the main window fullscreen (a kiosk screen, a game); see
    /// [`WindowHandle::set_fullscreen`](crate::WindowHandle::set_fullscreen).
    pub fn fullscreen(mut self, fullscreen: bool) -> Self {
        self.fullscreen = fullscreen;
        self
    }

    /// The main window's icon; see [`WindowOptions::icon`](crate::WindowOptions::icon).
    pub fn icon(mut self, icon: crate::WindowIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// When the app ends on the desktop: when the main window is closed (the default) or the
    /// last one. Phones and the web have one window that the system closes.
    pub fn quit_on(mut self, quit_on: QuitOn) -> Self {
        self.quit_on = quit_on;
        self
    }

    /// Chooses the renderer, e.g. from a "software rendering" setting. The environment variable
    /// `DELTAUI_RENDERER=cpu|gpu` overrides it; on the web the URL parameter does.
    pub fn renderer(mut self, renderer: Renderer) -> Self {
        self.renderer = renderer;
        self
    }

    /// Whether frames wait for the display's refresh (default: yes). Without it the GPU renders
    /// as fast as it can, which costs power; meant for measuring. `DELTAUI_NOVSYNC` turns it
    /// off as well. Ignored on the web (the browser paces frames) and by the CPU renderer.
    pub fn vsync(mut self, vsync: bool) -> Self {
        self.vsync = vsync;
        self
    }

    /// Initial window size in logical pixels (ignored on the web, where the app fills its
    /// container).
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.size = (width, height);
        self
    }

    /// Makes the window transparent: wherever the theme's `background` (and any other color)
    /// has an alpha below 1, what is behind the window shows through. Fixed when the window
    /// is created. On the web the page behind the canvas shows through. On Android the window
    /// becomes translucent and shows the system wallpaper behind it (not tested on devices
    /// yet: if the first frames are black, set `android:windowShowWallpaper` and
    /// `android:windowIsTranslucent` in the activity's theme).
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
    /// # use deltaui::prelude::*;
    /// # use deltaui::*;
    /// # fn main() { let _ = {
    /// App::new("Glass").transparent(true).blur(true)
    ///     .theme(Theme { background: rgba(24, 24, 27, 190), ..Theme::dark() })
    /// # }; }
    /// ```
    pub fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    /// Blurs what is behind a [`transparent`](Self::transparent) window. It can be switched
    /// at runtime with [`WindowHandle::set_blur`](crate::WindowHandle::set_blur).
    ///
    /// Support depends on the platform: Windows 11 (acrylic), KDE Plasma on Wayland and X11,
    /// macOS and the web (`backdrop-filter`). Other compositors, such as Hyprland, blur
    /// transparent windows by themselves if you enable it in their configuration.
    pub fn blur(mut self, blur: bool) -> Self {
        self.blur = blur;
        self
    }

    /// Sets the initial theme (it can be changed later with [`set_theme`](crate::set_theme)).
    pub fn theme(self, theme: Theme) -> Self {
        crate::set_theme(theme);
        self
    }

    /// Adds a font (TTF/OTF/TTC bytes), e.g. `include_bytes!("Inter.ttf")`. Fonts are
    /// available by family name and as fallback for missing glyphs. On the web, only
    /// bundled fonts exist (plus a default Roboto), so add what your app needs.
    pub fn font(mut self, data: impl Into<crate::text::FontData>) -> Self {
        self.fonts.push(data.into());
        self
    }

    /// Adds a font (TTF/OTF/TTC bytes) and makes it the default one: text without a family of
    /// its own (buttons, labels, text inputs and their placeholders) uses it instead of the
    /// system's sans-serif font. It is also a glyph fallback, like [`font`](Self::font).
    pub fn default_font(mut self, data: impl Into<crate::text::FontData>) -> Self {
        let data = data.into();
        crate::text::mark_default(data.clone());
        self.fonts.push(data);
        self
    }

    /// Adds a monospace font (TTF/OTF/TTC bytes) and makes it the one `Span::code()`, code in
    /// `markdown` and the terminal widget use, instead of whatever the system (or, on the web,
    /// nothing) offers. It is also a glyph fallback, like [`font`](Self::font).
    pub fn monospace_font(mut self, data: impl Into<crate::text::FontData>) -> Self {
        let data = data.into();
        crate::text::mark_monospace(data.clone());
        self.fonts.push(data);
        self
    }

    /// Collects crash reports: the last log lines are kept in memory, and a panic or a native
    /// crash writes them to a file in the app's data directory (`<data>/crashes`), where
    /// [`crash::pending`](crate::crash::pending) finds it on the next start. Off by default;
    /// see the [`crash`](crate::crash) module for what is caught.
    pub fn crash_reports(mut self, on: bool) -> Self {
        self.crash_reports = on;
        self
    }

    /// Web only: id of the DOM element to render into (default: the whole page).
    pub fn mount(mut self, element_id: impl Into<String>) -> Self {
        self.mount = Some(element_id.into());
        self
    }

    /// Builds the root component and runs the app.
    ///
    /// On desktop this blocks until the window is closed. On the web it returns right away
    /// and the app keeps running in the browser's event loop.
    pub fn run<V: View>(self, root: impl FnOnce() -> V) -> Result<(), Error> {
        // The inspector is put in while the main window's root is built (Ctrl+Shift+I opens it).
        #[cfg(feature = "devtools")]
        let root = move || {
            crate::devtools::install();
            root()
        };
        if self.crash_reports
            && let Some(dir) = crate::dirs::data_dir(&self.title)
        {
            crate::crash::install(dir.join("crashes"));
        }
        RENDERER.store(self.renderer as u8, Ordering::Relaxed);
        crate::notifications::set_app_name(&self.title);
        #[cfg(windows)]
        if let Some(id) = &self.app_id {
            crate::notifications::set_app_id(id);
        }
        VSYNC.store(self.vsync, Ordering::Relaxed);
        // Headless screenshot mode, e.g. for docs and CI:
        // `DELTAUI_SCREENSHOT=out.png cargo run --example todo --features testing`
        #[cfg(all(feature = "testing", not(target_arch = "wasm32")))]
        if let Ok(path) = std::env::var("DELTAUI_SCREENSHOT") {
            let mut harness =
                crate::testing::Harness::with_size(self.size.0 as u32, self.size.1 as u32, root);
            if let Ok(script) = std::env::var("DELTAUI_SCRIPT") {
                harness.run_script(&script);
            }
            harness.render().save(&path).map_err(Error::new)?;
            return Ok(());
        }

        #[cfg(target_os = "android")]
        return crate::android_host::run(self, root);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        return crate::desktop::run(self, root);
        #[cfg(target_arch = "wasm32")]
        return crate::web::run(self, root);
    }
}

thread_local! {
    static THEME_SYNC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes the tree follow the theme (text colors, default gap, window backgrounds, font
/// sizes). Done once per thread.
pub(crate) fn init_theme_sync() {
    if THEME_SYNC.with(|s| s.replace(true)) {
        return;
    }
    // The theme outlives every component, so it gets its own root.
    let owner = deltaui_reactive::Owner::new_root();
    owner.with(|| {
        deltaui_reactive::Effect::new(|| {
            let t = crate::theme::theme();
            let reduced = crate::motion::reduced_motion().get();
            crate::tree::with_tree(|tree| {
                tree.set_motion(t.motion, reduced);
                tree.set_theme_values(t.text, t.text_disabled, t.space(8.0) as f32);
                tree.retheme_text(&t);
                for w in 0..tree.wins.len() {
                    if tree.window_alive(w) {
                        tree.set_background(w, t.background);
                    }
                }
            });
        });
    });
}

#[cfg(feature = "testing")]
pub(crate) fn init_headless() {
    init_theme_sync();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// API-11: the app's choice of renderer and vsync is what the renderer reads, unless the
    /// environment overrides it.
    #[test]
    fn the_app_chooses_the_renderer_and_vsync() {
        if std::env::var_os("DELTAUI_RENDERER").is_some()
            || std::env::var_os("DELTAUI_NOVSYNC").is_some()
        {
            return;
        }
        for r in [Renderer::Cpu, Renderer::Gpu, Renderer::Auto] {
            RENDERER.store(r as u8, Ordering::Relaxed);
            assert_eq!(renderer(), r);
        }
        VSYNC.store(false, Ordering::Relaxed);
        assert!(!vsync());
        VSYNC.store(true, Ordering::Relaxed);
        assert!(vsync());
    }
}
