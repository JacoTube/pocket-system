//! Body entities: material, spawning, floating-origin transforms, level of detail and per-frame
//! lighting uniforms.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::ImageLoaderSettings;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use super::meshes::{self, LOD_MIN_PX, SphereLods};
use super::mipmaps::MipmapQueue;
use super::rings::RingTextures;
use crate::astro::{AU_KM, frames};
use crate::catalog::{BodyId, BodyKind, Catalog, Photometry, ShapeSpec, SurfaceSpec};
use crate::sim::BodyStates;
use crate::state::{CameraState, ViewSettings};

pub const SUN_RADIUS_KM: f32 = 695_700.0;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct BodyUniform {
    pub sun_local: Vec4,
    pub radii: Vec4,
    pub light: Vec4,
    pub photometry: Vec4,
    pub maps: Vec4,
    pub maps2: Vec4,
    pub tint: Vec4,
    pub procedural: Vec4,
    pub extinction: Vec4,
    pub occluders: [Vec4; 4],
    pub planetshine: Vec4,
    pub ring: Vec4,
    pub ring_level: Vec4,
    /// Impact craters (see `crate::impact::surface`): xyz unit centre (body-fixed), w final radius km (0 = none).
    pub craters: [Vec4; 4],
    /// x: age s (impact time since contact), y: final depth km, z: rim height km, w: transient radius km.
    pub crater_a: [Vec4; 4],
    /// x: formation time s, y: melt glow 0..1, z: air-blast front speed km/s (0 = airless), w: blast max radius km.
    pub crater_b: [Vec4; 4],
    /// x: fire (thermal ignition) radius km, y: seismic magnitude (0 = none), z: surface gravity km/s², w: ray seed.
    pub crater_c: [Vec4; 4],
    /// Fireball lighting the ground: x radius km, y time of maximum s, z height km.
    pub crater_d: [Vec4; 4],
    /// Dust veil: x optical depth, y and z half-widths in longitude and latitude (rad), w drift (rad).
    pub crater_e: [Vec4; 4],
    /// x: regrowth on the ejecta 0..1, y: burn scar 0..1, z: city lights back 0..1, w: water depth km.
    pub crater_f: [Vec4; 4],
    /// x: re-entry glow 0..1, y: global firestorm 0..1, z: magma ocean 0..1, w: emission scale.
    pub global_fx: Vec4,
    /// x: soot fraction of the dust, y: temperature change K, z: dead vegetation 0..1, w: city lights 0..1.
    pub climate: Vec4,
    /// Explosion cloud casting a shadow: xyz centre (body-fixed km), w radius (0 = none).
    pub cloud_shadow: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct BodyMaterial {
    #[uniform(0)]
    pub u: BodyUniform,
    #[texture(1)]
    #[sampler(2)]
    pub color: Option<Handle<Image>>,
    #[texture(3)]
    #[sampler(4)]
    pub night: Option<Handle<Image>>,
    #[texture(5)]
    #[sampler(6)]
    pub clouds: Option<Handle<Image>>,
    #[texture(7)]
    #[sampler(8)]
    pub specular: Option<Handle<Image>>,
    #[texture(9)]
    #[sampler(10)]
    pub normal: Option<Handle<Image>>,
    #[texture(11, sample_type = "float", filterable = false)]
    pub ring: Option<Handle<Image>>,
}

impl Material for BodyMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/body.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/body.wesl".into()
    }
}

/// Links an entity to the catalogue body it represents.
#[derive(Component, Debug, Clone, Copy)]
pub struct BodyEntity {
    pub id: BodyId,
}

/// The material handle of a body entity.
#[derive(Component, Debug, Clone)]
pub struct BodyMaterialHandle(pub Handle<BodyMaterial>);

/// Bodies whose mesh is one of the shared LOD spheres (irregular shapes keep their own mesh).
#[derive(Component, Debug, Clone, Copy)]
pub struct UsesSphereLod(pub usize);

/// Shadow casters for each body (computed once from the catalogue).
#[derive(Resource, Default)]
pub struct Occluders(pub Vec<Vec<BodyId>>);

