//! Rendering: bodies, rings, the Sun, sky, small-body belts and orbit lines.

pub mod atmosphere;
pub mod belts;
pub mod bodies;
pub mod comets;
pub mod meshes;
pub mod mipmaps;
pub mod orbits;
pub mod point_meshes;
pub mod rings;
pub mod sky;
pub mod sun;

use bevy::prelude::*;

/// Ordering of the per-frame render updates (after the camera has moved).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RenderUpdateSet;

pub struct PocketSystemRenderPlugin;

impl Plugin for PocketSystemRenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<bodies::BodyMaterial>::default(),
            MaterialPlugin::<rings::RingMaterial>::default(),
            mipmaps::MipmapPlugin,
            sun::SunPlugin,
            sky::SkyPlugin,
            belts::BeltsPlugin,
            atmosphere::AtmospherePlugin,
            comets::CometsPlugin,
        ))
        .add_systems(Startup, configure_gizmos)
        .add_systems(Startup, (rings::load_ring_textures, bodies::spawn_bodies, rings::spawn_rings).chain())
        .configure_sets(PostUpdate, RenderUpdateSet.before(bevy::transform::TransformSystems::Propagate))
        .add_systems(
            PostUpdate,
            (
                bodies::update_body_transforms,
                bodies::update_body_materials,
                rings::update_rings,
                orbits::draw_orbits,
                sort_background,
            )
                .chain()
                .in_set(RenderUpdateSet),
        );
    }
}

fn configure_gizmos(mut store: ResMut<GizmoConfigStore>) {
    let (config, _) = store.config_mut::<DefaultGizmoConfigGroup>();
    config.line.width = 1.4;
}

/// Stars and belt points compute their positions in the vertex shader and ignore the model
/// transform; their transform only drives transparent sorting. Placing it far along the view
/// direction makes them draw first, so rings and atmospheres composite over them.
fn sort_background(
    camera: Query<&Transform, (With<crate::state::MainCamera>, Without<sky::SkyStars>, Without<belts::Belt>)>,
    mut q: Query<&mut Transform, Or<(With<sky::SkyStars>, With<belts::Belt>)>>,
) {
    let Ok(cam) = camera.single() else { return };
    let far = cam.forward().as_vec3() * 1.0e13;
    for mut t in &mut q {
        t.translation = far;
    }
}
