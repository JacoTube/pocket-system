//! Orbit lines: one camera-facing ribbon mesh per orbit, expanded and anti-aliased on the GPU.
//!
//! Each orbit fades with the time since the body passed (a trail showing the direction of motion),
//! close to the camera (where the polyline would visibly miss the true orbit), and when it is only a
//! few pixels wide. Every fade is continuous, so nothing pops while the camera moves.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::math::DVec3;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

use crate::astro::frames;
use crate::catalog::{BodyId, BodyKind, Catalog, OrbitSpec};
use crate::sim::{BodyStates, SimClock, orbit_path};
use crate::state::{CameraState, Selection, ViewSettings};

const SEGMENTS_MAJOR: usize = 720;
const SEGMENTS_MINOR: usize = 180;
/// Positions are split into a multiple of this (km, exact in f32 up to 2.7e11 km) and a remainder.
const SPLIT_KM: f64 = 16_384.0;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct OrbitUniform {
    /// xyz: orbit centre relative to the camera (render space, km), high part; w: body position along the path.
    pub center_hi: Vec4,
    /// xyz: low part; w: direction of motion along the path (±1).
    pub center_lo: Vec4,
    /// rgb colour; w: opacity.
    pub color: Vec4,
    /// x, y: fade-in distances from the camera (km); z: line sigma (px); w: trail fade.
    pub params: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct OrbitMaterial {
    #[uniform(0)]
    pub u: OrbitUniform,
}

impl Material for OrbitMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/orbit.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/orbit.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn specialize(
        _p: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _k: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            Mesh::ATTRIBUTE_TANGENT.at_shader_location(2),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(3),
        ])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Marks an orbit line entity.
#[derive(Component)]
pub struct OrbitLine(BodyId);

struct CachedOrbit {
    jd: f64,
    path: Vec<DVec3>,
    entity: Entity,
    mesh: Handle<Mesh>,
    material: Handle<OrbitMaterial>,
}

#[derive(Default)]
pub struct OrbitCache {
    orbits: HashMap<BodyId, CachedOrbit>,
}

/// Splits a render-space position (km) into an exactly representable high part and a remainder.
fn split(p: DVec3) -> (Vec3, Vec3) {
    let hi = (p / SPLIT_KM).round() * SPLIT_KM;
    (hi.as_vec3(), (p - hi).as_vec3())
}

/// Ribbon mesh along a closed path (km, ecliptic, relative to the orbit centre).
fn ribbon(path: &[DVec3]) -> Mesh {
    let n = path.len();
    let mut hi = Vec::with_capacity(2 * (n + 1));
    let mut lo = Vec::with_capacity(2 * (n + 1));
    let mut tangents = Vec::with_capacity(2 * (n + 1));
    let mut uv = Vec::with_capacity(2 * (n + 1));
    for k in 0..=n {
        let (h, l) = split(frames::to_render(path[k % n]));
        let t = frames::to_render(path[(k + 1) % n] - path[(k + n - 1) % n]).normalize_or(DVec3::X).as_vec3();
        for side in [-1.0f32, 1.0] {
            hi.push(h.to_array());
            lo.push(l.to_array());
            tangents.push([t.x, t.y, t.z, side]);
            uv.push([k as f32 / n as f32, 0.0]);
        }
    }
    let mut indices = Vec::with_capacity(6 * n);
    for k in 0..n as u32 {
        let a = 2 * k;
        indices.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, hi)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, lo)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(indices))
}

/// Position of the body along its path, as a fraction of the samples (0-1).
fn position_along(path: &[DVec3], rel_body: DVec3) -> f64 {
    let n = path.len();
    let k = (0..n)
        .min_by(|&a, &b| (path[a] - rel_body).length_squared().total_cmp(&(path[b] - rel_body).length_squared()))
        .unwrap_or(0);
    let (prev, next) = (path[(k + n - 1) % n], path[(k + 1) % n]);
    let chord = next - prev;
    // Fraction of a segment before or after the nearest sample.
    let f = (2.0 * (rel_body - path[k]).dot(chord) / chord.length_squared().max(1e-9)).clamp(-1.0, 1.0);
    ((k as f64 + f) / n as f64).rem_euclid(1.0)
}

