//! The MCP server: an assistant sets theme parameters and looks at previews.
//!
//! Plain JSON-RPC 2.0 over stdio, one message per line (the MCP "stdio" transport). The server
//! keeps one theme ([`ThemeDoc`]); with a file it reads the file before every call and writes
//! it after every change, so an open editor window follows along and the other way round.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use base64::Engine as _;
use deltaui::theme_serde::{BaseTheme, ColorSpec};
use serde_json::{Value, json};

use crate::audit;
use crate::doc::{BASES, ThemeDoc, ThemeFile, base_by_name, base_name};
use crate::palette::{self, Seeds};
use crate::preview::{self, Options, Scene};
use crate::tokens;

/// The newest protocol revision this server knows; older ones the client asks for are answered
/// as asked (the part of MCP used here did not change).
const LATEST: &str = "2025-06-18";
const KNOWN: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

const INSTRUCTIONS: &str = "\
Edits a deltaui theme. Without a file given at start the theme lives in memory: `save_theme` with a path creates a theme file (and keeps it up to date from then on), `import_theme` with a path opens an existing one. The theme is a sparse JSON file: a `base` theme (dark, light, \
high_contrast_dark, high_contrast_light, cybercore) plus only the values that differ. \
A good loop: `generate_palette` from an accent color and a mode, `preview` to look at it, \
`set_theme` to adjust single values (radius, shadows, component styles), `check_contrast` \
before finishing. `describe_parameters` lists every key. The result is the file's JSON \
(`export_theme`), which an app reads with `Theme::from_json`.";

/// What a tool call produced.
struct Output {
    content: Vec<Value>,
}

impl Output {
    fn text(text: impl Into<String>) -> Self {
        Self {
            content: vec![json!({ "type": "text", "text": text.into() })],
        }
    }

    fn and_image(mut self, png: &[u8]) -> Self {
        self.content.push(json!({
            "type": "image",
            "data": base64::engine::general_purpose::STANDARD.encode(png),
            "mimeType": "image/png",
        }));
        self
    }
}

type ToolResult = Result<Output, String>;

/// The server's state: the theme and, if there is one, its file.
pub struct Server {
    doc: ThemeDoc,
    file: Option<ThemeFile>,
}

impl Server {
    /// A server for the theme in `path` (created by the first change if it does not exist), or
    /// for a theme that lives only in memory.
    pub fn new(path: Option<PathBuf>) -> Result<Self, String> {
        let mut server = Self {
            doc: ThemeDoc::default(),
            file: path.map(ThemeFile::new),
        };
        if let Some(doc) = server
            .file
            .as_mut()
            .map(ThemeFile::load)
            .transpose()?
            .flatten()
        {
            server.doc = doc;
        }
        Ok(server)
    }

    /// The theme.
    pub fn doc(&self) -> &ThemeDoc {
        &self.doc
    }

