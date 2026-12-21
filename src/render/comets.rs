//! Comet comae and tails: activity-driven ion (plasma) and dust tails plus a C₂ emission coma.
//!
//! Activity is modelled as water-ice sublimation turning on inside ~3 AU:
//! `A = clamp((3 / r)^4, 0, 400)` for `r ≤ 5 AU`, zero beyond. Tail lengths and widths scale with
//! `sqrt(A)`. The ion tail points exactly anti-sunward; the dust tail curves in the orbital plane
//! because of finite particle ejection speed relative to orbital motion.

use bevy::camera::visibility::NoFrustumCulling;
use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

use super::bodies::exposure_scale;
use crate::astro::{AU_KM, frames};
use crate::catalog::{BodyId, BodyKind, Catalog};
use crate::sim::BodyStates;
use crate::state::{CameraState, ViewSettings};

use super::RenderUpdateSet;

// ── Physical constants (km) ────────────────────────────────────────────────

/// Coma radius scale: `Rc = COMA_SCALE * sqrt(A)` km.
const COMA_SCALE: f64 = 1.0e5;
/// Ion tail length scale: `Li = ION_SCALE * sqrt(A)` km.
const ION_SCALE: f64 = 2.0e7;
/// Maximum coma radius (km).
const COMA_MAX_KM: f64 = 1.5e6;
/// Maximum ion tail length (km).
const ION_MAX_KM: f64 = 1.5e8;
/// Curvature coefficient for the dust-tail quadratic bend.
const DUST_CURVATURE: f32 = 0.9;

// ── Pure helpers ───────────────────────────────────────────────────────────

/// Solar activity as a function of heliocentric distance `r` in AU.
///
/// Models water-ice sublimation: `A = clamp((3 / r)⁴, 0, 400)` for `r ≤ 5 AU`, zero beyond.
pub fn activity(r_au: f64) -> f32 {
    if r_au > 5.0 || r_au <= 0.0 {
        return 0.0;
    }
    let ratio = 3.0 / r_au;
    let a = ratio.powi(4);
    (a.min(400.0)) as f32
}

/// Coma radius in km for activity `A`, clamped to `[0, 1.5 × 10⁶]`.
pub fn coma_radius_km(a: f32) -> f64 {
    (COMA_SCALE * (a as f64).sqrt()).min(COMA_MAX_KM)
}

/// Ion tail length in km for activity `A`, clamped to `[0, 1.5 × 10⁸]`.
pub fn ion_tail_length_km(a: f32) -> f64 {
    (ION_SCALE * (a as f64).sqrt()).min(ION_MAX_KM)
}

// ── Uniform types ──────────────────────────────────────────────────────────

/// Uniforms for the tail ribbon shader.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct TailUniform {
    /// xyz: comet position relative to camera (render space, km); w: length L (km).
    pub head: Vec4,
    /// xyz: start direction (render space, unit); w: curvature k (0 for ion tail).
    pub axis0: Vec4,
    /// xyz: −v̂ in render space (unit); w: half-width at the end (km).
    pub lag: Vec4,
    /// rgb: colour; w: intensity.
    pub color: Vec4,
    /// x: half-width at the head (km); y z w unused.
    pub extra: Vec4,
}

/// Uniforms for the coma billboard shader.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct ComaUniform {
    /// xyz: centre relative to camera (render space, km); w: radius (km).
    pub center_r: Vec4,
    /// rgb: colour; w: intensity.
    pub color: Vec4,
}

// ── Materials ──────────────────────────────────────────────────────────────

/// Additive ribbon material for comet tails (ion and dust).
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct TailMaterial {
    #[uniform(0)]
    pub u: TailUniform,
}

impl Material for TailMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/comet_tail.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/comet_tail.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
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

/// Additive billboard material for the comet coma.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct ComaMaterial {
    #[uniform(0)]
    pub u: ComaUniform,
}

impl Material for ComaMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/comet_coma.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/comet_coma.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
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

// ── Components and plugin ──────────────────────────────────────────────────

/// Which visual element of a comet this entity represents.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CometPartKind {
    IonTail,
    DustTail,
    Coma,
}

/// Marks an entity as a visual part of a specific comet body.
#[derive(Component)]
pub struct CometPart {
    pub body: BodyId,
    pub kind: CometPartKind,
}

/// Plugin that manages comet coma and tail rendering.
pub struct CometsPlugin;

impl Plugin for CometsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MaterialPlugin::<TailMaterial>::default(), MaterialPlugin::<ComaMaterial>::default()))
            .add_systems(Startup, spawn_comets)
            .add_systems(PostUpdate, update_comets.in_set(RenderUpdateSet));
    }
}

// ── Mesh builder ───────────────────────────────────────────────────────────

