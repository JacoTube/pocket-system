use crate::astro::frames::{ecliptic_dir_from_radec_deg, to_render};
use crate::data::small_bodies::SmallBody;
use crate::data::stars::{Star, blackbody_linear_srgb, temperature_from_bv};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};

/// Corner offsets for a unit quad billboard (in UV space).
const QUAD_CORNERS: [(f32, f32); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];

/// Build a [`Mesh`] for rendering stars as billboard point quads.
///
/// Each star becomes a quad of 4 vertices:
/// - `POSITION`: the ecliptic direction unit vector (same for all 4 corners of the quad)
/// - `UV_0`: corner offsets `(-1,-1), (1,-1), (1,1), (-1,1)`
/// - `COLOR`: `[r, g, b, alpha]` where rgb is the blackbody linear-sRGB colour and
///   alpha = 10^(-0.4 * vmag) (relative flux with Vega = 1)
///
/// Indices form two triangles per quad: `(0,1,2), (0,2,3)` offset by 4 per star.
pub fn star_mesh(stars: &[Star]) -> Mesh {
    let n = stars.len();
    let vertex_count = n * 4;
    let index_count = n * 6;

    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(vertex_count);
    let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(vertex_count);
    let mut colors: Vec<[f32; 4]> = Vec::with_capacity(vertex_count);
    let mut indices: Vec<u32> = Vec::with_capacity(index_count);

    for (i, star) in stars.iter().enumerate() {
        // Compute position from RA/Dec
        let dir = ecliptic_dir_from_radec_deg(star.ra_deg as f64, star.dec_deg as f64);
        let render_pos = to_render(dir);
        let pos: [f32; 3] = [render_pos.x as f32, render_pos.y as f32, render_pos.z as f32];

        // Compute colour from B-V and magnitude
        let temp = temperature_from_bv(star.b_minus_v);
        let [r, g, b] = blackbody_linear_srgb(temp);
        let alpha = 10f32.powf(-0.4 * star.vmag);
        let color: [f32; 4] = [r, g, b, alpha];

        // Base vertex index for this star's quad
        let base = (i * 4) as u32;

        for &(cx, cy) in QUAD_CORNERS.iter() {
            positions.push(pos);
            uvs.push([cx, cy]);
            colors.push(color);
        }

        // Two triangles: (0,1,2), (0,2,3)
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));

    mesh
}