    /// Answers the messages on stdin until it closes.
    pub fn run_stdio(mut self) -> std::io::Result<()> {
        let stdin = std::io::stdin();
        let mut stdout = std::io::stdout().lock();
        for line in stdin.lock().lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let reply = match serde_json::from_str::<Value>(&line) {
                Ok(message) => self.handle(&message),
                Err(e) => Some(error(Value::Null, -32700, format!("parse error: {e}"))),
            };
            if let Some(reply) = reply {
                writeln!(stdout, "{reply}")?;
                stdout.flush()?;
            }
        }
        Ok(())
    }

    /// The reply to one JSON-RPC message; `None` for notifications.
    pub fn handle(&mut self, message: &Value) -> Option<Value> {
        // Batches (removed from MCP, but legal JSON-RPC): answer each.
        if let Value::Array(items) = message {
            let replies: Vec<Value> = items.iter().filter_map(|m| self.handle(m)).collect();
            return (!replies.is_empty()).then_some(Value::Array(replies));
        }
        let method = message.get("method").and_then(Value::as_str)?;
        let id = message.get("id").cloned()?;
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        Some(match method {
            "initialize" => {
                let asked = params.get("protocolVersion").and_then(Value::as_str);
                let version = asked.filter(|v| KNOWN.contains(v)).unwrap_or(LATEST);
                result(
                    id,
                    json!({
                        "protocolVersion": version,
                        "capabilities": { "tools": { "listChanged": false } },
                        "serverInfo": { "name": "deltaui-theme-studio", "version": env!("CARGO_PKG_VERSION") },
                        "instructions": INSTRUCTIONS,
                    }),
                )
            }
            "ping" => result(id, json!({})),
            "tools/list" => result(id, json!({ "tools": tools() })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self.call(name, &args) {
                    Ok(out) => result(id, json!({ "content": out.content, "isError": false })),
                    Err(e) if e.starts_with("unknown tool") => error(id, -32602, e),
                    Err(e) => result(
                        id,
                        json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
                    ),
                }
            }
            "resources/list" => result(id, json!({ "resources": [] })),
            "prompts/list" => result(id, json!({ "prompts": [] })),
            _ => error(id, -32601, format!("method not found: {method}")),
        })
    }

    /// Runs a tool.
    fn call(&mut self, name: &str, args: &Value) -> ToolResult {
        // Somebody else (the editor window) may have changed the file.
        if let Some(doc) = self.file.as_mut().and_then(ThemeFile::changed) {
            self.doc = doc;
        }
        let before = self.doc.clone();
        let out = match name {
            "get_theme" => self.get_theme(args),
            "set_theme" => self.set_theme(args),
            "reset_theme" => self.reset_theme(args),
            "generate_palette" => self.generate_palette(args),
            "preview" => self.preview(args),
            "check_contrast" => Ok(Output::text(audit::report(&self.doc.theme()))),
            "describe_parameters" => Ok(Output::text(describe())),
            "export_theme" => self.export_theme(args),
            "import_theme" => self.import_theme(args),
            "save_theme" => self.save_theme(args),
            other => return Err(format!("unknown tool `{other}`")),
        }?;
        if self.doc != before {
            self.persist()?;
        }
        Ok(out)
    }

    fn persist(&mut self) -> Result<(), String> {
        match &mut self.file {
            Some(file) => file.save(&self.doc),
            None => Ok(()),
        }
    }

    // --- MARK: Tools

    fn get_theme(&self, args: &Value) -> ToolResult {
        if args.get("resolved").and_then(Value::as_bool) == Some(true) {
            let t = self.doc.theme();
            Ok(Output::text(format!(
                "Every value of the finished theme, as a complete theme file:\n{}",
                t.to_json()
            )))
        } else {
            Ok(Output::text(self.doc.json()))
        }
    }

    fn set_theme(&mut self, args: &Value) -> ToolResult {
        let patch = args
            .get("patch")
            .ok_or("missing `patch`: a JSON object such as {\"colors\": {\"accent\": \"#10b981\"}, \"radius\": 4}")?;
        let patch = match patch {
            // Some clients send the object as a string.
            Value::String(s) => {
                serde_json::from_str(s).map_err(|e| format!("`patch` is not valid JSON: {e}"))?
            }
            other => other.clone(),
        };
        self.doc.patch(&patch)?;
        Ok(Output::text(format!(
            "Theme updated.\n{}\n{}",
            self.doc.json(),
            contrast_summary(&self.doc)
        )))
    }

    fn reset_theme(&mut self, args: &Value) -> ToolResult {
        let base = match args.get("base").and_then(Value::as_str) {
            Some(name) => base_by_name(name).ok_or_else(|| {
                format!("unknown base `{name}`; one of {}", base_names().join(", "))
            })?,
            None => self.doc.base(),
        };
        self.doc.reset(base);
        Ok(Output::text(format!(
            "Theme reset to the plain `{}` theme.",
            base_name(base)
        )))
    }

    fn generate_palette(&mut self, args: &Value) -> ToolResult {
        let color = |key: &str| -> Result<Option<deltaui::Color>, String> {
            match args.get(key).and_then(Value::as_str) {
                None => Ok(None),
                Some(s) => ColorSpec::parse(s)
                    .map(|c| Some(c.0))
                    .ok_or_else(|| format!("`{key}`: `{s}` is not a color (#rrggbb)")),
            }
        };
        let accent = color("accent")?.ok_or("missing `accent`, a color like #10b981")?;
        let dark = match args.get("mode").and_then(Value::as_str) {
            Some("dark") | None => true,
            Some("light") => false,
            Some(other) => return Err(format!("`mode` is `dark` or `light`, not `{other}`")),
        };
        let tint = color("neutral_tint")?;
        let patch = palette::generate(&Seeds { dark, accent, tint });
        let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(true);
        if apply {
            // A palette is a whole set of colors: the base follows the mode, and the colors
            // set before go.
            let base = if dark {
                BaseTheme::Dark
            } else {
                BaseTheme::Light
            };
            let mut next = ThemeDoc::new(base);
            // What is not a color stays (radius, shape, components, …).
            let mut keep = self.doc.spec().clone();
            if let Some(map) = keep.as_object_mut() {
                map.remove("colors");
                map.remove("base");
                map.remove("is_dark");
            }
            next.patch(&keep)?;
            next.patch(&patch)?;
            self.doc = next;
            Ok(Output::text(format!(
                "Palette applied ({} theme, accent {}).\n{}\n{}",
                if dark { "dark" } else { "light" },
                ColorSpec(accent).to_hex(),
                self.doc.json(),
                contrast_summary(&self.doc)
            )))
        } else {
            Ok(Output::text(
                serde_json::to_string_pretty(&patch).expect("JSON"),
            ))
        }
    }

    fn preview(&self, args: &Value) -> ToolResult {
        let scene = match args.get("scene").and_then(Value::as_str) {
            None => Scene::Overview,
            Some(name) => Scene::by_name(name).ok_or_else(|| {
                format!(
                    "unknown scene `{name}`; one of {}",
                    Scene::ALL.map(Scene::name).join(", ")
                )
            })?,
        };
        let dimension = |key: &str| -> Result<Option<u32>, String> {
            match args.get(key).and_then(Value::as_u64) {
                None => Ok(None),
                Some(v) if (100..=3000).contains(&v) => Ok(Some(v as u32)),
                Some(v) => Err(format!("`{key}` is {v}; it has to be 100 to 3000 px")),
            }
        };
        let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
        if !(0.5..=3.0).contains(&scale) {
            return Err("`scale` is 0.5 to 3".into());
        }
        // A theme to look at without changing the one being edited.
        let doc = match args.get("theme") {
            None | Some(Value::Null) => self.doc.clone(),
            Some(patch) => {
                let mut doc = self.doc.clone();
                doc.patch(patch)?;
                doc
            }
        };
        let options = Options {
            scene,
            width: dimension("width")?,
            height: dimension("height")?,
            scale,
            hover: args
                .get("hover")
                .and_then(Value::as_str)
                .map(str::to_string),
        };
        let image = preview::render(&doc.theme(), &options)?;
        let png = preview::png(&image);
        let mut note = format!(
            "Preview `{}`: {}×{} px",
            scene.name(),
            image.width(),
            image.height()
        );
        if let Some(path) = args.get("save_to").and_then(Value::as_str) {
            std::fs::write(path, &png).map_err(|e| format!("cannot write {path}: {e}"))?;
            note.push_str(&format!(", saved to {path}"));
        }
        Ok(Output::text(note).and_image(&png))
    }

    fn export_theme(&self, args: &Value) -> ToolResult {
        let theme = self.doc.theme();
        Ok(Output::text(
            match args.get("format").and_then(Value::as_str) {
                None | Some("json") => self.doc.json(),
                Some("json_complete") => theme.to_json(),
                Some("base64") => theme.to_base64(),
                Some("rust") => theme.to_rust(),
                Some(other) => {
                    return Err(format!(
                        "unknown format `{other}`; one of json, json_complete, base64, rust"
                    ));
                }
            },
        ))
    }

    fn import_theme(&mut self, args: &Value) -> ToolResult {
        if let Some(path) = args.get("path").and_then(Value::as_str) {
            // Opening a file: from now on the server works on it (saves to it, follows its
            // changes), like one started with that file.
            let mut file = ThemeFile::new(path);
            let doc = file
                .load()?
                .ok_or_else(|| format!("{path} does not exist (`save_theme` creates a file)"))?;
            self.doc = doc;
            self.file = Some(file);
            return Ok(Output::text(format!(
                "Opened {path}; changes are saved to it from now on.\n{}\n{}",
                self.doc.json(),
                contrast_summary(&self.doc)
            )));
        }
        let theme = args
            .get("theme")
            .ok_or("give `path` (a theme file) or `theme` (JSON, or base64 of it)")?;
        let text = match theme {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        // Not from a file: the theme replaces the current one, in the file being worked on.
        self.doc = ThemeDoc::parse(&text)?;
        Ok(Output::text(format!(
            "Theme loaded.\n{}\n{}",
            self.doc.json(),
            contrast_summary(&self.doc)
        )))
    }

    fn save_theme(&mut self, args: &Value) -> ToolResult {
        let path = args
            .get("path")
            .and_then(Value::as_str)
            .ok_or("missing `path`")?;
        // Creating the file: from now on the server works on it (the editor window can open
        // the same file and follows along).
        let mut file = ThemeFile::new(path);
        file.save(&self.doc)?;
        self.file = Some(file);
        Ok(Output::text(format!(
            "Saved to {path}; changes are saved to it from now on."
        )))
    }
}

