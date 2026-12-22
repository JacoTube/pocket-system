//! Comet comae and tails: activity-driven ion (plasma) and dust tails plus a C₂ emission coma.
//!
//! Activity is modelled as water-ice sublimation turning on inside ~3 AU:
//! `A = clamp((3 / r)^4, 0, 400)`, dying out between 6 and 10 AU. Tail lengths and widths scale with
//! `sqrt(A)`. Tails are clouds of soft sprites with 3D positions (see `comet_tail.wesl`), so they
//! can be recognised from any direction. The ion tail points exactly anti-sunward; the dust tail
//! fans out and curves in the orbital plane.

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
/// Sprites per tail.
const DUST_SPRITES: usize = 2600;
const ION_SPRITES: usize = 1800;

// ── Pure helpers ───────────────────────────────────────────────────────────

/// Solar activity as a function of heliocentric distance `r` in AU.
///
/// Models water-ice sublimation, `A = clamp((3 / r)⁴, 0, 400)`, fading to zero between 6 and 10 AU
/// (more volatile ices keep a faint coma alive beyond the water-ice line).
pub fn activity(r_au: f64) -> f32 {
    if r_au >= 10.0 || r_au <= 0.0 {
        return 0.0;
    }
    let ratio = 3.0 / r_au;
    let a = ratio.powi(4);
    let x = ((r_au - 6.0) / 4.0).clamp(0.0, 1.0);
    (a.min(400.0) * (1.0 - x * x * (3.0 - 2.0 * x))) as f32
}

/// Direction of the ion tail (render space) for a comet at heliocentric position `pos_km`: away from the Sun.
pub fn antisun(pos_km: bevy::math::DVec3) -> Vec3 {
    frames::to_render(pos_km.normalize_or_zero()).as_vec3()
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

/// Uniforms for the tail shader.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct TailUniform {
    /// xyz: comet position relative to camera (render space, km); w: length L (km).
    pub head: Vec4,
    /// xyz: direction away from the Sun (render space, unit); w: 0 dust, 1 ions.
    pub axis: Vec4,
    /// xyz: −v̂ in render space (unit); w: number of sprites.
    pub lag: Vec4,
    /// rgb: colour; w: surface brightness.
    pub color: Vec4,
    /// x: time (days); y: coma radius (km).
    pub extra: Vec4,
}

/// Uniforms for the coma billboard shader.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct ComaUniform {
    /// xyz: centre relative to camera (render space, km); w: radius (km).
    pub center_r: Vec4,
    /// rgb: colour; w: intensity.
    pub color: Vec4,
    /// x: km per pixel at the comet; y: quad half-size (km).
    pub params: Vec4,
}

// ── Materials ──────────────────────────────────────────────────────────────

/// Additive sprite-cloud material for comet tails (ion and dust).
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
        let vertex_layout = layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
        ])?;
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

/// Builds a cloud of `n` quads carrying random numbers; the vertex shader places them.
fn build_tail_mesh(n: usize, seed: u32) -> Mesh {
    let mut state = seed;
    let mut random = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let mut x = state;
        x ^= x >> 16;
        x = x.wrapping_mul(0x7feb_352d);
        x ^= x >> 15;
        (x >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut a = Vec::with_capacity(4 * n);
    let mut b = Vec::with_capacity(4 * n);
    let mut uv = Vec::with_capacity(4 * n);
    let mut indices = Vec::with_capacity(6 * n);
    for i in 0..n as u32 {
        // Stratified along the tail, so there are no gaps.
        let numbers = [(i as f32 + random()) / n as f32, random(), random()];
        // Centrally concentrated point in the unit ball.
        let z = 2.0 * random() - 1.0;
        let phi = random() * std::f32::consts::TAU;
        let (rho, r) = ((1.0 - z * z).sqrt(), random());
        let ball = [rho * phi.cos() * r, rho * phi.sin() * r, z * r];
        for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0f32, 1.0]] {
            a.push(numbers);
            b.push(ball);
            uv.push(corner);
        }
        indices.extend_from_slice(&[4 * i, 4 * i + 1, 4 * i + 2, 4 * i, 4 * i + 2, 4 * i + 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, a)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, b)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(indices))
}

// ── Startup ────────────────────────────────────────────────────────────────

