//! The explosion cloud: a ray-marched volume (fireball, mushroom cap and stem, ground surge, ejecta
//! crown) and the air shock dome around it.
//!
//! [`CloudState`] describes the shape at a given impact time; the shader turns it into turbulent,
//! self-shadowed, glowing smoke using a tiling 3D noise texture built here once.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureDimension,
    TextureFormat,
};
use bevy::shader::ShaderRef;

/// Lengths in km, in a frame at the impact point: x east, y north, z up.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct CloudUniform {
    /// xyz: camera; w: planet radius.
    pub cam: Vec4,
    /// Local axes in render space; w: bounding sphere centre (local x, y, z).
    pub east: Vec4,
    pub north: Vec4,
    pub up: Vec4,
    /// xyz: direction to the Sun (local); w: irradiance.
    pub sun: Vec4,
    /// x: bounding radius (everything), y: bounding radius (cloud only), z: emission scale, w: seed.
    pub bounds: Vec4,
    /// Cap: x height, y disc radius, z thickness radius, w flattening.
    pub cap: Vec4,
    /// Stem: x radius, y strength. Ground surge: z radius, w height.
    pub stem: Vec4,
    /// Ejecta crown: x base radius, y height, z thickness, w opacity.
    pub crown: Vec4,
    /// x: length scale, y: rolling angle, z: density, w: temperature (K).
    pub gas: Vec4,
    /// Shock dome: x radius, y strength, z height of the burst; w: real time (s) for lightning.
    pub shock: Vec4,
    /// rgb: smoke albedo; w: lightning rate.
    pub smoke: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct CloudMaterial {
    #[uniform(0)]
    pub u: CloudUniform,
    #[texture(1, dimension = "3d")]
    #[sampler(2)]
    pub noise: Handle<Image>,
}

impl Material for CloudMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/impact_cloud.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/impact_cloud.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }
    fn depth_bias(&self) -> f32 {
        // Drawn after the particles, whose hot debris is mostly inside or behind the cloud.
        1.0e5
    }
    fn specialize(
        _p: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _k: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// What the cloud needs to know about the explosion.
#[derive(Clone, Copy, Debug)]
pub struct Explosion {
    /// Fireball radius, km.
    pub fireball_km: f32,
    /// Time the fireball takes to expand, s.
    pub expansion_time: f32,
    /// Time it keeps glowing, s.
    pub glow_time: f32,
    /// Surface gravity, km/s².
    pub gravity: f32,
    /// Altitude of the burst, km (0 at the ground).
    pub burst_km: f32,
    /// Transient crater radius, km (0 for an airburst), and its formation time, s.
    pub crater_km: f32,
    pub formation_time: f32,
    /// Speed of the shock (km/s) and the distance where it dies out (km).
    pub shock_speed: f32,
    pub shock_max_km: f32,
    pub ocean: bool,
}

/// Shape of the cloud at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CloudState {
    pub cap: Vec4,
    pub stem: Vec4,
    pub crown: Vec4,
    pub gas: Vec4,
    /// Shock radius (km) and strength (0-1).
    pub shock: Vec2,
    /// Radius around the impact point that contains the cloud, km.
    pub reach_km: f32,
}

fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Explosion {
    /// Time after which the cloud has dispersed, s.
    pub fn lifetime(&self) -> f32 {
        55.0 * (self.fireball_km / self.gravity.max(1e-6)).sqrt().max(self.glow_time * 0.2)
    }

    /// How high the hot gas has risen by buoyancy, km. It levels off after about three fireball radii.
    fn rise(&self, t: f32) -> f32 {
        let v = 0.45 * (self.gravity * self.fireball_km).sqrt();
        let t = (t - self.expansion_time).max(0.0);
        v * t / (1.0 + t * self.gravity / (15.0 * v).max(1e-9))
    }

    /// Shape `t` seconds after the explosion, or `None` before it and once it has dispersed.
    pub fn at(&self, t: f32) -> Option<CloudState> {
        let life = self.lifetime();
        if t < 0.0 || t > life || self.fireball_km <= 0.0 {
            return None;
        }
        let rf = self.fireball_km;
        let grown = 1.0 - (-2.5 * t / self.expansion_time.max(1e-3)).exp();
        let rise = self.rise(t);
        let lifted = rise / rf;
        // Late in life the cloud spreads out, flattens against the stratosphere and thins.
        let old = t / life;
        let spread = 1.0 + 1.6 * old;
        let disc = rf * (0.22 * grown + 0.46 * lifted) * spread;
        let thick = rf * grown.max(0.02) * (0.80 - 0.08 * lifted.min(3.0));
        let flat = 1.0 - 0.32 * ease(0.4, 3.0, lifted) - 0.2 * old;
        let height = self.burst_km + rf * 0.30 * grown + rise;
        let has_ground = self.burst_km < rf * 1.5;
        let stem = if has_ground { ease(0.15, 0.9, lifted) } else { 0.0 };
        let stem_r = rf * (0.30 + 0.05 * lifted) * (1.0 + 0.5 * old);
        // Dust rolling outward along the ground.
        let surge_t = t / (rf / self.gravity).sqrt();
        let surge_r =
            if has_ground { rf * (0.7 * grown + 1.15 * (1.0 - (-surge_t * 0.35).exp())) * spread } else { 0.0 };
        let surge_h = if has_ground { rf * 0.17 * grown * (1.0 - 0.6 * old) } else { 0.0 };

        // The crown: a cone of ejecta sweeping outward from the rim of the growing cavity.
        let s = t / self.formation_time.max(1e-3);
        let crown = if self.crater_km > 0.0 && s < 8.0 {
            let base = self.crater_km * (s.min(1.0).powf(0.4) + 0.35 * (s - 1.0).max(0.0));
            let h = self.crater_km * 3.0 * (std::f32::consts::PI * (s / 8.0).powf(0.7)).sin();
            Vec4::new(base, h, self.crater_km * 0.16, ease(0.0, 0.15, s) * (1.0 - ease(4.5, 8.0, s)))
        } else {
            Vec4::ZERO
        };

        // The skin cools within the glow time; the inside, which shows through the gaps, keeps
        // burning until the cloud has mixed with cold air.
        let mixing = (rf / self.gravity).sqrt() * 0.5 + self.glow_time;
        let temperature = 2100.0 + 5200.0 / (1.0 + 0.9 * t / self.glow_time.max(1e-3)).powf(0.9)
            - 1650.0 * ease(0.3 * mixing, 28.0 * mixing, t);
        let density = (1.0 - ease(0.45, 1.0, old)) / (spread * spread).sqrt();
        let radius = self.shock_speed * t;
        let shock = if radius > 0.0 && radius < self.shock_max_km {
            Vec2::new(radius, (1.0 - radius / self.shock_max_km).powi(2) * ease(0.6, 1.2, radius / rf))
        } else {
            Vec2::ZERO
        };
        let top = height + thick;
        let side = (disc + thick).max(surge_r + surge_h).max(crown.x + crown.y);
        Some(CloudState {
            cap: Vec4::new(height, disc, thick, flat),
            stem: Vec4::new(stem_r, stem, surge_r, surge_h),
            crown,
            gas: Vec4::new(rf, (1.1 * (1.0 + surge_t).ln()).min(2.4), density, temperature),
            shock,
            reach_km: (top * top + side * side).sqrt() * 1.25,
        })
    }
}

// ---------------------------------------------------------------- noise texture

const NOISE_SIZE: usize = 64;

fn hash3(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^ (h >> 15)
}

/// Tiling value noise with `n` cells per side, at `p` in [0, 1)³.
fn value_noise(p: Vec3, n: i32, seed: u32) -> f32 {
    let q = p * n as f32;
    let i = q.floor();
    let f = q - i;
    let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let at = |dx: i32, dy: i32, dz: i32| {
        let c = |v: f32, d: i32| (v as i32 + d).rem_euclid(n);
        (hash3(c(i.x, dx), c(i.y, dy), c(i.z, dz), seed) >> 8) as f32 / (1u32 << 24) as f32
    };
    let x = |y, z| at(0, y, z) + (at(1, y, z) - at(0, y, z)) * w.x;
    let y = |z| x(0, z) + (x(1, z) - x(0, z)) * w.y;
    y(0) + (y(1) - y(0)) * w.z
}