fn base_names() -> Vec<&'static str> {
    BASES.iter().map(|b| base_name(*b)).collect()
}

fn contrast_summary(doc: &ThemeDoc) -> String {
    let failing: Vec<_> = audit::audit(&doc.theme())
        .into_iter()
        .filter(|p| !p.passes())
        .map(|p| format!("{} {:.1}:1", p.name, p.ratio))
        .collect();
    if failing.is_empty() {
        "Contrast: every checked pair reads well.".into()
    } else {
        format!(
            "Contrast, {} pair(s) too low (see `check_contrast`): {}",
            failing.len(),
            failing.join("; ")
        )
    }
}

fn result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: String) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

// --- MARK: Tool descriptions

fn tools() -> Value {
    let color = json!({ "type": "string", "description": "A color: #rgb, #rrggbb or #rrggbbaa." });
    let bases = base_names();
    let scenes: Vec<&str> = Scene::ALL.map(Scene::name).to_vec();
    json!([
        {
            "name": "get_theme",
            "description": "The theme being edited, as the sparse theme file (the base and only the values that differ from it). With `resolved: true`, every value of the finished theme.",
            "inputSchema": { "type": "object", "properties": {
                "resolved": { "type": "boolean", "description": "Return the complete theme with every value instead of the sparse file." }
            } }
        },
        {
            "name": "set_theme",
            "description": "Changes theme values with a JSON merge patch: objects merge key by key, `null` removes a key (the value follows the base again), anything else replaces. Example: {\"colors\": {\"accent\": \"#10b981\", \"accent_hover\": \"#34d399\"}, \"radius\": 2, \"shape\": {\"border_width\": 2}}. A wrong key or value is refused and names the key; nothing changes then. Returns the new file and a contrast summary. See `describe_parameters` for the keys.",
            "inputSchema": { "type": "object", "properties": {
                "patch": { "type": "object", "description": "The values to set; `null` removes one." }
            }, "required": ["patch"] }
        },
        {
            "name": "generate_palette",
            "description": "Makes the whole set of colors from an accent color and a mode: backgrounds, surfaces, controls, borders and text in even steps, the accent's hover and pressed shades, the text on it, the focus ring, and danger/success/warning. Replaces all colors (other values such as radius and component styles stay). The quickest start for a new theme; adjust single colors with `set_theme` afterwards.",
            "inputSchema": { "type": "object", "properties": {
                "accent": color,
                "mode": { "type": "string", "enum": ["dark", "light"], "description": "Default dark." },
                "neutral_tint": { "type": "string", "description": "A color whose hue tints the greys (a warm or cool look). Default: the accent's hue, very faint." },
                "apply": { "type": "boolean", "description": "false: only return the colors, do not change the theme. Default true." }
            }, "required": ["accent"] }
        },
        {
            "name": "preview",
            "description": "Renders the theme as an image: the same widgets in whatever theme, so two themes compare. Scenes: overview (a bit of everything), forms (inputs and controls), data (table, tabs, tree), overlays (a dialog above a page), palette (every color token with name and value). `hover` names a text on screen (e.g. \"Primary\") to show that widget hovered. `theme` is a merge patch applied for this preview only, to try a change without keeping it.",
            "inputSchema": { "type": "object", "properties": {
                "scene": { "type": "string", "enum": scenes, "description": "Default overview." },
                "width": { "type": "integer", "description": "Window width in px (100–3000); default depends on the scene." },
                "height": { "type": "integer", "description": "Window height in px (100–3000)." },
                "scale": { "type": "number", "description": "Device pixels per px (0.5–3), for a sharper image. Default 1." },
                "hover": { "type": "string", "description": "Text of a widget to hover." },
                "theme": { "type": "object", "description": "A merge patch for this preview only." },
                "save_to": { "type": "string", "description": "Also write the PNG to this path." }
            } }
        },
        {
            "name": "check_contrast",
            "description": "WCAG contrast of the pairs that matter (text on background, surface and controls, text on the accent, the focus ring, input borders, …), failures first. Text needs 4.5:1, controls and outlines 3:1.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "describe_parameters",
            "description": "Every key a theme file can set, what each color is for, and the current values of the colors.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "reset_theme",
            "description": "Throws away everything set and starts again from a base theme.",
            "inputSchema": { "type": "object", "properties": {
                "base": { "type": "string", "enum": bases, "description": "Default: the current base." }
            } }
        },
        {
            "name": "export_theme",
            "description": "The theme in a form to use: `json` (the sparse theme file, for Theme::from_json), `json_complete` (every value), `base64` (one line, for an environment variable and Theme::from_encoded), or `rust` (a Rust expression).",
            "inputSchema": { "type": "object", "properties": {
                "format": { "type": "string", "enum": ["json", "json_complete", "base64", "rust"], "description": "Default json." }
            } }
        },
        {
            "name": "import_theme",
            "description": "Opens a theme file (`path`, which has to exist): the theme is replaced by its content and every later change is saved to that file, and changes made to it elsewhere (the editor window) are picked up. Or replaces the theme with JSON or base64 given as `theme`, without changing which file is worked on.",
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string" },
                "theme": { "type": "string", "description": "Theme JSON, or base64 of it." }
            } }
        },
        {
            "name": "save_theme",
            "description": "Creates (or overwrites) a theme file at `path` with the current theme, and works on that file from now on: every later change is saved to it. Use it to start a new theme file when the server was started without one. Use an absolute path.",
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string" }
            }, "required": ["path"] }
        }
    ])
}

