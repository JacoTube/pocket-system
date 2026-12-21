//! Planetary rings: radial profiles (measured or analytic), GPU textures with a filtered mip chain,
//! ring meshes and their material.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;

use crate::astro::{AU_KM, frames};
use crate::catalog::{BodyId, Catalog, RingSource};
use crate::data::rings::{RingProfile, parse_ring_profile};
use crate::sim::BodyStates;
use crate::state::{CameraState, ViewSettings};

/// Texels per row of the packed ring textures.
pub const RING_TEX_WIDTH: usize = 8192;

/// One radial sample: normal optical depth and particle properties.
#[derive(Debug, Clone, Copy, Default)]
struct Sample {
    tau: f32,
    /// Particle single-scattering albedo × phase normalisation (0..1).
    albedo: f32,
    /// 0 = neutral grey, 1 = Saturn's B-ring peach.
    redness: f32,
    /// Fraction of the scattering due to fine, forward-scattering dust.
    dust: f32,
}

/// A packed ring texture and the metadata needed to sample it.
#[derive(Debug, Clone)]
pub struct RingTexture {
    pub image: Handle<Image>,
    pub r0_km: f32,
    pub dr_km: f32,
    pub width: usize,
    /// (first row, sample count) of every mip level.
    pub levels: Vec<(u32, u32)>,
    /// Level used for ring shadows on the planet (≈ 8 km resolution).
    pub shadow_level: usize,
}

#[derive(Resource, Default)]
pub struct RingTextures {
    pub saturn: Option<RingTexture>,
    pub uranus: Option<RingTexture>,
    pub neptune: Option<RingTexture>,
    pub jupiter: Option<RingTexture>,
}

impl RingTextures {
    pub fn get(&self, s: RingSource) -> Option<&RingTexture> {
        match s {
            RingSource::SaturnPps => self.saturn.as_ref(),
            RingSource::UranusPps => self.uranus.as_ref(),
            RingSource::Neptune => self.neptune.as_ref(),
            RingSource::Jupiter => self.jupiter.as_ref(),
        }
    }
}

fn smooth_box(r: f32, a: f32, b: f32, edge: f32) -> f32 {
    let s = |x: f32| (x.clamp(0.0, 1.0)) * (x.clamp(0.0, 1.0)) * (3.0 - 2.0 * x.clamp(0.0, 1.0));
    s((r - a) / edge + 0.5) * (1.0 - s((r - b) / edge + 0.5))
}

/// Particle properties across Saturn's rings, following Cassini ISS/VIMS photometry: the C ring and
/// Cassini Division are darker and greyer, the B ring is the brightest and reddest, the A ring is
/// intermediate; the D, F and G rings are dusty.
fn saturn_particles(r: f32, tau: f32) -> Sample {
    // Outside the main rings the 1-km PPS profile is dominated by photon noise (τ ≈ 0.01, spikes
    // to 0.08): subtract the noise floor so only real ringlets (F ring, D-ring structure) remain.
    let tau = if !(74_490.0..=136_800.0).contains(&r) { (tau - 0.04).max(0.0) } else { tau };
    let regions: [(f32, f32, f32, f32, f32); 7] = [
        // (from km, to km, albedo, redness, dust)
        (66_000.0, 74_490.0, 0.30, 0.30, 0.90),   // D ring
        (74_490.0, 91_980.0, 0.17, 0.30, 0.05),   // C ring
        (91_980.0, 99_000.0, 0.48, 0.65, 0.00),   // inner B ring (B1)
        (99_000.0, 117_580.0, 0.62, 0.90, 0.00),  // B ring core
        (117_580.0, 122_170.0, 0.20, 0.30, 0.05), // Cassini Division
        (122_170.0, 136_800.0, 0.42, 0.55, 0.02), // A ring
        (136_800.0, 142_600.0, 0.55, 0.30, 0.60), // F ring region
    ];
    let mut acc = Sample::default();
    let mut w = 0.0;
    for (a, b, alb, red, dust) in regions {
        let k = smooth_box(r, a, b, 250.0);
        acc.albedo += alb * k;
        acc.redness += red * k;
        acc.dust += dust * k;
        w += k;
    }
    if w > 0.0 {
        acc.albedo /= w;
        acc.redness /= w;
        acc.dust /= w;
    }
    // Denser regions of the C ring (plateaus) and of the B ring look brighter and slightly redder.
    let dense = 1.0 - (-tau).exp();
    acc.albedo *= 0.85 + 0.25 * dense;
    acc.redness = (acc.redness + 0.15 * dense).min(1.0);
    acc.tau = tau;
    acc
}

