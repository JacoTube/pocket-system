//! Orbit camera with cinematic fly-to transitions, a floating origin and a dynamic near plane.
//!
//! The camera lives at the render origin; its heliocentric position (f64 km) is published in
//! [`CameraState`] and every renderer draws positions relative to it.

use std::f64::consts::PI;

use bevy::camera::Hdr;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::math::{DQuat, DVec3};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::Tonemapping;
use bevy_egui::input::EguiWantsInput;

use crate::astro::{AU_KM, frames};
use crate::catalog::{BodyId, BodyKind, Catalog};
use crate::sim::{BodyStates, SimClock, SimSet};
use crate::state::{CameraCommand, CameraState, MainCamera, Selection};

pub const FOV_Y: f32 = std::f32::consts::FRAC_PI_4; // 45°

/// Where the camera orbits and from which direction.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub focus: BodyId,
    /// Pivot offset from the focus centre (ecliptic km); zero for body views.
    pub offset: DVec3,
    /// Direction from the pivot to the camera (ecliptic, unit).
    pub dir: DVec3,
    /// Distance from the pivot (km).
    pub distance: f64,
}

#[derive(Debug, Clone)]
struct Flight {
    /// Start: camera position relative to the old focus centre, and the old focus.
    from_focus: BodyId,
    from_rel: DVec3,
    from_rot: Quat,
    to: View,
    t: f32,
    duration: f32,
}

#[derive(Resource, Debug, Clone)]
pub struct CameraRig {
    pub view: View,
    /// Free-look offsets (right drag): yaw, pitch in radians.
    pub look: Vec2,
    flight: Option<Flight>,
    /// Smoothed input velocities for inertia.
    orbit_vel: Vec2,
    zoom_vel: f32,
}

impl CameraRig {
    fn new(view: View) -> Self {
        Self { view, look: Vec2::ZERO, flight: None, orbit_vel: Vec2::ZERO, zoom_vel: 0.0 }
    }
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraState>().add_systems(Startup, setup_camera).add_systems(
            Update,
            (keyboard_controls, handle_commands, mouse_controls, update_camera).chain().after(SimSet),
        );
    }
}

/// Elevation/azimuth helper in the ecliptic frame.
fn dir_from_angles(azimuth: f64, elevation: f64) -> DVec3 {
    DVec3::new(elevation.cos() * azimuth.cos(), elevation.cos() * azimuth.sin(), elevation.sin())
}

fn max_radius(catalog: &Catalog, id: BodyId) -> f64 {
    catalog.body(id).radii_km.max_element()
}

/// Spin axis (ecliptic) of a body, from its current orientation.
fn pole(states: &BodyStates, id: BodyId) -> DVec3 {
    states.orient[id] * DVec3::Z
}

/// A pleasant default viewpoint for a body: three-quarter lit, slightly above the equator, sized to fill ~45%
/// of the screen height (or the whole ring system).
pub fn body_view(catalog: &Catalog, states: &BodyStates, id: BodyId) -> View {
    let b = catalog.body(id);
    let half = (FOV_Y as f64) * 0.5;
    let r_max = max_radius(catalog, id);
    // Frame bright ring systems (Saturn's reach 2.4 R), not faint dusty halos.
    let extent = b.rings.map_or(r_max, |r| r.outer_km.min(2.4 * r_max).max(r_max) * 0.8);
    let mut distance = extent / (half * 0.55).tan();
    // Active comets: step back to show the coma and tails (activity starts inside ~3 AU).
    if b.kind == BodyKind::Comet && states.pos[id].length() < 3.0 * AU_KM {
        distance = distance.max(2.5e7);
    }
    if b.kind == BodyKind::Star {
        return View { focus: id, offset: DVec3::ZERO, dir: dir_from_angles(-0.6, 0.35), distance: distance * 1.5 };
    }
    let to_sun = (-states.pos[id]).normalize_or(DVec3::X);
    let p = pole(states, id);
    // Rotate the Sun direction by ~60° about the pole so the terminator and relief are visible.
    let lit = DQuat::from_axis_angle(p, 62f64.to_radians()) * to_sun;
    // Lift above the equator on the sunlit hemisphere side (shows the lit face of any rings).
    let side = if p.dot(to_sun) >= 0.0 { 1.0 } else { -1.0 };
    let lift = if b.rings.is_some() { 0.55 } else { 0.25 };
    let dir = (lit + p * side * lift).normalize();
    View { focus: id, offset: DVec3::ZERO, dir, distance }
}

