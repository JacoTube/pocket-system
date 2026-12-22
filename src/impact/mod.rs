//! Impact simulator: throw an impactor at a body and watch the consequences.
//!
//! - [`physics`]: the Earth Impact Effects Program model (Collins, Melosh & Marcus 2005), generalised.
//! - [`emitters`] + [`particles`]: GPU particles (entry trail, fireball, ejecta curtain, plumes, debris).
//! - Surface scars and global effects are drawn by the body shader from fields this module writes into
//!   each body's material (`crater*`, `global_fx`).
//!
//! Time: impacts run on their own clock ("impact time", seconds since contact) so the spectacle can be
//! slowed down around the moment of impact and sped up for the aftermath, independently of the
//! simulation clock, which is paused while an impact plays.

pub mod aftermath;
pub mod cloud;
pub mod emitters;
pub mod geography;
pub mod particles;
pub mod physics;
pub mod ui;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::camera::visibility::NoFrustumCulling;
use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;

use crate::astro::frames;
use crate::camera::{CameraRig, View};
use crate::catalog::{BodyId, BodyKind, Catalog, RotationSpec};
use crate::render::bodies::{BodyEntity, BodyMaterial, BodyMaterialHandle, EXPOSURE_KEY};
use crate::sim::{BodyStates, SimClock};
use crate::state::{CameraCommand, CameraState, MainCamera, ViewSettings};
use aftermath::{Aftermath, Climate};
use cloud::{CloudMaterial, CloudUniform, Explosion};
use particles::{ParticleMaterial, ParticleUniform};
use physics::{Atmosphere, CraterKind, Fate, Impactor, Outcome, Surface, Target};

/// Seconds of the impact clock per simulated day.
const DAY: f64 = aftermath::DAY;
const AU_KM: f64 = 149_597_870.7;
const GM_SUN: f64 = 1.327_124_400_18e11; // km^3/s^2
/// Most scars kept per body (the body shader has room for four).
const MAX_SCARS: usize = 4;

// ---------------------------------------------------------------- state

/// What the user has set up in the Impact window.
#[derive(Resource, Debug, Clone)]
pub struct ImpactSettings {
    pub open: bool,
    pub diameter_m: f64,
    pub density: f64,
    pub velocity_km_s: f64,
    /// Angle of the trajectory above the horizon, degrees.
    pub angle_deg: f64,
    /// Direction the impactor comes FROM, clockwise from north, degrees.
    pub azimuth_deg: f64,
    pub lat_deg: f64,
    pub lon_deg: f64,
    /// Water depth at the impact point (0 = land). Only offered for bodies with oceans.
    pub ocean_depth_m: f64,
    /// Latitude and longitude under the mouse while choosing the impact point.
    pub hover: Option<(f64, f64)>,
    /// While an impact plays, hide everything but the scene and a small control bar.
    pub immersive: bool,
    /// The camera follows the action until the user moves it.
    pub auto_camera: bool,
    /// Carry on after the explosion through the following days, years and decades.
    pub show_aftermath: bool,
    /// Time runs slowly near the moment of impact and speeds up afterwards.
    pub cinematic: bool,
    /// Cinematic pace (e-foldings of impact time per real second).
    pub cinematic_pace: f64,
    /// Fixed playback rate when not cinematic (impact seconds per real second).
    pub rate: f64,
    pub particle_budget: usize,
    /// Distance of the imaginary witness in the report, km.
    pub observer_km: f64,
    /// Body the next impact targets (defaults to the selection).
    pub target: Option<BodyId>,
}

impl Default for ImpactSettings {
    fn default() -> Self {
        Self {
            open: false,
            diameter_m: 1000.0,
            density: 3000.0,
            velocity_km_s: 20.0,
            angle_deg: 45.0,
            azimuth_deg: 270.0,
            lat_deg: 20.0,
            lon_deg: -60.0,
            ocean_depth_m: 0.0,
            hover: None,
            immersive: true,
            auto_camera: true,
            show_aftermath: true,
            cinematic: true,
            cinematic_pace: 0.9,
            rate: 1.0,
            particle_budget: 160_000,
            observer_km: 100.0,
            target: None,
        }
    }
}

/// A crater or scar left on a body.
#[derive(Debug, Clone)]
pub struct Scar {
    /// Impact-clock time of contact.
    pub t0: f64,
    pub center: DVec3,
    pub final_radius_km: f32,
    pub depth_km: f32,
    pub rim_km: f32,
    pub transient_radius_km: f32,
    pub formation_time: f32,
    pub melt: f32,
    pub blast_speed: f32,
    pub blast_max_km: f32,
    pub fire_radius_km: f32,
    pub magnitude: f32,
    /// Fireball that lights up the surroundings: radius km, time of maximum s, height km.
    pub fireball: Vec3,
    /// Altitude of an airburst, km (0 when it reached the ground).
    pub burst_km: f32,
    /// Surface gravity, km/s² (ejecta fallout spreads ballistically).
    pub gravity: f32,
    pub seed: f32,
    /// Depth of the sea at the impact point, km (0 on land).
    pub water_km: f32,
    /// Climate response of the planet (bodies with a real atmosphere).
    pub aftermath: Option<Arc<Aftermath>>,
    /// Radius of the plume that carries the dust aloft, radians.
    pub plume: f64,
    /// Time the explosion cloud takes to disperse into the veil, s.
    pub cloud_life: f64,
    /// Size of the impactor, for the marker on the map.
    pub diameter_m: f64,
}

/// Whole-planet consequences, each ramping in over time after contact.
#[derive(Debug, Clone, Copy, Default)]
pub struct GlobalFx {
    pub t0: f64,
    /// Glow of the sky from ejecta falling back everywhere.
    pub reentry: f32,
    pub fire: f32,
    pub magma: f32,
    /// When the surface started to melt.
    pub magma_t0: f64,
    /// Impact-clock time after which the body is gone (Fate::Disrupted).
    pub destroy_at: Option<f64>,
}

/// An impact being played.
pub struct ActiveImpact {
    pub body: BodyId,
    pub t0: f64,
    /// Impact time at which playback started (negative: the approach).
    pub start: f64,
    /// Impact time after which the show is over.
    pub end: f64,
    pub point: DVec3,
    /// Distance of the impact point from the body centre, km.
    pub radius_km: f64,
    /// Top of the atmosphere, km (0 without one): returning ejecta glow below it.
    pub atmosphere_top_km: f32,
    pub travel_dir: DVec3,
    pub impactor: Impactor,
    pub particles: Entity,
    pub particle_material: Handle<ParticleMaterial>,
    /// The explosion cloud (bodies with an atmosphere).
    pub cloud: Option<ActiveCloud>,
    pub rock: Entity,
    pub rock_material: Handle<StandardMaterial>,
    /// Impact time at which the impactor stops being a single rock (contact, breakup or airburst).
    pub rock_end: f64,
    pub entry_speed_km_s: f64,
    /// Simulated date at contact.
    pub jd: f64,
    /// Days after contact when the date starts moving on by whole days: at once, or after the sunrise when
    /// the impact happens at night.
    pub dawn: f64,
    /// End of the explosion itself; the slower story of the aftermath follows.
    pub spectacle_end: f64,
    /// Distance that frames the whole event, km.
    pub extent_km: f64,
    /// Direction across the trajectory: the side to watch from (body-fixed).
    pub side: DVec3,
    /// What happens when, for the captions: impact time (s) and text.
    pub story: Vec<(f64, String)>,
}

pub struct ActiveCloud {
    pub explosion: Explosion,
    /// Impact time of the explosion (slightly negative for airbursts).
    pub start: f64,
    /// Foot of the cloud: body-fixed unit vector.
    pub foot: DVec3,
    pub entity: Entity,
    pub material: Handle<CloudMaterial>,
    pub seed: f32,
}

impl ActiveImpact {
    fn despawn(&self, commands: &mut Commands) {
        commands.entity(self.particles).despawn();
        commands.entity(self.rock).despawn();
        if let Some(c) = &self.cloud {
            commands.entity(c.entity).despawn();
        }
    }
}

/// Tiling 3D noise shared by all clouds.
#[derive(Resource)]
struct CloudNoise(Handle<Image>);

