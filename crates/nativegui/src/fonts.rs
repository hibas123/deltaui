//! Font registration that also makes fonts usable as glyph fallback.

use std::sync::Arc;

use masonry::app::RenderRoot;
use masonry::parley::fontique::{FallbackKey, Script};
use masonry::peniko::Blob;

/// Scripts for which registered fonts are added to the fallback chain. `Zyyy` (common)
/// covers symbols, arrows, punctuation and emoji.
const SCRIPTS: &[[u8; 4]] = &[
    *b"Zyyy", *b"Zinh", *b"Latn", *b"Grek", *b"Cyrl", *b"Arab", *b"Hebr", *b"Deva", *b"Thai",
    *b"Hani", *b"Hira", *b"Kana", *b"Hang",
];

thread_local! {
    /// Every font registered so far (also used for text inside SVGs).
    static REGISTERED: std::cell::RefCell<Vec<&'static [u8]>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The fonts registered with [`register_font`], oldest first.
pub(crate) fn registered_fonts() -> Vec<&'static [u8]> {
    REGISTERED.with(|r| r.borrow().clone())
}

/// Registers `data` with the root's font collection and appends its families to the
/// fallback chains, so text in any font can use it for glyphs it lacks.
pub(crate) fn register_font(root: &mut RenderRoot, data: &'static [u8]) {
    REGISTERED.with(|r| {
        let mut r = r.borrow_mut();
        if !r.iter().any(|d| std::ptr::eq(*d, data)) {
            r.push(data);
        }
    });
    let families: Vec<_> = root
        .register_fonts(Blob::new(Arc::new(data)))
        .into_iter()
        .map(|(family, _)| family)
        .collect();
    let root_id = root.get_layer_root(0).id();
    root.edit_widget(root_id, |mut widget| {
        let (fonts, _) = widget.ctx.text_contexts();
        for script in SCRIPTS {
            fonts.collection.append_fallbacks(
                FallbackKey::new(Script::from_bytes(*script), None),
                families.iter().copied(),
            );
        }
    });
    // Registering an empty blob re-runs the "fonts changed" pass, so text that was laid
    // out before the fallbacks existed is shaped again.
    root.register_fonts(Blob::new(Arc::new(Vec::<u8>::new())));
}