/// Per-frame exposure scale applied to sunlight: `light = EXPOSURE_KEY * (r_ref / r)^2 * 2^ev`.
pub const EXPOSURE_KEY: f32 = 4.5;

pub fn spawn_bodies(
    mut commands: Commands,
    catalog: Res<Catalog>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BodyMaterial>>,
    asset_server: Res<AssetServer>,
    mut mipmaps: ResMut<MipmapQueue>,
    rings: Res<RingTextures>,
) {
    let lods = meshes::build_sphere_lods(&mut meshes);
    let load = |path: &'static str, srgb: bool, mipmaps: &mut MipmapQueue| -> Handle<Image> {
        let h: Handle<Image> = if srgb {
            asset_server.load(path)
        } else {
            asset_server.load_builder().with_settings(|s: &mut ImageLoaderSettings| s.is_srgb = false).load(path)
        };
        mipmaps.request(&h, true);
        h
    };

    let mut occluders = vec![Vec::new(); catalog.bodies.len()];
    for b in &catalog.bodies {
        if b.kind == BodyKind::Star {
            continue; // The Sun has its own renderer.
        }
        let id = b.id;
        // Shadow casters: a planet's four largest moons, a moon's parent and largest siblings.
        let mut casters: Vec<BodyId> = Vec::new();
        let big = |ids: &[BodyId]| -> Vec<BodyId> {
            let mut v: Vec<BodyId> =
                ids.iter().copied().filter(|&c| c != id && catalog.body(c).mean_radius_km > 100.0).collect();
            v.sort_by(|a, b| catalog.body(*b).mean_radius_km.total_cmp(&catalog.body(*a).mean_radius_km));
            v
        };
        if let Some(p) = b.parent.filter(|&p| catalog.body(p).kind != BodyKind::Star) {
            casters.push(p);
            casters.extend(big(catalog.children(p)).into_iter().take(3));
        } else {
            casters.extend(big(catalog.children(id)).into_iter().take(4));
        }
        casters.truncate(4);
        occluders[id] = casters;

        let mut u = BodyUniform {
            radii: Vec4::new(b.radii_km.x as f32, b.radii_km.y as f32, b.radii_km.z as f32, b.mean_radius_km as f32),
            climate: Vec4::W,
            ..default()
        };
        let mut mat =
            BodyMaterial { u, color: None, night: None, clouds: None, specular: None, normal: None, ring: None };
        match &b.surface {
            SurfaceSpec::Textured { color, night, clouds, specular, normal, tint } => {
                mat.color = Some(load(color, true, &mut mipmaps));
                mat.night = night.map(|p| load(p, true, &mut mipmaps));
                mat.clouds = clouds.map(|p| load(p, true, &mut mipmaps));
                mat.specular = specular.map(|p| load(p, false, &mut mipmaps));
                mat.normal = normal.map(|p| load(p, false, &mut mipmaps));
                u.tint = Vec4::new(tint[0], tint[1], tint[2], 0.0);
                u.maps = Vec4::new(
                    1.0,
                    mat.night.is_some() as u8 as f32,
                    mat.clouds.is_some() as u8 as f32,
                    mat.specular.is_some() as u8 as f32,
                );
                u.maps2.x = mat.normal.is_some() as u8 as f32;
            }
            SurfaceSpec::Procedural { color, contrast, crater_density } => {
                u.tint = Vec4::new(color[0], color[1], color[2], *contrast);
                u.maps2.y = 1.0;
                u.procedural = Vec4::new(*crater_density, (id as f32 * 7.31) % 97.0, 0.0, 0.0);
            }
        }
        // Solid surfaces get fine mottling close up; clouds and gas stay smooth.
        u.procedural.w =
            !matches!(b.key.as_str(), "venus" | "jupiter" | "saturn" | "uranus" | "neptune" | "titan") as u8 as f32;
        u.maps2.w = 1.0;
        u.photometry = match b.photometry {
            Photometry::LunarLambert => Vec4::new(0.0, 0.0, 0.0, 0.0),
            Photometry::Lambert => Vec4::new(1.0, 0.0, 0.0, 0.0),
            Photometry::Minnaert(k) => Vec4::new(2.0, k, 0.0, 0.0),
        };
        if b.key == "earth" {
            u.photometry.w = 1.0 / 400.0; // slow cloud drift (fraction of a turn per day)
        }
        if let Some(a) = &b.atmosphere {
            // Vertical optical depth = β·H summed over Rayleigh, Mie and absorption.
            let r = Vec3::from_array(a.rayleigh) * a.rayleigh_scale_km;
            let m = Vec3::splat(a.mie * 1.11) * a.mie_scale_km;
            let o = Vec3::from_array(a.absorption) * 15.0;
            let tau = (r + m + o).min(Vec3::splat(3.0));
            u.extinction = tau.extend(1.0);
        }
        if let Some(ring) = b.rings.and_then(|rs| rings.get(rs.source)) {
            mat.ring = Some(ring.image.clone());
            u.maps2.z = 1.0;
            u.ring = Vec4::new(ring.r0_km, ring.dr_km, ring.width as f32, 0.0);
            let lvl = ring.shadow_level;
            u.ring_level = Vec4::new(ring.levels[lvl].0 as f32, ring.levels[lvl].1 as f32, (1u32 << lvl) as f32, 0.0);
        }
        // Light gain: textures are photographs, so they already carry albedo; procedural colours too.
        u.light = Vec4::new(1.0, 2.0e-4, 0.6, 1.0);
        mat.u = u;

        let (mesh, lod) = match b.shape {
            ShapeSpec::Irregular { roughness } => {
                (meshes.add(meshes::irregular((id as u32).wrapping_mul(2_654_435_761), roughness)), None)
            }
            ShapeSpec::Ellipsoid => (lods.levels[1].clone(), Some(1)),
        };
        let handle = materials.add(mat);
        let mut e = commands.spawn((
            Name::new(b.name.clone()),
            BodyEntity { id },
            BodyMaterialHandle(handle.clone()),
            Mesh3d(mesh),
            MeshMaterial3d(handle),
            Transform::from_scale(b.radii_km.as_vec3()),
            Visibility::Hidden,
            NoFrustumCulling,
        ));
        if let Some(l) = lod {
            e.insert(UsesSphereLod(l));
        }
    }
    commands.insert_resource(lods);
    commands.insert_resource(Occluders(occluders));
}