/// Everything about impacts that persists.
#[derive(Resource, Default)]
pub struct ImpactScene {
    /// Global impact clock (s). Ages of all scars are measured on it.
    pub clock: f64,
    pub playing: bool,
    pub active: Option<ActiveImpact>,
    pub scars: HashMap<BodyId, Vec<Scar>>,
    pub global: HashMap<BodyId, GlobalFx>,
    pub destroyed: HashSet<BodyId>,
    /// Result of the last impact, for the report.
    pub last: Option<Report>,
    /// Hold the active impact at this impact time (automated screenshots).
    pub freeze_at: Option<f64>,
    /// Sim clock pause state to restore when the show ends.
    sim_was_paused: Option<bool>,
    /// While nothing plays the impact clock follows the simulated date: (clock, jd) at the last sync.
    anchor: Option<(f64, f64)>,
    /// Blinding light on the screen (0-1), fading in real time.
    pub flash: f32,
}

/// The numbers shown in the report panel.
#[derive(Debug, Clone)]
pub struct Report {
    pub body: BodyId,
    pub outcome: Outcome,
    pub target: Target,
    pub gas_giant: bool,
}

/// Run condition: an impact is playing in the immersive mode.
pub fn is_immersive(settings: Res<ImpactSettings>, scene: Res<ImpactScene>) -> bool {
    is_immersive_now(&settings, &scene)
}

fn is_immersive_now(settings: &ImpactSettings, scene: &ImpactScene) -> bool {
    settings.immersive && scene.active.is_some()
}

impl ImpactScene {
    /// Impact time of the active impact (None when nothing plays).
    pub fn active_time(&self) -> Option<f64> {
        self.active.as_ref().map(|a| self.clock - a.t0)
    }

    /// State of the climate of a body: all its impacts together, with the leading one and its age.
    pub fn climate(&self, body: BodyId) -> Option<(Climate, &Scar, f64)> {
        let mut total = Climate::default();
        let mut leading: Option<(&Scar, f64, f64)> = None;
        for s in self.scars.get(&body)? {
            let Some(a) = &s.aftermath else { continue };
            let age = self.clock - s.t0;
            if age < 0.0 {
                continue;
            }
            let c = a.at(age);
            total.tau += c.tau;
            total.sunlight *= c.sunlight;
            total.temperature += c.temperature;
            total.dead = total.dead.max(c.dead);
            total.lights = total.lights.min(c.lights);
            let weight = a.tau0 * (-age / (20.0 * aftermath::YEAR)).exp();
            if leading.is_none_or(|(_, _, w)| weight > w) {
                leading = Some((s, age, weight));
            }
        }
        leading.map(|(s, age, _)| (total, s, age))
    }

    /// Jumps ahead: the impact being played, or the simulated date.
    pub fn skip(&mut self, seconds: f64, clock: &mut SimClock) {
        if let Some(a) = &self.active {
            let t = (self.clock - a.t0).max(0.0) + seconds;
            self.clock = a.t0 + t.min(a.end * 0.9999);
        } else {
            clock.jd = (clock.jd + seconds / DAY).clamp(crate::sim::JD_MIN, crate::sim::JD_MAX);
        }
    }
}

/// Ask for an impact with the current settings.
#[derive(Message, Debug, Clone, Copy)]
pub struct LaunchImpact;

/// Remove all scars and global effects (and bring destroyed bodies back).
#[derive(Message, Debug, Clone, Copy)]
pub struct ResetImpacts;

// ---------------------------------------------------------------- plugin

pub struct ImpactPlugin;

impl Plugin for ImpactPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MaterialPlugin::<ParticleMaterial>::default(), MaterialPlugin::<CloudMaterial>::default()))
            .add_systems(Startup, |mut commands: Commands, mut images: ResMut<Assets<Image>>| {
                commands.insert_resource(CloudNoise(images.add(cloud::noise_image())));
            })
            .init_resource::<ImpactSettings>()
            .init_resource::<ImpactScene>()
            .insert_resource(geography::LandMask::load())
            .add_message::<LaunchImpact>()
            .add_message::<ResetImpacts>()
            .add_systems(
                Update,
                (aim_with_mouse, launch, reset, advance_clock, direct_camera).chain().before(crate::camera::CameraSet),
            )
            .add_systems(
                PostUpdate,
                (update_impact_entities, write_surface_fx)
                    .after(crate::render::bodies::update_body_materials)
                    .in_set(crate::render::RenderUpdateSet),
            )
            .add_systems(
                bevy_egui::EguiPrimaryContextPass,
                (ui::impact_window, ui::aim_marker, ui::scar_markers, ui::show_captions)
                    .in_set(crate::ui::UiSet::Windows),
            );
    }
}

// ---------------------------------------------------------------- target description

/// Atmosphere parameters by body key: surface density, scale height, pressure, sound speed.
/// Earth uses the Collins et al. values (rho0 = 1 kg/m^3, H = 8 km); gas giants are given at the 1-bar level.
fn atmosphere_of(key: &str) -> Option<Atmosphere> {
    let (rho, h, p, c) = match key {
        "earth" => (1.0, 8_000.0, 1.0e5, 330.0),
        "venus" => (65.0, 15_900.0, 9.2e6, 410.0),
        "mars" => (0.020, 11_100.0, 610.0, 240.0),
        "titan" => (5.3, 20_000.0, 1.467e5, 194.0),
        "jupiter" => (0.16, 27_000.0, 1.0e5, 1_100.0),
        "saturn" => (0.19, 59_500.0, 1.0e5, 800.0),
        "uranus" => (0.42, 27_700.0, 1.0e5, 600.0),
        "neptune" => (0.45, 19_700.0, 1.0e5, 600.0),
        _ => return None,
    };
    Some(Atmosphere { surface_density: rho, scale_height: h, surface_pressure: p, sound_speed: c })
}

/// Gas and ice giants have no surface: the impactor explodes in the atmosphere.
pub fn is_gas_giant(catalog: &Catalog, id: BodyId) -> bool {
    matches!(catalog.body(id).key.as_str(), "jupiter" | "saturn" | "uranus" | "neptune")
}

/// Whether the body can be hit (it needs a known mass).
pub fn can_target(catalog: &Catalog, id: BodyId) -> bool {
    let b = catalog.body(id);
    b.kind != BodyKind::Star && b.gm_km3_s2.is_some()
}

/// Physical description of a catalogue body as an impact target.
pub fn target_of(catalog: &Catalog, states: &BodyStates, id: BodyId, jd: f64, ocean_depth_m: f64) -> Option<Target> {
    let b = catalog.body(id);
    let mass = b.mass_kg()?;
    let gravity = b.surface_gravity()?;
    let r = b.mean_radius_km * 1000.0;
    let bulk = b.density_g_cm3.unwrap_or(2.5) * 1000.0;
    let icy = bulk < 2_200.0 && !is_gas_giant(catalog, id);
    let density = if icy { 920.0 } else { 2_750.0 };
    let surface = if ocean_depth_m > 0.0 && b.key == "earth" {
        Surface::Water { depth_m: ocean_depth_m }
    } else if icy {
        Surface::Ice
    } else {
        Surface::Rock
    };
    // Orbital speed about the Sun (or the parent for moons), vis-viva with a ≈ r.
    let (gm_c, r_c) = match b.parent {
        Some(p) if catalog.body(p).kind != BodyKind::Star => {
            (catalog.body(p).gm_km3_s2.unwrap_or(0.0), (states.pos[id] - states.pos[p]).length())
        }
        _ => (GM_SUN, states.pos[id].length()),
    };
    let orbital_speed = if r_c > 0.0 { (gm_c / r_c).sqrt() * 1000.0 } else { 0.0 };
    // Spin angular momentum, moment-of-inertia factor 0.33.
    let period_s = match &b.rotation {
        RotationSpec::Iau(m) => {
            let w = m.w_rate(jd).abs();
            if w > 1e-10 { 360.0 / w * 86_400.0 } else { 86_400.0 }
        }
        RotationSpec::Uniform { period_hours, .. } => period_hours.abs().max(1e-3) * 3600.0,
        RotationSpec::Synchronous => 30.0 * 86_400.0,
    };
    let spin = 0.33 * mass * r * r * std::f64::consts::TAU / period_s;
    Some(Target {
        radius: r,
        mass,
        gravity,
        density,
        surface,
        atmosphere: atmosphere_of(&b.key),
        orbital_speed,
        spin_angular_momentum: spin,
    })
}

