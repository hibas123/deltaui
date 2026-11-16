//! Audit: expected NOT to compile (API-03). `cargo check --bin style_then_builder`
use deltaui::prelude::*;
fn main() {
    let v = signal(0.5);
    let _a = slider(v, 0.0..=1.0).step(0.1).style(|s| s.width(200.0)); // fine
    let _b = slider(v, 0.0..=1.0).style(|s| s.width(200.0)).step(0.1); // error
    let _c = row((text("a"),)).style(|s| s.padding(4.0)).gap(2.0); // error
    let _d = text("a").style(|s| s.padding(4.0)).bold(); // fine: forwarded
}