/// Writes floating-origin transforms, picks the LOD and hides sub-pixel bodies.
pub fn update_body_transforms(
    catalog: Res<Catalog>,
    states: Res<BodyStates>,
    cam: Res<CameraState>,
    settings: Res<ViewSettings>,
    lods: Res<SphereLods>,
    windows: Query<&Window>,
    impacts: Option<Res<crate::impact::ImpactScene>>,
    mut q: Query<(&BodyEntity, &mut Transform, &mut Visibility, Option<&mut UsesSphereLod>, &mut Mesh3d)>,
) {
    if states.pos.len() != catalog.bodies.len() {
        return;
    }
    let height = windows.iter().next().map_or(1080.0, |w| w.height());
    let px_per_rad = height / (2.0 * (cam.fov_y * 0.5).tan());
    for (be, mut t, mut vis, lod, mut mesh) in &mut q {
        let b = catalog.body(be.id);
        let rel = states.pos[be.id] - cam.position;
        let dist = rel.length();
        let px = (b.radii_km.max_element() / dist.max(1e-3)) as f32 * px_per_rad;
        let hidden_minor = !b.major && !settings.show_minor_moons && cam.focus != Some(be.id);
        // Bodies smaller than ~0.6 px are drawn as markers by the UI instead.
        let destroyed = impacts.as_ref().is_some_and(|s| s.destroyed.contains(&be.id));
        let visible = px > 0.6 && !hidden_minor && !destroyed;
        let want = if visible { Visibility::Visible } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
        if !visible {
            continue;
        }
        t.translation = frames::to_render(rel).as_vec3();
        t.rotation = frames::to_render_quat(states.orient[be.id]).as_quat();
        t.scale = b.radii_km.as_vec3();
        if let Some(mut lod) = lod {
            let level = LOD_MIN_PX.iter().rposition(|&m| px >= m).unwrap_or(0);
            if lod.0 != level {
                lod.0 = level;
                mesh.0 = lods.levels[level].clone();
            }
        }
    }
}