fn spawn_comets(
    mut commands: Commands,
    catalog: Res<Catalog>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut tail_mats: ResMut<Assets<TailMaterial>>,
    mut coma_mats: ResMut<Assets<ComaMaterial>>,
) {
    let ion_mesh = meshes.add(build_tail_mesh(ION_SPRITES, 7));
    let dust_mesh = meshes.add(build_tail_mesh(DUST_SPRITES, 91));

    for (id, body) in catalog.bodies.iter().enumerate() {
        if body.kind != BodyKind::Comet {
            continue;
        }

        // Ion tail
        let mat = tail_mats.add(TailMaterial { u: TailUniform::default() });
        commands.spawn((
            Name::new(format!("{} ion tail", body.name)),
            CometPart { body: id, kind: CometPartKind::IonTail },
            Mesh3d(ion_mesh.clone()),
            MeshMaterial3d(mat),
            Transform::default(),
            NoFrustumCulling,
        ));

        // Dust tail
        let mat = tail_mats.add(TailMaterial { u: TailUniform::default() });
        commands.spawn((
            Name::new(format!("{} dust tail", body.name)),
            CometPart { body: id, kind: CometPartKind::DustTail },
            Mesh3d(dust_mesh.clone()),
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
    km_per_px: f64,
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
    let dist = (pos_km - cam.position).length().max(1.0);
    let km_per_px = dist * 2.0 * (cam.fov_y as f64 * 0.5).tan() / height_px;
    // Tails span an enormous range of true brightness: compress it so that a comet can be seen both
    // from next to it and from across the Solar System, whatever the exposure is set for.
    let sun = exposure_scale(catalog, states, cam, settings) * (AU_KM / r.max(1.0)).powi(2);
    let gain = (a / (a + 8.0)).powf(0.6) * ((sun / 4.5) as f32).clamp(0.02, 30.0).powf(0.3);
    // Fade in as it grows beyond a couple of pixels.
    let size_px = (li_km / km_per_px) as f32;
    let resolved = ((size_px - 1.5) / 4.0).clamp(0.0, 1.0);
    CometData {
        visible: a > 0.0 && resolved > 0.0,
        pos_rel: frames::to_render(pos_km - cam.position).as_vec3(),
        antisun: antisun(pos_km),
        v_hat,
        rc_km,
        li_km,
        ld_km,
        km_per_px,
        intensity: 0.42 * gain * resolved,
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
        let (length_km, kind, count, color) = if ion {
            (d.li_km, 1.0, ION_SPRITES, Vec4::new(0.28, 0.50, 1.0, d.intensity * 0.9))
        } else {
            (d.ld_km, 0.0, DUST_SPRITES, Vec4::new(1.0, 0.92, 0.75, d.intensity))
        };
        let u = TailUniform {
            head: d.pos_rel.extend(length_km as f32),
            axis: d.antisun.extend(kind),
            lag: (-d.v_hat).extend(count as f32),
            color,
            extra: Vec4::new(
                (clock.jd - crate::astro::time::J2000_JD).rem_euclid(1000.0) as f32,
                d.rc_km as f32,
                0.0,
                0.0,
            ),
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
        // Inside the coma its light is spread all around: clear the view of the nucleus.
        let depth = (d.pos_rel.length() / d.rc_km as f32).max(1e-6);
        let outside = 0.04 + 0.96 * ((depth - 0.02) / 1.5).clamp(0.0, 1.0);
        let u = ComaUniform {
            center_r: d.pos_rel.extend(d.rc_km as f32),
            color: Vec4::new(0.45, 1.0, 0.72, d.intensity * 1.6 * outside),
            params: Vec4::new(d.km_per_px as f32, d.rc_km.max(d.km_per_px * 4.0) as f32, 0.0, 0.0),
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
    fn activity_dies_out_by_10au() {
        assert!(activity(5.0) > 0.1);
        assert!(activity(8.0) < activity(6.0));
        assert_eq!(activity(10.0), 0.0);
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
    fn tail_points_away_from_the_sun() {
        let pos = bevy::math::DVec3::new(1.0e8, -4.0e7, 2.0e7);
        let end = frames::to_render(pos) + antisun(pos).as_dvec3() * 1.0e7;
        assert!(end.length() > pos.length() + 0.99e7);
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
