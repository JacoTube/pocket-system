//! CPU-side mipmap generation for loaded textures.
//!
//! Bevy 0.20 does not automatically generate mip chains for PNG/JPEG images.
//! This module provides a plugin that queues images for mipmap generation,
//! processes them on background threads via `AsyncComputeTaskPool`, and applies
//! the resulting mip chain plus a trilinear anisotropic sampler back to the asset.

use bevy::asset::{AssetEvent, Assets};
use bevy::image::{Image, ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureDataOrder, TextureFormat};
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use std::sync::OnceLock;

// ---------------------------------------------------------------------------
// sRGB ↔ linear lookup table (256 entries)
// ---------------------------------------------------------------------------

/// Precomputed 256-entry LUT mapping sRGB byte values to linear f32.
static SRGB_TO_LINEAR: OnceLock<[f32; 256]> = OnceLock::new();

fn get_srgb_to_linear() -> &'static [f32; 256] {
    SRGB_TO_LINEAR.get_or_init(|| {
        let mut table = [0.0f32; 256];
        for (i, val) in table.iter_mut().enumerate() {
            let s = i as f32 / 255.0;
            *val = if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) };
        }
        table
    })
}

/// Convert a single linear f32 value in [0, 1] back to an sRGB byte (round-half-up).
fn linear_to_srgb_byte(linear: f32) -> u8 {
    let clamped = linear.clamp(0.0, 1.0);
    let s = if clamped <= 0.0031308 { clamped * 12.92 } else { 1.055 * clamped.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5).floor().clamp(0.0, 255.0) as u8
}

// ---------------------------------------------------------------------------
// Mip-chain builder (pure function, unit-tested)
// ---------------------------------------------------------------------------

/// Build a full mip chain from `data` starting at level 0.
///
/// Returns `(concatenated_bytes, level_count)`.
///
/// * `width`, `height` — dimensions of the base level.
/// * `srgb` — when true, RGB channels are averaged in linear light using a
///   precomputed sRGB→linear LUT and converted back via the exact inverse
///   formula. Alpha is always averaged linearly (no gamma).
/// * Each output texel averages the 2×2 source block at `(x*2, y*2)` …
///   `(x*2+1, y*2+1)`, clamping source coordinates to the previous level's
///   bounds so odd-sized dimensions are handled correctly.
pub fn build_mip_chain(data: &[u8], width: u32, height: u32, srgb: bool) -> (Vec<u8>, u32) {
    let max_dim = width.max(height);
    let level_count = 1 + (max_dim as f64).log2().floor() as u32;

    let mut output = Vec::with_capacity(
        data.len() * 4 / 3 + 64, // generous upper bound
    );

    let mut current_data: Vec<u8> = data.to_vec();
    let mut cur_w = width;
    let mut cur_h = height;

    for level in 0..level_count {
        if level > 0 {
            // Downsample from previous level.
            let next_w = (cur_w / 2).max(1);
            let next_h = (cur_h / 2).max(1);
            let mut downsampled = vec![0u8; (next_w * next_h * 4) as usize];

            for y in 0..next_h {
                for x in 0..next_w {
                    let src_x0 = (x * 2).min(cur_w - 1);
                    let src_y0 = (y * 2).min(cur_h - 1);
                    let src_x1 = (x * 2 + 1).min(cur_w - 1);
                    let src_y1 = (y * 2 + 1).min(cur_h - 1);

                    let dst_idx = ((y * next_w + x) * 4) as usize;

                    for c in 0..3 {
                        // Gather four source texels.
                        let v00 = current_data[(src_y0 * cur_w + src_x0) as usize * 4 + c] as f32;
                        let v10 = current_data[(src_y0 * cur_w + src_x1) as usize * 4 + c] as f32;
                        let v01 = current_data[(src_y1 * cur_w + src_x0) as usize * 4 + c] as f32;
                        let v11 = current_data[(src_y1 * cur_w + src_x1) as usize * 4 + c] as f32;

                        if srgb {
                            // Average in linear light.
                            let lut = get_srgb_to_linear();
                            let lin_avg =
                                (lut[v00 as usize] + lut[v10 as usize] + lut[v01 as usize] + lut[v11 as usize]) / 4.0;
                            downsampled[dst_idx + c] = linear_to_srgb_byte(lin_avg);
                        } else {
                            // Simple average with round-half-up.
                            let avg = (v00 + v10 + v01 + v11) / 4.0;
                            downsampled[dst_idx + c] = (avg + 0.5).floor() as u8;
                        }
                    }

                    // Alpha: always linear average.
                    let a00 = current_data[(src_y0 * cur_w + src_x0) as usize * 4 + 3];
                    let a10 = current_data[(src_y0 * cur_w + src_x1) as usize * 4 + 3];
                    let a01 = current_data[(src_y1 * cur_w + src_x0) as usize * 4 + 3];
                    let a11 = current_data[(src_y1 * cur_w + src_x1) as usize * 4 + 3];
                    let alpha_avg = (a00 as u16 + a10 as u16 + a01 as u16 + a11 as u16) / 4;
                    downsampled[dst_idx + 3] = alpha_avg as u8;
                }
            }

            current_data = downsampled;
            cur_w = next_w;
            cur_h = next_h;
        }

        // Append the current level.
        let level_size = (cur_w * cur_h * 4) as usize;
        output.extend_from_slice(&current_data[..level_size]);
    }

    (output, level_count)
}