fn feature_view(catalog: &Catalog, states: &BodyStates, id: BodyId, lat_deg: f64, lon_deg: f64) -> View {
    let b = catalog.body(id);
    let (lat, lon) = (lat_deg.to_radians(), lon_deg.to_radians());
    let local = DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin());
    let dir = (states.orient[id] * local).normalize();
    let r = b.mean_radius_km;
    View { focus: id, offset: DVec3::ZERO, dir, distance: r * 1.9 }
}

fn ring_view(catalog: &Catalog, states: &BodyStates, id: BodyId, radius_km: f64) -> View {
    let p = pole(states, id);
    let to_sun = (-states.pos[id]).normalize_or(DVec3::X);
    // Pivot on the ring at radius r, 50° from the sub-solar azimuth (sunlit, away from the planet's shadow).
    let in_plane = (to_sun - p * p.dot(to_sun)).normalize_or(p.any_orthonormal_vector());
    let az = DQuat::from_axis_angle(p, 50f64.to_radians()) * in_plane;
    let offset = az * radius_km;
    let side = if p.dot(to_sun) >= 0.0 { 1.0 } else { -1.0 };
    // Look down at ~30° on the lit face, from outside the pivot toward the planet.
    let dir = (p * side * 0.6 + az * 0.5 + az.cross(p) * 0.4).normalize();
    let _ = catalog;
    View { focus: id, offset, dir, distance: (radius_km * 0.18).max(2_000.0) }
}

fn system_view(catalog: &Catalog, states: &BodyStates, id: BodyId) -> View {
    let children = catalog.children(id);
    let major: Vec<BodyId> = children.iter().copied().filter(|&c| catalog.body(c).major).collect();
    let set = if major.is_empty() { children.to_vec() } else { major };
    let reach =
        set.iter().map(|&c| (states.pos[c] - states.pos[id]).length()).fold(max_radius(catalog, id) * 4.0, f64::max);
    let p = if catalog.body(id).kind == BodyKind::Star { DVec3::Z } else { pole(states, id) };
    let to_sun = (-states.pos[id]).normalize_or(DVec3::X);
    let dir = (to_sun * 0.6 + p * 0.8).normalize();
    View { focus: id, offset: DVec3::ZERO, dir, distance: reach * 1.15 / (FOV_Y as f64 * 0.5).tan() }
}

fn overview(catalog: &Catalog) -> View {
    let sun = catalog.get("sun").unwrap_or(0);
    View {
        focus: sun,
        offset: DVec3::ZERO,
        dir: dir_from_angles(-1.9, 0.95),
        distance: 6.5 * AU_KM / (FOV_Y as f64 * 0.5).tan(),
    }
}

fn setup_camera(mut commands: Commands, catalog: Res<Catalog>, states: Res<BodyStates>) {
    // Start looking at Earth from a three-quarter view, as a familiar entry point.
    let earth = catalog.get("earth").unwrap_or(0);
    let view =
        if states.pos.len() == catalog.bodies.len() { body_view(&catalog, &states, earth) } else { overview(&catalog) };
    commands.insert_resource(CameraRig::new(view));
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { fov: FOV_Y, near: 1.0, ..default() }),
        Transform::default(),
        Hdr,
        Tonemapping::AgX,
        Bloom { intensity: 0.12, ..Bloom::NATURAL },
        Msaa::Sample4,
    ));
}

