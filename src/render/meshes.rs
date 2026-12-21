//! Body meshes: shared ico-spheres at several levels of detail and per-body irregular shapes.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

/// Shared unit-sphere meshes, coarse to fine.
#[derive(Resource, Clone)]
pub struct SphereLods {
    pub levels: [Handle<Mesh>; 4],
}

/// Ico-sphere subdivisions (edges split into s+1 segments, 20·(s+1)² faces) for the three
/// coarse LODs; the finest LOD is a 1024×512 UV sphere (~1 M triangles) for full-screen close-ups.
pub const LOD_SUBDIVISIONS: [u32; 3] = [3, 12, 40];
/// Minimum on-screen radius (px) at which each LOD is used.
pub const LOD_MIN_PX: [f32; 4] = [0.0, 12.0, 80.0, 450.0];

pub fn build_sphere_lods(meshes: &mut Assets<Mesh>) -> SphereLods {
    let [a, b, c] = LOD_SUBDIVISIONS.map(|n| meshes.add(icosphere(n)));
    let fine = meshes.add(Sphere::new(1.0).mesh().uv(1024, 512));
    SphereLods { levels: [a, b, c, fine] }
}

/// Unit ico-sphere with outward normals (`s` < 80 subdivisions).
pub fn icosphere(s: u32) -> Mesh {
    Sphere::new(1.0).mesh().ico(s.min(79)).unwrap_or_else(|_| Sphere::new(1.0).mesh().uv(256, 128))
}

fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

fn lattice(ix: i32, iy: i32, iz: i32, seed: u32) -> f32 {
    let h = hash(
        (ix as u32).wrapping_mul(73_856_093)
            ^ (iy as u32).wrapping_mul(19_349_663)
            ^ (iz as u32).wrapping_mul(83_492_791)
            ^ seed,
    );
    (h & 0xffff) as f32 / 65_535.0 * 2.0 - 1.0
}

fn value_noise(p: Vec3, seed: u32) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (i.x as i32, i.y as i32, i.z as i32);
    let c = |dx, dy, dz| lattice(x + dx, y + dy, z + dz, seed);
    let x00 = c(0, 0, 0) + (c(1, 0, 0) - c(0, 0, 0)) * u.x;
    let x10 = c(0, 1, 0) + (c(1, 1, 0) - c(0, 1, 0)) * u.x;
    let x01 = c(0, 0, 1) + (c(1, 0, 1) - c(0, 0, 1)) * u.x;
    let x11 = c(0, 1, 1) + (c(1, 1, 1) - c(0, 1, 1)) * u.x;
    let y0 = x00 + (x10 - x00) * u.y;
    let y1 = x01 + (x11 - x01) * u.y;
    y0 + (y1 - y0) * u.z
}

/// Irregular body: ico-sphere displaced by fractal noise plus a few large impact depressions.
/// The result stays in "unit ellipsoid" space: the transform scale applies the measured semi-axes.
pub fn irregular(seed: u32, roughness: f32) -> Mesh {
    let mesh = icosphere(48);
    let Some(VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION).cloned() else {
        return mesh;
    };
    // A handful of large craters (direction, angular radius, depth).
    let craters: Vec<(Vec3, f32, f32)> = (0..7)
        .map(|k| {
            let h = |j: u32| (hash(seed ^ (k * 977 + j * 31)) & 0xffff) as f32 / 65_535.0;
            let z = h(1) * 2.0 - 1.0;
            let a = h(2) * std::f32::consts::TAU;
            let r = (1.0 - z * z).sqrt();
            (Vec3::new(r * a.cos(), r * a.sin(), z), 0.25 + 0.45 * h(3), 0.05 + 0.1 * h(4))
        })
        .collect();
    let displaced: Vec<[f32; 3]> = pos
        .iter()
        .map(|p| {
            let d = Vec3::from_array(*p).normalize();
            let mut h = 0.0;
            let mut amp = 1.0;
            let mut freq = 1.3;
            for o in 0..5 {
                h += value_noise(d * freq, seed.wrapping_add(o)) * amp;
                amp *= 0.5;
                freq *= 2.1;
            }
            let mut r = 1.0 + roughness * h * 0.6;
            for (c, size, depth) in &craters {
                let ang = d.angle_between(*c);
                if ang < *size {
                    let x = ang / size;
                    r -= depth * roughness * 2.0 * (1.0 - x * x);
                }
            }
            (d * r.max(0.4)).to_array()
        })
        .collect();
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    let indices = mesh.indices().cloned().unwrap_or(Indices::U32(Vec::new()));
    out.insert_attribute(Mesh::ATTRIBUTE_POSITION, displaced);
    out.insert_indices(indices);
    out.compute_smooth_normals();
    out
}
