//! The desktop's appearance settings on Linux, from the XDG settings portal
//! (`org.freedesktop.portal.Settings`): dark or light, the accent color, high contrast, reduced
//! motion and the text scale. Read once at start and followed while the app runs (MIS-07).
//!
//! The portal's own `org.freedesktop.appearance` keys win; GNOME's `org.gnome.desktop.interface`
//! fills in what they don't say (most portal backends pass it through). Without a portal (no
//! session bus, a minimal window manager) nothing is reported and the app keeps its theme.

use std::collections::HashMap;
use std::sync::Once;

use peniko::Color;
use zbus::zvariant::{OwnedValue, Value};

const APPEARANCE: &str = "org.freedesktop.appearance";
const GNOME: &str = "org.gnome.desktop.interface";

/// One setting as the app sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Setting {
    Dark(bool),
    Accent(Option<Color>),
    HighContrast(bool),
    ReducedMotion(bool),
    TextScale(f64),
}

/// What the portal said so far, by namespace and key.
#[derive(Default)]
struct Raw(HashMap<(String, String), OwnedValue>);

impl Raw {
    /// The value of a key, out of any variants around it (the portal's older `Read` wraps
    /// values twice).
    fn get(&self, namespace: &str, key: &str) -> Option<&Value<'static>> {
        let mut v: &Value<'static> = self.0.get(&(namespace.to_string(), key.to_string()))?;
        while let Value::Value(inner) = v {
            v = inner;
        }
        Some(v)
    }

    fn u32(&self, namespace: &str, key: &str) -> Option<u32> {
        match self.get(namespace, key)? {
            Value::U32(v) => Some(*v),
            _ => None,
        }
    }

    fn string(&self, namespace: &str, key: &str) -> Option<String> {
        match self.get(namespace, key)? {
            Value::Str(s) => Some(s.to_string()),
            _ => None,
        }
    }

    fn bool(&self, namespace: &str, key: &str) -> Option<bool> {
        match self.get(namespace, key)? {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn f64(&self, namespace: &str, key: &str) -> Option<f64> {
        match self.get(namespace, key)? {
            Value::F64(v) => Some(*v),
            _ => None,
        }
    }

    /// The settings these values add up to.
    fn settings(&self) -> Vec<Setting> {
        let mut out = Vec::new();
        // color-scheme: 1 dark, 2 light, 0 no preference (then GNOME's word, if any).
        let dark = match self.u32(APPEARANCE, "color-scheme") {
            Some(1) => Some(true),
            Some(2) => Some(false),
            _ => self
                .string(GNOME, "color-scheme")
                .map(|s| s == "prefer-dark"),
        };
        out.extend(dark.map(Setting::Dark));
        out.push(Setting::Accent(self.accent()));
        out.extend(
            self.u32(APPEARANCE, "contrast")
                .map(|c| Setting::HighContrast(c == 1)),
        );
        let reduced = match self.u32(APPEARANCE, "reduced-motion") {
            Some(r) => Some(r == 1),
            None => self.bool(GNOME, "enable-animations").map(|on| !on),
        };
        out.extend(reduced.map(Setting::ReducedMotion));
        out.extend(
            self.f64(GNOME, "text-scaling-factor")
                .filter(|s| s.is_finite() && *s > 0.0)
                .map(Setting::TextScale),
        );
        out
    }

    /// The accent: the portal's RGB triple (each in 0..=1; anything else means none), else
    /// GNOME's named accent.
    fn accent(&self) -> Option<Color> {
        if let Some(Value::Structure(s)) = self.get(APPEARANCE, "accent-color") {
            let rgb: Vec<f64> = s
                .fields()
                .iter()
                .filter_map(|f| match f {
                    Value::F64(v) => Some(*v),
                    _ => None,
                })
                .collect();
            if let [r, g, b] = rgb[..]
                && [r, g, b].iter().all(|c| (0.0..=1.0).contains(c))
            {
                return Some(Color::new([r as f32, g as f32, b as f32, 1.0]));
            }
        }
        gnome_accent(&self.string(GNOME, "accent-color")?)
    }
}

/// GNOME's named accent colors (libadwaita's values).
fn gnome_accent(name: &str) -> Option<Color> {
    let hex = match name {
        "blue" => 0x3584e4,
        "teal" => 0x2190a4,
        "green" => 0x3a944a,
        "yellow" => 0xc88800,
        "orange" => 0xed5b00,
        "red" => 0xe62d42,
        "pink" => 0xd56199,
        "purple" => 0x9141ac,
        "slate" => 0x6f8396,
        _ => return None,
    };
    Some(crate::hex(hex))
}

/// Starts following the portal (once per process). Reports arrive on the UI thread.
pub(crate) fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let (tx, mut rx) = deltaui_reactive::ui_channel::<Vec<Setting>>();
        let spawned = std::thread::Builder::new()
            .name("deltaui-portal".into())
            .spawn(move || {
                if let Err(e) = follow(&tx) {
                    tracing::debug!("settings portal: {e}");
                }
            });
        if spawned.is_err() {
            return;
        }
        deltaui_reactive::spawn_detached(async move {
            let mut last: Vec<Setting> = Vec::new();
            while let Some(settings) = rx.recv().await {
                for s in &settings {
                    if !last.contains(s) {
                        apply(*s);
                    }
                }
                last = settings;
            }
        });
    });
}