fn handle_commands(
    mut commands_in: MessageReader<CameraCommand>,
    mut rig: ResMut<CameraRig>,
    catalog: Res<Catalog>,
    states: Res<BodyStates>,
    cam: Single<&Transform, With<MainCamera>>,
    mut state: ResMut<CameraState>,
    mut selection: ResMut<Selection>,
) {
    if states.pos.len() != catalog.bodies.len() {
        return;
    }
    for cmd in commands_in.read() {
        let to = match *cmd {
            CameraCommand::FlyTo(id) => body_view(&catalog, &states, id),
            CameraCommand::FlyToFeature { body, lat_deg, lon_deg } => {
                feature_view(&catalog, &states, body, lat_deg, lon_deg)
            }
            CameraCommand::FlyToRing { body, radius_km } => ring_view(&catalog, &states, body, radius_km),
            CameraCommand::FrameSystem(id) => system_view(&catalog, &states, id),
            CameraCommand::Overview => overview(&catalog),
        };
        selection.selected = Some(to.focus);
        start_flight(&mut rig, &states, cam.rotation, &mut state, to);
    }
}

fn start_flight(rig: &mut CameraRig, states: &BodyStates, rot: Quat, state: &mut CameraState, to: View) {
    let from_focus = rig.view.focus;
    let from_rel = state.position - states.pos[from_focus];
    let d0 = (state.position - (states.pos[to.focus] + to.offset)).length().max(1e-3);
    let ratio = (d0 / to.distance.max(1e-3)).ln().abs() as f32;
    let angle = from_rel.normalize_or(DVec3::X).angle_between(to.dir) as f32;
    let duration = (1.2 + 0.32 * ratio + 0.4 * angle).clamp(1.2, 7.0);
    rig.flight = Some(Flight { from_focus, from_rel, from_rot: rot, to, t: 0.0, duration });
    rig.orbit_vel = Vec2::ZERO;
    rig.zoom_vel = 0.0;
}

fn keyboard_controls(
    keys: Res<ButtonInput<KeyCode>>,
    egui: Option<Res<EguiWantsInput>>,
    mut clock: ResMut<SimClock>,
    mut selection: ResMut<Selection>,
    mut settings: ResMut<crate::state::ViewSettings>,
    catalog: Res<Catalog>,
    mut out: MessageWriter<CameraCommand>,
) {
    if egui.is_some_and(|e| e.wants_keyboard_input()) {
        return;
    }
    const PRESETS: [f64; 9] = [1.0, 60.0, 600.0, 3600.0, 21_600.0, 86_400.0, 604_800.0, 2_592_000.0, 31_557_600.0];
    if keys.just_pressed(KeyCode::Space) {
        clock.paused = !clock.paused;
    }
    let step = |rate: f64, up: bool| -> f64 {
        let sign = if rate < 0.0 { -1.0 } else { 1.0 };
        let mag = rate.abs();
        let next = if up {
            PRESETS.iter().copied().find(|&p| p > mag * 1.001).unwrap_or(PRESETS[PRESETS.len() - 1])
        } else {
            PRESETS.iter().rev().copied().find(|&p| p < mag * 0.999).unwrap_or(PRESETS[0])
        };
        sign * next
    };
    if keys.just_pressed(KeyCode::BracketRight) || keys.just_pressed(KeyCode::Period) {
        clock.rate = step(clock.rate, true);
    }
    if keys.just_pressed(KeyCode::BracketLeft) || keys.just_pressed(KeyCode::Comma) {
        clock.rate = step(clock.rate, false);
    }
    if keys.just_pressed(KeyCode::Backspace) {
        clock.rate = -clock.rate;
    }
    if keys.just_pressed(KeyCode::KeyN) {
        clock.jd = SimClock::now_jd();
        clock.rate = 1.0;
        clock.paused = false;
    }
    if keys.just_pressed(KeyCode::Tab) {
        settings.show_ui = !settings.show_ui;
    }
    if keys.just_pressed(KeyCode::Home) {
        out.write(CameraCommand::Overview);
    }
    if keys.just_pressed(KeyCode::Escape) {
        selection.selected = None;
    }
    if keys.just_pressed(KeyCode::KeyF)
        && let Some(id) = selection.selected
    {
        out.write(CameraCommand::FlyTo(id));
    }
    let digits = [
        (KeyCode::Digit0, "sun"),
        (KeyCode::Digit1, "mercury"),
        (KeyCode::Digit2, "venus"),
        (KeyCode::Digit3, "earth"),
        (KeyCode::Digit4, "mars"),
        (KeyCode::Digit5, "jupiter"),
        (KeyCode::Digit6, "saturn"),
        (KeyCode::Digit7, "uranus"),
        (KeyCode::Digit8, "neptune"),
        (KeyCode::Digit9, "pluto"),
    ];
    for (k, key) in digits {
        if keys.just_pressed(k)
            && let Some(id) = catalog.get(key)
        {
            out.write(CameraCommand::FlyTo(id));
        }
    }
}

