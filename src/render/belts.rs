//! GPU small-body belt rendering (asteroids and trans-Neptunian objects).
//!
//! Orbital elements are packed into vertex attributes; the vertex shader performs
//! Keplerian propagation in real time on the GPU.

use bevy::{
    camera::visibility::NoFrustumCulling,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError},
    shader::ShaderRef,
};

use crate::data::small_bodies::parse_small_bodies;
use crate::render::point_meshes::small_body_mesh;
use crate::sim::SimClock;
use crate::state::{CameraState, ViewSettings};

/// Kilometres in one astronomical unit (IAU 2012).
const AU_KM: f64 = 149_597_870.7;

// ---------------------------------------------------------------- Belt kind

/// Which population of small bodies this entity represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeltKind {
    /// Main-belt / near-Earth asteroids (`data/asteroids.bin`).
    Asteroids,
    /// Trans-Neptunian objects (`data/tnos.bin`).
    Tnos,
}

/// Marker component attached to belt entities.
#[derive(Component)]
pub struct Belt {
    /// Which small-body population this belt renders.
    pub kind: BeltKind,
}

// ---------------------------------------------------------------- Uniforms

/// Uniform block for the belt point-sprite shader.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct BeltUniform {
    /// `xyz`: camera heliocentric ecliptic position in AU (f32), `w`: time in days since J2000.
    pub cam_au: Vec4,
    /// `x`: brightness multiplier, `y`: px per radian, `z`: point radius (px), `w`: visible (1/0).
    pub params: Vec4,
    /// `x`: exposure scale (default 1.0), `y`/`z`/`w`: unused.
    pub sun: Vec4,
}

// ---------------------------------------------------------------- Material

/// Material for rendering small-body belt point sprites with GPU Keplerian propagation.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct BeltMaterial {
    #[uniform(0)]
    pub u: BeltUniform,
}

impl Material for BeltMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/belt.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/belt.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
        ])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

// ---------------------------------------------------------------- Plugin

/// Bevy plugin that registers the belt material and spawns / updates belt entities.
pub struct BeltsPlugin;

impl Plugin for BeltsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<BeltMaterial>::default())
            .add_systems(Startup, spawn_belts)
            .add_systems(Update, update_belts);
    }
}

// ---------------------------------------------------------------- Startup

fn spawn_belts(
    mut commands: Commands,
    mut belt_materials: ResMut<Assets<BeltMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    // ---- Asteroids
    let path = crate::asset_path("data/asteroids.bin");
    match std::fs::read(&path) {
        Ok(bytes) => match parse_small_bodies(&bytes) {
            Ok(bodies) => {
                if !bodies.is_empty() {
                    let mesh = small_body_mesh(&bodies);
                    let material = BeltMaterial {
                        u: BeltUniform {
                            cam_au: Vec4::ZERO,
                            params: Vec4::new(1.0, 0.0, 1.3, 1.0),
                            sun: Vec4::new(1.0, 0.0, 0.0, 0.0),
                        },
                    };
                    let handle = belt_materials.add(material);
                    commands.spawn((
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(handle),
                        Transform::default(),
                        NoFrustumCulling,
                        Belt { kind: BeltKind::Asteroids },
                    ));
                }
            }
            Err(e) => {
                error!("Failed to parse asteroids.bin: {e}");
            }
        },
        Err(e) => {
            error!("Failed to read {}: {e}", path.display());
        }
    }

    // ---- TNOs
    let path = crate::asset_path("data/tnos.bin");
    match std::fs::read(&path) {
        Ok(bytes) => match parse_small_bodies(&bytes) {
            Ok(bodies) => {
                if !bodies.is_empty() {
                    let mesh = small_body_mesh(&bodies);
                    let material = BeltMaterial {
                        u: BeltUniform {
                            cam_au: Vec4::ZERO,
                            params: Vec4::new(1.0, 0.0, 1.3, 1.0),
                            sun: Vec4::new(1.0, 0.0, 0.0, 0.0),
                        },
                    };
                    let handle = belt_materials.add(material);
                    commands.spawn((
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(handle),
                        Transform::default(),
                        NoFrustumCulling,
                        Belt { kind: BeltKind::Tnos },
                    ));
                }
            }
            Err(e) => {
                error!("Failed to parse tnos.bin: {e}");
            }
        },
        Err(e) => {
            error!("Failed to read {}: {e}", path.display());
        }
    }
}

