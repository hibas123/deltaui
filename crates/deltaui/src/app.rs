use std::fmt;

use crate::Theme;
use crate::view::View;

/// An application window (on the web: the page).
///
/// ```ignore
/// App::new("Counter").size(400.0, 300.0).run(counter)?;
/// ```
pub struct App {
    pub(crate) title: String,
    pub(crate) size: (f64, f64),
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) mount: Option<String>,
    pub(crate) fonts: Vec<&'static [u8]>,
    pub(crate) transparent: bool,
    pub(crate) blur: bool,
}

impl App {
    /// Starts configuring an app whose (main) window has the given title.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            size: (800.0, 600.0),
            mount: None,
            fonts: Vec::new(),
            transparent: false,
            blur: false,
        }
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
    /// ```ignore
    /// App::new("Glass").transparent(true).blur(true)
    ///     .theme(Theme { background: rgba(24, 24, 27, 190), ..Theme::dark() })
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
    pub fn font(mut self, data: &'static [u8]) -> Self {
        self.fonts.push(data);
        self
    }

    /// Adds a font (TTF/OTF/TTC bytes) and makes it the default one: text without a family of
    /// its own (buttons, labels, text inputs and their placeholders) uses it instead of the
    /// system's sans-serif font. It is also a glyph fallback, like [`font`](Self::font).
    pub fn default_font(mut self, data: &'static [u8]) -> Self {
        crate::text::mark_default(data);
        self.fonts.push(data);
        self
    }

    /// Adds a monospace font (TTF/OTF/TTC bytes) and makes it the one `Span::code()`, code in
    /// `markdown` and the terminal widget use, instead of whatever the system (or, on the web,
    /// nothing) offers. It is also a glyph fallback, like [`font`](Self::font).
    pub fn monospace_font(mut self, data: &'static [u8]) -> Self {
        crate::text::mark_monospace(data);
        self.fonts.push(data);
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

        #[cfg(not(target_arch = "wasm32"))]
        return crate::desktop::run(self, root);
        #[cfg(target_arch = "wasm32")]
        return crate::web::run(self, root);
    }
}

/// An error that prevented the app from starting.
#[derive(Debug)]
pub struct Error(String);

impl Error {
    pub(crate) fn new(err: impl fmt::Display) -> Self {
        Self(err.to_string())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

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
            crate::tree::with_tree(|tree| {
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