/// Build a [`Mesh`] for rendering small bodies as billboard point quads.
///
/// Orbital elements are packed into vertex attributes for GPU-side Keplerian propagation:
/// - `POSITION`: `[a_au, e, i_rad]`
/// - `NORMAL`: `[node_rad, arg_peri_rad, mean_anomaly_at_epoch_rad]`
/// - `COLOR`: `[mean_motion_rad_per_day, (epoch_jd - 2451545.0) as f32, class_code as f32, h_mag]`
///   where `h_mag` NaN is replaced with 99.0
/// - `UV_0`: corner offsets for the billboard quad
///
/// Indices form two triangles per body: `(0,1,2), (0,2,3)` offset by 4 per body.
pub fn small_body_mesh(bodies: &[SmallBody]) -> Mesh {
    let n = bodies.len();
    let vertex_count = n * 4;
    let index_count = n * 6;

    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(vertex_count);
    let mut normals: Vec<[f32; 3]> = Vec::with_capacity(vertex_count);
    let mut colors: Vec<[f32; 4]> = Vec::with_capacity(vertex_count);
    let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(vertex_count);
    let mut indices: Vec<u32> = Vec::with_capacity(index_count);

    for (i, body) in bodies.iter().enumerate() {
        // POSITION: [a_au, e, i_rad]
        let i_rad = body.i_deg.to_radians() as f32;
        let pos: [f32; 3] = [body.a_au as f32, body.e as f32, i_rad];

        // NORMAL: [node_rad, arg_peri_rad, mean_anomaly_at_epoch_rad]
        let node_rad = body.node_deg.to_radians() as f32;
        let arg_peri_rad = body.arg_peri_deg.to_radians() as f32;
        let ma_rad = body.mean_anomaly_deg.to_radians() as f32;
        let normal: [f32; 3] = [node_rad, arg_peri_rad, ma_rad];

        // COLOR: [mean_motion_rad_per_day, epoch_offset, class_code, h_mag]
        // mean_motion is in deg/day from the helper; convert to rad/day
        let mean_motion_deg = crate::data::small_bodies::mean_motion_deg_per_day(body.a_au);
        let mean_motion_rad = mean_motion_deg.to_radians() as f32;
        let epoch_offset = (body.epoch_jd - 2451545.0) as f32;
        let class_code = body.class.to_code() as f32;
        let h_mag = if body.h_mag.is_nan() { 99.0 } else { body.h_mag as f32 };
        let color: [f32; 4] = [mean_motion_rad, epoch_offset, class_code, h_mag];

        // Base vertex index for this body's quad
        let base = (i * 4) as u32;

        for &(cx, cy) in QUAD_CORNERS.iter() {
            positions.push(pos);
            normals.push(normal);
            colors.push(color);
            uvs.push([cx, cy]);
        }

        // Two triangles: (0,1,2), (0,2,3)
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));

    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::stars::Star;

    #[test]
    fn test_star_mesh_vertex_and_index_count() {
        let stars = vec![
            Star { ra_deg: 0.0, dec_deg: 0.0, vmag: 1.0, b_minus_v: 0.5, hr: 1, name: "A".into() },
            Star { ra_deg: 90.0, dec_deg: 45.0, vmag: 2.0, b_minus_v: 1.0, hr: 2, name: "B".into() },
            Star { ra_deg: 180.0, dec_deg: -30.0, vmag: 0.5, b_minus_v: -0.3, hr: 3, name: "C".into() },
        ];

        let mesh = star_mesh(&stars);

        // 3 stars × 4 vertices = 12 vertices
        assert_eq!(mesh.count_vertices(), 12);

        // 3 stars × 6 indices = 18 indices
        if let Some(Indices::U32(idx)) = mesh.indices() {
            assert_eq!(idx.len(), 18, "expected 18 indices");
        } else {
            panic!("expected U32 indices");
        }
    }

    #[test]
    fn test_star_mesh_topology_and_usage() {
        let stars = vec![Star { ra_deg: 0.0, dec_deg: 0.0, vmag: 0.0, b_minus_v: 0.0, hr: 1, name: String::new() }];
        let mesh = star_mesh(&stars);
        assert_eq!(mesh.primitive_topology(), PrimitiveTopology::TriangleList);
    }

    #[test]
    fn test_small_body_mesh_counts() {
        use crate::data::small_bodies::{SmallBody, SmallBodyClass};

        let bodies = vec![
            SmallBody {
                a_au: 2.5,
                e: 0.1,
                i_deg: 5.0,
                node_deg: 80.0,
                arg_peri_deg: 90.0,
                mean_anomaly_deg: 45.0,
                epoch_jd: 2460000.0,
                h_mag: 18.0,
                class: SmallBodyClass::Apollo,
            },
            SmallBody {
                a_au: 3.0,
                e: 0.2,
                i_deg: 10.0,
                node_deg: 100.0,
                arg_peri_deg: 150.0,
                mean_anomaly_deg: 200.0,
                epoch_jd: 2459500.0,
                h_mag: f64::NAN,
                class: SmallBodyClass::MainBelt,
            },
        ];

        let mesh = small_body_mesh(&bodies);

        // 2 bodies × 4 vertices = 8 vertices
        assert_eq!(mesh.count_vertices(), 8);

        // 2 bodies × 6 indices = 12 indices
        if let Some(Indices::U32(idx)) = mesh.indices() {
            assert_eq!(idx.len(), 12);
        } else {
            panic!("expected U32 indices");
        }
    }
}
