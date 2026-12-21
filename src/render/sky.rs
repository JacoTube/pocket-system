//! Sky rendering: star billboards and the Milky Way background sphere.

use bevy::{
    camera::visibility::NoFrustumCulling,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError},
    shader::ShaderRef,
};

use crate::data::stars::parse_stars;
use crate::render::point_meshes::star_mesh;
use crate::state::{CameraState, ViewSettings};

// ---------------------------------------------------------------- Star material

/// Uniform block for the star point-sprite shader.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct StarUniform {
    /// `x`: brightness multiplier, `y`: px per radian, `z`: min star radius (px), `w`: visible (1/0).
    pub params: Vec4,
}

/// Material for rendering stars as additive billboard point sprites.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct StarMaterial {
    #[uniform(0)]
    pub u: StarUniform,
}

impl Material for StarMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/stars.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/stars.wesl".into()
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
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
        ])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

// ---------------------------------------------------------------- Milky Way material

/// Uniform block for the Milky Way background shader.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct MilkyWayUniform {
    /// `x`: brightness multiplier, `y`: visible (1/0), `z`/`w`: unused.
    pub params: Vec4,
}

/// Material for the Milky Way equirectangular background sphere.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct MilkyWayMaterial {
    #[uniform(0)]
    pub u: MilkyWayUniform,
    #[texture(1)]
    #[sampler(2)]
    pub texture: Handle<Image>,
}

impl Material for MilkyWayMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/milky_way.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/milky_way.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

// ---------------------------------------------------------------- Plugin

/// Bevy plugin that registers sky materials and spawns / updates sky entities.
pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<StarMaterial>::default())
            .add_plugins(MaterialPlugin::<MilkyWayMaterial>::default())
            .add_systems(Startup, spawn_sky)
            .add_systems(Update, update_sky);
    }
}

/// Marker component for the star billboard mesh entity.
#[derive(Component)]
pub struct SkyStars;

/// Marker component for the Milky Way sphere entity.
#[derive(Component)]
pub struct SkyMilkyWay;

// ---------------------------------------------------------------- Startup

fn spawn_sky(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut star_materials: ResMut<Assets<StarMaterial>>,
    mut mw_materials: ResMut<Assets<MilkyWayMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    // ---- Stars
    let path = crate::asset_path("data/stars.bin");
    match std::fs::read(&path) {
        Ok(bytes) => match parse_stars(&bytes) {
            Ok(stars) => {
                if !stars.is_empty() {
                    let mesh = star_mesh(&stars);
                    let material = StarMaterial { u: StarUniform { params: Vec4::new(1.0, 0.0, 1.2, 1.0) } };
                    let handle = star_materials.add(material);
                    commands.spawn((
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(handle),
                        Transform::default(),
                        NoFrustumCulling,
                        SkyStars,
                    ));
                }
            }
            Err(e) => {
                error!("Failed to parse stars.bin: {e}");
            }
        },
        Err(e) => {
            error!("Failed to read {}: {e}", path.display());
        }
    }

    // ---- Milky Way
    let mw_mesh = Sphere::new(1.0).mesh().uv(128, 64);
    let mw_material = MilkyWayMaterial {
        u: MilkyWayUniform { params: Vec4::new(1.0, 1.0, 0.0, 0.0) },
        texture: asset_server.load("textures/milky_way.jpg"),
    };
    let mw_handle = mw_materials.add(mw_material);
    commands.spawn((
        Mesh3d(meshes.add(mw_mesh)),
        MeshMaterial3d(mw_handle),
        Transform::default(),
        NoFrustumCulling,
        SkyMilkyWay,
    ));
}

// ---------------------------------------------------------------- Update

/// Tracks the last values pushed to uniforms so we only call `get_mut` on change.
#[derive(Default)]
struct LastSkyValues {
    star_brightness: f32,
    show_stars: bool,
    show_milky_way: bool,
    px_per_radian: f32,
}

fn update_sky(
    settings: Res<ViewSettings>,
    camera_state: Res<CameraState>,
    windows: Query<&Window>,
    mut star_materials: ResMut<Assets<StarMaterial>>,
    mut mw_materials: ResMut<Assets<MilkyWayMaterial>>,
    star_q: Query<&MeshMaterial3d<StarMaterial>>,
    mw_q: Query<&MeshMaterial3d<MilkyWayMaterial>>,
    mut last: Local<LastSkyValues>,
) {
    // Compute px per radian from the primary window and camera FOV.
    let px_per_radian = windows
        .iter()
        .next()
        .map(|w| {
            let h = w.height();
            let half_fov = (camera_state.fov_y * 0.5).tan();
            if half_fov > 1e-6 { h / (2.0 * half_fov) } else { 0.0 }
        })
        .unwrap_or(0.0);

    let star_changed = settings.star_brightness != last.star_brightness
        || settings.show_stars != last.show_stars
        || px_per_radian != last.px_per_radian;

    if star_changed {
        for mat_handle in &star_q {
            if let Some(mut mat) = star_materials.get_mut(&mat_handle.0) {
                mat.u.params.x = settings.star_brightness;
                mat.u.params.y = px_per_radian;
                mat.u.params.z = 1.2;
                mat.u.params.w = if settings.show_stars { 1.0 } else { 0.0 };
            }
        }
    }

    let mw_changed = settings.show_milky_way != last.show_milky_way;
    if mw_changed {
        for mat_handle in &mw_q {
            if let Some(mut mat) = mw_materials.get_mut(&mat_handle.0) {
                mat.u.params.y = if settings.show_milky_way { 1.0 } else { 0.0 };
            }
        }
    }

    last.star_brightness = settings.star_brightness;
    last.show_stars = settings.show_stars;
    last.show_milky_way = settings.show_milky_way;
    last.px_per_radian = px_per_radian;
}
