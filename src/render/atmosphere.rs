//! Atmosphere shells: a sphere slightly larger than the planet, shaded by a single-scattering
//! ray marcher (`assets/shaders/atmosphere.wesl`).

use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

use super::bodies::{SUN_RADIUS_KM, exposure_scale};
use super::meshes::icosphere;
use crate::astro::{AU_KM, frames};
use crate::catalog::{BodyId, Catalog};
use crate::sim::BodyStates;
use crate::state::{CameraState, ViewSettings};

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct AtmoUniform {
    pub sun_local: Vec4,
    pub radii: Vec4,
    pub rayleigh: Vec4,
    pub mie: Vec4,
    pub absorb: Vec4,
    pub params: Vec4,
    /// Dust veil high in the atmosphere after an impact: rgb tint of the scattered light, w cover 0..1.
    pub dust: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct AtmosphereMaterial {
    #[uniform(0)]
    pub u: AtmoUniform,
}

impl Material for AtmosphereMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/atmosphere.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/atmosphere.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }
    fn specialize(
        _p: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _k: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        // Both faces: the shader keeps front faces from outside and back faces from inside.
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub struct AtmosphereShell {
    pub body: BodyId,
}

pub struct AtmospherePlugin;

impl Plugin for AtmospherePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<AtmosphereMaterial>::default())
            .add_systems(Startup, spawn_atmospheres)
            .add_systems(PostUpdate, update_atmospheres.in_set(super::RenderUpdateSet));
    }
}

fn spawn_atmospheres(
    mut commands: Commands,
    catalog: Res<Catalog>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<AtmosphereMaterial>>,
) {
    let mesh = meshes.add(icosphere(24));
    for b in &catalog.bodies {
        let Some(a) = b.atmosphere else { continue };
        let r = b.radii_km.as_vec3();
        let u = AtmoUniform {
            sun_local: Vec4::ZERO,
            radii: r.extend(b.mean_radius_km as f32),
            rayleigh: Vec3::from_array(a.rayleigh).extend(a.rayleigh_scale_km),
            mie: (Vec3::from_array(a.mie_color) * a.mie).extend(a.mie_scale_km),
            absorb: Vec3::from_array(a.absorption).extend(a.mie_g),
            params: Vec4::new(1.0, a.height_km, 1.0, 1.0),
            dust: Vec4::ZERO,
        };
        let handle = materials.add(AtmosphereMaterial { u });
        commands.spawn((
            Name::new(format!("{} atmosphere", b.name)),
            AtmosphereShell { body: b.id },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(handle),
            Transform::from_scale(r + Vec3::splat(a.height_km)),
            Visibility::Hidden,
            NoFrustumCulling,
        ));
    }
}

fn update_atmospheres(
    catalog: Res<Catalog>,
    states: Res<BodyStates>,
    cam: Res<CameraState>,
    settings: Res<ViewSettings>,
    impacts: Res<crate::impact::ImpactScene>,
    windows: Query<&Window>,
    mut q: Query<(&AtmosphereShell, &MeshMaterial3d<AtmosphereMaterial>, &mut Transform, &mut Visibility)>,
    mut materials: ResMut<Assets<AtmosphereMaterial>>,
) {
    if states.pos.len() != catalog.bodies.len() {
        return;
    }
    let height = windows.iter().next().map_or(1080.0, |w| w.height()) as f64;
    let px_per_rad = height / (2.0 * (cam.fov_y as f64 * 0.5).tan());
    let exposure = exposure_scale(&catalog, &states, &cam, &settings);
    for (shell, mh, mut t, mut vis) in &mut q {
        let id = shell.body;
        let b = catalog.body(id);
        let rel = states.pos[id] - cam.position;
        let px = b.radii_km.max_element() / rel.length().max(1.0) * px_per_rad;
        let visible = settings.show_atmospheres
            && px > 2.0
            && !impacts.destroyed.contains(&id)
            && !(b.key == "venus" && !settings.venus_clouds);
        let want = if visible { Visibility::Visible } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
        if !visible {
            continue;
        }
        t.translation = frames::to_render(rel).as_vec3();
        t.rotation = frames::to_render_quat(states.orient[id]).as_quat();
        let Some(mut m) = materials.get_mut(&mh.0) else { continue };
        let inv = states.orient[id].inverse();
        m.u.sun_local = (inv * -states.pos[id]).as_vec3().extend(SUN_RADIUS_KM);
        m.u.dust = impacts.climate(id).map_or(Vec4::ZERO, |(c, s, _)| {
            let soot = s.aftermath.as_ref().map_or(0.0, |a| a.fire) as f32;
            Vec3::new(0.40, 0.25, 0.14)
                .lerp(Vec3::new(0.13, 0.08, 0.05), soot)
                .extend(1.0 - (-0.35 * c.tau).exp() as f32)
        });
        // Rock vapour above a magma ocean.
        if let Some(g) = impacts.global.get(&id).filter(|g| g.magma > 0.0 && impacts.clock > g.magma_t0) {
            let spread = ((impacts.clock - g.magma_t0) / 1800.0).min(1.0) as f32 * g.magma.min(1.0);
            m.u.dust = Vec3::new(0.34, 0.13, 0.055).extend(0.9 * spread).max(m.u.dust);
        }
        m.u.params.x = (exposure * (AU_KM / states.pos[id].length().max(1.0)).powi(2)) as f32;
    }
}