fn apply(setting: Setting) {
    match setting {
        Setting::Dark(dark) => crate::system::report_dark(dark),
        Setting::Accent(accent) => crate::system::report_accent(accent),
        Setting::HighContrast(on) => crate::system::report_high_contrast(on),
        Setting::ReducedMotion(on) => {
            // The environment variable (tests, screenshots) wins over the desktop.
            if std::env::var_os("DELTAUI_REDUCED_MOTION").is_none() {
                crate::motion::report_reduced_motion(on);
            }
        }
        Setting::TextScale(scale) => crate::system::report_font_scale(scale),
    }
}

fn read_all(proxy: &zbus::blocking::Proxy<'_>) -> zbus::Result<Raw> {
    let all: HashMap<String, HashMap<String, OwnedValue>> =
        proxy.call("ReadAll", &(vec![APPEARANCE, GNOME],))?;
    let mut raw = Raw::default();
    for (namespace, values) in all {
        for (key, value) in values {
            raw.0.insert((namespace.clone(), key), value);
        }
    }
    Ok(raw)
}

/// Reads all settings, then follows their changes until the bus goes away.
fn follow(tx: &deltaui_reactive::UiSender<Vec<Setting>>) -> zbus::Result<()> {
    let conn = zbus::blocking::Connection::session()?;
    let proxy = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )?;
    // Subscribed before reading, so no change falls between the two.
    let changes = proxy.receive_signal("SettingChanged")?;
    let mut raw = read_all(&proxy)?;
    if tx.send(raw.settings()).is_err() {
        return Ok(());
    }
    for message in changes {
        let Ok((namespace, key, value)) =
            message.body().deserialize::<(String, String, OwnedValue)>()
        else {
            continue;
        };
        if namespace != APPEARANCE && namespace != GNOME {
            continue;
        }
        raw.0.insert((namespace, key), value);
        if tx.send(raw.settings()).is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(entries: &[(&str, &str, Value<'static>)]) -> Raw {
        let mut r = Raw::default();
        for (ns, key, v) in entries {
            r.0.insert(
                (ns.to_string(), key.to_string()),
                OwnedValue::try_from(v.clone()).unwrap(),
            );
        }
        r
    }

    /// Against the session's real portal: `cargo test -p deltaui --lib portal -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore = "needs a session bus with the settings portal"]
    fn reads_the_real_portal() {
        let conn = zbus::blocking::Connection::session().unwrap();
        let proxy = zbus::blocking::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )
        .unwrap();
        let settings = read_all(&proxy).unwrap().settings();
        println!("{settings:?}");
        assert!(settings.iter().any(|s| matches!(s, Setting::Dark(_))));
    }

    #[test]
    fn the_portal_wins_and_gnome_fills_in() {
        let r = raw(&[
            (APPEARANCE, "color-scheme", Value::U32(2)),
            (GNOME, "color-scheme", Value::from("prefer-dark")),
            (GNOME, "enable-animations", Value::Bool(false)),
            (GNOME, "accent-color", Value::from("green")),
            (GNOME, "text-scaling-factor", Value::F64(1.25)),
            (APPEARANCE, "contrast", Value::U32(1)),
        ]);
        let s = r.settings();
        assert!(s.contains(&Setting::Dark(false)), "{s:?}");
        assert!(s.contains(&Setting::ReducedMotion(true)));
        assert!(s.contains(&Setting::HighContrast(true)));
        assert!(s.contains(&Setting::TextScale(1.25)));
        assert!(s.contains(&Setting::Accent(Some(crate::hex(0x3a944a)))));
    }

    #[test]
    fn no_preference_falls_back_and_an_out_of_range_accent_is_none() {
        let r = raw(&[
            (APPEARANCE, "color-scheme", Value::U32(0)),
            (GNOME, "color-scheme", Value::from("prefer-dark")),
            (
                APPEARANCE,
                "accent-color",
                Value::from((-1.0f64, -1.0f64, -1.0f64)),
            ),
            (APPEARANCE, "reduced-motion", Value::U32(0)),
            (GNOME, "enable-animations", Value::Bool(false)),
        ]);
        let s = r.settings();
        assert!(s.contains(&Setting::Dark(true)));
        assert!(s.contains(&Setting::Accent(None)));
        assert!(
            s.contains(&Setting::ReducedMotion(false)),
            "the portal key wins"
        );
        let r = raw(&[(
            APPEARANCE,
            "accent-color",
            Value::from((1.0f64, 0.5f64, 0.0f64)),
        )]);
        assert_eq!(r.accent(), Some(Color::new([1.0, 0.5, 0.0, 1.0])));
    }
}
