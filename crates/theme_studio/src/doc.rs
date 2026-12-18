//! The theme being edited, as the data a theme file holds.
//!
//! A [`ThemeDoc`] keeps the *sparse* spec (a base theme plus only the values that differ), as a
//! JSON object, and checks every change against [`ThemeSpec`], so a typo in a key or a value
//! that is not a color is refused with a message that names it. The editor window and the MCP
//! server both change it through [`ThemeDoc::patch`], a JSON merge patch (RFC 7386).

use std::path::{Path, PathBuf};

use base64::Engine as _;
use deltaui::Theme;
use deltaui::theme_serde::{BaseTheme, ColorSpec, ThemeSpec};
use serde_json::{Map, Value, json};

/// A theme that is being edited.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeDoc {
    spec: Value,
}

impl Default for ThemeDoc {
    fn default() -> Self {
        Self::new(BaseTheme::Dark)
    }
}

/// The name of a base theme in a file.
pub fn base_name(base: BaseTheme) -> &'static str {
    match base {
        BaseTheme::Dark => "dark",
        BaseTheme::Light => "light",
        BaseTheme::HighContrastDark => "high_contrast_dark",
        BaseTheme::HighContrastLight => "high_contrast_light",
        BaseTheme::Cybercore => "cybercore",
    }
}

/// All base themes, with the name a file uses.
pub const BASES: [BaseTheme; 5] = [
    BaseTheme::Dark,
    BaseTheme::Light,
    BaseTheme::HighContrastDark,
    BaseTheme::HighContrastLight,
    BaseTheme::Cybercore,
];

/// The base theme a name stands for.
pub fn base_by_name(name: &str) -> Option<BaseTheme> {
    BASES.into_iter().find(|b| base_name(*b) == name)
}

impl ThemeDoc {
    /// A theme with nothing set, on top of `base`.
    pub fn new(base: BaseTheme) -> Self {
        Self {
            spec: json!({ "base": base_name(base) }),
        }
    }

    /// Reads a doc from theme JSON (a partial overlay, see `ThemeSpec`) or from base64 of it.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let json = if text.starts_with('{') {
            text.to_string()
        } else {
            let compact: String = text.split_whitespace().collect();
            let bytes = [
                base64::engine::general_purpose::STANDARD,
                base64::engine::general_purpose::STANDARD_NO_PAD,
                base64::engine::general_purpose::URL_SAFE,
                base64::engine::general_purpose::URL_SAFE_NO_PAD,
            ]
            .iter()
            .find_map(|e| e.decode(&compact).ok())
            .ok_or("not JSON (it does not start with `{`) and not base64")?;
            String::from_utf8(bytes).map_err(|_| "the base64 is not text")?
        };
        let spec: Value = serde_json::from_str(&json).map_err(|e| format!("invalid JSON: {e}"))?;
        Self::from_value(spec)
    }

    /// A doc from a JSON value that has to be a valid theme spec.
    pub fn from_value(mut spec: Value) -> Result<Self, String> {
        if !spec.is_object() {
            return Err("a theme is a JSON object".into());
        }
        prune(&mut spec);
        check(&spec)?;
        Ok(Self { spec })
    }

    /// The sparse spec: what a theme file holds.
    pub fn spec(&self) -> &Value {
        &self.spec
    }

    /// The spec as pretty JSON.
    pub fn json(&self) -> String {
        serde_json::to_string_pretty(&self.spec).expect("JSON serializes")
    }

    /// The base theme.
    pub fn base(&self) -> BaseTheme {
        self.spec
            .get("base")
            .and_then(Value::as_str)
            .and_then(base_by_name)
            .unwrap_or_default()
    }

    /// The finished theme.
    pub fn theme(&self) -> Theme {
        serde_json::from_value::<ThemeSpec>(self.spec.clone())
            .expect("a doc always holds a valid spec")
            .build()
    }

    /// Applies a JSON merge patch (RFC 7386): objects merge key by key, `null` removes a key
    /// (the value falls back to the base), everything else replaces. Nothing changes when the
    /// result is not a valid theme; the error names the key.
    pub fn patch(&mut self, patch: &Value) -> Result<(), String> {
        if !patch.is_object() {
            return Err(
                "a patch is a JSON object, like {\"colors\": {\"accent\": \"#10b981\"}}".into(),
            );
        }
        let mut next = self.spec.clone();
        merge(&mut next, patch);
        prune(&mut next);
        check(&next)?;
        self.spec = next;
        Ok(())
    }

    /// Sets the color token `name` (`accent`, `border_hover`, …).
    pub fn set_color(&mut self, name: &str, color: deltaui::Color) {
        let hex = ColorSpec(color).to_hex();
        self.patch(&json!({ "colors": { name: hex } }))
            .expect("a color token is valid");
    }

    /// Sets a top-level number (`radius`, `font_size`, …) or removes it with `None`.
    pub fn set_number(&mut self, key: &str, value: Option<f64>) {
        let v = value.map_or(Value::Null, |v| json!(v));
        let _ = self.patch(&json!({ key: v }));
    }

    /// Whether the doc sets the color token `name` itself (otherwise it follows the base).
    pub fn sets_color(&self, name: &str) -> bool {
        self.spec
            .get("colors")
            .and_then(|c| c.get(name))
            .is_some_and(|v| !v.is_null())
    }

    /// Removes everything the doc sets and starts again from `base`.
    pub fn reset(&mut self, base: BaseTheme) {
        *self = Self::new(base);
    }

    /// Changes the base theme and keeps what the doc sets on top of it.
    pub fn set_base(&mut self, base: BaseTheme) {
        let _ = self.patch(&json!({ "base": base_name(base) }));
    }
}