/// Body-fixed unit vector of planetocentric latitude / east longitude (degrees).
pub fn dir_from_lat_lon(lat_deg: f64, lon_deg: f64) -> DVec3 {
    let (lat, lon) = (lat_deg.to_radians(), lon_deg.to_radians());
    DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin())
}

/// Direction of motion of an impactor arriving at `point` from `azimuth` (clockwise from north, the
/// direction it comes FROM) at `angle` above the horizon.
pub fn travel_direction(point: DVec3, azimuth_deg: f64, angle_deg: f64) -> DVec3 {
    let up = point.normalize();
    let east = DVec3::Z.cross(up).normalize_or(DVec3::Y);
    let north = up.cross(east);
    let (az, el) = (azimuth_deg.to_radians(), angle_deg.to_radians());
    let from_h = north * az.cos() + east * az.sin();
    // Coming from (horizontal from_h, elevated): moving toward -from.
    -(from_h * el.cos() + up * el.sin()).normalize()
}

// ---------------------------------------------------------------- systems

/// While the Impact window is open, the point of the target under the mouse is tracked, a click chooses
/// it and Shift+click launches at once.
#[allow(clippy::too_many_arguments)]
fn aim_with_mouse(
    mut settings: ResMut<ImpactSettings>,
    scene: Res<ImpactScene>,
    (buttons, keys): (Res<ButtonInput<MouseButton>>, Res<ButtonInput<KeyCode>>),
    egui: Option<Res<bevy_egui::input::EguiWantsInput>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    catalog: Option<Res<Catalog>>,
    states: Option<Res<BodyStates>>,
    cam_state: Res<CameraState>,
    land: Res<geography::LandMask>,
    mut launch: MessageWriter<LaunchImpact>,
    mut pressed_at: Local<Option<Vec2>>,
) {
    let mut hover = None;
    let over_ui = egui.is_some_and(|e| e.wants_pointer_input() || e.is_pointer_over_area());
    let cursor = windows.single().ok().and_then(|w| w.cursor_position());
    if settings.open
        && scene.active.is_none()
        && !over_ui
        && let (Some(catalog), Some(states)) = (&catalog, &states)
        && let (Some(cursor), Some(id), Ok((camera, cam_tf))) = (cursor, settings.target, cam_q.single())
        && !scene.destroyed.contains(&id)
        && let Ok(ray) = camera.viewport_to_world(cam_tf, cursor)
    {
        // Too small on screen to aim at.
        let size = catalog.body(id).mean_radius_km / (states.pos[id] - cam_state.position).length().max(1.0);
        if size > 0.02 {
            hover = pick_surface(catalog, states, &cam_state, id, ray.origin, *ray.direction)
                .map(|p| (p.z.clamp(-1.0, 1.0).asin().to_degrees(), p.y.atan2(p.x).to_degrees()));
        }
    }
    if settings.hover != hover {
        settings.hover = hover;
    }
    if buttons.just_pressed(MouseButton::Left) {
        *pressed_at = cursor.filter(|_| !over_ui);
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    // Dragging orbits the camera; only a still click aims.
    let (Some(from), Some(to), Some((lat, lon))) = (pressed_at.take(), cursor, hover) else { return };
    if from.distance(to) > 5.0 {
        return;
    }
    settings.aim_at(lat, lon, catalog.as_deref(), &land);
    if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
        launch.write(LaunchImpact);
    }
}

impl ImpactSettings {
    /// Sets the impact point; on Earth the depth of the sea there follows.
    pub fn aim_at(&mut self, lat_deg: f64, lon_deg: f64, catalog: Option<&Catalog>, land: &geography::LandMask) {
        (self.lat_deg, self.lon_deg) = (lat_deg, lon_deg);
        let earth = catalog.zip(self.target).is_some_and(|(c, id)| c.body(id).key == "earth");
        self.ocean_depth_m = if earth { land.sea_depth_m(lat_deg, lon_deg) } else { 0.0 };
    }
}

/// Body-fixed unit vector where a render-space ray first hits the ellipsoid of a body.
fn pick_surface(
    catalog: &Catalog,
    states: &BodyStates,
    cam: &CameraState,
    id: BodyId,
    origin: Vec3,
    dir: Vec3,
) -> Option<DVec3> {
    // render → ecliptic is the inverse of (x, y, z) → (x, z, -y).
    let to_ecliptic = |v: Vec3| DVec3::new(v.x as f64, -v.z as f64, v.y as f64);
    // In body-fixed axes scaled by the radii the ellipsoid is the unit sphere.
    let radii = catalog.body(id).radii_km;
    let to_body = states.orient[id].inverse();
    let o = to_body * (to_ecliptic(origin) + cam.position - states.pos[id]) / radii;
    let d = (to_body * to_ecliptic(dir) / radii).normalize();
    let b = o.dot(d);
    let c = o.length_squared() - 1.0;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let t = -b - disc.sqrt();
    if t < 0.0 {
        return None;
    }
    Some(((o + d * t) * radii).normalize())
}

/// A view of an event `distance` km across from: beside it when it is local, from above when it is
/// as large as the globe. `side` points toward the observer along the ground.
fn impact_view(id: BodyId, up: DVec3, side: DVec3, r_local: f64, r: f64, distance: f64, height: f64) -> View {
    let ease = |a: f64, b: f64, x: f64| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // 0 beside the event, 1 looking at the whole globe.
    let globe = ease(0.35, 2.4, distance / r);
    let elevation = 0.40 + 1.0 * globe;
    let side = (side - up * side.dot(up)).normalize_or(up.any_orthonormal_vector());
    View {
        focus: id,
        // Sinks toward the centre only when most of the globe is in view, so the event stays in frame.
        offset: up * (r_local + height) * (1.0 - globe.powi(3)),
        dir: (up * elevation.sin() + side * elevation.cos()).normalize(),
        distance,
        up: (up * (1.0 - globe) + DVec3::Z * globe).normalize_or(DVec3::Z),
        fixed: true,
    }
}