/// Builds a unit ribbon mesh: 64 segments along +X, two vertices per segment at y = ±1.
/// Positions are in [0, 1] × {−1, +1}; all spatial scaling happens in the vertex shader.
fn build_tail_mesh(meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
    const SEGMENTS: usize = 64;
    let mut positions: Vec<[f32; 3]> = Vec::with_capacity((SEGMENTS + 1) * 2);
    for i in 0..=SEGMENTS {
        let u = i as f32 / SEGMENTS as f32;
        positions.push([u, -1.0, 0.0]);
        positions.push([u, 1.0, 0.0]);
    }
    let mut indices: Vec<u32> = Vec::with_capacity(SEGMENTS * 6);
    for i in 0..SEGMENTS {
        let a = (i * 2) as u32;
        let (b, c, d) = (a + 1, a + 2, a + 3);
        indices.extend_from_slice(&[a, c, b, b, c, d]);
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_indices(Indices::U32(indices));
    meshes.add(mesh)
}

// ── Startup ────────────────────────────────────────────────────────────────

fn spawn_comets(
    mut commands: Commands,
    catalog: Res<Catalog>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut tail_mats: ResMut<Assets<TailMaterial>>,
    mut coma_mats: ResMut<Assets<ComaMaterial>>,
) {
    let tail_mesh = build_tail_mesh(&mut meshes);

    for (id, body) in catalog.bodies.iter().enumerate() {
        if body.kind != BodyKind::Comet {
            continue;
        }

        // Ion tail
        let mat = tail_mats.add(TailMaterial { u: TailUniform::default() });
        commands.spawn((
            Name::new(format!("{} ion tail", body.name)),
            CometPart { body: id, kind: CometPartKind::IonTail },
            Mesh3d(tail_mesh.clone()),
            MeshMaterial3d(mat),
            Transform::default(),
            NoFrustumCulling,
        ));

        // Dust tail
        let mat = tail_mats.add(TailMaterial { u: TailUniform::default() });
        commands.spawn((
            Name::new(format!("{} dust tail", body.name)),
            CometPart { body: id, kind: CometPartKind::DustTail },
            Mesh3d(tail_mesh.clone()),
            MeshMaterial3d(mat),
            Transform::default(),
            NoFrustumCulling,
        ));

        // Coma
        let mat = coma_mats.add(ComaMaterial { u: ComaUniform::default() });
        commands.spawn((
            Name::new(format!("{} coma", body.name)),
            CometPart { body: id, kind: CometPartKind::Coma },
            Mesh3d(meshes.add(Rectangle::new(2.0, 2.0))),
            MeshMaterial3d(mat),
            Transform::default(),
            NoFrustumCulling,
        ));
    }
}

// ── Per-frame update ───────────────────────────────────────────────────────

/// Per-comet values shared by its three parts.
struct CometData {
    visible: bool,
    pos_rel: Vec3,
    antisun: Vec3,
    v_hat: Vec3,
    rc_km: f64,
    li_km: f64,
    ld_km: f64,
    intensity: f32,
}

#[allow(clippy::too_many_arguments)]
fn comet_data(
    catalog: &Catalog,
    states: &BodyStates,
    cam: &CameraState,
    settings: &ViewSettings,
    jd: f64,
    height_px: f64,
    id: BodyId,
) -> CometData {
    let pos_km = states.pos[id];
    let r = pos_km.length();
    let a = activity(r / AU_KM);
    let rc_km = coma_radius_km(a);
    let li_km = ion_tail_length_km(a);
    let ld_km = 0.6 * li_km;
    // Velocity direction by central difference (comets orbit the Sun, at the origin).
    let v_hat = match catalog.body(id).kepler() {
        Some(k) => frames::to_render((k.position(jd + 0.01) - k.position(jd - 0.01)).normalize_or_zero()).as_vec3(),
        None => Vec3::ZERO,
    };
    let dist = (pos_km - cam.position).length().max(rc_km * 1.0001).max(1.0);
    let km_per_px = dist * 2.0 * (cam.fov_y as f64 * 0.5).tan() / height_px;
    // Same lighting scale as the bodies: exposure × inverse-square sunlight.
    let sun = exposure_scale(catalog, states, cam, settings) * (AU_KM / r.max(1.0)).powi(2);
    CometData {
        visible: a > 0.0 && rc_km / km_per_px >= 0.5,
        pos_rel: frames::to_render(pos_km - cam.position).as_vec3(),
        antisun: frames::to_render((-pos_km).normalize_or_zero()).as_vec3(),
        v_hat,
        rc_km,
        li_km,
        ld_km,
        intensity: 0.004 * a.min(40.0) * (sun / 4.5) as f32,
    }
}

#[allow(clippy::too_many_arguments)]
fn update_comets(
    catalog: Res<Catalog>,
    states: Res<BodyStates>,
    cam: Res<CameraState>,
    settings: Res<ViewSettings>,
    clock: Res<crate::sim::SimClock>,
    windows: Query<&Window>,
    mut tails: Query<(&mut Visibility, &CometPart, &MeshMaterial3d<TailMaterial>)>,
    mut comae: Query<
        (&mut Visibility, &CometPart, &MeshMaterial3d<ComaMaterial>),
        Without<MeshMaterial3d<TailMaterial>>,
    >,
    mut tail_mats: ResMut<Assets<TailMaterial>>,
    mut coma_mats: ResMut<Assets<ComaMaterial>>,
) {
    if states.pos.len() != catalog.bodies.len() {
        return;
    }
    let height = windows.iter().next().map_or(1080.0, |w| w.height()) as f64;
    let cache: HashMap<BodyId, CometData> = catalog
        .bodies
        .iter()
        .filter(|b| b.kind == BodyKind::Comet)
        .map(|b| (b.id, comet_data(&catalog, &states, &cam, &settings, clock.jd, height, b.id)))
        .collect();
    let data = |id: BodyId| -> &CometData { &cache[&id] };

    for (mut vis, part, mh) in &mut tails {
        let d = data(part.body);
        let want = if d.visible { Visibility::Visible } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
        if !d.visible {
            continue;
        }
        let ion = part.kind == CometPartKind::IonTail;
        let (length_km, curvature, end_hw, color) = if ion {
            (d.li_km, 0.0, 0.015 * d.li_km, Vec4::new(0.30, 0.50, 1.0, d.intensity * 0.7))
        } else {
            (d.ld_km, DUST_CURVATURE, 0.07 * d.ld_km, Vec4::new(1.0, 0.92, 0.75, d.intensity))
        };
        let u = TailUniform {
            head: d.pos_rel.extend(length_km as f32),
            axis0: d.antisun.extend(curvature),
            lag: (-d.v_hat).extend(end_hw as f32),
            color,
            extra: Vec4::new(0.3 * d.rc_km as f32, 0.0, 0.0, 0.0),
        };
        if let Some(mut m) = tail_mats.get_mut(&mh.0) {
            m.u = u;
        }
    }
    for (mut vis, part, mh) in &mut comae {
        let d = data(part.body);
        let want = if d.visible { Visibility::Visible } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
        if !d.visible {
            continue;
        }
        let u = ComaUniform {
            center_r: d.pos_rel.extend(d.rc_km as f32),
            color: Vec4::new(0.80, 0.95, 0.85, d.intensity * 2.0),
        };
        if let Some(mut m) = coma_mats.get_mut(&mh.0) {
            m.u = u;
        }
    }
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_zero_beyond_5au() {
        assert_eq!(activity(5.01), 0.0);
        assert_eq!(activity(6.0), 0.0);
        assert_eq!(activity(100.0), 0.0);
    }

    #[test]
    fn activity_monotonic_decreasing_between_05_and_3au() {
        let mut prev = f32::MAX;
        // Below ~0.67 AU the activity is clamped at 400, so start at 0.7 AU.
        for i in 7..=30 {
            let r = i as f64 / 10.0; // 0.7 to 3.0 AU
            let a = activity(r);
            assert!(a < prev, "activity({r}) = {a} should be < {prev}");
            prev = a;
        }
    }

    #[test]
    fn activity_positive_inside_3au() {
        assert!(activity(1.0) > 0.0);
        assert!(activity(2.0) > 0.0);
        assert!(activity(3.0) > 0.0);
    }

    #[test]
    fn activity_clamped_at_400() {
        // At r = 0.5 AU: (3/0.5)^4 = 6^4 = 1296, clamped to 400.
        assert_eq!(activity(0.5), 400.0);
    }

    #[test]
    fn coma_radius_scales_with_sqrt_activity() {
        let r1 = coma_radius_km(100.0);
        let r2 = coma_radius_km(25.0);
        // sqrt(100) / sqrt(25) = 2
        assert!((r1 / r2 - 2.0).abs() < 1e-6);
    }

    #[test]
    fn coma_radius_clamped() {
        // A = 400 → Rc = 1e5 * 20 = 2e6, clamped to 1.5e6.
        assert_eq!(coma_radius_km(400.0), COMA_MAX_KM);
    }

    #[test]
    fn coma_radius_zero_at_zero_activity() {
        assert_eq!(coma_radius_km(0.0), 0.0);
    }

    #[test]
    fn ion_tail_length_scales_with_sqrt_activity() {
        // Below the clamp: sqrt(16) / sqrt(4) = 2
        let l1 = ion_tail_length_km(16.0);
        let l2 = ion_tail_length_km(4.0);
        assert!((l1 / l2 - 2.0).abs() < 1e-6);
    }

    #[test]
    fn ion_tail_length_clamped() {
        // A = 400 → Li = 2e7 * 20 = 4e8, clamped to 1.5e8.
        assert_eq!(ion_tail_length_km(400.0), ION_MAX_KM);
    }

    #[test]
    fn ion_tail_length_zero_at_zero_activity() {
        assert_eq!(ion_tail_length_km(0.0), 0.0);
    }
}
