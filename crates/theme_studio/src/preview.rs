//! Preview scenes: the same widgets whatever the theme, so two themes can be compared, in the
//! editor window and as PNGs the MCP server renders headlessly.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{AnyView, Theme};
use image::RgbaImage;

/// What a preview shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// A bit of everything: text, buttons, inputs, banners, a table.
    Overview,
    /// Inputs and controls, with their states.
    Forms,
    /// A table, a list, tabs and a tree.
    Data,
    /// A dialog and a menu above the page.
    Overlays,
    /// Every color of the theme as a swatch, with its name and value.
    Palette,
}

impl Scene {
    /// All scenes.
    pub const ALL: [Scene; 5] = [
        Scene::Overview,
        Scene::Forms,
        Scene::Data,
        Scene::Overlays,
        Scene::Palette,
    ];

    /// The name used on the command line and in MCP calls.
    pub fn name(self) -> &'static str {
        match self {
            Scene::Overview => "overview",
            Scene::Forms => "forms",
            Scene::Data => "data",
            Scene::Overlays => "overlays",
            Scene::Palette => "palette",
        }
    }

    /// The label in the editor.
    pub fn label(self) -> &'static str {
        match self {
            Scene::Overview => "Overview",
            Scene::Forms => "Forms",
            Scene::Data => "Data",
            Scene::Overlays => "Overlays",
            Scene::Palette => "Palette",
        }
    }

    /// The scene called `name`.
    pub fn by_name(name: &str) -> Option<Scene> {
        Scene::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The window size the scene is made for, in logical px.
    pub fn size(self) -> (u32, u32) {
        match self {
            Scene::Overview => (960, 800),
            Scene::Forms => (760, 760),
            Scene::Data => (860, 640),
            Scene::Overlays => (760, 440),
            Scene::Palette => (960, 440),
        }
    }

    /// The scene's view, for a picture: the dialog of the overlays scene is already open.
    /// Its styles read `theme()`, so it follows the theme around it.
    pub fn view(self) -> AnyView {
        self.view_in(false)
    }

    /// The scene's view. `interactive`: the overlays scene starts with its dialog closed, and
    /// has buttons to open it (a dialog open from the start would cover the editor).
    pub fn view_in(self, interactive: bool) -> AnyView {
        match self {
            Scene::Overview => overview().into_any(),
            Scene::Forms => forms().into_any(),
            Scene::Data => data().into_any(),
            Scene::Overlays => overlays(!interactive).into_any(),
            Scene::Palette => palette().into_any(),
        }
    }
}

// --- MARK: Building blocks

fn primary(s: Style) -> Style {
    s.background(theme().accent)
        .border_color(theme().accent)
        .color(theme().on_accent)
        .when_hovered(|s| s.background(theme().accent_hover))
        .when_pressed(|s| s.background(theme().accent_active))
}

fn danger(s: Style) -> Style {
    s.background(theme().danger)
        .border_color(theme().danger)
        .color(theme().text_on(theme().danger))
}

fn muted(s: Style) -> Style {
    s.color(theme().text_muted)
}

fn titled(title: &'static str, content: impl View) -> impl View {
    card(
        column((
            text(title).bold().font_size(theme().font_size + 1.0),
            content,
        ))
        .style(|s| s.gap(10.0)),
    )
}

#[derive(Clone, PartialEq)]
struct Row {
    name: &'static str,
    kind: &'static str,
    size: &'static str,
}

fn rows() -> Vec<Row> {
    [
        ("Quarterly report.pdf", "Document", "1.2 MB"),
        ("Team photo.png", "Image", "4.8 MB"),
        ("Backup.zip", "Archive", "212 MB"),
        ("Interview.ogg", "Audio", "18 MB"),
        ("Notes.md", "Document", "3 KB"),
        ("Logo.svg", "Image", "12 KB"),
    ]
    .into_iter()
    .map(|(name, kind, size)| Row { name, kind, size })
    .collect()
}

fn file_table(height: f64) -> impl View {
    let selected = signal(Some(rows()[1].clone()));
    table(rows)
        .column(table_column("Name", |r: &Row| text(r.name).clip()))
        .column(table_column("Kind", |r: &Row| text(r.kind).clip()).width(100.0))
        .column(table_column("Size", |r: &Row| text(r.size)).width(80.0))
        .selection(selected)
        .style(move |s| s.height(height))
}

// --- MARK: Scenes