/// Automatic direction: follows the impactor down, stays with the explosion as it grows and pulls
/// back to the whole planet for the aftermath. The user takes over by moving the camera.
fn direct_camera(
    time: Res<Time<Real>>,
    settings: Res<ImpactSettings>,
    scene: Res<ImpactScene>,
    catalog: Option<Res<Catalog>>,
    mut rig: ResMut<CameraRig>,
    mut shaken: Local<f64>,
) {
    let (Some(a), Some(catalog)) = (scene.active.as_ref(), catalog) else { return };
    let t = scene.clock - a.t0;
    let r = catalog.body(a.body).mean_radius_km;
    let Some(c) = &a.cloud else {
        // A planet falls apart: back off with the debris.
        let gone = scene.global.get(&a.body).is_some_and(|g| g.destroy_at.is_some());
        if gone && t > 0.0 && settings.auto_camera && rig.is_free() {
            let distance = (t * 16.0).clamp(a.extent_km, (r * 80.0).max(a.extent_km));
            let k = if scene.freeze_at.is_some() { 1.0 } else { 1.0 - (-time.delta_secs_f64().min(0.1) * 1.6).exp() };
            rig.steer(impact_view(a.body, a.point, a.side, a.radius_km, r, distance, 0.0), k);
        }
        return;
    };
    let e = &c.explosion;
    let since = t - c.start;
    let rf = e.fireball_km as f64;

    // The shock of the explosion.
    if since >= 0.0 && *shaken != a.t0 && scene.playing {
        *shaken = a.t0;
        let near = (rf / rig.view().distance.max(1e-3)).min(0.3);
        rig.shake(0.05 * near as f32);
    }
    if !settings.auto_camera || !rig.is_free() {
        return;
    }
    let close = (rf * 11.0).max(a.extent_km * 0.5).max(e.burst_km as f64 * 2.6);
    let (distance, height) = if since < 0.0 {
        // Close in as the impactor falls.
        let to_go = -since * a.entry_speed_km_s;
        ((to_go * 1.1).clamp(close, r * 3.0), e.burst_km as f64 * 0.5)
    } else if let Some(s) = e.at(since as f32) {
        let top = (s.cap.x + s.cap.z) as f64;
        let shock = if s.shock.y > 0.12 { (s.shock.x as f64 * 1.8).min(r * 0.8) } else { 0.0 };
        if e.burst_km > e.fireball_km * 1.5 {
            // An airburst: watch the explosion itself, then back off as the shock runs down to the ground.
            ((rf * 11.0).max(shock).max(e.burst_km as f64 * 1.3), e.burst_km as f64)
        } else {
            (close.max(top * 3.4).max(shock.min(close * 3.0)), (top * 0.42).min(r))
        }
    } else {
        (close, 0.0)
    };
    // Then the region, and the whole planet when it is affected.
    let whole = scene.climate(a.body).is_some_and(|(_, s, _)| s.aftermath.as_ref().is_some_and(|m| m.tau0 > 0.05));
    let last = if whole { r * 3.3 } else { close * 3.0 };
    let from = (e.lifetime() as f64 * 0.35).max(300.0);
    let out = ((t.max(1.0) / from).ln() / (1.2 * DAY / from).ln().max(1.0)).clamp(0.0, 1.0);
    let distance = if last > distance { (distance.ln() * (1.0 - out) + last.ln() * out).exp() } else { distance };
    // The last shot returns to the scar.
    let mut back = 0.0;
    let scar = scene.scars.get(&a.body).and_then(|s| s.last()).filter(|s| s.t0 == a.t0);
    let (distance, height) = match scar.filter(|_| settings.show_aftermath && a.end > 100.0 * DAY) {
        Some(s) => {
            let size = if s.final_radius_km > 0.2 {
                s.final_radius_km as f64
            } else {
                (s.fire_radius_km * 0.4).max(s.blast_max_km * 0.12) as f64
            };
            back = ((t.max(1.0) / (a.end * 0.12)).ln() / 5f64.ln()).clamp(0.0, 1.0);
            back = back * back * (3.0 - 2.0 * back);
            let near = (size * 11.0).max(12.0).min(distance);
            ((distance.ln() * (1.0 - back) + near.ln() * back).exp(), height * (1.0 - back))
        }
        None => (distance, height),
    };
    // Drift slowly around the scene.
    let drift = DQuat::from_axis_angle(a.point, 0.10 * (time.elapsed_secs_f64() * 0.06).sin());
    // An oblique airburst happens before the point the impactor was aimed at.
    let above = c.foot.lerp(a.point, back).normalize();
    let mut to = impact_view(a.body, above, drift * a.side, a.radius_km, r, distance, height);
    to.offset = to.offset.lerp(a.point * a.radius_km, back);
    to.dir = (to.dir + a.point * 1.2 * back).normalize();
    let k = if scene.freeze_at.is_some() { 1.0 } else { 1.0 - (-time.delta_secs_f64().min(0.1) * 1.6).exp() };
    rig.steer(to, k);
}