/// Tiling inverted cellular noise: round billows, 1 at the cell points.
fn billows(p: Vec3, n: i32, seed: u32) -> f32 {
    let q = p * n as f32;
    let i = q.floor().as_ivec3();
    let mut best = 4.0f32;
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let c = i + IVec3::new(dx, dy, dz);
                let w = c.rem_euclid(IVec3::splat(n));
                let h = hash3(w.x, w.y, w.z, seed);
                let jitter =
                    Vec3::new((h & 1023) as f32, ((h >> 10) & 1023) as f32, ((h >> 20) & 1023) as f32) / 1023.0;
                best = best.min((c.as_vec3() + jitter - q).length_squared());
            }
        }
    }
    (1.0 - best.sqrt()).max(0.0)
}

/// Tiling 3D noise: r billows (broad), g billows (medium), b billows (fine), a smooth noise.
pub fn noise_image() -> Image {
    let n = NOISE_SIZE;
    let threads = std::thread::available_parallelism().map_or(4, |t| t.get()).min(16);
    let mut data = vec![0u8; n * n * n * 4];
    std::thread::scope(|scope| {
        for (chunk_index, chunk) in data.chunks_mut(n * n * 4 * n.div_ceil(threads)).enumerate() {
            let first = chunk_index * n.div_ceil(threads);
            scope.spawn(move || {
                for (k, texel) in chunk.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let (x, y, z) = (k % n, k / n % n, first + k / (n * n));
                    let p = Vec3::new(x as f32, y as f32, z as f32) / n as f32;
                    let smooth = value_noise(p, 4, 11) * 0.53
                        + value_noise(p, 8, 12) * 0.27
                        + value_noise(p, 16, 13) * 0.14
                        + value_noise(p, 32, 14) * 0.06;
                    let values = [billows(p, 4, 1), billows(p, 9, 2), billows(p, 19, 3), smooth];
                    for (out, v) in texel.iter_mut().zip(values) {
                        *out = (v.clamp(0.0, 1.0) * 255.0) as u8;
                    }
                }
            });
        }
    });
    let mut image = Image::new(
        Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: n as u32 },
        TextureDimension::D3,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_km_asteroid() -> Explosion {
        Explosion {
            fireball_km: 8.0,
            expansion_time: 0.5,
            glow_time: 3.0,
            gravity: 0.0098,
            burst_km: 0.0,
            crater_km: 5.0,
            formation_time: 30.0,
            shock_speed: 0.53,
            shock_max_km: 400.0,
            ocean: false,
        }
    }

    #[test]
    fn cloud_exists_only_between_explosion_and_dispersal() {
        let e = one_km_asteroid();
        assert!(e.at(-0.1).is_none());
        assert!(e.at(1.0).is_some());
        assert!(e.at(e.lifetime() + 1.0).is_none());
    }

    #[test]
    fn cloud_rises_cools_and_stays_in_bounds() {
        let e = one_km_asteroid();
        let mut last = e.at(0.5).unwrap();
        for k in 1..60 {
            let s = e.at(0.5 + k as f32 * 20.0).unwrap();
            assert!(s.cap.x >= last.cap.x, "rises");
            assert!(s.gas.w <= last.gas.w, "cools");
            assert!(s.reach_km > s.cap.x + s.cap.z && s.reach_km > s.cap.y + s.cap.z);
            last = s;
        }
        // Levels off a few fireball radii up.
        assert!(last.cap.x < 5.0 * e.fireball_km);
    }

    #[test]
    fn noise_tiles() {
        let p = |x: f32| Vec3::new(x, 0.3, 0.7);
        assert!((value_noise(p(0.0), 8, 3) - value_noise(p(1.0), 8, 3)).abs() < 1e-4);
        assert!((billows(p(0.0), 9, 3) - billows(p(1.0), 9, 3)).abs() < 1e-4);
    }
}
