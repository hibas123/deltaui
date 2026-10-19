# Patches to imaging_vello_hybrid 0.0.1

- `src/lib.rs`: `VelloHybridRenderer::render_source_into_texture` keeps the native `vello_hybrid::Scene`
  after a frame (`spare_scene`) and `encode_source` resets and reuses it when the size is the same.
  Before, every frame created a new scene: its wide tiles (one per 256x4 px of the target) were allocated
  and freed again (16% of the render thread on a phone), and the glyph outline and hinting caches the
  scene owns were thrown away, so every glyph was outlined and hinted again each frame.
- `src/glyph_cache.rs`, `src/scene_sink.rs` (`draw_glyph_run_cached`): a cache of rasterized glyphs. Text is
  filled glyph by glyph; Hybrid flattens every outline and generates its strips on the CPU each frame (half of the
  CPU time of a scrolling text list on a phone). Each glyph is now rasterized once with `vello_cpu` (same hinting)
  into a coverage image, keyed by font, glyph, device size and a quarter-pixel horizontal position, and drawn as
  an image rectangle tinted with the text color (`TintMode::AlphaMask`). Glyphs sit on whole device pixels
  vertically. Runs with strokes, gradient brushes, per-glyph transforms, rotation or huge glyphs (> 160 px) take
  the outline path as before. `DELTAUI_GLYPH_CACHE=off` switches the cache off. Test:
  `cached_glyphs_match_outline_glyphs` (mean difference 0.4 of 255).
- `src/image_registry.rs`: images are looked up in a hash map by the identity of their data blob (clones share
  it) instead of a linear search by a hash of the pixels: the glyph cache resolves an image for every glyph it
  draws. Least recently used images are evicted first. Two images with equal pixels but separate blobs are
  uploaded twice.