fn mouse_controls(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    egui: Option<Res<EguiWantsInput>>,
    time: Res<Time>,
    mut rig: ResMut<CameraRig>,
) {
    let over_ui = egui.as_ref().is_some_and(|e| e.wants_pointer_input() || e.is_pointer_over_area());
    let dt = time.delta_secs().min(0.1);
    let mut orbit_in = Vec2::ZERO;
    if !over_ui && buttons.pressed(MouseButton::Left) {
        orbit_in = motion.delta * 0.0045;
    }
    if !over_ui && buttons.pressed(MouseButton::Right) {
        rig.look.x -= motion.delta.x * 0.0025;
        rig.look.y = (rig.look.y - motion.delta.y * 0.0025).clamp(-1.4, 1.4);
    }
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    let zoom_in = if over_ui { 0.0 } else { lines };
    if rig.flight.is_some() {
        // Any manual input cancels nothing; it is ignored until the flight ends.
        return;
    }
    // Inertia: blend toward the input, decay when idle.
    if buttons.pressed(MouseButton::Left) && !over_ui {
        rig.orbit_vel = orbit_in;
    } else {
        rig.orbit_vel *= (-dt * 6.0).exp();
    }
    rig.zoom_vel = rig.zoom_vel * (-dt * 9.0).exp() + zoom_in * 0.22;
    let v = rig.orbit_vel;
    if v.length_squared() > 1e-10 {
        // Orbit about the ecliptic pole (yaw) and the camera's right axis (pitch).
        let dir = rig.view.dir;
        let yaw = DQuat::from_rotation_z(-v.x as f64);
        let right = DVec3::Z.cross(dir).normalize_or(DVec3::X);
        let mut new_dir = yaw * dir;
        let pitched = DQuat::from_axis_angle(yaw * right, v.y as f64) * new_dir;
        // Keep away from the poles to avoid flipping.
        if pitched.z.abs() < 0.995 {
            new_dir = pitched;
        }
        rig.view.dir = new_dir.normalize();
    }
}