fn uranus_particles(_r: f32, tau: f32) -> Sample {
    // The narrow rings have τ ≳ 0.2; below 0.12 the 1-km profile is photon noise.
    let tau = if tau < 0.12 { 0.0 } else { tau };
    // Uranian ring particles are extremely dark (albedo ~0.02–0.05) and neutral.
    Sample { tau, albedo: 0.06, redness: 0.05, dust: 0.0 }
}

/// Analytic profile for Neptune's rings (Voyager 2 imaging; optical depths from de Pater et al. 2018).
fn neptune_profile() -> Vec<Sample> {
    let r0 = 40_900.0;
    let n = 63_000 - 40_900 + 1;
    (0..n)
        .map(|k| {
            let r = r0 + k as f32;
            let mut tau = 0.0;
            tau += 1.0e-4 * smooth_box(r, 40_900.0, 42_900.0, 300.0); // Galle
            tau += 2.0e-3 * smooth_box(r, 53_143.0, 53_257.0, 20.0); // Le Verrier
            tau += 1.5e-4 * smooth_box(r, 53_200.0, 57_200.0, 200.0); // Lassell
            tau += 4.0e-4 * smooth_box(r, 57_150.0, 57_250.0, 20.0); // Arago
            tau += 4.0e-3 * smooth_box(r, 62_907.0, 62_957.0, 8.0); // Adams
            Sample { tau, albedo: 0.05, redness: 0.25, dust: 0.6 }
        })
        .collect()
}

/// Analytic profile for Jupiter's dusty rings (Ockert-Bell et al. 1999; Burns et al. 1999).
fn jupiter_profile() -> Vec<Sample> {
    let r0 = 92_000.0;
    let n = 226_000 - 92_000 + 1;
    (0..n)
        .map(|k| {
            let r = r0 + k as f32;
            let mut tau = 0.0;
            tau += 1.0e-6 * smooth_box(r, 92_000.0, 122_500.0, 3000.0); // halo
            tau += 5.0e-6 * smooth_box(r, 122_500.0, 129_000.0, 400.0); // main ring
            tau += 1.0e-7 * smooth_box(r, 129_000.0, 182_000.0, 2000.0); // Amalthea gossamer
            tau += 3.0e-8 * smooth_box(r, 129_000.0, 226_000.0, 3000.0); // Thebe gossamer
            Sample { tau, albedo: 0.05, redness: 0.45, dust: 1.0 }
        })
        .collect()
}

/// Builds a mip chain where optical depth is averaged so that transmission is preserved, and the
/// particle properties are averaged weighted by each sample's opacity.
fn mip_chain(level0: Vec<Sample>) -> Vec<Vec<Sample>> {
    let mut levels = vec![level0];
    while levels.last().is_some_and(|l| l.len() > 1) {
        let prev = levels.last().map(Vec::as_slice).unwrap_or(&[]);
        let next: Vec<Sample> = prev
            .chunks(2)
            .map(|c| {
                if c.len() == 1 {
                    return c[0];
                }
                let (a, b) = (c[0], c[1]);
                let ta = (-a.tau).exp();
                let tb = (-b.tau).exp();
                let tau = -((ta + tb) * 0.5).max(1e-12).ln();
                let wa = 1.0 - ta + 1e-9;
                let wb = 1.0 - tb + 1e-9;
                let w = wa + wb;
                Sample {
                    tau,
                    albedo: (a.albedo * wa + b.albedo * wb) / w,
                    redness: (a.redness * wa + b.redness * wb) / w,
                    dust: (a.dust * wa + b.dust * wb) / w,
                }
            })
            .collect();
        levels.push(next);
    }
    levels
}

