# Patches to imaging_vello_hybrid 0.0.1

- `src/lib.rs`: `VelloHybridRenderer::render_source_into_texture` keeps the native `vello_hybrid::Scene`
  after a frame (`spare_scene`) and `encode_source` resets and reuses it when the size is the same.
  Before, every frame created a new scene: its wide tiles (one per 256x4 px of the target) were allocated
  and freed again (16% of the render thread on a phone), and the glyph outline and hinting caches the
  scene owns were thrown away, so every glyph was outlined and hinted again each frame.