fn base_color(kind: BodyKind) -> Vec3 {
    match kind {
        BodyKind::Planet => Vec3::new(0.35, 0.6, 1.0),
        BodyKind::DwarfPlanet => Vec3::new(0.65, 0.5, 1.0),
        BodyKind::Moon => Vec3::new(0.55, 0.65, 0.75),
        BodyKind::Asteroid => Vec3::new(0.8, 0.68, 0.5),
        BodyKind::Comet => Vec3::new(0.4, 0.9, 0.8),
        BodyKind::Star => Vec3::ONE,
    }
}

/// How long a cached path stays valid (days of simulated time).
fn refresh_days(b: &crate::catalog::Body) -> f64 {
    match &b.orbit {
        OrbitSpec::Moon => 0.25,
        OrbitSpec::Kepler(k) => {
            let prec = k.apsis_period_days.into_iter().chain(k.node_period_days).fold(f64::MAX, |a, p| a.min(p.abs()));
            (prec / 720.0).clamp(0.05, 3650.0)
        }
        _ => 365.0,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_orbits(
    mut commands: Commands,
    catalog: Res<Catalog>,
    states: Res<BodyStates>,
    cam: Res<CameraState>,
    settings: Res<ViewSettings>,
    selection: Res<Selection>,
    clock: Res<SimClock>,
    windows: Query<&Window>,
    impacts: Option<Res<crate::impact::ImpactScene>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<OrbitMaterial>>,
    mut lines: Query<(&OrbitLine, &mut Visibility)>,
    mut cache: Local<OrbitCache>,
) {
    if states.pos.len() != catalog.bodies.len() {
        return;
    }
    let mut shown: HashMap<BodyId, OrbitUniform> = HashMap::new();
    if settings.show_orbits {
        let height = windows.iter().next().map_or(1080.0, |w| w.height()) as f64;
        let px_per_rad = height / (2.0 * (cam.fov_y as f64 * 0.5).tan());
        let mut focus_family: Vec<BodyId> = cam.focus.map(|f| catalog.ancestors(f)).unwrap_or_default();
        focus_family.extend(cam.focus);
        let focus_is_sun = cam.focus.is_none_or(|f| catalog.body(f).kind == BodyKind::Star);

        for b in &catalog.bodies {
            let id = b.id;
            if matches!(b.orbit, OrbitSpec::Fixed) || impacts.as_ref().is_some_and(|s| s.destroyed.contains(&id)) {
                continue;
            }
            let selected = selection.selected == Some(id);
            let focused = cam.focus == Some(id) || selected;
            if !b.major && !settings.show_minor_moons && !focused {
                continue;
            }
            // Moons orbiting inside a ring system would draw lines over the rings: skip unless selected.
            if let Some(rings) = b.parent.and_then(|p| catalog.body(p).rings)
                && !focused
                && b.kepler().is_some_and(|k| k.a_km < rings.outer_km * 1.02)
            {
                continue;
            }
            let center = states.orbit_center[id];
            let rel_body = states.pos[id] - center;
            // Projected size of the orbit around its centre.
            let d_center = (center - cam.position).length().max(1.0);
            let px = rel_body.length() / d_center * px_per_rad;
            if px < 4.0 {
                continue;
            }
            let in_family = focus_family.contains(&id);
            let tone = if selected {
                1.4
            } else if in_family {
                0.9
            } else {
                0.7
            };
            let mut alpha = if selected {
                0.85
            } else if b.major {
                0.45
            } else {
                0.18
            } * smoothstep(4.0, 14.0, px);
            // Close to a body its own orbit degenerates into a straight line through the view: fade it.
            let d_body = (states.pos[id] - cam.position).length();
            let body_r = b.radii_km.max_element();
            alpha *= smoothstep(body_r * 30.0, body_r * 600.0, d_body).max(0.08);
            // When looking at a planetary system, unrelated orbits recede into the background; those
            // much larger than the screen only cross the view as near-straight lines: hide them.
            let related = in_family || b.parent.is_some_and(|p| cam.focus == Some(p)) || focus_is_sun;
            if !related {
                alpha *= 0.3 * (1.0 - smoothstep(1.5 * height, 4.0 * height, px));
            }
            if alpha < 0.004 {
                continue;
            }

            let n = if b.major { SEGMENTS_MAJOR } else { SEGMENTS_MINOR };
            let jd = clock.jd;
            let stale = cache.orbits.get(&id).is_none_or(|o| (o.jd - jd).abs() > refresh_days(b));
            if stale && let Some(path) = orbit_path(&catalog, id, jd, n).filter(|p| p.len() >= 3) {
                let mesh = meshes.add(ribbon(&path));
                if let Some(o) = cache.orbits.get_mut(&id) {
                    commands.entity(o.entity).insert(Mesh3d(mesh.clone()));
                    (o.jd, o.path, o.mesh) = (jd, path, mesh);
                } else {
                    let material = materials.add(OrbitMaterial { u: OrbitUniform::default() });
                    let entity = commands
                        .spawn((
                            Name::new(format!("{} orbit", b.name)),
                            OrbitLine(id),
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(material.clone()),
                            Transform::default(),
                            Visibility::Hidden,
                            NoFrustumCulling,
                        ))
                        .id();
                    cache.orbits.insert(id, CachedOrbit { jd, path, entity, mesh, material });
                }
            }
            let Some(orbit) = cache.orbits.get(&id) else { continue };
            let path = &orbit.path;

            // Seen edge-on, all the planets' orbits pile up into one line: tone them down a little.
            let normal = path[0].cross(path[path.len() / 4]).normalize_or_zero();
            let to_cam = cam.position - center;
            let elevation = (normal.dot(to_cam).abs() / to_cam.length().max(1.0)).min(1.0);
            if !selected {
                alpha *= 0.45 + 0.55 * smoothstep(0.0, 0.12, elevation);
            }

            let along = position_along(path, rel_body);
            let k = (along * path.len() as f64) as usize % path.len();
            let forward = path[(k + 1) % path.len()] - path[k];
            let sign = if forward.dot(states_velocity_hint(b, rel_body)) >= 0.0 { 1.0 } else { -1.0 };
            // Distance from the camera at which the chords miss the true orbit by half a pixel.
            let size = path.iter().map(|p| p.length_squared()).fold(0.0, f64::max).sqrt();
            let chord_error = size * (std::f64::consts::PI / path.len() as f64).powi(2) * 0.5;
            let visible_error = chord_error * px_per_rad / 0.5;

            let (hi, lo) = split(frames::to_render(center - cam.position));
            shown.insert(
                id,
                OrbitUniform {
                    center_hi: hi.extend(along as f32),
                    center_lo: lo.extend(sign),
                    color: (base_color(b.kind) * tone).extend(alpha as f32),
                    params: Vec4::new(
                        (visible_error * 0.3) as f32,
                        visible_error as f32,
                        if selected { 0.85 } else { 0.65 },
                        0.8,
                    ),
                },
            );
        }
    }

    for (line, mut vis) in &mut lines {
        let u = shown.get(&line.0);
        let want = if u.is_some() { Visibility::Visible } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
        if let Some(u) = u
            && let Some(orbit) = cache.orbits.get(&line.0)
            && let Some(mut m) = materials.get_mut(&orbit.material)
        {
            m.u = *u;
        }
    }
}

/// Approximate direction of motion: prograde for all catalogued orbits except retrograde moons,
/// detected from the orbit normal and the current position (needs only one sample).
fn states_velocity_hint(b: &crate::catalog::Body, rel: DVec3) -> DVec3 {
    let normal = match &b.orbit {
        OrbitSpec::Kepler(k) => k.frame_to_ecliptic() * k.elements_at(0.0).normal(),
        _ => DVec3::Z,
    };
    normal.cross(rel)
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_is_exact() {
        let p = DVec3::new(4.503e9 + 0.25, -1.2e11 - 7.5, 12.125);
        let (hi, lo) = split(p);
        assert!((hi.as_dvec3() + lo.as_dvec3() - p).length() < 2e-3);
        assert_eq!(hi.x as f64 % SPLIT_KM, 0.0);
    }

    #[test]
    fn position_along_interpolates_between_samples() {
        let n = 360;
        let at = |f: f64| {
            let a = f * std::f64::consts::TAU;
            DVec3::new(a.cos(), a.sin(), 0.0) * 1e8
        };
        let path: Vec<DVec3> = (0..n).map(|k| at(k as f64 / n as f64)).collect();
        for f in [0.0, 0.1234, 0.5007, 0.9995] {
            let got = position_along(&path, at(f));
            let err = (got - f + 0.5).rem_euclid(1.0) - 0.5;
            assert!(err.abs() < 1e-4, "{f}: {got}");
        }
    }
}