fn pack(levels: &[Vec<Sample>], width: usize) -> (Vec<f32>, usize, Vec<(u32, u32)>) {
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    let mut row = 0usize;
    for level in levels {
        let rows = level.len().div_ceil(width).max(1);
        offsets.push((row as u32, level.len() as u32));
        for s in level {
            data.extend_from_slice(&[s.tau, s.albedo, s.redness, s.dust]);
        }
        data.resize((row + rows) * width * 4, 0.0);
        row += rows;
    }
    (data, row, offsets)
}

fn make_texture(images: &mut Assets<Image>, r0: f32, dr: f32, level0: Vec<Sample>) -> RingTexture {
    let levels = mip_chain(level0);
    let (data, rows, offsets) = pack(&levels, RING_TEX_WIDTH);
    let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
    let image = Image::new(
        Extent3d { width: RING_TEX_WIDTH as u32, height: rows as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba32Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    // Shadow level ≈ 8 km per sample.
    let shadow_level = ((8.0 / dr).log2().round().max(0.0) as usize).min(offsets.len() - 1);
    RingTexture { image: images.add(image), r0_km: r0, dr_km: dr, width: RING_TEX_WIDTH, levels: offsets, shadow_level }
}

fn profile_samples(p: &RingProfile, f: fn(f32, f32) -> Sample) -> Vec<Sample> {
    p.tau.iter().enumerate().map(|(k, &t)| f(p.r0_km + p.dr_km * k as f32, t)).collect()
}

/// Loads the ring data synchronously at startup (a few hundred kB).
pub fn load_ring_textures(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut out = RingTextures::default();
    let read = |path: &str| -> Option<RingProfile> {
        let bytes = std::fs::read(crate::asset_path(path)).map_err(|e| error!("{path}: {e}")).ok()?;
        parse_ring_profile(&bytes).map_err(|e| error!("{path}: {e}")).ok()
    };
    if let Some(p) = read("data/saturn_rings_tau.bin") {
        out.saturn = Some(make_texture(&mut images, p.r0_km, p.dr_km, profile_samples(&p, saturn_particles)));
    }
    if let Some(p) = read("data/uranus_rings_tau.bin") {
        out.uranus = Some(make_texture(&mut images, p.r0_km, p.dr_km, profile_samples(&p, uranus_particles)));
    }
    out.neptune = Some(make_texture(&mut images, 40_900.0, 1.0, neptune_profile()));
    out.jupiter = Some(make_texture(&mut images, 92_000.0, 1.0, jupiter_profile()));
    commands.insert_resource(out);
}

// ------------------------------------------------------------------ material

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct RingUniform {
    /// xyz: Sun relative to the planet centre, body-fixed km; w: solar radius.
    pub sun_local: Vec4,
    /// xyz: planet semi-axes (km); w: irradiance.
    pub planet: Vec4,
    /// x: r0, y: dr, z: texture width, w: number of levels.
    pub tex: Vec4,
    /// (row, len) pairs for up to 24 levels.
    pub levels: [Vec4; 12],
    /// x: Neptune arcs enabled, y: current longitude of the arcs' centre (rad, body-fixed frame is not
    /// used: measured from the planet's +X axis at J2000 orientation), z, w: unused.
    pub arcs: Vec4,
    /// x: inner radius, y: outer radius (km), z: planet albedo for planetshine, w: unused.
    pub extent: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct RingMaterial {
    #[uniform(0)]
    pub u: RingUniform,
    #[texture(1, sample_type = "float", filterable = false)]
    pub profile: Handle<Image>,
}

impl Material for RingMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/rings.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/rings.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        // Rings are visible from both faces, and they write depth so that orbit lines, stars and
        // haze behind them are hidden (transparent gaps hide them too; a negligible error).
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_write_enabled = Some(true);
        }
        Ok(())
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub struct RingEntity {
    pub planet: BodyId,
}

#[derive(Component, Debug, Clone)]
pub struct RingMaterialHandle(pub Handle<RingMaterial>);

/// Flat annulus in the XY plane (z = 0), radii in km.
fn annulus(inner: f32, outer: f32, segments: u32, rings: u32) -> Mesh {
    let mut pos = Vec::new();
    let mut nrm = Vec::new();
    let mut idx = Vec::new();
    for j in 0..=rings {
        let r = inner + (outer - inner) * j as f32 / rings as f32;
        for i in 0..segments {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            pos.push([r * a.cos(), r * a.sin(), 0.0]);
            nrm.push([0.0, 0.0, 1.0]);
        }
    }
    for j in 0..rings {
        for i in 0..segments {
            let a = j * segments + i;
            let b = j * segments + (i + 1) % segments;
            let c = a + segments;
            let d = b + segments;
            idx.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
    m.insert_indices(Indices::U32(idx));
    m
}

pub fn spawn_rings(
    mut commands: Commands,
    catalog: Res<Catalog>,
    textures: Res<RingTextures>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<RingMaterial>>,
) {
    for b in &catalog.bodies {
        let Some(spec) = b.rings else { continue };
        let Some(tex) = textures.get(spec.source) else { continue };
        let mut u = RingUniform {
            tex: Vec4::new(tex.r0_km, tex.dr_km, tex.width as f32, tex.levels.len().min(24) as f32),
            ..default()
        };
        for (k, (row, len)) in tex.levels.iter().take(24).enumerate() {
            let v = &mut u.levels[k / 2];
            if k % 2 == 0 {
                v.x = *row as f32;
                v.y = *len as f32;
            } else {
                v.z = *row as f32;
                v.w = *len as f32;
            }
        }
        u.planet = b.radii_km.as_vec3().extend(1.0);
        u.extent = Vec4::new(spec.inner_km as f32, spec.outer_km as f32, b.geometric_albedo.unwrap_or(0.4) as f32, 0.0);
        if spec.source == RingSource::Neptune {
            // Adams ring arcs: centred near 247° (Fraternité) at the Voyager epoch; mean motion 820.1194°/day.
            u.arcs = Vec4::new(1.0, 247f32.to_radians(), 0.0, 0.0);
        }
        let mat = materials.add(RingMaterial { u, profile: tex.image.clone() });
        let mesh = meshes.add(annulus(spec.inner_km as f32, spec.outer_km as f32, 720, 8));
        commands.spawn((
            Name::new(format!("{} rings", b.name)),
            RingEntity { planet: b.id },
            RingMaterialHandle(mat.clone()),
            Mesh3d(mesh),
            MeshMaterial3d(mat),
            Transform::default(),
            Visibility::Hidden,
            NoFrustumCulling,
        ));
    }
}

pub fn update_rings(
    catalog: Res<Catalog>,
    states: Res<BodyStates>,
    cam: Res<CameraState>,
    settings: Res<ViewSettings>,
    clock: Res<crate::sim::SimClock>,
    mut q: Query<(&RingEntity, &RingMaterialHandle, &mut Transform, &mut Visibility)>,
    mut materials: ResMut<Assets<RingMaterial>>,
) {
    if states.pos.len() != catalog.bodies.len() {
        return;
    }
    let exposure = super::bodies::exposure_scale(&catalog, &states, &cam, &settings);
    let height_px = 1080.0;
    let px_per_rad = height_px / (2.0 * (cam.fov_y as f64 * 0.5).tan());
    for (re, mh, mut t, mut vis) in &mut q {
        let id = re.planet;
        let b = catalog.body(id);
        let rel = states.pos[id] - cam.position;
        let outer = b.rings.map_or(0.0, |r| r.outer_km);
        let px = outer / rel.length().max(1.0) * px_per_rad;
        let visible = settings.show_rings && px > 1.0;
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
        m.u.sun_local = (inv * -states.pos[id]).as_vec3().extend(super::bodies::SUN_RADIUS_KM);
        let r_sun = states.pos[id].length();
        m.u.planet.w = (exposure * (AU_KM / r_sun).powi(2)) as f32;
        if m.u.arcs.x > 0.5 {
            // Longitude of the arcs, propagated in f64 from the Voyager 2 epoch (1989-08-25).
            // Inertial longitude in Neptune's equatorial frame, converted to the rotating body-fixed
            // frame by subtracting the prime-meridian angle W. The epoch longitude is approximate.
            let lon = 247.0 + 820.1194 * (clock.jd - 2_447_763.5);
            let (_, _, w) = crate::astro::rotation::RotationModel::Neptune.evaluate(clock.jd);
            m.u.arcs.y = (lon - w).rem_euclid(360.0).to_radians() as f32;
        }
    }
}