/// The keys of a theme file, for `describe_parameters`.
fn describe() -> String {
    let mut s = String::from(
        "A theme file is a JSON object. `base` picks the theme to start from; every other key is optional and \
         overrides it. Colors are \"#rrggbb\" or \"#rrggbbaa\".\n\n\
         base: dark | light | high_contrast_dark | high_contrast_light | cybercore\n\
         is_dark: bool, whether it is a dark theme (picks icons)\n\n\
         colors: (the current value in the theme being edited is shown later)\n",
    );
    for t in &tokens::COLORS {
        s.push_str(&format!("  {}: {}\n", t.name, t.doc));
    }
    s.push_str(
        "\nNumbers:\n\
         radius: corner radius of controls in px (6)\n\
         font_size: normal text size in px (15)\n\
         spacing: base unit for padding and gaps in px (4); controls scale with it\n\
         control_height: height of single-line controls at the default spacing (36)\n\
         font_family, mono_family: font names (must be installed or registered)\n\n\
         shape: { border_width, radius_small, radius_large, radius_pill, corners: { top_left, top_right, bottom_right, bottom_left } }\n\
         \x20 border_width in px (1); radii in px (small ≈ ⅔ radius, large ≈ 1½ radius, pill fully round);\n\
         \x20 corners are factors of the radius per corner (1 = all, 0 = square)\n\
         shadows: { small, medium, large, glow }, each { x, y, blur, color }\n\
         \x20 small: tooltips; medium: menus, dropdowns, toasts; large: dialogs; glow: active tab/nav indicator\n\
         scrim: color of the dimmed layer behind dialogs\n\
         terminal: { background, border, header, title, text, prompt, output, input_background } (colors)\n\
         scrollbar: { thumb, thumb_active (colors), width, margin, min_thumb, grab_zone, wheel_line, wheel_page (px) }\n\
         motion: { state, movement, presence }, each { ms, easing: linear | ease_in | ease_out | ease_in_out }; ms 0 = none\n\
         breakpoints: { compact, wide } widths in px where layouts change\n\n\
         components: a style for one widget, applied on top of the theme's colors. Widgets: button, checkbox, radio_button, \
         switch, dropdown, text_input, step_input, progress, slider, badge, scroll_bar, tab, tab_selected, tab_list, popup, \
         popup_item, popup_item_active, card, dialog, dialog_title. A style can hold:\n\
         \x20 background, color (text/icons), border_width, border_color, radius (number or [tl, tr, br, bl]),\n\
         \x20 shadow { x, y, blur, color }, accent_bar { width, color }, corner_marks { length, thickness, color }, opacity (0–1),\n\
         \x20 and the same again under hovered, focused, pressed, disabled.\n\
         \x20 Example: {\"components\": {\"button\": {\"border_width\": 1, \"border_color\": \"#10b981\", \"hovered\": {\"background\": \"#10b981\", \"color\": \"#000000\"}}}}\n\n\
         A widget that is listed under components gets exactly the style written there; unset keys follow the theme's colors.\n",
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(server: &mut Server, name: &str, args: Value) -> Value {
        let reply = server
            .handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": name, "arguments": args } }))
            .unwrap();
        reply["result"].clone()
    }

    #[test]
    fn initialize_answers_with_the_asked_version() {
        let mut s = Server::new(None).unwrap();
        let r = s
            .handle(&json!({ "jsonrpc": "2.0", "id": 7, "method": "initialize",
                "params": { "protocolVersion": "2025-03-26" } }))
            .unwrap();
        assert_eq!(r["id"], 7);
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        // A notification gets no answer.
        assert!(
            s.handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
                .is_none()
        );
    }

    #[test]
    fn tools_are_listed_with_schemas() {
        let mut s = Server::new(None).unwrap();
        let r = s
            .handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
            .unwrap();
        let tools = r["result"]["tools"].as_array().unwrap();
        assert!(tools.len() >= 8);
        for t in tools {
            assert!(t["name"].is_string() && t["description"].is_string());
            assert_eq!(t["inputSchema"]["type"], "object");
        }
    }

    #[test]
    fn setting_and_reading_back() {
        let mut s = Server::new(None).unwrap();
        let r = call(
            &mut s,
            "set_theme",
            json!({ "patch": { "colors": { "accent": "#10b981" }, "radius": 2 } }),
        );
        assert_eq!(r["isError"], false);
        assert_eq!(s.doc().theme().radius, 2.0);
        let r = call(
            &mut s,
            "set_theme",
            json!({ "patch": { "colors": { "acent": "#fff" } } }),
        );
        assert_eq!(r["isError"], true);
        assert!(r["content"][0]["text"].as_str().unwrap().contains("acent"));
        // The failed patch changed nothing.
        assert_eq!(s.doc().theme().radius, 2.0);
    }

    #[test]
    fn a_palette_replaces_the_colors_and_keeps_the_rest() {
        let mut s = Server::new(None).unwrap();
        call(
            &mut s,
            "set_theme",
            json!({ "patch": { "radius": 1, "colors": { "text": "#ff0000" } } }),
        );
        let r = call(
            &mut s,
            "generate_palette",
            json!({ "accent": "#6366f1", "mode": "light" }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let t = s.doc().theme();
        assert!(!t.is_dark);
        assert_eq!(t.radius, 1.0);
        assert_ne!(ColorSpec(t.text).to_hex(), "#ff0000");
    }

    #[test]
    fn a_preview_is_a_png() {
        let mut s = Server::new(None).unwrap();
        let r = call(
            &mut s,
            "preview",
            json!({ "scene": "palette", "width": 400, "height": 300 }),
        );
        assert_eq!(r["isError"], false, "{r}");
        let image = &r["content"][1];
        assert_eq!(image["type"], "image");
        assert_eq!(image["mimeType"], "image/png");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(image["data"].as_str().unwrap())
            .unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
        // A theme given for the preview alone does not stay.
        call(
            &mut s,
            "preview",
            json!({ "scene": "forms", "theme": { "radius": 14 } }),
        );
        assert_eq!(s.doc().theme().radius, 6.0);
    }

    #[test]
    fn a_file_can_be_created_and_opened_through_the_tools() {
        let dir = std::env::temp_dir().join(format!("theme-studio-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.json"), dir.join("b.json"));
        let _ = std::fs::remove_file(&a);
        std::fs::write(&b, r#"{ "base": "light", "radius": 2 }"#).unwrap();
        let mut s = Server::new(None).unwrap();
        // A file that does not exist cannot be opened.
        let r = call(
            &mut s,
            "import_theme",
            json!({ "path": a.to_str().unwrap() }),
        );
        assert_eq!(r["isError"], true);
        // Saving creates it and links it: the next change lands in the file.
        call(&mut s, "save_theme", json!({ "path": a.to_str().unwrap() }));
        call(&mut s, "set_theme", json!({ "patch": { "radius": 9 } }));
        assert!(
            std::fs::read_to_string(&a)
                .unwrap()
                .contains("\"radius\": 9")
        );
        // Opening another one switches to it.
        call(
            &mut s,
            "import_theme",
            json!({ "path": b.to_str().unwrap() }),
        );
        assert!(!s.doc().theme().is_dark);
        call(&mut s, "set_theme", json!({ "patch": { "radius": 5 } }));
        assert!(
            std::fs::read_to_string(&b)
                .unwrap()
                .contains("\"radius\": 5")
        );
        assert!(
            std::fs::read_to_string(&a)
                .unwrap()
                .contains("\"radius\": 9")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_is_kept_in_step_both_ways() {
        let dir = std::env::temp_dir().join(format!("theme-studio-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("theme.json");
        let _ = std::fs::remove_file(&path);
        let mut s = Server::new(Some(path.clone())).unwrap();
        call(&mut s, "set_theme", json!({ "patch": { "radius": 3 } }));
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["radius"], 3);
        // Somebody else edits the file (the window): the server sees it on the next call.
        std::fs::write(&path, r#"{ "base": "light", "radius": 9 }"#).unwrap();
        let r = call(&mut s, "get_theme", json!({}));
        assert!(
            r["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("\"radius\": 9"),
            "{r}"
        );
        assert!(!s.doc().theme().is_dark);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
