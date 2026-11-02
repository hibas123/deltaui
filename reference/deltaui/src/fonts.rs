//! Font registration that also makes fonts usable as glyph fallback.

use std::sync::Arc;

use masonry::app::RenderRoot;
use masonry::parley::fontique::{FallbackKey, GenericFamily, Script};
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

/// Fonts (by address) that were registered as *the* monospace font.
static MONOSPACE: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

/// Marks `data` as a monospace font: when it is registered, it also becomes the first family of
/// the generic `monospace`, which `Span::code()` and `rich_text` code blocks ask for.
pub(crate) fn mark_monospace(data: &'static [u8]) {
    let mut marked = MONOSPACE.lock().unwrap();
    let key = data.as_ptr() as usize;
    if !marked.contains(&key) {
        marked.push(key);
    }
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
    let mono = MONOSPACE
        .lock()
        .unwrap()
        .contains(&(data.as_ptr() as usize));
    let root_id = root.get_layer_root(0).id();
    root.edit_widget(root_id, |mut widget| {
        let (fonts, _) = widget.ctx.text_contexts();
        if mono {
            // Ahead of the system's monospace fonts, so the same font shows everywhere.
            let rest: Vec<_> = fonts
                .collection
                .generic_families(GenericFamily::Monospace)
                .filter(|f| !families.contains(f))
                .collect();
            fonts.collection.set_generic_families(
                GenericFamily::Monospace,
                families.iter().copied().chain(rest),
            );
        }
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
