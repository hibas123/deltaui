// Copyright 2026 the Imaging Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::Error;
use crate::glyph_cache::FastBuildHasher;
use peniko::{ImageBrush, ImageData};
use std::collections::HashMap;
use vello_common::paint::{Image as VelloImage, ImageId, ImageSource};

/// PATCH (deltaui): the registry is a hash map keyed by the image's identity (the identity of its
/// data blob) instead of a list searched linearly by a hash of its pixels. The glyph cache
/// resolves an image for every glyph it draws, thousands of times per frame.
#[derive(Debug)]
pub(crate) struct HybridImageRegistry {
    live: HashMap<ImageKey, RegisteredImage, FastBuildHasher>,
    bytes_used: usize,
    max_bytes: usize,
    /// Counts uses, to evict the least recently used images first.
    clock: u64,
}

impl Default for HybridImageRegistry {
    fn default() -> Self {
        Self::new(64 * 1024 * 1024)
    }
}

impl HybridImageRegistry {
    pub(crate) fn new(max_bytes: usize) -> Self {
        Self {
            live: HashMap::default(),
            bytes_used: 0,
            max_bytes,
            clock: 0,
        }
    }

    pub(crate) fn begin_upload_session<'a>(
        &'a mut self,
        renderer: &'a mut vello_hybrid::Renderer,
        device: &'a wgpu::Device,
        queue: &'a wgpu::Queue,
        mut encoder: wgpu::CommandEncoder,
    ) -> HybridImageUploadSession<'a> {
        // We evict excess images at the start of the session,
        // as opposed to keeping a strict limit during resolving.
        // This is because our current goal is to avoid the AtlasLimitReached crash,
        // and the exact memory usage isn't as important. While doing it at resolve time
        // can lead to situations where we evict something from the same session,
        // which would mean dangling image references in draw calls.
        self.evict_to_budget(renderer, device, queue, &mut encoder);

        HybridImageUploadSession {
            registry: self,
            renderer,
            device,
            queue,
            encoder: Some(encoder),
            pending: HashMap::default(),
        }
    }

    fn evict_to_budget(
        &mut self,
        renderer: &mut vello_hybrid::Renderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        if self.bytes_used <= self.max_bytes {
            return;
        }
        let mut by_age: Vec<(u64, ImageKey)> = self
            .live
            .iter()
            .map(|(key, image)| (image.last_used, *key))
            .collect();
        by_age.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in by_age {
            if self.bytes_used <= self.max_bytes {
                break;
            }
            if let Some(oldest) = self.live.remove(&key) {
                self.bytes_used = self.bytes_used.saturating_sub(oldest.bytes);
                renderer.destroy_image(device, queue, encoder, oldest.id);
            }
        }
    }

    pub(crate) fn clear(
        &mut self,
        renderer: &mut vello_hybrid::Renderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        for (_, image) in self.live.drain() {
            renderer.destroy_image(device, queue, encoder, image.id);
        }
        self.bytes_used = 0;
    }
}

pub(crate) struct HybridImageUploadSession<'a> {
    registry: &'a mut HybridImageRegistry,
    renderer: &'a mut vello_hybrid::Renderer,
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    encoder: Option<wgpu::CommandEncoder>,
    pending: HashMap<ImageKey, RegisteredImage, FastBuildHasher>,
}

impl HybridImageUploadSession<'_> {
    pub(crate) fn resolve_image_brush(&mut self, brush: &ImageBrush) -> Result<VelloImage, Error> {
        let key = ImageKey::derive(&brush.image);
        let image = if let Some(image) = self.pending.get(&key).copied() {
            image
        } else if let Some(image) = self.registry.live.get_mut(&key) {
            self.registry.clock += 1;
            image.last_used = self.registry.clock;
            *image
        } else {
            let image_source = ImageSource::from_peniko_image_data(&brush.image);
            let ImageSource::Pixmap(pixmap) = image_source else {
                return Err(Error::Internal(
                    "peniko image conversion did not produce a pixmap",
                ));
            };
            let id = self.renderer.upload_image(
                self.device,
                self.queue,
                self.encoder
                    .as_mut()
                    .expect("hybrid image upload session should own an encoder"),
                &pixmap,
            );
            self.registry.clock += 1;
            let image = RegisteredImage {
                id,
                may_have_opacities: pixmap.may_have_opacities(),
                bytes: brush
                    .image
                    .format
                    .size_in_bytes(brush.image.width, brush.image.height)
                    .unwrap_or_else(|| brush.image.data.data().len()),
                last_used: self.registry.clock,
            };
            self.pending.insert(key, image);
            image
        };

        Ok(VelloImage {
            image: ImageSource::opaque_id_with_opacity_hint(image.id, image.may_have_opacities),
            sampler: brush.sampler,
        })
    }

    pub(crate) fn finish(&mut self, success: bool) {
        if success {
            for (key, image) in self.pending.drain() {
                self.registry.bytes_used = self.registry.bytes_used.saturating_add(image.bytes);
                self.registry.live.insert(key, image);
            }
        } else {
            for (_, image) in self.pending.drain() {
                self.renderer.destroy_image(
                    self.device,
                    self.queue,
                    self.encoder
                        .as_mut()
                        .expect("hybrid image upload session should own an encoder"),
                    image.id,
                );
            }
        }

        if let Some(encoder) = self.encoder.take() {
            self.queue.submit([encoder.finish()]);
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct RegisteredImage {
    id: ImageId,
    may_have_opacities: bool,
    bytes: usize,
    last_used: u64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct ImageKey {
    format: core::mem::Discriminant<peniko::ImageFormat>,
    alpha_type: core::mem::Discriminant<peniko::ImageAlphaType>,
    width: u32,
    height: u32,
    /// PATCH (deltaui): identity of the data blob (clones share it), not a hash of the pixels.
    blob: u64,
}

impl ImageKey {
    fn derive(image: &ImageData) -> Self {
        Self {
            format: core::mem::discriminant(&image.format),
            alpha_type: core::mem::discriminant(&image.alpha_type),
            width: image.width,
            height: image.height,
            blob: image.data.id(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ImageKey;
    use peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};
    use std::sync::Arc;

    fn image(bytes: [u8; 16]) -> ImageData {
        ImageData {
            data: Blob::new(Arc::new(bytes)),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: 2,
            height: 2,
        }
    }

    #[test]
    fn image_key_is_the_identity_of_the_data() {
        let a = image([1, 2, 3, 4, 9, 8, 7, 6, 5, 4, 3, 2, 10, 11, 12, 13]);
        // A clone shares the blob; a new image with the same pixels is a different image.
        assert_eq!(ImageKey::derive(&a), ImageKey::derive(&a.clone()));
        let b = image([1, 2, 3, 4, 9, 8, 7, 6, 5, 4, 3, 2, 10, 11, 12, 13]);
        assert_ne!(ImageKey::derive(&a), ImageKey::derive(&b));
    }

    #[test]
    fn image_key_distinguishes_metadata_changes() {
        let a = image([1, 2, 3, 4, 9, 8, 7, 6, 5, 4, 3, 2, 10, 11, 12, 13]);
        let mut b = a.clone();
        b.alpha_type = ImageAlphaType::AlphaPremultiplied;
        assert_ne!(ImageKey::derive(&a), ImageKey::derive(&b));

        let mut c = a.clone();
        c.format = ImageFormat::Bgra8;
        assert_ne!(ImageKey::derive(&a), ImageKey::derive(&c));
    }
}