// ---------------------------------------------------------------- Update

/// Tracks last uniform values to avoid redundant `get_mut` calls.
#[derive(Default)]
struct LastBeltValues {
    cam_x: f32,
    cam_y: f32,
    cam_z: f32,
    time_days: f32,
    px_per_radian: f32,
    show_asteroids: bool,
    show_kuiper_belt: bool,
}

fn update_belts(
    camera_state: Res<CameraState>,
    clock: Res<SimClock>,
    settings: Res<ViewSettings>,
    windows: Query<&Window>,
    mut belt_materials: ResMut<Assets<BeltMaterial>>,
    belt_q: Query<(&Belt, &MeshMaterial3d<BeltMaterial>)>,
    mut last: Local<LastBeltValues>,
) {
    // Camera position in AU (ecliptic).
    let cam_au = camera_state.position / AU_KM;
    let cam_x = cam_au.x as f32;
    let cam_y = cam_au.y as f32;
    let cam_z = cam_au.z as f32;

    // Time in days since J2000.
    let time_days = (clock.jd - 2451545.0) as f32;

    // Pixels per radian from the primary window and camera FOV.
    let px_per_radian = windows
        .iter()
        .next()
        .map(|w| {
            let h = w.height();
            let half_fov = (camera_state.fov_y * 0.5).tan();
            if half_fov > 1e-6 { h / (2.0 * half_fov) } else { 0.0 }
        })
        .unwrap_or(0.0);

    let cam_changed = cam_x != last.cam_x
        || cam_y != last.cam_y
        || cam_z != last.cam_z
        || time_days != last.time_days
        || px_per_radian != last.px_per_radian;

    for (belt, mat_handle) in &belt_q {
        let visible = match belt.kind {
            BeltKind::Asteroids => settings.show_asteroids,
            BeltKind::Tnos => settings.show_kuiper_belt,
        };

        let vis_changed = match belt.kind {
            BeltKind::Asteroids => settings.show_asteroids != last.show_asteroids,
            BeltKind::Tnos => settings.show_kuiper_belt != last.show_kuiper_belt,
        };

        if (cam_changed || vis_changed)
            && let Some(mut mat) = belt_materials.get_mut(&mat_handle.0)
        {
            mat.u.cam_au.x = cam_x;
            mat.u.cam_au.y = cam_y;
            mat.u.cam_au.z = cam_z;
            mat.u.cam_au.w = time_days;
            mat.u.params.y = px_per_radian;
            mat.u.params.w = if visible { 1.0 } else { 0.0 };
        }
    }

    last.cam_x = cam_x;
    last.cam_y = cam_y;
    last.cam_z = cam_z;
    last.time_days = time_days;
    last.px_per_radian = px_per_radian;
    last.show_asteroids = settings.show_asteroids;
    last.show_kuiper_belt = settings.show_kuiper_belt;
}

// ---------------------------------------------------------------- Reference Kepler solver (for tests)

