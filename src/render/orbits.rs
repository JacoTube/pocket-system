//! Orbit lines drawn with gizmos, relative to the floating origin. Each orbit fades behind its body
//! (a trail showing the direction of motion) and close to the body (where the polyline would visibly
//! miss it), and is hidden when it would be smaller than a few pixels.

use std::collections::HashMap;

use bevy::math::DVec3;
use bevy::prelude::*;

use crate::astro::frames;
use crate::catalog::{BodyId, BodyKind, Catalog, OrbitSpec};
use crate::sim::{BodyStates, SimClock, orbit_path};
use crate::state::{CameraState, Selection, ViewSettings};

const SEGMENTS_MAJOR: usize = 720;
const SEGMENTS_MINOR: usize = 180;

#[derive(Default)]
pub struct OrbitCache {
    paths: HashMap<BodyId, (f64, Vec<DVec3>)>,
}

fn base_color(kind: BodyKind) -> Vec3 {
    match kind {
        BodyKind::Planet => Vec3::new(0.35, 0.6, 1.0),
        BodyKind::DwarfPlanet => Vec3::new(0.65, 0.5, 1.0),
        BodyKind::Moon => Vec3::new(0.55, 0.65, 0.75),
        BodyKind::Asteroid => Vec3::new(0.8, 0.68, 0.5),
        BodyKind::Comet => Vec3::new(0.4, 0.9, 0.8),
        BodyKind::Star => Vec3::ONE,
    }
}

