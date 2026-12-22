//! The Sun: a limb-darkened photosphere and a camera-facing glow that keeps it visible as a
//! dazzling point from the outer Solar System.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

use super::mipmaps::MipmapQueue;
use crate::astro::frames;
use crate::catalog::Catalog;
use crate::sim::BodyStates;
use crate::state::CameraState;

/// Displayed radiance of the photosphere centre (HDR units; a sunlit white surface at the
/// reference distance is ≈ 1.4). Far below the real ratio (~4.6·10⁴) so bloom stays tasteful.
pub const SUN_RADIANCE: f32 = 60.0;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct SunUniform {
    /// x: radiance, y: time (days), z, w: unused
    pub params: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct SunMaterial {
    #[uniform(0)]
    pub u: SunUniform,
    #[texture(1)]
    #[sampler(2)]
    pub texture: Handle<Image>,
}

impl Material for SunMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/sun.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/sun.wesl".into()
    }
}

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct GlowUniform {
    /// x: solar radius (km), y: glow quad half-size (km), z: km per pixel at the Sun's distance, w: intensity
    pub params: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct GlowMaterial {
    #[uniform(0)]
    pub u: GlowUniform,
}

impl Material for GlowMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/sun_glow.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/sun_glow.wesl".into()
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

#[derive(Component)]
pub struct SunBody;
#[derive(Component)]
pub struct SunGlow;

pub struct SunPlugin;

impl Plugin for SunPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MaterialPlugin::<SunMaterial>::default(), MaterialPlugin::<GlowMaterial>::default()))
            .add_systems(Startup, spawn_sun)
            .add_systems(PostUpdate, update_sun.before(TransformSystems::Propagate));
    }
}

fn spawn_sun(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut sun_mats: ResMut<Assets<SunMaterial>>,
    mut glow_mats: ResMut<Assets<GlowMaterial>>,
    mut mipmaps: ResMut<MipmapQueue>,
) {
    let texture: Handle<Image> = asset_server.load("textures/sun.jpg");
    mipmaps.request(&texture, true);
    let mat = sun_mats.add(SunMaterial { u: SunUniform { params: Vec4::new(SUN_RADIANCE, 0.0, 0.0, 0.0) }, texture });
    commands.spawn((
        Name::new("Sun"),
        SunBody,
        Mesh3d(meshes.add(Sphere::new(1.0).mesh().ico(40).unwrap_or_else(|_| Sphere::new(1.0).mesh().uv(256, 128)))),
        MeshMaterial3d(mat),
        Transform::default(),
        NoFrustumCulling,
    ));
    let glow = glow_mats.add(GlowMaterial { u: GlowUniform::default() });
    commands.spawn((
        Name::new("Sun glow"),
        SunGlow,
        Mesh3d(meshes.add(Rectangle::new(2.0, 2.0))),
        MeshMaterial3d(glow),
        Transform::default(),
        NoFrustumCulling,
    ));
}

#[allow(clippy::too_many_arguments)]
fn update_sun(
    catalog: Res<Catalog>,
    states: Res<BodyStates>,
    cam: Res<CameraState>,
    clock: Res<crate::sim::SimClock>,
    windows: Query<&Window>,
    mut sun: Query<(&mut Transform, &MeshMaterial3d<SunMaterial>), (With<SunBody>, Without<SunGlow>)>,
    mut glow: Query<(&mut Transform, &MeshMaterial3d<GlowMaterial>), (With<SunGlow>, Without<SunBody>)>,
    mut sun_mats: ResMut<Assets<SunMaterial>>,
    mut glow_mats: ResMut<Assets<GlowMaterial>>,
) {
    let Some(id) = catalog.get("sun") else { return };
    if states.pos.len() != catalog.bodies.len() {
        return;
    }
    let b = catalog.body(id);
    let r = b.mean_radius_km;
    let rel = states.pos[id] - cam.position;
    let translation = frames::to_render(rel).as_vec3();
    let dist = rel.length().max(r * 1.0001);
    let height = windows.iter().next().map_or(1080.0, |w| w.height()) as f64;
    let km_per_px = dist * 2.0 * (cam.fov_y as f64 * 0.5).tan() / height;

    // Close to the Sun the eye adapts: lower the photosphere radiance so limb darkening and
    // granulation stay visible, and shrink the glow that would otherwise fill the screen.
    let d_rs = (dist / r) as f32;
    let near = smoothstep(6.0, 80.0, d_rs);
    let radiance = 3.0 + (SUN_RADIANCE - 3.0) * near;
    let glow_gain = 0.08 + 0.92 * near;

    if let Ok((mut t, mh)) = sun.single_mut() {
        t.translation = translation;
        t.rotation = frames::to_render_quat(states.orient[id]).as_quat();
        t.scale = Vec3::splat(r as f32);
        if let Some(mut m) = sun_mats.get_mut(&mh.0) {
            // An unresolved disk would flash as it crosses pixel boundaries; the glow core takes over.
            m.u.params.x = radiance * smoothstep(0.4, 1.6, (r / km_per_px) as f32);
            m.u.params.y = (clock.jd - crate::astro::time::J2000_JD) as f32;
        }
    }
    if let Ok((mut t, mh)) = glow.single_mut() {
        // Glow extends to 14 solar radii, or at least 90 px on screen.
        let half = (r * 14.0).max(km_per_px * 90.0);
        t.translation = translation;
        t.scale = Vec3::ONE;
        if let Some(mut m) = glow_mats.get_mut(&mh.0) {
            m.u.params = Vec4::new(r as f32, half as f32, km_per_px as f32, glow_gain);
        }
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