fn overview() -> impl View {
    let (name, volume, notify, agree) = (
        signal(String::from("Ada Lovelace")),
        signal(70.0),
        signal(true),
        signal(true),
    );
    let country = signal(1usize);
    let left = column((
        titled(
            "Profile",
            column((
                row((
                    avatar("Ada Lovelace").size(44.0),
                    column((
                        text("Ada Lovelace").bold(),
                        text("Analytical engineer").style(muted),
                    )),
                ))
                .style(|s| s.gap(12.0)),
                text_input(name).placeholder("Your name"),
                dropdown(
                    country,
                    DropdownOption::indexed(["Germany", "France", "Spain"]),
                ),
                row((checkbox(agree, "Subscribe"), switch(notify))).style(|s| s.gap(16.0)),
                slider(volume, 0.0..=100.0),
                progress(|| Some(0.6)),
            ))
            .style(|s| s.gap(10.0)),
        ),
        titled(
            "Buttons",
            wrap((
                button("Default"),
                button("Primary").style(primary),
                button("Danger").style(danger),
                button("Disabled").disabled(|| true),
            ))
            .gap(8.0),
        ),
    ))
    .style(|s| s.gap(14.0))
    .flex(1.0);
    let right = column((
        titled(
            "Typography",
            column((
                text("Heading").font_size(24.0).bold(),
                text("Body text in the normal color, a little longer so it wraps over a line or two.")
                    .wrap(),
                text("Muted text for hints and captions").style(muted),
                row((chip("Chip"), badge("3"), badge("New"))).style(|s| s.gap(8.0)),
            ))
            .style(|s| s.gap(6.0)),
        ),
        titled(
            "Messages",
            column((
                banner(BannerKind::Info, "Information"),
                banner(BannerKind::Success, "Saved"),
                banner(BannerKind::Warning, "Disk almost full"),
                banner(BannerKind::Error, "Upload failed"),
            ))
            .style(|s| s.gap(6.0)),
        ),
        titled("Files", file_table(190.0)),
    ))
    .style(|s| s.gap(14.0))
    .flex(1.0);
    row((left, right)).align(Align::Start).style(|s| {
        s.gap(14.0)
            .padding(16.0)
            .fill_width()
            .background(theme().background)
    })
}

fn forms() -> impl View {
    let (t1, t2, t3) = (
        signal(String::from("Typed text")),
        signal(String::new()),
        signal(String::from("Read only")),
    );
    let (a, b, c) = (signal(true), signal(false), signal(true));
    let (on, off) = (signal(true), signal(false));
    let plan = signal("pro");
    let (v1, v2) = (signal(30.0), signal(80.0));
    let seats = signal(4.0);
    let when = signal(None);
    let tab = signal(0usize);
    let form = form_grid()
        .row("Text", text_input(t1).placeholder("Placeholder"))
        .row("Empty", text_input(t2).placeholder("Placeholder"))
        .row(
            "Disabled",
            text_input(t3).placeholder("Placeholder").disabled(|| true),
        )
        .row(
            "Checkboxes",
            row((
                checkbox(a, "On"),
                checkbox(b, "Off"),
                checkbox(c, "Disabled").disabled(|| true),
            ))
            .style(|s| s.gap(14.0)),
        )
        .row(
            "Switches",
            row((switch(on), switch(off))).style(|s| s.gap(14.0)),
        )
        .row(
            "Plan",
            radio_group(plan, [("free", "Free"), ("pro", "Pro"), ("team", "Team")]).horizontal(),
        )
        .row("Volume", slider(v1, 0.0..=100.0))
        .row("Sliders", slider(v2, 0.0..=100.0).style(|s| s.width(200.0)))
        .row("Seats", number_input(seats, 1.0..=50.0).step(1.0))
        .row("Date", date_picker(when))
        .row("Progress", progress(|| Some(0.35)))
        .row(
            "Segmented",
            segmented(tab, [(0usize, "Day"), (1, "Week"), (2, "Month")]),
        );
    column((
        titled("Form", form),
        titled(
            "Buttons",
            wrap((
                button("Default"),
                button("Primary").style(primary),
                button("Danger").style(danger),
                button("Disabled").disabled(|| true),
            ))
            .gap(8.0),
        ),
    ))
    .style(|s| {
        s.gap(14.0)
            .padding(16.0)
            .fill_width()
            .background(theme().background)
    })
}