/// `target` with `patch` merged in (RFC 7386).
fn merge(target: &mut Value, patch: &Value) {
    let Value::Object(patch) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let Value::Object(map) = target else { return };
    for (key, value) in patch {
        if value.is_null() {
            map.shift_remove(key);
        } else if value.is_object() {
            merge(map.entry(key.clone()).or_insert(Value::Null), value);
        } else {
            map.insert(key.clone(), value.clone());
        }
    }
}

/// Removes objects that became empty, so a theme file holds only what is set.
fn prune(v: &mut Value) {
    if let Value::Object(map) = v {
        for child in map.values_mut() {
            prune(child);
        }
        map.retain(|_, c| !matches!(c, Value::Object(m) if m.is_empty()));
    }
}

fn check(spec: &Value) -> Result<(), String> {
    serde_json::from_value::<ThemeSpec>(spec.clone())
        .map(drop)
        .map_err(|e| e.to_string())
}

// --- MARK: Files

/// A theme file on disk that the doc is kept in step with: the editor window and the MCP
/// server can both work on it, and each sees the other's changes.
#[derive(Debug)]
pub struct ThemeFile {
    path: PathBuf,
    /// The text we last wrote or read.
    known: Option<String>,
}

impl ThemeFile {
    /// A file at `path`; it does not have to exist yet.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            known: None,
        }
    }

    /// The path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the file. `Ok(None)` if it does not exist.
    pub fn load(&mut self) -> Result<Option<ThemeDoc>, String> {
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return Ok(None);
        };
        let doc = ThemeDoc::parse(&text).map_err(|e| format!("{}: {e}", self.path.display()))?;
        self.known = Some(text);
        Ok(Some(doc))
    }

    /// Reads the file if somebody else changed it since we last read or wrote it. A file that
    /// is half written or invalid is ignored until it is valid. (The text is compared, not the
    /// modification time, which can be the same for two writes a few milliseconds apart.)
    pub fn changed(&mut self) -> Option<ThemeDoc> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        if self.known.as_ref() == Some(&text) {
            return None;
        }
        let doc = ThemeDoc::parse(&text).ok()?;
        self.known = Some(text);
        Some(doc)
    }

    /// Writes the doc (nothing if the file already holds it).
    pub fn save(&mut self, doc: &ThemeDoc) -> Result<(), String> {
        let mut text = doc.json();
        text.push('\n');
        if self.known.as_ref() == Some(&text) {
            return Ok(());
        }
        std::fs::write(&self.path, &text)
            .map_err(|e| format!("cannot write {}: {e}", self.path.display()))?;
        self.known = Some(text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_merges_and_null_removes() {
        let mut doc = ThemeDoc::new(BaseTheme::Dark);
        doc.patch(&json!({ "colors": { "accent": "#10b981" }, "radius": 2 }))
            .unwrap();
        doc.patch(&json!({ "colors": { "text": "#fff" } })).unwrap();
        assert_eq!(doc.theme().radius, 2.0);
        assert!(doc.sets_color("accent") && doc.sets_color("text"));
        doc.patch(&json!({ "colors": { "accent": null, "text": null }, "radius": null }))
            .unwrap();
        // Nothing left: the colors object is gone, not empty.
        assert_eq!(doc.spec(), &json!({ "base": "dark" }));
        assert_eq!(doc.theme(), Theme::dark());
    }

    #[test]
    fn a_bad_patch_changes_nothing_and_names_the_key() {
        let mut doc = ThemeDoc::new(BaseTheme::Light);
        let before = doc.clone();
        let e = doc
            .patch(&json!({ "colors": { "acent": "#10b981" } }))
            .unwrap_err();
        assert!(e.contains("acent"), "{e}");
        let e = doc
            .patch(&json!({ "colors": { "accent": "green" } }))
            .unwrap_err();
        assert!(e.contains("green"), "{e}");
        assert_eq!(doc, before);
    }

    #[test]
    fn base64_and_json_read_alike() {
        let theme = Theme::dark().with_accent(deltaui::rgb(220, 38, 38));
        let a = ThemeDoc::parse(&theme.to_json()).unwrap();
        let b = ThemeDoc::parse(&theme.to_base64()).unwrap();
        assert_eq!(a, b);
        // Compared as files: the hex of a color has 8 bits per channel.
        assert_eq!(a.theme().to_json(), theme.to_json());
    }
}