// ---------------------------------------------------------------------------
// MipmapQueue resource
// ---------------------------------------------------------------------------

/// Tracks which images still need mip generation.
#[derive(Resource, Default)]
pub struct MipmapQueue {
    /// Images waiting for their asset to finish loading.
    pending: Vec<(AssetId<Image>, bool)>,
    /// Images whose background task has been spawned but not yet collected.
    in_flight: Vec<(AssetId<Image>, Task<(Vec<u8>, u32)>, bool)>,
}

impl MipmapQueue {
    /// Request mipmaps for this image.
    ///
    /// `repeat_u` controls whether the U address mode is `Repeat` (useful for
    /// equirectangular maps that wrap horizontally). V is always `ClampToEdge`.
    pub fn request(&mut self, handle: &Handle<Image>, repeat_u: bool) {
        let id = handle.id();
        // Avoid duplicate requests.
        if self.pending.iter().any(|(pid, _)| *pid == id) {
            return;
        }
        if self.in_flight.iter().any(|(fid, _, _)| *fid == id) {
            return;
        }
        self.pending.push((id, repeat_u));
    }
}

// ---------------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------------

/// Inserts [`MipmapQueue`] and schedules the mipmap-generation systems.
pub struct MipmapPlugin;

impl Plugin for MipmapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MipmapQueue>().add_systems(Update, (collect_loaded_images, poll_mip_tasks));
    }
}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// Detect newly loaded images and spawn background mip-chain tasks for them.
fn collect_loaded_images(
    mut queue: ResMut<MipmapQueue>,
    mut events: MessageReader<AssetEvent<Image>>,
    mut images: ResMut<Assets<Image>>,
) {
    // Collect IDs that just finished loading.
    let mut ready_ids: Vec<(AssetId<Image>, bool)> = Vec::new();

    for event in events.read() {
        match event {
            AssetEvent::LoadedWithDependencies { id } | AssetEvent::Added { id } => {
                // Find if this image is pending.
                if let Some(pos) = queue.pending.iter().position(|(pid, _)| *pid == *id) {
                    let (_, repeat_u) = queue.pending.remove(pos);
                    ready_ids.push((*id, repeat_u));
                }
            }
            _ => {}
        }
    }

    // Also check images that were already loaded when `request` was called.
    let still_pending: Vec<(AssetId<Image>, bool)> = queue
        .pending
        .drain(..)
        .filter(|(id, repeat_u)| {
            if let Some(img) = images.get(*id) {
                if img.data.is_some() {
                    ready_ids.push((*id, *repeat_u));
                    false // remove from pending
                } else {
                    true // keep in pending
                }
            } else {
                true // asset not yet available
            }
        })
        .collect();
    queue.pending = still_pending;

    // Spawn tasks for ready images.
    let pool = AsyncComputeTaskPool::get();
    for (id, repeat_u) in ready_ids {
        if let Some(img) = images.get(id) {
            let data = img.data.clone();
            let format = img.texture_descriptor.format;
            let width = img.texture_descriptor.size.width;
            let height = img.texture_descriptor.size.height;

            match (data, format) {
                (Some(raw), TextureFormat::Rgba8UnormSrgb) => {
                    let task = pool.spawn(async move { build_mip_chain(&raw, width, height, true) });
                    queue.in_flight.push((id, task, repeat_u));
                }
                (Some(raw), TextureFormat::Rgba8Unorm) => {
                    let task = pool.spawn(async move { build_mip_chain(&raw, width, height, false) });
                    queue.in_flight.push((id, task, repeat_u));
                }
                (Some(_), other) => {
                    warn!("Mipmap generation skipped for unsupported format {:?} on asset {:?}", other, id);
                    // Still set the sampler even though we can't generate mips.
                    if let Some(mut img) = images.get_mut(id) {
                        img.sampler = make_sampler(repeat_u);
                    }
                }
                (None, _) => {
                    // Data not available yet — re-queue.
                    queue.pending.push((id, repeat_u));
                }
            }
        } else {
            // Asset not in the Assets store yet; re-queue.
            queue.pending.push((id, repeat_u));
        }
    }
}

/// Poll in-flight tasks and apply completed mip chains to their images.
fn poll_mip_tasks(mut queue: ResMut<MipmapQueue>, mut images: ResMut<Assets<Image>>) {
    let mut i = 0;
    while i < queue.in_flight.len() {
        let (id, task, repeat_u) = &mut queue.in_flight[i];
        let (id, repeat_u) = (*id, *repeat_u);

        if let Some((chain, levels)) = block_on(future::poll_once(task)) {
            // Task finished — apply results.
            if let Some(mut img) = images.get_mut(id) {
                img.data = Some(chain);
                img.texture_descriptor.mip_level_count = levels;
                img.data_order = TextureDataOrder::LayerMajor;
                img.sampler = make_sampler(repeat_u);
                // The CPU copy is no longer needed once uploaded: let the render world own it.
                img.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
            } else {
                warn!("Mipmap task completed but asset {:?} is no longer available", id);
            }
            // The finished task handle is dropped here.
            drop(queue.in_flight.swap_remove(i));
        } else {
            i += 1;
        }
    }
}