/// Integrates zoom, flights and writes the camera transform, near plane and [`CameraState`].
#[allow(clippy::too_many_arguments)]
fn update_camera(
    time: Res<Time>,
    catalog: Res<Catalog>,
    states: Res<BodyStates>,
    mut rig: ResMut<CameraRig>,
    mut state: ResMut<CameraState>,
    cam: Single<(&mut Transform, &mut Projection), With<MainCamera>>,
) {
    if states.pos.len() != catalog.bodies.len() {
        return;
    }
    let (mut transform, mut projection) = cam.into_inner();
    let dt = time.delta_secs().min(0.1);

    // Zoom by altitude above the surface (body views) or by distance (offset pivots).
    let focus = rig.view.focus;
    let r = max_radius(&catalog, focus);
    let zoom = rig.zoom_vel as f64 * dt as f64 * 8.0;
    if zoom.abs() > 1e-9 {
        if rig.view.offset == DVec3::ZERO {
            let min_alt = (r * 0.0008).max(0.05);
            let alt = (rig.view.distance - r).max(min_alt);
            rig.view.distance = r + (alt * (-zoom).exp()).clamp(min_alt, 2.0e11);
        } else {
            rig.view.distance = (rig.view.distance * (-zoom).exp()).clamp(0.5, 2.0e11);
        }
    }

    let pivot = |v: &View| states.pos[v.focus] + v.offset;
    let up_r = Vec3::Y; // ecliptic north in render space

    let (position, rotation) = if let Some(f) = rig.flight.as_mut() {
        f.t += dt / f.duration;
        let t = f.t.min(1.0) as f64;
        // Smootherstep easing.
        let s = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let target = pivot(&f.to);
        let start = states.pos[f.from_focus] + f.from_rel;
        let rel0 = start - target;
        let d0 = rel0.length().max(1e-3);
        let dir0 = rel0 / d0;
        let d1 = f.to.distance;
        let dist = (d0.ln() * (1.0 - s) + d1.ln() * s).exp();
        let dir = slerp_dir(dir0, f.to.dir, s);
        let pos = target + dir * dist;
        let look =
            Transform::default().looking_to(frames::to_render(target - pos).as_vec3().normalize(), up_r).rotation;
        let k = smoothstep(0.0, 0.35, t as f32);
        let rot = f.from_rot.slerp(look, k);
        if f.t >= 1.0 {
            rig.view = f.to;
            rig.look = Vec2::ZERO;
            rig.flight = None;
        }
        (pos, rot)
    } else {
        let p = pivot(&rig.view);
        let pos = p + rig.view.dir * rig.view.distance;
        let base = Transform::default().looking_to(frames::to_render(-rig.view.dir).as_vec3(), up_r).rotation;
        let rot = base * Quat::from_euler(EulerRot::YXZ, rig.look.x, rig.look.y, 0.0);
        (pos, rot)
    };

    // Never end up inside a body (e.g. orbiting a ring pivot near the planet).
    let mut position = position;
    for (id, b) in catalog.bodies.iter().enumerate() {
        let rel = position - states.pos[id];
        let rmax = b.radii_km.max_element();
        let min = rmax * 1.0004 + 0.02;
        let d = rel.length();
        if d < min && d > 0.0 {
            position = states.pos[id] + rel / d * min;
        }
    }

    transform.translation = Vec3::ZERO;
    transform.rotation = rotation;

    // Dynamic near plane: a fraction of the distance to the nearest surface (or ring plane).
    let mut nearest = f64::MAX;
    for (id, b) in catalog.bodies.iter().enumerate() {
        let rel = position - states.pos[id];
        let alt = rel.length() - b.radii_km.max_element();
        nearest = nearest.min(alt);
        if let Some(rings) = b.rings {
            let p = pole(&states, id);
            let h = rel.dot(p).abs();
            let rho = (rel - p * rel.dot(p)).length();
            if rho > rings.inner_km * 0.9 && rho < rings.outer_km * 1.1 {
                nearest = nearest.min(h);
            }
        }
    }
    let near = (nearest * 0.4).clamp(1.0e-5, 1000.0) as f32;
    if let Projection::Perspective(pp) = projection.as_mut()
        && (pp.near - near).abs() > near * 0.05
    {
        pp.near = near;
    }

    state.position = position;
    state.focus = Some(rig.flight.as_ref().map_or(rig.view.focus, |f| f.to.focus));
    state.distance_km = (position - states.pos[rig.view.focus]).length();
    state.fov_y = FOV_Y;
    state.flying = rig.flight.is_some();
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn slerp_dir(a: DVec3, b: DVec3, t: f64) -> DVec3 {
    let dot = a.dot(b).clamp(-1.0, 1.0);
    let theta = dot.acos();
    if theta < 1e-6 {
        return b;
    }
    if (PI - theta) < 1e-3 {
        // Opposite: go around through the ecliptic pole side.
        let axis = a.cross(DVec3::Z).normalize_or(DVec3::X);
        return DQuat::from_axis_angle(axis, theta * t) * a;
    }
    let s = theta.sin();
    (a * ((1.0 - t) * theta).sin() / s + b * (t * theta).sin() / s).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slerp_endpoints() {
        let a = DVec3::X;
        let b = DVec3::Y;
        assert!((slerp_dir(a, b, 0.0) - a).length() < 1e-12);
        assert!((slerp_dir(a, b, 1.0) - b).length() < 1e-12);
        let m = slerp_dir(a, b, 0.5);
        assert!((m - DVec3::new(1.0, 1.0, 0.0).normalize()).length() < 1e-12);
    }

    #[test]
    fn slerp_opposite_is_finite() {
        let m = slerp_dir(DVec3::X, -DVec3::X, 0.5);
        assert!(m.is_finite());
        assert!((m.length() - 1.0).abs() < 1e-9);
    }
}