/// Updates lighting uniforms (Sun, shadows, exposure). Runs every frame but only touches the
/// materials of bodies that are currently visible.
#[allow(clippy::too_many_arguments)]
pub fn update_body_materials(
    catalog: Res<Catalog>,
    states: Res<BodyStates>,
    cam: Res<CameraState>,
    settings: Res<ViewSettings>,
    occluders: Res<Occluders>,
    clock: Res<crate::sim::SimClock>,
    q: Query<(&BodyEntity, &BodyMaterialHandle, &Visibility)>,
    mut materials: ResMut<Assets<BodyMaterial>>,
) {
    if states.pos.len() != catalog.bodies.len() {
        return;
    }
    let exposure = exposure_scale(&catalog, &states, &cam, &settings);
    for (be, mh, vis) in &q {
        if *vis == Visibility::Hidden {
            continue;
        }
        let id = be.id;
        let b = catalog.body(id);
        let inv = states.orient[id].inverse();
        let to_local = |p: DVec3| -> Vec3 { (inv * (p - states.pos[id])).as_vec3() };
        let sun_local = to_local(DVec3::ZERO);
        let r_sun = states.pos[id].length().max(1.0);
        let irradiance = (exposure * (AU_KM / r_sun).powi(2)) as f32;

        let mut occ = [Vec4::ZERO; 4];
        for (k, &o) in occluders.0[id].iter().enumerate() {
            let ob = catalog.body(o);
            occ[k] = to_local(states.pos[o]).extend(ob.mean_radius_km as f32);
        }
        // Planetshine: light reflected by the parent planet onto the night side of a moon.
        let mut shine = Vec4::ZERO;
        if let Some(p) = b.parent.filter(|&p| catalog.body(p).kind != BodyKind::Star) {
            let pb = catalog.body(p);
            let to_parent = states.pos[p] - states.pos[id];
            let d = to_parent.length();
            let parent_phase = (-states.pos[p]).normalize().dot(-to_parent / d); // cos of phase seen from the moon
            let albedo = pb.geometric_albedo.unwrap_or(0.3);
            let solid = (pb.mean_radius_km / d).powi(2);
            let illum = (1.0 + parent_phase) * 0.5;
            let intensity = irradiance as f64 * albedo * solid * illum;
            shine = (inv * (to_parent / d)).as_vec3().extend(intensity as f32);
        }

        let Some(mut m) = materials.get_mut(&mh.0) else { continue };
        let has_ring_tex = m.ring.is_some();
        let u = &mut m.u;
        u.sun_local = sun_local.extend(SUN_RADIUS_KM);
        u.light.x = irradiance;
        u.photometry.z = (clock.jd - crate::astro::time::J2000_JD) as f32;
        u.occluders = occ;
        u.planetshine = shine;
        if b.key == "venus" {
            u.maps2.w = if settings.venus_clouds { 0.0 } else { 1.0 };
            u.maps.z = if settings.venus_clouds { 1.0 } else { 0.0 };
        }
        // Sunlight reddening through the atmosphere only when atmospheres are shown (lets the user
        // see Titan's surface map with the haze switched off).
        if b.atmosphere.is_some() {
            u.extinction.w = if settings.show_atmospheres { 1.0 } else { 0.0 };
        }
        u.maps2.z = if b.rings.is_some() && settings.show_rings && has_ring_tex { 1.0 } else { 0.0 };
    }
}

/// Exposure so that the focused body is well exposed (a camera adapting to the local sunlight).
pub fn exposure_scale(catalog: &Catalog, states: &BodyStates, cam: &CameraState, settings: &ViewSettings) -> f64 {
    let ev = 2f64.powf(settings.exposure_ev as f64);
    if !settings.auto_exposure {
        return EXPOSURE_KEY as f64 * ev;
    }
    let reference = cam
        .focus
        .filter(|&f| catalog.body(f).kind != BodyKind::Star)
        .map(|f| states.pos[f].length())
        .unwrap_or(AU_KM)
        .max(0.3 * AU_KM);
    EXPOSURE_KEY as f64 * (reference / AU_KM).powi(2) * ev
}