/// Build the trilinear anisotropic sampler descriptor.
fn make_sampler(repeat_u: bool) -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: if repeat_u { ImageAddressMode::Repeat } else { ImageAddressMode::ClampToEdge },
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: create a solid-colour RGBA image of given dimensions.
    fn solid_image(w: u32, h: u32, r: u8, g: u8, b: u8, a: u8) -> Vec<u8> {
        let mut data = vec![0u8; (w * h * 4) as usize];
        for px in data.as_chunks_mut::<4>().0 {
            px[0] = r;
            px[1] = g;
            px[2] = b;
            px[3] = a;
        }
        data
    }

    #[test]
    fn constant_colour_4x4() {
        let data = solid_image(4, 4, 128, 64, 32, 255);
        let (chain, levels) = build_mip_chain(&data, 4, 4, true);

        // Level count: 1 + floor(log2(4)) = 1 + 2 = 3.
        assert_eq!(levels, 3);

        // Expected total bytes: 4*(16 + 4 + 1) = 84.
        let expected_bytes = 4 * (16 + 4 + 1);
        assert_eq!(chain.len(), expected_bytes);

        // Every texel should be identical to the input colour because averaging
        // a constant value in linear space still yields that value.
        for chunk in chain.as_chunks::<4>().0 {
            assert_eq!(chunk[0], 128);
            assert_eq!(chunk[1], 64);
            assert_eq!(chunk[2], 32);
            assert_eq!(chunk[3], 255);
        }
    }

    #[test]
    fn srgb_averaging_2x2() {
        // 2×2 image: R alternates 0 and 255, G=B=0, A=255.
        // Layout (row-major):
        //   (0,0)=R0  (1,0)=R255
        //   (0,1)=R255 (1,1)=R0
        let mut data = vec![0u8; 2 * 2 * 4];
        // Pixel (0,0): R=0
        data[0] = 0;
        data[1] = 0;
        data[2] = 0;
        data[3] = 255;
        // Pixel (1,0): R=255
        data[4] = 255;
        data[5] = 0;
        data[6] = 0;
        data[7] = 255;
        // Pixel (0,1): R=255
        data[8] = 255;
        data[9] = 0;
        data[10] = 0;
        data[11] = 255;
        // Pixel (1,1): R=0
        data[12] = 0;
        data[13] = 0;
        data[14] = 0;
        data[15] = 255;

        let (chain, levels) = build_mip_chain(&data, 2, 2, true);
        assert_eq!(levels, 2); // 1 + floor(log2(2)) = 2

        // Level 0 is the original data (first 16 bytes).
        assert_eq!(&chain[..16], &data[..]);

        // Level 1: single texel. The four R values are 0, 255, 255, 0.
        // In linear light: srgb_to_linear(0) = 0.0, srgb_to_linear(255) = 1.0.
        // Average = (0 + 1 + 1 + 0) / 4 = 0.5.
        // linear_to_srgb(0.5) ≈ 0.7354 → byte ≈ 188.
        let level1_r = chain[16]; // first byte of level 1
        assert_eq!(level1_r, 188);
    }

    #[test]
    fn linear_averaging_2x2() {
        // Same layout as above but srgb=false.
        let mut data = vec![0u8; 2 * 2 * 4];
        data[0] = 0;
        data[1] = 0;
        data[2] = 0;
        data[3] = 255;
        data[4] = 255;
        data[5] = 0;
        data[6] = 0;
        data[7] = 255;
        data[8] = 255;
        data[9] = 0;
        data[10] = 0;
        data[11] = 255;
        data[12] = 0;
        data[13] = 0;
        data[14] = 0;
        data[15] = 255;

        let (chain, _levels) = build_mip_chain(&data, 2, 2, false);

        // Level 1 R: (0 + 255 + 255 + 0) / 4 = 127.5 → round half up → 128.
        let level1_r = chain[16];
        assert_eq!(level1_r, 128);
    }

    #[test]
    fn odd_dimensions_5x3() {
        let data = solid_image(5, 3, 100, 100, 100, 255);
        let (chain, levels) = build_mip_chain(&data, 5, 3, false);

        // max(5,3)=5 → floor(log2(5))=2 → levels=3.
        assert_eq!(levels, 3);

        // Level sizes: 5×3=15 texels, 2×1=2 texels, 1×1=1 texel.
        let expected = (15 + 2 + 1) * 4;
        assert_eq!(chain.len(), expected);

        // All texels should be the same constant colour.
        for chunk in chain.as_chunks::<4>().0 {
            assert_eq!(chunk[0], 100);
            assert_eq!(chunk[3], 255);
        }
    }
}