fn data() -> impl View {
    let tab = signal(0usize);
    let path = signal(Some("Home/Projects".to_string()));
    column((
        titled("Table", file_table(220.0)),
        row((
            titled(
                "Tabs",
                tabs(tab)
                    .tab(0, "General", || text("The first tab's content"))
                    .tab(1, "Network", || text("The second tab's content"))
                    .tab(2, "Advanced", || text("The third tab's content"))
                    .style(|s| s.width(300.0)),
            ),
            titled(
                "Tree",
                tree(
                    || vec!["Home".to_string(), "Projects".to_string()],
                    |p: &String| {
                        if p.matches('/').count() >= 2 || p.ends_with(".txt") {
                            Vec::new()
                        } else {
                            vec![format!("{p}/folder"), format!("{p}/notes.txt")]
                        }
                    },
                    |p: &String| text(p.rsplit('/').next().unwrap_or(p).to_string()),
                )
                .has_children(|p: &String| !p.ends_with(".txt"))
                .selection(path)
                .style(|s| s.height(170.0).width(240.0)),
            ),
        ))
        .style(|s| s.gap(14.0)),
    ))
    .style(|s| {
        s.gap(14.0)
            .padding(16.0)
            .fill_width()
            .background(theme().background)
    })
}

fn overlays(open: bool) -> impl View {
    let dialog = signal(open);
    column((
        titled(
            "Menus and messages",
            row((
                button("Open dialog").on_click(move || dialog.set(true)),
                menu_button("Menu", || {
                    menu()
                        .item("Open", || {})
                        .item("Rename", || {})
                        .item("Delete", || {})
                }),
                button("Show a message").on_click(|| toast(Toast::success("Saved"))),
            ))
            .style(|s| s.gap(8.0)),
        ),
        titled("The page below", file_table(160.0)),
        modal(dialog, move || {
            container(
                column((
                    text("Delete everything?")
                        .font_size(18.0)
                        .bold()
                        .style(dialog_title_style),
                    paragraph("This dialog is a modal layer above the page.").style(muted),
                    row((
                        button("Cancel").on_click(move || dialog.set(false)),
                        button("Delete")
                            .style(danger)
                            .on_click(move || dialog.set(false)),
                    ))
                    .style(|s| s.gap(8.0)),
                ))
                .style(|s| s.gap(12.0).width(320.0)),
            )
            .style(|s| dialog_style(s.padding(20.0)))
        }),
    ))
    .style(|s| {
        s.gap(14.0)
            .padding(16.0)
            .fill_width()
            .background(theme().background)
    })
}

fn palette() -> impl View {
    let swatch = |name: &'static str, get: fn(&Theme) -> deltaui::Color| {
        column((
            text(name).bold().font_size(theme().font_size - 2.0),
            text(move || {
                let c = get(&theme()).to_rgba8();
                if c.a == 255 {
                    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
                } else {
                    format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
                }
            })
            .font_size(theme().font_size - 3.0),
        ))
        .style(move |s| {
            let t = theme();
            let color = get(&t);
            // Text on the swatch is read against what is behind it: the swatch laid over the
            // window's background.
            s.background(color)
                .color(t.text_on(color))
                .border(1.0, t.border)
                .radius(t.radius)
                .padding(10.0)
                .width(158.0)
                .height(64.0)
                .gap(2.0)
        })
    };
    let swatches: Vec<AnyView> = crate::tokens::COLORS
        .iter()
        .map(|t| swatch(t.name, t.get).into_any())
        .collect();
    column((wrap(swatches).gap(10.0),))
        .style(|s| s.padding(16.0).fill_width().background(theme().background))
}

// --- MARK: Rendering

/// How [`render`] draws a scene.
#[derive(Clone, Debug)]
pub struct Options {
    /// What to draw.
    pub scene: Scene,
    /// Window width in logical px (default: the scene's own size).
    pub width: Option<u32>,
    /// Window height in logical px (default: the scene's own size).
    pub height: Option<u32>,
    /// Device pixels per logical pixel.
    pub scale: f64,
    /// The text of a widget to hover, to show its hover state.
    pub hover: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scene: Scene::Overview,
            width: None,
            height: None,
            scale: 1.0,
            hover: None,
        }
    }
}

/// Draws `options.scene` in `theme` with the headless harness (CPU rasterizer: no window, no
/// GPU). Replaces the thread's current theme.
pub fn render(theme: &Theme, options: &Options) -> Result<RgbaImage, String> {
    let theme = theme.clone();
    let scene = options.scene;
    let (default_w, default_h) = scene.size();
    let (width, height) = (
        options.width.unwrap_or(default_w),
        options.height.unwrap_or(default_h),
    );
    let mut h = Harness::with_size(width, height, move || {
        set_theme(theme.clone());
        scene.view()
    });
    if let Some(label) = &options.hover {
        let id = h
            .find_text(label)
            .ok_or_else(|| format!("nothing on screen shows the text `{label}` to hover"))?;
        h.hover(id);
    }
    h.pump_settled();
    Ok(if options.scale == 1.0 {
        h.render()
    } else {
        h.render_scaled(options.scale)
    })
}

/// A PNG file's bytes.
pub fn png(image: &RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("a PNG can be encoded in memory");
    out.into_inner()
}