/// How long a cached path stays valid (days of simulated time).
fn refresh_days(b: &crate::catalog::Body) -> f64 {
    match &b.orbit {
        OrbitSpec::Moon => 0.25,
        OrbitSpec::Kepler(k) => {
            let prec = k.apsis_period_days.into_iter().chain(k.node_period_days).fold(f64::MAX, |a, p| a.min(p.abs()));
            (prec / 720.0).clamp(0.05, 3650.0)
        }
        _ => 365.0,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_orbits(
    mut gizmos: Gizmos,
    catalog: Res<Catalog>,
    states: Res<BodyStates>,
    cam: Res<CameraState>,
    settings: Res<ViewSettings>,
    selection: Res<Selection>,
    clock: Res<SimClock>,
    windows: Query<&Window>,
    mut cache: Local<OrbitCache>,
) {
    if !settings.show_orbits || states.pos.len() != catalog.bodies.len() {
        return;
    }
    let height = windows.iter().next().map_or(1080.0, |w| w.height()) as f64;
    let px_per_rad = height / (2.0 * (cam.fov_y as f64 * 0.5).tan());
    let mut focus_family: Vec<BodyId> = cam.focus.map(|f| catalog.ancestors(f)).unwrap_or_default();
    focus_family.extend(cam.focus);
    let focus_is_sun = cam.focus.is_none_or(|f| catalog.body(f).kind == BodyKind::Star);

    for b in &catalog.bodies {
        let id = b.id;
        if matches!(b.orbit, OrbitSpec::Fixed) {
            continue;
        }
        let focused = cam.focus == Some(id) || selection.selected == Some(id);
        if !b.major && !settings.show_minor_moons && !focused {
            continue;
        }
        // Moons orbiting inside a ring system would draw lines over the rings: skip unless selected.
        if let Some(rings) = b.parent.and_then(|p| catalog.body(p).rings)
            && !focused
            && b.kepler().is_some_and(|k| k.a_km < rings.outer_km * 1.02)
        {
            continue;
        }
        let center = states.orbit_center[id];
        let rel_body = states.pos[id] - center;
        let a = rel_body.length();
        // Projected size of the orbit around its centre.
        let d_center = (center - cam.position).length().max(1.0);
        let px = a / d_center * px_per_rad;
        if px < 6.0 {
            continue;
        }
        let n = if b.major { SEGMENTS_MAJOR } else { SEGMENTS_MINOR };
        let jd = clock.jd;
        let stale = cache.paths.get(&id).is_none_or(|(t, _)| (t - jd).abs() > refresh_days(b));
        if stale && let Some(p) = orbit_path(&catalog, id, jd, n) {
            cache.paths.insert(id, (jd, p));
        }
        let Some((_, path)) = cache.paths.get(&id) else { continue };
        if path.len() < 3 {
            continue;
        }

        // Index of the sample nearest to the body, and the direction of motion along the samples.
        let (k0, _) = path
            .iter()
            .enumerate()
            .map(|(k, p)| (k, (*p - rel_body).length_squared()))
            .fold((0, f64::MAX), |acc, x| if x.1 < acc.1 { x } else { acc });
        let len = path.len();
        let next = path[(k0 + 1) % len] - path[k0];
        let velocity_sign = if next.dot(states_velocity_hint(b, rel_body)) >= 0.0 { 1i64 } else { -1 };

        let selected = selection.selected == Some(id);
        let in_family = focus_family.contains(&id);
        let color = base_color(b.kind)
            * if selected {
                1.4
            } else if in_family {
                0.9
            } else {
                0.7
            };
        let base_alpha = if selected {
            0.85
        } else if b.major {
            0.45
        } else {
            0.18
        };
        let d_body = (states.pos[id] - cam.position).length();
        let body_r = b.radii_km.max_element();
        // Close to a body its own orbit degenerates into a straight line through the view: fade it.
        let own_fade = smoothstep(body_r * 30.0, body_r * 600.0, d_body) as f32;
        let base_alpha = base_alpha * own_fade.max(0.08);
        // When looking at a planetary system, unrelated orbits recede into the background.
        let related = in_family || b.parent.is_some_and(|p| cam.focus == Some(p)) || focus_is_sun;
        // Unrelated orbits much larger than the screen surround the camera and only cross the view
        // as near-straight lines (heliocentric orbits seen from inside a planetary system): hide them.
        let base_alpha = if related {
            base_alpha
        } else {
            base_alpha * 0.3 * (1.0 - smoothstep(1.5 * height, 4.0 * height, px)) as f32
        };
        // Seen edge-on an orbit collapses into a line across the whole view: fade it out
        // (except the selected one) by the elevation of the camera above the orbit plane.
        let normal = path[0].cross(path[len / 4]).normalize_or_zero();
        let to_cam = cam.position - center;
        let elevation = (normal.dot(to_cam).abs() / to_cam.length().max(1.0)).min(1.0);
        let edge_on = if selected { 1.0 } else { smoothstep(0.015, 0.09, elevation) as f32 };
        let base_alpha = base_alpha * edge_on;
        if base_alpha < 0.015 {
            continue;
        }

        // Fade out near the body where the polyline chord error becomes visible.
        let fade_r = (d_body * 0.6).max(body_r * 4.0);
        // Split the strip into runs of visible points: nearly transparent segments are skipped
        // entirely (gizmo lines write depth, so even invisible segments would cut holes).
        let mut run: Vec<(Vec3, Color)> = Vec::with_capacity(len + 1);
        for j in 0..=len as i64 {
            // Walk the orbit starting at the body, going backwards in time (the trail).
            let k = (k0 as i64 - velocity_sign * j).rem_euclid(len as i64) as usize;
            let p = if j == 0 || j == len as i64 { rel_body } else { path[k] };
            let world = center + p;
            let behind = j as f32 / len as f32; // 0 at the body, 1 a full turn behind
            let trail = 1.0 - 0.8 * behind;
            let near = smoothstep(fade_r * 0.15, fade_r, (p - rel_body).length()) as f32;
            let alpha = base_alpha * trail * near;
            if alpha < 0.015 {
                if run.len() > 1 {
                    gizmos.linestrip_gradient(run.drain(..));
                }
                run.clear();
                continue;
            }
            let pos = frames::to_render(world - cam.position).as_vec3();
            run.push((pos, Color::LinearRgba(LinearRgba::new(color.x, color.y, color.z, alpha))));
        }
        if run.len() > 1 {
            gizmos.linestrip_gradient(run);
        }
    }
}

/// Approximate direction of motion: prograde for all catalogued orbits except retrograde moons,
/// detected from the orbit normal and the current position (needs only one sample).
fn states_velocity_hint(b: &crate::catalog::Body, rel: DVec3) -> DVec3 {
    let normal = match &b.orbit {
        OrbitSpec::Kepler(k) => k.frame_to_ecliptic() * k.elements_at(0.0).normal(),
        _ => DVec3::Z,
    };
    normal.cross(rel)
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
