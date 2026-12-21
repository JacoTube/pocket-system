# Task 03 — CPU mipmap generation for loaded textures (`src/render/mipmaps.rs`)

Bevy 0.20.1 does not generate mipmaps for PNG/JPEG images. Write a module that does it on a background thread.

Relevant Bevy 0.20 API (verified):
```rust
use bevy::prelude::*;
use bevy::image::{Image, ImageSampler, ImageSamplerDescriptor, ImageAddressMode, ImageFilterMode};
use bevy::render::render_resource::{TextureFormat, TextureDataOrder};
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
// Image fields: pub data: Option<Vec<u8>>, pub data_order: TextureDataOrder,
//               pub texture_descriptor: TextureDescriptor (fields .size: Extent3d {width,height,depth_or_array_layers},
//               .mip_level_count: u32, .format: TextureFormat), pub sampler: ImageSampler
// Messages (Bevy 0.20 calls events "messages"): `MessageReader<AssetEvent<Image>>`,
//   AssetEvent::LoadedWithDependencies { id: AssetId<Image> }
// `Assets<Image>::get(id)`, `get_mut(id)` (returns Option<...>; in 0.20 get_mut may return a guard type: use it
//   only as `if let Some(mut img) = images.get_mut(id) { ... }` and assign fields through it).
```

## Public API
```rust
/// Marks image handles that must receive a full mip chain + trilinear anisotropic sampler.
#[derive(Resource, Default)]
pub struct MipmapQueue { pending: Vec<UntypedAssetId-or-AssetId<Image>>, ... }
impl MipmapQueue {
    /// Request mipmaps for this image. `repeat_u`: whether the U address mode is Repeat (equirectangular maps wrap
    /// horizontally) — V is always ClampToEdge.
    pub fn request(&mut self, handle: &Handle<Image>, repeat_u: bool);
    /// Number of images still waiting or processing (for a loading indicator).
    pub fn outstanding(&self) -> usize;
}
pub struct MipmapPlugin;   // inserts MipmapQueue and adds the systems to Update
/// Pure function, unit-tested: returns the full mip chain (level 0 included) concatenated, and the level count.
/// `bytes_per_pixel` is 4. `srgb` = true → average in linear light (use a 256-entry sRGB→linear f32 LUT and the
/// exact linear→sRGB formula when writing back); alpha is always averaged linearly.
pub fn build_mip_chain(data: &[u8], width: u32, height: u32, srgb: bool) -> (Vec<u8>, u32);
```

## Behaviour
1. `request` stores (id, repeat_u). If the image is already loaded (Assets contains it with data) it is processed on the
   next frame; otherwise wait for `AssetEvent::LoadedWithDependencies`/`Added` with that id.
2. Processing: clone the image's `data` (only `Rgba8UnormSrgb` and `Rgba8Unorm` formats; other formats: log a warning
   with `warn!` and just set the sampler), spawn on `AsyncComputeTaskPool::get().spawn(async move { build_mip_chain(..) })`,
   keep the `Task<(Vec<u8>, u32)>` in the queue.
3. Each frame poll tasks with `block_on(future::poll_once(&mut task))`. When done, `get_mut` the image and set
   `data = Some(chain)`, `texture_descriptor.mip_level_count = levels`, `data_order = TextureDataOrder::LayerMajor`,
   and `sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: if repeat_u {Repeat} else {ClampToEdge},
   address_mode_v: ClampToEdge, mag_filter: Linear, min_filter: Linear, mipmap_filter: Linear, anisotropy_clamp: 16,
   ..default() })`.
4. Level count = 1 + floor(log2(max(w, h))). Each level: w' = max(1, w/2), h' = max(1, h/2). Each output texel averages the
   2×2 block (x*2, y*2), (x*2+1, ...) clamping source coordinates to the previous level's bounds (handles odd sizes and
   1-pixel dimensions).
5. Use multiple threads inside `build_mip_chain`? Not required; keep it single-threaded but efficient (no per-pixel
   allocation; precompute the LUT once with `std::sync::OnceLock`).

## Tests
- 4×4 image of constant colour (sRGB 128,64,32,255) → 3 levels, total bytes 4*(16+4+1), every texel identical to input.
- 2×2 image with sRGB values 0 and 255 alternating in R, srgb=true → level-1 R value is 188 (linear 0.5 → sRGB 188).
  With srgb=false → 128 (round half up: (0+255+0+255)/4 = 127.5 → 128).
- 5×3 image → levels: 5×3, 2×1, 1×1 (count 3).