/// Propagate a body in the ecliptic frame using classical Keplerian elements.
///
/// All angles are in radians. Returns `(x, y, z)` in AU.
///
/// This is a CPU reference implementation matching the GPU shader logic.
#[allow(dead_code)]
fn propagate(
    a_au: f64,
    e: f64,
    i_rad: f64,
    node_rad: f64,
    argp_rad: f64,
    m0_rad: f64,
    n_rad_per_day: f64,
    t_days: f64,
) -> (f64, f64, f64) {
    let two_pi = 2.0 * std::f64::consts::PI;

    // Mean anomaly at time t.
    let mut m = m0_rad + n_rad_per_day * t_days;
    m -= two_pi * (m / two_pi).floor();

    // Solve Kepler's equation: E − e sinE = M.
    let mut ecc_anom = if e >= 0.8 { std::f64::consts::PI } else { m + e * m.sin() };
    for _ in 0..8 {
        let f = ecc_anom - e * ecc_anom.sin() - m;
        let fp = 1.0 - e * ecc_anom.cos();
        if fp.abs() < 1e-15 {
            break;
        }
        ecc_anom -= f / fp;
    }

    // Perifocal coordinates (AU).
    let cos_e = ecc_anom.cos();
    let sin_e = ecc_anom.sin();
    let xp = a_au * (cos_e - e);
    let yp = a_au * (1.0 - e * e).sqrt() * sin_e;

    // Rotation to ecliptic (3-1-3 Euler: Ω, i, ω).
    let co = node_rad.cos();
    let so = node_rad.sin();
    let ci = i_rad.cos();
    let si = i_rad.sin();
    let cw = argp_rad.cos();
    let sw = argp_rad.sin();

    let x = (co * cw - so * sw * ci) * xp + (-co * sw - so * cw * ci) * yp;
    let y = (so * cw + co * sw * ci) * xp + (-so * sw + co * cw * ci) * yp;
    let z = (sw * si) * xp + (cw * si) * yp;

    (x, y, z)
}

// ---------------------------------------------------------------- Tests

#[cfg(test)]
mod tests {
    use super::*;

    /// Circular orbit: e=0, i=0, Ω=0, ω=0, M₀=0.
    /// At t = quarter period the body should be at (0, a, 0).
    #[test]
    fn test_circular_orbit_quarter_period() {
        let a = 1.0; // AU
        let e = 0.0;
        let i_rad = 0.0_f64.to_radians();
        let node_rad = 0.0_f64.to_radians();
        let argp_rad = 0.0_f64.to_radians();
        let m0_rad = 0.0_f64.to_radians();

        // Mean motion for a=1 AU: n ≈ 0.9856 deg/day → rad/day.
        let n_deg = crate::data::small_bodies::mean_motion_deg_per_day(a);
        let n_rad = n_deg.to_radians();

        // Quarter period in days.
        let quarter_period = (std::f64::consts::PI / 2.0) / n_rad;

        let (x, y, z) = propagate(a, e, i_rad, node_rad, argp_rad, m0_rad, n_rad, quarter_period);

        // At M = π/2 with e=0: E = π/2, xp = 0, yp = a → (0, a, 0).
        assert!(x.abs() < 1e-5, "x={x}");
        assert!((y - a).abs() < 1e-5, "y={y}, expected {a}");
        assert!(z.abs() < 1e-5, "z={z}");
    }

    /// Inclination test: i=90°, Ω=0, ω=0, E=π/2 should give z = a.
    /// With e=0 and M=π/2 (so E=π/2): xp=0, yp=a.
    /// Rotation with i=π/2, Ω=0, ω=0:
    ///   x = 0*0 - 0*1*0 = 0
    ///   y = 0*0 + 1*1*0 = 0  (wait, let me compute properly)
    /// Actually with i=90°, Ω=0, ω=0:
    ///   x = (1·1 − 0·0·0)·xp + (−1·0 − 0·1·0)·yp = xp
    ///   y = (0·1 + 1·0·0)·xp + (−0·0 + 1·1·0)·yp = 0
    ///   z = (0·1)·xp + (1·1)·yp = yp
    /// So at E=π/2: xp=0, yp=a → z = a. ✓
    #[test]
    fn test_inclined_orbit_z_equals_a() {
        let a = 1.0;
        let e = 0.0;
        let i_rad = std::f64::consts::FRAC_PI_2; // 90°
        let node_rad = 0.0_f64.to_radians();
        let argp_rad = 0.0_f64.to_radians();
        let m0_rad = 0.0_f64.to_radians();

        let n_deg = crate::data::small_bodies::mean_motion_deg_per_day(a);
        let n_rad = n_deg.to_radians();

        // Time to reach M = π/2 (quarter period).
        let t = (std::f64::consts::FRAC_PI_2) / n_rad;

        let (_x, _y, z) = propagate(a, e, i_rad, node_rad, argp_rad, m0_rad, n_rad, t);

        assert!((z - a).abs() < 1e-5, "z={z}, expected {a} for i=90°, E=π/2");
    }
}