#[allow(clippy::too_many_arguments)]
fn launch(
    mut events: MessageReader<LaunchImpact>,
    mut commands: Commands,
    mut scene: ResMut<ImpactScene>,
    settings: Res<ImpactSettings>,
    catalog: Option<Res<Catalog>>,
    states: Option<Res<BodyStates>>,
    mut clock: ResMut<SimClock>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut particle_mats: ResMut<Assets<ParticleMaterial>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    (mut cloud_mats, noise): (ResMut<Assets<CloudMaterial>>, Res<CloudNoise>),
    mut camera: MessageWriter<CameraCommand>,
) {
    if events.read().last().is_none() {
        return;
    }
    let (Some(catalog), Some(states)) = (catalog, states) else { return };
    let Some(id) = settings.target.filter(|&id| can_target(&catalog, id)) else { return };
    if scene.destroyed.contains(&id) {
        return;
    }
    let Some(target) = target_of(&catalog, &states, id, clock.jd, settings.ocean_depth_m) else { return };
    let body = catalog.body(id);
    let gas_giant = is_gas_giant(&catalog, id);
    let impactor = Impactor {
        diameter: settings.diameter_m,
        density: settings.density,
        velocity: settings.velocity_km_s * 1000.0,
        angle_deg: settings.angle_deg.clamp(1.0, 90.0),
    };
    let mut outcome = physics::simulate(&impactor, &target);
    if gas_giant && outcome.crater.is_some() {
        // No surface: everything that reaches the 1-bar level explodes there (Shoemaker–Levy 9).
        outcome.crater = None;
        outcome.richter = None;
        outcome.volume_ratio = 0.0;
    }

    // Finish the previous show.
    if let Some(prev) = scene.active.take() {
        prev.despawn(&mut commands);
    }

    let point = dir_from_lat_lon(settings.lat_deg, settings.lon_deg);
    let travel_dir = travel_direction(point, settings.azimuth_deg, impactor.angle_deg);
    // Local radius of the ellipsoid, so that everything starts exactly at ground level.
    let r_local = (point / body.radii_km).length().recip();
    let r_km = r_local as f32;
    let gm = body.gm_km3_s2.unwrap_or(0.0) as f32;
    let atm_top = target.atmosphere.map(|a| (a.scale_height * 12.0 / 1000.0) as f32);

    let crater = outcome.crater;
    let fireball_km = outcome.fireball_radius.map(|r| (r / 1000.0) as f32);
    let mut event = emitters::Event {
        diameter_km: (impactor.diameter / 1000.0) as f32,
        entry_speed: settings.velocity_km_s as f32,
        surface_speed: (outcome.entry.surface_velocity / 1000.0) as f32,
        breakup_alt_km: outcome.entry.breakup_altitude.map(|z| (z / 1000.0) as f32),
        airburst_alt_km: if gas_giant && crater.is_none() && outcome.entry.airburst_altitude.is_none() {
            Some(0.0)
        } else {
            outcome.entry.airburst_altitude.map(|z| (z / 1000.0) as f32)
        },
        transient_radius_km: crater.map_or(0.0, |c| (c.transient_diameter / 2000.0) as f32).min(r_km * 0.5),
        formation_time: crater.map_or(1.0, |c| c.formation_time as f32),
        fireball_radius_km: fireball_km,
        fireball_time: outcome.fireball_time.map(|t| t as f32),
        energy_j: outcome.blast_energy.max(outcome.entry_energy * 1e-6) as f32,
        fate: outcome.fate,
        ocean: matches!(target.surface, Surface::Water { .. }),
    };
    // The scaling laws are for impacts much smaller than the target; beyond that, cap the fireball.
    let fireball = event.fireball_km().min(r_km * 0.25);
    event.fireball_radius_km = Some(fireball);
    event.fireball_time = event.fireball_time.map(|t| t.min(fireball / event.surface_speed.max(0.1)));
    // Cracking matters little to a body that crosses the whole atmosphere in a blink.
    event.breakup_alt_km = event.breakup_alt_km.filter(|_| event.diameter_km < 2.0);
    // Dark stain left in the clouds of a gas giant, sized like the Shoemaker–Levy 9 spots
    // (~6000 km radius for ~6e20 J). Its plumes rose about 3000 km above the cloud tops.
    let stain_km = (6_000.0 * (outcome.blast_energy / 6e20).cbrt()).min(body.mean_radius_km * 0.6) as f32;
    if gas_giant {
        event.fireball_radius_km = Some(stain_km * 0.1);
        event.fireball_time = Some(stain_km * 0.1 / 10.0);
    }
    let geometry = emitters::Geometry {
        radius_km: r_km,
        gm,
        point: point.as_vec3(),
        travel_dir: travel_dir.as_vec3(),
        atmosphere_top_km: atm_top,
    };
    let seed = (scene.clock.to_bits() ^ (id as u64).wrapping_mul(0x9E37_79B9)) | 1;
    // Where the energy is released: the ground, or a point of the trajectory for an airburst.
    let burst = match event.airburst_alt_km {
        Some(h) => emitters::path_pos(&geometry, &event, emitters::time_at_altitude(&geometry, &event, h)).as_dvec3(),
        None => point * r_local,
    };
    let volumetric = target.atmosphere.is_some() && !gas_giant && event.fireball_km() < r_km * 0.12;
    let specs = emitters::emit(&geometry, &event, settings.particle_budget, volumetric, seed);
    let mesh = meshes.add(particles::build_particle_mesh(&specs));
    let pmat = particle_mats.add(ParticleMaterial { u: ParticleUniform::default() });
    let particles_e = commands
        .spawn((
            ImpactOwned,
            Mesh3d(mesh),
            MeshMaterial3d(pmat.clone()),
            Transform::default(),
            NoFrustumCulling,
            Visibility::Hidden,
        ))
        .id();

    // The impactor itself: a dark rock that heats up in the atmosphere.
    // Beyond a few hundred km gravity pulls bodies round.
    let roughness = (0.25 * (300.0 / event.diameter_km.max(1e-6))).clamp(0.004, 0.25);
    let rock_mesh = meshes.add(crate::render::meshes::irregular(seed as u32, roughness));
    let rock_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgb(0.18, 0.16, 0.14),
        perceptual_roughness: 0.95,
        ..default()
    });
    let rock_e = commands
        .spawn((
            ImpactOwned,
            Mesh3d(rock_mesh),
            MeshMaterial3d(rock_mat.clone()),
            Transform::default(),
            NoFrustumCulling,
            Visibility::Hidden,
            // Everything else computes its own sunlight; the rock is the only thing this light touches.
            children![(RockSun, DirectionalLight { shadow_maps_enabled: false, ..default() })],
        ))
        .id();

    // Time line. The approach starts far enough out to see the impactor coming.
    let v = settings.velocity_km_s.max(0.1);
    let start_alt = (body.mean_radius_km * 0.6)
        .clamp(200.0, 30_000.0)
        .max((event.diameter_km as f64 * 20.0).min(body.mean_radius_km * 4.0));
    let start = -(start_alt / (-travel_dir.dot(point)).max(0.05)) / v;
    let rock_end = if let Some(zb) = event.airburst_alt_km {
        emitters::time_at_altitude(&geometry, &event, zb) as f64
    } else if let Some(zs) = event.breakup_alt_km {
        emitters::time_at_altitude(&geometry, &event, zs) as f64
    } else {
        // Large bodies take a while to plunge in entirely.
        0.5 * event.diameter_km as f64 / v
    };
    let tf = event.formation_time as f64;
    let mut spectacle_end = (tf * 60.0).max(1800.0);
    if outcome.fate != Fate::Intact || outcome.surface_energy > 1e22 {
        spectacle_end = spectacle_end.max(6.0 * 3600.0);
    }

    // How the planet responds over the years.
    let is_earth = body.key == "earth";
    let has_air = target.atmosphere.is_some() && !gas_giant;
    let released = outcome.surface_energy.max(outcome.blast_energy);
    let world_fire = if is_earth && crater.is_some() {
        ((outcome.surface_energy / 5e22).max(1.0).log10() / 1.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thin = target.atmosphere.is_none_or(|a| a.surface_pressure < 100.0);
    let after = (has_air && !thin && outcome.fate == Fate::Intact).then(|| {
        let mut a = Aftermath::new(released, crater.is_none(), world_fire);
        a.living = is_earth;
        Arc::new(a)
    });
    let mut end = spectacle_end;
    if settings.show_aftermath && outcome.fate == Fate::Intact && !gas_giant {
        end = match &after {
            Some(a) if a.tau0 > 0.3 => 100.0 * aftermath::YEAR,
            Some(_) => aftermath::YEAR,
            None => spectacle_end,
        };
    }
    let plume = (event.fireball_km() * 2.0 / r_km).clamp(0.003, 0.5) as f64;

    // Scar and global effects (they show up once the impact time passes 0).
    let t0 = scene.clock - start;
    let blast = target.atmosphere.map(|a| {
        let max = outcome
            .radius_where(&target, 2_000.0, |o, r, t| o.overpressure(r, t))
            .unwrap_or(0.0)
            .min(target.radius * std::f64::consts::PI);
        (a.sound_speed as f32 / 1000.0 * 1.6, (max / 1000.0) as f32)
    });
    // Scorched or flattened forest: where the heat ignites trees or the blast fells them.
    let felled = outcome.radius_where(&target, 20_000.0, |o, r, t| o.overpressure(r, t)).unwrap_or(0.0) / 1000.0;
    let fire = if is_earth {
        outcome
            .radius_where(&target, 0.0, |o, r, t| {
                let need = physics::ignition_exposure(physics::ignition::DECIDUOUS_TREES, o.surface_energy);
                o.thermal_exposure(r, t) - need
            })
            .map_or(0.0, |r| r / 1000.0)
            .max(felled) as f32
    } else {
        0.0
    };
    // The explosion in air is a ray-marched volume. Planet-sized ones ignore the air altogether and
    // are left to the particles.
    let burst_time = event.airburst_alt_km.map_or(0.0, |h| emitters::time_at_altitude(&geometry, &event, h));
    let cloud = volumetric.then(|| {
        let explosion = Explosion {
            fireball_km: event.fireball_km(),
            expansion_time: event.fireball_time.unwrap_or(0.3).max(0.05),
            glow_time: event.glow_time(),
            gravity: (target.gravity / 1000.0) as f32,
            burst_km: event.airburst_alt_km.unwrap_or(0.0),
            crater_km: event.transient_radius_km,
            formation_time: event.formation_time,
            shock_speed: blast.map_or(0.0, |b| b.0),
            shock_max_km: blast.map_or(0.0, |b| b.1),
            ocean: event.ocean,
        };
        let seed = (seed % 997) as f32 * 0.137;
        let material = cloud_mats.add(CloudMaterial { u: CloudUniform::default(), noise: noise.0.clone() });
        let entity = commands
            .spawn((
                ImpactOwned,
                Mesh3d(meshes.add(Rectangle::new(2.0, 2.0))),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                NoFrustumCulling,
                Visibility::Hidden,
            ))
            .id();
        ActiveCloud { explosion, start: burst_time as f64, foot: burst.normalize(), entity, material, seed }
    });
    let light_radius = event.fireball_km();
    let light = Vec3::new(light_radius, event.glow_time(), event.airburst_alt_km.unwrap_or(0.0) + light_radius * 0.5);
    let common = Scar {
        t0,
        center: point,
        final_radius_km: 0.001,
        depth_km: 0.0,
        rim_km: 0.0,
        transient_radius_km: 0.001,
        formation_time: 1.0,
        melt: 0.0,
        blast_speed: 0.0,
        blast_max_km: 0.0,
        fire_radius_km: 0.0,
        magnitude: 0.0,
        fireball: Vec3::ZERO,
        burst_km: 0.0,
        gravity: 0.0,
        seed: 0.0,
        water_km: match target.surface {
            Surface::Water { depth_m } => (depth_m / 1000.0) as f32,
            _ => 0.0,
        },
        aftermath: after.clone(),
        plume,
        cloud_life: 55.0 * (event.fireball_km() as f64 * 1000.0 / target.gravity).sqrt(),
        diameter_m: impactor.diameter,
    };
    let scar = if let Some(c) = crater {
        let melt_province = c.kind == CraterKind::MeltProvince;
        Some(Scar {
            t0,
            center: point,
            final_radius_km: (c.final_diameter / 2000.0) as f32,
            depth_km: if melt_province { 0.5 } else { (c.final_depth / 1000.0) as f32 },
            rim_km: (c.rim_height / 1000.0) as f32,
            transient_radius_km: (c.transient_diameter / 2000.0) as f32,
            formation_time: c.formation_time as f32,
            melt: if melt_province {
                1.0
            } else {
                ((c.melt_volume / 1e9).log10() as f32 * 0.25 + 0.4).clamp(0.15, 1.0)
            },
            blast_speed: blast.map_or(0.0, |b| b.0),
            blast_max_km: blast.map_or(0.0, |b| b.1),
            fire_radius_km: fire,
            magnitude: outcome.richter.unwrap_or(0.0) as f32,
            fireball: light,
            burst_km: event.airburst_alt_km.unwrap_or(0.0),
            gravity: (target.gravity / 1000.0) as f32,
            seed: (seed % 1000) as f32 * 0.137,
            ..common
        })
    } else if gas_giant {
        // A dark debris scar in the clouds.
        let r = stain_km;
        Some(Scar {
            t0,
            center: point,
            final_radius_km: r,
            depth_km: 0.0,
            rim_km: 0.0,
            transient_radius_km: r,
            formation_time: 600.0,
            melt: 0.0,
            blast_speed: 0.0,
            blast_max_km: 0.0,
            fire_radius_km: 0.0,
            magnitude: 0.0,
            fireball: light,
            burst_km: event.airburst_alt_km.unwrap_or(0.0),
            gravity: 0.0,
            seed: 1.0,
            ..common
        })
    } else {
        blast.filter(|b| b.1 > 1.0).map(|b| Scar {
            t0,
            center: burst.normalize(),
            final_radius_km: 0.001,
            depth_km: 0.0,
            rim_km: 0.0,
            transient_radius_km: 0.001,
            formation_time: 1.0,
            melt: 0.0,
            blast_speed: b.0,
            blast_max_km: b.1,
            fire_radius_km: fire,
            magnitude: 0.0,
            fireball: light,
            burst_km: event.airburst_alt_km.unwrap_or(0.0),
            gravity: 0.0,
            seed: 0.0,
            ..common
        })
    };
    let stain_radius = scar.as_ref().map_or(0.0, |s| s.final_radius_km as f64);
    if let Some(s) = scar {
        let list = scene.scars.entry(id).or_default();
        if list.len() >= MAX_SCARS {
            list.remove(0);
        }
        list.push(s);
    }
    let e = outcome.surface_energy;
    let fire_g = world_fire as f32;
    let reentry = if has_air && !thin { ((e / 3e22).max(1.0).log10() / 1.2).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let ratio = e / outcome.binding_energy;
    let magma = if gas_giant { 0.0 } else { ((ratio / 1e-3).max(1.0).log10()).clamp(0.0, 1.0) as f32 };
    let destroy_at = (outcome.fate == Fate::Disrupted).then(|| t0 + (body.mean_radius_km / 8.0).min(600.0));
    if reentry > 0.0 || fire_g > 0.0 || magma > 0.0 || destroy_at.is_some() {
        // What an earlier impact set going counts only while it lasts.
        let old = scene.global.get(&id).copied().unwrap_or(GlobalFx { t0, ..default() });
        let since = t0 - old.t0;
        let lasting = |v: f32, span: f64| if (0.0..span).contains(&since) { v } else { 0.0 };
        let molten = old.magma > 0.0 && old.magma_t0 <= t0;
        scene.global.insert(
            id,
            GlobalFx {
                t0,
                reentry: lasting(old.reentry, 9.0 * 3600.0).max(reentry),
                fire: lasting(old.fire, 40.0 * DAY).max(fire_g),
                magma: if molten { old.magma.max(magma) } else { magma },
                magma_t0: if molten { old.magma_t0 } else { t0 },
                destroy_at: destroy_at.or(old.destroy_at),
            },
        );
    }

    // Camera: side view of the trajectory, framing the largest visible effect.
    let up = point;
    let side = up.cross(travel_dir).normalize_or(up.any_orthonormal_vector());
    let horiz = (travel_dir - up * travel_dir.dot(up)).normalize_or(side);
    let r = body.mean_radius_km;
    let burst_km = event.airburst_alt_km.unwrap_or(0.0) as f64;
    let extent_km = match crater {
        _ if outcome.fate == Fate::Disrupted => r * 7.0,
        _ if outcome.fate != Fate::Intact || magma > 0.5 => r * 4.5,
        None if gas_giant => (stain_radius * 2.2).max(event.fireball_km() as f64 * 25.0),
        Some(c) => (c.final_diameter / 1000.0 * 4.0).max(event.fireball_km() as f64 * 8.0).max(40.0),
        None => (burst_km * 2.2).max(event.fireball_km() as f64 * 25.0).max(20.0),
    };
    let side = if side.dot(DVec3::Z) < 0.0 { side } else { -side }; // from the equator side, on average better lit
    let opening = View {
        focus: id,
        offset: DVec3::ZERO,
        dir: (up * 0.8 + side * 0.7 - horiz * 0.2).normalize(),
        distance: (r * 3.0).max(extent_km),
        up: DVec3::Z,
        fixed: true,
    };
    let shown = if settings.auto_camera && volumetric {
        opening
    } else {
        impact_view(id, up, side - horiz * 0.3, r_local, r, extent_km, burst_km * 0.5)
    };
    camera.write(CameraCommand::FlyToImpact {
        body: id,
        dir_local: shown.dir,
        distance_km: shown.distance,
        pivot_local: shown.offset,
        up_local: shown.up,
    });
    let story = ui::tell_story(&outcome, &target, gas_giant, reentry > 0.0, fire_g > 0.0);

    let dawn = if catalog.body(id).key == "earth" {
        let sun = catalog.get("sun").map_or(DVec3::ZERO, |sun| states.pos[sun]);
        let sun = states.orient[id].inverse() * (sun - states.pos[id]);
        days_to_morning(point, sun)
    } else {
        0.0
    };
    if scene.sim_was_paused.is_none() {
        scene.sim_was_paused = Some(clock.paused);
    }
    clock.paused = true;
    scene.playing = true;
    scene.last = Some(Report { body: id, outcome, target, gas_giant });
    scene.active = Some(ActiveImpact {
        body: id,
        t0,
        start,
        end,
        point,
        radius_km: r_local,
        atmosphere_top_km: geometry.atmosphere_top_km.unwrap_or(0.0),
        travel_dir,
        impactor,
        particles: particles_e,
        cloud,
        particle_material: pmat,
        rock: rock_e,
        rock_material: rock_mat,
        rock_end,
        entry_speed_km_s: v,
        jd: clock.jd,
        dawn,
        spectacle_end,
        extent_km,
        side: (side - horiz * 0.3).normalize(),
        story,
    });
}

/// Days until the Sun (body-fixed direction) stands well up in the morning sky of `point`; 0 by day.
fn days_to_morning(point: DVec3, sun: DVec3) -> f64 {
    use std::f64::consts::{PI, TAU};
    let ahead = (sun.y.atan2(sun.x) - point.y.atan2(point.x) + PI).rem_euclid(TAU) - PI;
    if ahead.abs() < 1.0 { 0.0 } else { ((ahead - 0.6) / TAU).rem_euclid(1.0) }
}

fn reset(
    mut events: MessageReader<ResetImpacts>,
    mut commands: Commands,
    mut scene: ResMut<ImpactScene>,
    mut clock: ResMut<SimClock>,
) {
    if events.read().last().is_none() {
        return;
    }
    if let Some(prev) = scene.active.take() {
        prev.despawn(&mut commands);
    }
    scene.scars.clear();
    scene.global.clear();
    scene.destroyed.clear();
    scene.last = None;
    scene.playing = false;
    scene.anchor = None;
    if let Some(p) = scene.sim_was_paused.take() {
        clock.paused = p;
    }
}

/// Advances the impact clock: cinematic (logarithmic around contact) or at a fixed rate; when no
/// impact plays, scars age with simulated time.
fn advance_clock(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<ImpactSettings>,
    mut scene: ResMut<ImpactScene>,
    mut clock: ResMut<SimClock>,
) {
    let dt = time.delta_secs_f64().min(0.1);
    scene.flash *= (-dt * 4.0).exp() as f32;
    let Some(t) = scene.active_time() else {
        // Scars age with the simulated date, also when it jumps or runs backwards.
        let (at, jd) = *scene.anchor.get_or_insert((0.0, clock.jd));
        scene.clock = at + (clock.jd - jd) * DAY;
        mark_destroyed(&mut scene);
        return;
    };
    // The pause key and the play button of the time bar control the impact while it plays.
    if !clock.paused {
        clock.paused = true;
        scene.playing = !scene.playing;
    }
    let a = scene.active.as_ref().expect("active");
    let (jd, dawn, end, spectacle_end) = (a.jd, a.dawn, a.end, a.spectacle_end);
    let burst = a.cloud.as_ref().map_or(0.0, |c| c.start);
    let bright = a.cloud.as_ref().map_or(0.0, |c| (c.explosion.fireball_km / 4.0).clamp(0.05, 1.0));
    if let Some(f) = scene.freeze_at {
        scene.clock += f - t;
    } else if scene.playing {
        let step = if settings.cinematic {
            // Exponential approach to and departure from contact: |t| changes by a factor e^(pace) per second,
            // never slower than a minimum scale set by the impactor's crossing time. The aftermath
            // spans many more orders of magnitude and goes at a calmer pace.
            let t_min = (a.impactor.diameter / 1000.0 / a.entry_speed_km_s).max(0.02);
            let calm = ((t.max(1.0) / spectacle_end).ln() / 2.0).clamp(0.0, 1.0);
            dt * settings.cinematic_pace * (1.0 - 0.62 * calm) * t.abs().max(t_min)
        } else {
            dt * settings.rate
        };
        scene.clock += step;
        if t < burst && t + step >= burst {
            scene.flash = bright;
        }
    }
    // By day the planet stands still while the date moves on by whole days, so that the light on the scene
    // changes only with the seasons. After an impact at night the Sun rises first.
    let days = (t / DAY).max(0.0);
    let date = if days < dawn { days } else { dawn + (days - dawn).floor() };
    clock.jd = (jd + date).min(crate::sim::JD_MAX);
    // The show is over: the scars stay and age with the simulated date from here on.
    if t > end
        && let Some(a) = scene.active.take()
    {
        a.despawn(&mut commands);
        scene.playing = false;
        scene.anchor = Some((scene.clock, clock.jd));
        if let Some(p) = scene.sim_was_paused.take() {
            clock.paused = p;
        }
    }
    mark_destroyed(&mut scene);
}

/// Destroys bodies whose time has come, and brings them back when the date returns to before that.
fn mark_destroyed(scene: &mut ImpactScene) {
    let gone = |g: &GlobalFx| g.destroy_at.is_some_and(|d| scene.clock >= d);
    let due: HashSet<BodyId> = scene.global.iter().filter(|(_, g)| gone(g)).map(|(&id, _)| id).collect();
    if scene.destroyed != due {
        scene.destroyed = due;
    }
}

/// Exposure factor shared by the particles and the surface glow.
fn emission_scale(settings: &ViewSettings, catalog: &Catalog, states: &BodyStates, cam: &CameraState) -> f32 {
    let exposure = crate::render::bodies::exposure_scale(catalog, states, cam, settings);
    (0.15 * exposure / EXPOSURE_KEY as f64) as f32
}

/// Places the particle and impactor entities on their body and feeds the particle uniform.
#[allow(clippy::too_many_arguments)]
fn update_impact_entities(
    scene: Res<ImpactScene>,
    catalog: Option<Res<Catalog>>,
    states: Option<Res<BodyStates>>,
    cam: Res<CameraState>,
    settings: Res<ViewSettings>,
    mut owned: Query<(&mut Transform, &mut Visibility), With<ImpactOwned>>,
    mut particle_mats: ResMut<Assets<ParticleMaterial>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    (mut cloud_mats, time): (ResMut<Assets<CloudMaterial>>, Res<Time<Real>>),
    mut suns: Query<(&mut Transform, &mut DirectionalLight), (With<RockSun>, Without<ImpactOwned>)>,
) {
    let (Some(catalog), Some(states)) = (catalog, states) else { return };
    let Some(a) = scene.active.as_ref() else { return };
    let t = scene.clock - a.t0;
    let body = catalog.body(a.body);
    // Body placement, recomputed like the body renderer does (scale 1).
    let rel = states.pos[a.body] - cam.position;
    let translation = frames::to_render(rel).as_vec3();
    let rotation = frames::to_render_quat(states.orient[a.body]).as_quat();

    // Particles.
    if let Ok((mut tf, mut vis)) = owned.get_mut(a.particles) {
        *tf = Transform { translation, rotation, scale: Vec3::ONE };
        *vis = if scene.playing || t < a.end { Visibility::Visible } else { Visibility::Hidden };
    }
    let sun_local = (states.orient[a.body].inverse() * (-states.pos[a.body])).normalize_or(DVec3::X);
    let exposure = crate::render::bodies::exposure_scale(&catalog, &states, &cam, &settings);
    let irradiance = exposure * (AU_KM / states.pos[a.body].length().max(1.0)).powi(2);
    let alive = !scene.destroyed.contains(&a.body);
    if let Some(mut m) = particle_mats.get_mut(&a.particle_material) {
        m.u = ParticleUniform {
            time: Vec4::new(t as f32, a.radius_km as f32, body.gm_km3_s2.unwrap_or(0.0) as f32, a.atmosphere_top_km),
            sun: sun_local.as_vec3().extend(irradiance as f32),
            params: Vec4::new(
                emission_scale(&settings, &catalog, &states, &cam),
                1.2,
                1.0,
                if alive { 1.0 } else { 0.0 },
            ),
        };
    }

    // The explosion cloud.
    if let Some(c) = &a.cloud
        && let Ok((mut tf, mut vis)) = owned.get_mut(c.entity)
    {
        let state = c.explosion.at((t - c.start) as f32).filter(|_| alive);
        *vis = if state.is_some() { Visibility::Visible } else { Visibility::Hidden };
        if let (Some(s), Some(mut m)) = (state, cloud_mats.get_mut(&c.material)) {
            // Frame at the foot of the cloud: x east, y north, z up.
            let up = c.foot;
            let east = DVec3::Z.cross(up).normalize_or(DVec3::Y);
            let north = up.cross(east);
            let to_render = |v: DVec3| frames::to_render(states.orient[a.body] * v);
            let foot_rel = rel + states.orient[a.body] * (up * a.radius_km);
            let cam_from_foot = states.orient[a.body].inverse() * -foot_rel;
            let local = |v: DVec3| DVec3::new(v.dot(east), v.dot(north), v.dot(up)).as_vec3();
            let cam_local = local(cam_from_foot);
            let e = &c.explosion;
            let reach = s.reach_km.max(if s.shock.y > 0.0 { s.shock.x + e.burst_km } else { 0.0 });
            let ash = if e.ocean { Vec3::new(0.70, 0.73, 0.77) } else { Vec3::new(0.27, 0.215, 0.17) };
            let smoky = 1.0 - ((s.gas.w - 900.0) / 1600.0).clamp(0.0, 1.0);
            m.u = CloudUniform {
                cam: cam_local.extend(a.radius_km as f32),
                east: to_render(east).as_vec3().extend(0.0),
                north: to_render(north).as_vec3().extend(0.0),
                up: to_render(up).as_vec3().extend(0.0),
                sun: local(sun_local).extend(irradiance as f32),
                bounds: Vec4::new(reach, s.reach_km, emission_scale(&settings, &catalog, &states, &cam), c.seed),
                cap: s.cap,
                stem: s.stem,
                crown: s.crown,
                gas: s.gas,
                shock: Vec4::new(s.shock.x, s.shock.y, e.burst_km, time.elapsed_secs() % 600.0),
                smoke: ash.extend(0.45 * smoky),
            };
            // Only used to sort transparent objects.
            tf.translation = frames::to_render(foot_rel).as_vec3();
        }
    }

    // The impactor rock, on its straight path until contact / breakup / airburst.
    if let Ok((mut tf, mut vis)) = owned.get_mut(a.rock) {
        if t < a.rock_end {
            let r = a.radius_km;
            let local = a.point * r - a.travel_dir * (a.entry_speed_km_s * (-t));
            let world = translation + rotation * local.as_vec3();
            let size = (a.impactor.diameter / 2000.0) as f32;
            *tf = Transform {
                translation: world,
                rotation: Quat::from_rotation_y(t as f32 * 0.7),
                scale: Vec3::splat(size),
            };
            *vis = Visibility::Visible;
            for (mut sun_tf, mut light) in &mut suns {
                let from_sun = frames::to_render(states.pos[a.body]).as_vec3().normalize_or(Vec3::X);
                let world_rot = Transform::default().looking_to(from_sun, Vec3::Y).rotation;
                sun_tf.rotation = tf.rotation.inverse() * world_rot;
                // Undo the camera exposure that standard materials apply, to match the other shaders.
                light.illuminance = (irradiance / bevy::camera::Exposure::default().exposure() as f64) as f32;
            }
            // Heating: glows once it ploughs into the atmosphere.
            let alt = local.length() - r;
            let heat = match atmosphere_of(&body.key) {
                Some(atm) => (-(alt * 1000.0) / atm.scale_height).exp().min(1.0) as f32,
                None => 0.0,
            };
            if let Some(mut m) = std_mats.get_mut(&a.rock_material) {
                // Alpha 0: emission not scaled by the camera exposure.
                let glow = heat.powf(0.3) * 8.0 * (20_000.0 / a.impactor.diameter as f32).min(1.0);
                m.emissive = LinearRgba::new(glow, glow * 0.55, glow * 0.25, 0.0);
            }
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

/// Marks the particle and rock entities owned by the impact system.
#[derive(Component)]
struct ImpactOwned;

/// Sunlight for the impactor rock.
#[derive(Component)]
struct RockSun;

/// Writes scars and global effects into the materials of the affected bodies.
fn write_surface_fx(
    scene: Res<ImpactScene>,
    catalog: Option<Res<Catalog>>,
    states: Option<Res<BodyStates>>,
    cam: Res<CameraState>,
    settings: Res<ViewSettings>,
    q: Query<(&BodyEntity, &BodyMaterialHandle)>,
    mut materials: ResMut<Assets<BodyMaterial>>,
    mut cleared: Local<HashSet<BodyId>>,
) {
    let (Some(catalog), Some(states)) = (catalog, states) else { return };
    if scene.scars.is_empty() && scene.global.is_empty() && cleared.is_empty() {
        return;
    }
    let emission = emission_scale(&settings, &catalog, &states, &cam);
    for (be, mh) in &q {
        let id = be.id;
        let scars = scene.scars.get(&id);
        let global = scene.global.get(&id);
        if scars.is_none() && global.is_none() {
            if cleared.remove(&id)
                && let Some(mut m) = materials.get_mut(&mh.0)
            {
                m.u.craters = [Vec4::ZERO; 4];
                m.u.crater_e = [Vec4::ZERO; 4];
                m.u.global_fx = Vec4::ZERO;
                m.u.climate = Vec4::W;
                m.u.cloud_shadow = Vec4::ZERO;
            }
            continue;
        }
        cleared.insert(id);
        let Some(mut m) = materials.get_mut(&mh.0) else { continue };
        let u = &mut m.u;
        u.craters = [Vec4::ZERO; 4];
        u.crater_e = [Vec4::ZERO; 4];
        for (i, s) in scars.into_iter().flatten().enumerate().take(MAX_SCARS) {
            let age = (scene.clock - s.t0) as f32;
            u.craters[i] = s.center.as_vec3().extend(s.final_radius_km.max(1e-3));
            u.crater_a[i] = Vec4::new(age, s.depth_km, s.rim_km, s.transient_radius_km);
            u.crater_b[i] = Vec4::new(s.formation_time, s.melt, s.blast_speed, s.blast_max_km);
            u.crater_c[i] = Vec4::new(s.fire_radius_km, s.magnitude, s.gravity, s.seed);
            u.crater_d[i] = s.fireball.extend(s.burst_km);
            let age = scene.clock - s.t0;
            let years = (age / aftermath::YEAR).max(0.0) as f32;
            let since = |a: f32, b: f32| ((years - a) / (b - a)).clamp(0.0, 1.0);
            u.crater_f[i] = Vec4::new(
                if catalog.body(id).key == "earth" { since(1.0, 60.0).sqrt() } else { 0.0 },
                1.0 - since(1.0, 45.0).sqrt(),
                since(5.0, 60.0),
                s.water_km,
            );
            if let Some(a) = s.aftermath.as_ref().filter(|_| age > 0.0) {
                let (lon, lat, drift) = aftermath::spread(age, s.plume, a.tau0);
                // The same dust over a smaller area is thicker.
                let area = 2.0 * lon.min(std::f64::consts::PI) * 2.0 * lat.min(std::f64::consts::FRAC_PI_2).sin();
                let share = (4.0 * std::f64::consts::PI / area).max(1.0);
                // The explosion cloud thins into the veil as it disperses.
                let rising = ((age / s.cloud_life - 0.25) / 1.5).clamp(0.0, 1.0);
                let tau = (a.dust(age) * share).min(5.0 * (a.tau0 * 20.0).min(1.0) + a.tau0) * rising * rising;
                u.crater_e[i] = Vec4::new(tau as f32, lon as f32, lat as f32, drift as f32);
            }
        }
        u.climate = Vec4::W;
        if let Some((c, s, _)) = scene.climate(id) {
            let soot = s.aftermath.as_ref().map_or(0.0, |a| a.fire * 0.85);
            u.climate = if catalog.body(id).key == "earth" {
                Vec4::new(soot as f32, c.temperature as f32, c.dead as f32, c.lights as f32)
            } else {
                Vec4::W
            };
        }
        u.cloud_shadow = Vec4::ZERO;
        if let Some(a) = scene.active.as_ref().filter(|a| a.body == id)
            && let Some(c) = &a.cloud
            && let Some(state) = c.explosion.at((scene.clock - a.t0 - c.start) as f32)
        {
            let center = c.foot * (a.radius_km + state.cap.x as f64);
            u.cloud_shadow = center.as_vec3().extend((state.cap.y + state.cap.z) * state.gas.z.min(1.0).sqrt());
        }
        u.global_fx = Vec4::new(0.0, 0.0, 0.0, emission);
        if let Some(g) = global {
            let age = scene.clock - g.t0;
            let ramp =
                |start: f64, full: f64| -> f32 { (((age - start) / (full - start)).clamp(0.0, 1.0) as f32).powf(0.7) };
            u.global_fx.x = g.reentry * ramp(400.0, 2400.0) * (1.0 - ramp(2.0 * 3600.0, 9.0 * 3600.0));
            // The fires burn for days and smoulder for weeks.
            u.global_fx.y = g.fire
                * ramp(1800.0, 4.0 * 3600.0)
                * (1.0 - 0.7 * ramp(3.0 * DAY, 10.0 * DAY))
                * (1.0 - ramp(10.0 * DAY, 40.0 * DAY));
            let melting =
                ((scene.clock - g.magma_t0) / if g.destroy_at.is_some() { 400.0 } else { 3600.0 }).clamp(0.0, 1.0);
            u.global_fx.z = g.magma * (melting as f32).powf(0.7);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_rises_after_a_night_impact() {
        let site = dir_from_lat_lon(10.0, 0.0);
        let noon = dir_from_lat_lon(0.0, 0.0);
        let midnight = dir_from_lat_lon(0.0, 180.0);
        assert_eq!(days_to_morning(site, noon), 0.0);
        let wait = days_to_morning(site, midnight);
        // The Sun moves west as the Earth turns: after the wait it stands in the eastern sky.
        let sun_lon = 180.0 - 360.0 * wait;
        assert!((0.3..0.5).contains(&wait), "{wait}");
        assert!((20.0..50.0).contains(&sun_lon), "{sun_lon}");
    }

    /// Aiming at a point of the ellipsoid, wherever the camera is, picks exactly that point.
    #[test]
    fn aiming_hits_the_point_under_the_cursor() {
        let json = include_str!("../../assets/data/satellites.json");
        let catalog = Catalog::build(json).expect("catalog");
        let n = catalog.bodies.len();
        for key in ["earth", "saturn", "phobos"] {
            let id = catalog.get(key).unwrap();
            let mut states =
                BodyStates { pos: vec![DVec3::ZERO; n], orient: vec![DQuat::IDENTITY; n], ..Default::default() };
            states.pos[id] = DVec3::new(1.0e8, -4.0e7, 2.0e6);
            states.orient[id] = DQuat::from_euler(EulerRot::XYZ, 0.4, -0.3, 2.0);
            let radii = catalog.body(id).radii_km;
            for (lat, lon) in [(0.0, 0.0), (42.0, 12.5), (-70.0, -150.0)] {
                let want = dir_from_lat_lon(lat, lon);
                let point = states.pos[id] + states.orient[id] * (want / (want / radii).length());
                let outward = states.orient[id] * (want + DVec3::new(0.1, 0.2, -0.1)).normalize();
                let cam = CameraState { position: point + outward * radii.x * 2.0, ..default() };
                let dir = frames::to_render(point - cam.position).as_vec3();
                let got = pick_surface(&catalog, &states, &cam, id, Vec3::ZERO, dir).unwrap();
                assert!(got.angle_between(want) < 1e-5, "{key} {lat} {lon}: {got} instead of {want}");
                assert!(pick_surface(&catalog, &states, &cam, id, Vec3::ZERO, -dir).is_none());
            }
        }
    }

    #[test]
    fn a_destroyed_body_returns_when_the_date_goes_back() {
        let mut scene = ImpactScene::default();
        scene.global.insert(3, GlobalFx { destroy_at: Some(600.0), ..default() });
        scene.clock = 700.0;
        mark_destroyed(&mut scene);
        assert!(scene.destroyed.contains(&3));
        scene.clock = 100.0;
        mark_destroyed(&mut scene);
        assert!(scene.destroyed.is_empty());
    }
}
