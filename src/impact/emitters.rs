//! Particle emitters for impact events.
//!
//! Pure functions that generate [`ParticleSpec`]s from an impact [`Geometry`] and [`Event`].
//! Deterministic for a given seed via a tiny xorshift64* RNG.

use bevy::math::Vec3;
use std::f32::consts::PI;

use crate::impact::particles::{MotionKind, ParticleSpec};
use crate::impact::physics::Fate;

// ---------------------------------------------------------------------------
// Tiny deterministic RNG (xorshift64*)
// ---------------------------------------------------------------------------

/// A simple xorshift64* pseudo-random number generator.
pub(crate) struct Rng(u64);

impl Rng {
    /// Create a new RNG from `seed`. If `seed` is 0, uses the golden-ratio constant.
    pub fn new(seed: u64) -> Self {
        let s = if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed };
        Rng(s)
    }

    /// Advance state and return the next 64-bit pseudo-random value.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Return a float in `[0, 1)` from the top 24 bits.
    pub fn f32(&mut self) -> f32 {
        let v = self.next_u64() >> 40; // top 24 bits
        (v as f32) / ((1u32 << 24) as f32)
    }

    /// Uniform float in `[a, b)`.
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f32()
    }

    /// Uniform unit vector on the sphere.
    pub fn unit_vector(&mut self) -> Vec3 {
        let z = self.range(-1.0, 1.0);
        let phi = self.range(0.0, 2.0 * PI);
        let r = (1.0 - z * z).sqrt();
        Vec3::new(r * phi.cos(), r * phi.sin(), z)
    }

    /// Standard normal sample via Box–Muller transform.
    pub fn normal(&mut self) -> f32 {
        let u1 = self.f32().max(1e-30);
        let u2 = self.f32();
        (-2.0 * u1.ln()).sqrt() * (2.0 * PI * u2).cos()
    }
}

// ---------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------

/// Two unit tangent vectors orthogonal to `n` and each other.
pub(crate) fn tangent_basis(n: Vec3) -> (Vec3, Vec3) {
    n.any_orthonormal_pair()
}

/// Point on the sphere at great-circle distance `dist_km` from `g.point` toward unit tangent `azimuth_dir`.
pub(crate) fn surface_point(g: &Geometry, azimuth_dir: Vec3, dist_km: f32) -> Vec3 {
    let a = dist_km / g.radius_km;
    (g.point * a.cos() + azimuth_dir * a.sin()) * g.radius_km
}

/// Straight-line impactor path position at time `t` (t <= 0).
pub(crate) fn path_pos(g: &Geometry, e: &Event, t: f32) -> Vec3 {
    let p = g.point * g.radius_km;
    p - g.travel_dir * (e.entry_speed * (-t))
}

/// Time `t <= 0` at which the approach path crosses altitude `h` km (0 when it never does).
pub(crate) fn time_at_altitude(g: &Geometry, e: &Event, h: f32) -> f32 {
    let (v, r) = (e.entry_speed as f64, g.radius_km as f64);
    if v <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    // |P - d v s|² = (R + h)² with s = -t: s² v² - 2 s v (P·d) - (2 R h + h²) = 0, one positive root.
    let half_b = -v * r * g.point.as_dvec3().dot(g.travel_dir.as_dvec3());
    let c = 2.0 * r * h as f64 + (h * h) as f64;
    let s = c / (half_b + (half_b * half_b + v * v * c).sqrt());
    -(s as f32)
}

/// Cosine-weighted direction in the hemisphere about `up`.
fn hemisphere(rng: &mut Rng, up: Vec3, t1: Vec3, t2: Vec3) -> Vec3 {
    let (u, phi) = (rng.f32(), rng.range(0.0, 2.0 * PI));
    (up * u.sqrt() + (t1 * phi.cos() + t2 * phi.sin()) * (1.0 - u).sqrt()).normalize()
}

// ---------------------------------------------------------------------------
// Public input types
// ---------------------------------------------------------------------------

/// Geometric setup for the impact.
#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    /// Body radius in km.
    pub radius_km: f32,
    /// Gravitational parameter GM in km³/s².
    pub gm: f32,
    /// Unit vector from body centre to impact point (body-fixed).
    pub point: Vec3,
    /// Unit direction of the impactor's motion; `dot(travel_dir, point) < 0`.
    pub travel_dir: Vec3,
    /// Altitude (km) where entry glow starts. `None` for airless bodies.
    pub atmosphere_top_km: Option<f32>,
}

/// Physical parameters of the impact event.
#[derive(Clone, Copy, Debug)]
pub struct Event {
    /// Impactor diameter L₀ in km.
    pub diameter_km: f32,
    /// Entry speed v₀ in km/s.
    pub entry_speed: f32,
    /// Surface impact speed vᵢ in km/s.
    pub surface_speed: f32,
    /// Breakup altitude in km (if atmospheric breakup occurs).
    pub breakup_alt_km: Option<f32>,
    /// Airburst altitude in km — `Some` means no crater forms.
    pub airburst_alt_km: Option<f32>,
    /// Transient crater radius D_tc / 2 in km (0 if airburst).
    pub transient_radius_km: f32,
    /// Crater formation time in seconds.
    pub formation_time: f32,
    /// Fireball radius in km (if visible).
    pub fireball_radius_km: Option<f32>,
    /// Fireball duration in seconds.
    pub fireball_time: Option<f32>,
    /// Blast energy in joules.
    pub energy_j: f32,
    /// Outcome of the impact on the target body.
    pub fate: Fate,
    /// Whether the impact is into ocean.
    pub ocean: bool,
}

impl Event {
    /// Radius of the fireball, km (a rough scaling when the model gives none).
    pub fn fireball_km(&self) -> f32 {
        self.fireball_radius_km.unwrap_or(0.002 * self.energy_j.max(0.0).cbrt() / 1000.0)
    }

    /// Time scale on which the fireball dims, s. Large ones are optically thick and stay hot far
    /// longer than they take to expand.
    pub fn glow_time(&self) -> f32 {
        self.fireball_time.unwrap_or(0.0).max(0.9 * self.fireball_km().sqrt()).max(0.05)
    }
}

// ---------------------------------------------------------------------------
// Ejecta emitter (exposed for testing)
// ---------------------------------------------------------------------------

/// Emit ejecta curtain particles. Returns up to `count` particle specs.
pub fn emit_ejecta(g: &Geometry, e: &Event, count: usize, volumetric: bool, rng: &mut Rng) -> Vec<ParticleSpec> {
    if count == 0 || e.transient_radius_km <= 0.0 {
        return Vec::new();
    }

    let r = g.radius_km;
    let up = g.point;
    let (t1, t2) = tangent_basis(up);
    let rt = e.transient_radius_km;
    let tf = e.formation_time;
    let gsurf = g.gm / (r * r);

    // Downrange tangent direction on the surface
    let dr_raw = g.travel_dir - up * g.travel_dir.dot(up);
    let dr_len = dr_raw.length();
    let has_dr = dr_len > 1e-6;
    let dr = if has_dr { dr_raw / dr_len } else { Vec3::ZERO };

    // Impact angle from horizontal (degrees)
    let theta_deg = (-g.travel_dir.dot(up)).clamp(0.0, 1.0).asin().to_degrees();
    let k = ((45.0 - theta_deg) / 45.0).clamp(0.0, 1.0) * 2.0;

    // Obliquity weighting parameters
    let forbidden_cos_threshold =
        if theta_deg < 15.0 { Some(((15.0 - theta_deg) * 4.0).to_radians().cos()) } else { None };

    let esc_speed = (2.0 * g.gm / r).sqrt();

    let mut out = Vec::with_capacity(count);

    for _ in 0..count {
        // Azimuth with obliquity weighting — retry up to 8 times
        let mut az = Vec3::ZERO;
        for attempt in 0..8 {
            let phi = rng.range(0.0, 2.0 * PI);
            let candidate = t1 * phi.cos() + t2 * phi.sin();
            if !has_dr {
                az = candidate;
                break;
            }
            let dot_ad = candidate.dot(dr);
            let accept_prob = (1.0 + k * dot_ad) / (1.0 + k);
            // Check forbidden zone for shallow impacts
            let in_forbidden = if let Some(fc) = forbidden_cos_threshold { dot_ad < -fc } else { false };
            if !in_forbidden && rng.f32() < accept_prob {
                az = candidate;
                break;
            }
            // On last attempt, just accept whatever we have
            if attempt == 7 {
                az = candidate;
            }
        }

        // Launch distance from crater centre
        let x = rt * (rng.range(0.0225, 1.0)).sqrt();

        // Birth time scales with distance
        let xr = x / rt;
        let birth = tf * xr.powf(2.8);

        // Ejection speed
        let mut speed = (0.8 * (gsurf * rt).sqrt() * xr.powf(-1.82)).min(0.5 * e.surface_speed);

        // Ocean: reduce speed and change albedo
        let albedo_base = if e.ocean {
            speed *= 0.7;
            Vec3::new(0.75, 0.8, 0.85)
        } else {
            Vec3::new(0.32, 0.28, 0.24)
        };

        // Elevation angle (degrees), clamped
        let el_deg = (45.0 + 7.0 * rng.normal()).clamp(20.0, 70.0);
        let el_rad = el_deg.to_radians();

        // Position on the surface at launch point
        let pos = surface_point(g, az, x);
        let n = pos / pos.length();

        // Horizontal direction at launch point (az projected onto local tangent plane)
        let h_raw = az - n * az.dot(n);
        let h_len = h_raw.length();
        let h = if h_len > 1e-8 { h_raw / h_len } else { t1 };

        // Velocity
        let vel = (h * el_rad.cos() + n * el_rad.sin()) * speed;

        // Temperature: hot melt near crater centre, cold farther out
        let molten = x < 0.4 * rt || (volumetric && rng.f32() < 0.35);
        let (temp0, cool) = if molten {
            (rng.range(1800.0, 2600.0), rng.range(20.0, 60.0) * (rt / 10.0).max(1.0))
        } else {
            (300.0, 1.0)
        };

        // Lifetime
        let tfl = 2.0 * speed * el_rad.sin() / gsurf;
        let life = if speed > esc_speed { 21600.0 } else { (tfl * 1.15 + 5.0).min(14400.0) };

        // Size
        // The fast ejecta from the centre are fine spray; the slow curtain near the rim is dense.
        let size0 = rt * rng.range(0.008, 0.026) * xr;
        let size1 = size0 * 3.0;

        // Albedo variation (skip for ocean — already set)
        let albedo = if e.ocean { albedo_base } else { albedo_base * rng.range(0.7, 1.2) };

        out.push(ParticleSpec {
            pos_km: pos,
            vel_km_s: vel,
            birth,
            life,
            size0_km: size0,
            size1_km: size1,
            temp0_k: temp0,
            cool_time: cool,
            albedo,
            // The crown of the cloud already shows the bulk of the curtain.
            opacity: if volumetric { 0.22 } else { 0.55 },
            kind: MotionKind::Ballistic,
            drag_tau: 1.0,
            seed: rng.f32(),
            rise: 0.0,
        });
    }

    out
}

// ---------------------------------------------------------------------------
// Main emitter
// ---------------------------------------------------------------------------

/// Generate all impact particles. Returns up to `budget + 4` particle specs
/// (the extra 4 are flash / core-glow particles). With `volumetric`, the fireball and its smoke are
/// drawn by the ray-marched cloud and left out here.
pub fn emit(g: &Geometry, e: &Event, budget: usize, volumetric: bool, seed: u64) -> Vec<ParticleSpec> {
    let mut rng = Rng::new(seed);

    let r = g.radius_km;
    let up = g.point;
    let (t1, t2) = tangent_basis(up);
    let p_surface = up * r;
    let l = e.diameter_km;
    let gsurf = g.gm / (r * r);

    // Determine if a crater forms
    let has_crater = e.airburst_alt_km.is_none();
    let is_airburst = e.airburst_alt_km.is_some();

    // Flash origin and radius
    let flash_birth = if is_airburst { time_at_altitude(g, e, e.airburst_alt_km.unwrap_or(0.0)) } else { 0.0 };
    let pf = path_pos(g, e, flash_birth);
    let rf = e.fireball_km();
    // Expansion and cooling times of the fireball.
    let tt = e.fireball_time.unwrap_or(0.3).max(0.05);
    let tc = e.glow_time();

    // Ejecta fraction depends on fate
    let ejecta_frac: f32 = if e.fate != Fate::Intact { 0.20 } else { 0.50 };

    let mut out = Vec::with_capacity(budget + 4);

    // ---- 0. Dust hugging the ground: first, so that everything else covers it (crater) ----
    if has_crater && !volumetric && e.transient_radius_km < 0.1 * r {
        let count = (budget as f32 * 0.12) as usize;
        let rt = e.transient_radius_km;
        let tf = e.formation_time;
        for _ in 0..count {
            let phi = rng.range(0.0, 2.0 * PI);
            let az = t1 * phi.cos() + t2 * phi.sin();
            let dist = rt * rng.range(0.3, 1.6);
            let pos = surface_point(g, az, dist) + up * rt * 0.25 * rng.f32().powi(2);

            let v_scale = (gsurf * rt).sqrt();
            let vel = (az * rng.range(0.05, 0.3) + up * rng.range(0.02, 0.15)) * v_scale;

            let albedo = if e.ocean { Vec3::new(0.85, 0.87, 0.9) } else { Vec3::new(0.42, 0.37, 0.31) };

            out.push(ParticleSpec {
                pos_km: pos,
                vel_km_s: vel,
                birth: tf * rng.range(0.2, 1.0),
                life: (tf * rng.range(3.0, 16.0)).max(20.0),
                size0_km: rt * 0.05,
                size1_km: rt * rng.range(0.15, 0.4),
                temp0_k: 300.0,
                cool_time: 1.0,
                albedo,
                opacity: 0.035,
                kind: MotionKind::Plume,
                drag_tau: 30.0 * (rt / 10.0).max(0.2),
                seed: rng.f32(),
                rise: 0.0,
            });
        }
    }

    let ground_dust = out.len();

    // ---- 1. Trail (atmospheric entry glow) ----
    if let Some(top) = g.atmosphere_top_km
        && e.entry_speed > 0.0
    {
        let h_end = e.airburst_alt_km.unwrap_or(0.0);
        let tb0 = time_at_altitude(g, e, top);
        let tb1 = time_at_altitude(g, e, h_end);
        // High winds bend the wake as it lingers.
        let (w1, w2) = tangent_basis(g.travel_dir);
        let count = (budget as f32 * 0.06) as usize;
        for _ in 0..count {
            let birth = rng.range(tb0, tb1);
            let pos = path_pos(g, e, birth) + rng.unit_vector() * (l * 0.5);
            let vel = g.travel_dir * e.entry_speed * 0.02
                + rng.unit_vector() * (0.08 + 0.4 * l)
                + (w1 * (birth * 9.0).sin() + w2 * (birth * 13.0 + 1.0).sin()) * (0.05 + 0.3 * l);
            // The wake follows the air density: a thread high up, thick and blinding low down.
            let h = (pos.length() - r).max(0.0);
            let air = (-h / (top * 0.28)).exp();
            let size0 = (l * 1.5).max(0.03) * (0.25 + 0.75 * air);
            out.push(ParticleSpec {
                pos_km: pos,
                vel_km_s: vel,
                birth,
                life: rng.range(3.0, 30.0),
                size0_km: size0,
                size1_km: size0 * rng.range(2.0, 9.0),
                temp0_k: rng.range(4500.0, 7500.0),
                cool_time: rng.range(0.03, 0.35),
                albedo: Vec3::splat(0.5),
                opacity: 0.07 * air,
                kind: MotionKind::Dragged,
                drag_tau: 1.5,
                seed: rng.f32(),
                rise: 0.0,
            });
        }
    }

    // ---- 2. Fragments (atmospheric breakup) ----
    if let Some(breakup) = e.breakup_alt_km {
        let tb = time_at_altitude(g, e, breakup);
        let origin = path_pos(g, e, tb);
        let (p1, p2) = tangent_basis(g.travel_dir);
        let vel_base = e.surface_speed.max(e.entry_speed * 0.5);
        let count = (budget as f32 * 0.03) as usize;
        for _ in 0..count {
            let spread = (p1 * rng.normal() + p2 * rng.normal()) * e.entry_speed * 0.006;
            let vel = g.travel_dir * vel_base * rng.range(0.75, 1.0) + spread;
            let size0 = (l * 0.08).max(0.01);
            out.push(ParticleSpec {
                pos_km: origin,
                vel_km_s: vel,
                birth: tb,
                life: (-tb * 1.6).max(0.5),
                size0_km: size0,
                size1_km: size0 * 3.0,
                temp0_k: rng.range(4000.0, 6500.0),
                cool_time: rng.range(0.5, 2.0),
                albedo: Vec3::splat(0.4),
                opacity: 0.1,
                kind: MotionKind::Dragged,
                drag_tau: 8.0,
                seed: rng.f32(),
                rise: 0.0,
            });
        }
    }

    // ---- 3. Flash: a blinding point that outshines everything, then a fading glow in the air ----
    let halo = |size: f32, temp: f32, cool: f32, life: f32, seed: f32| ParticleSpec {
        pos_km: pf + up * rf * 0.2,
        vel_km_s: Vec3::ZERO,
        birth: flash_birth,
        life,
        size0_km: size,
        size1_km: size * 1.4,
        temp0_k: temp,
        cool_time: cool,
        albedo: Vec3::ONE,
        opacity: 0.0,
        kind: MotionKind::Fixed,
        drag_tau: 1.0,
        seed,
        rise: 0.0,
    };
    out.push(halo(rf * 2.0, 14_000.0, tc * 0.05, tc * 1.5, rng.f32()));
    out.push(halo(rf * 3.0, 4_500.0, tc * 0.12, tc * 1.6, rng.f32()));

    // ---- 4. Fireball: optically thick gas expanding to rf in about tt, then rising and turning to smoke ----
    if !volumetric {
        let count = (budget as f32 * 0.08) as usize;
        // Planet-sized explosions ignore the air altogether.
        let in_air = g.atmosphere_top_km.is_some() && rf < 0.2 * r;
        let buoyancy = if in_air { 0.45 * (gsurf * rf).sqrt() } else { 0.0 };
        for _ in 0..count {
            let dir = if is_airburst { rng.unit_vector() } else { hemisphere(&mut rng, up, t1, t2) };
            // Lumpy front: a few directions run ahead of the others.
            let lump = 0.85 + 0.15 * ((dir.dot(t1) * 7.0).sin() + (dir.dot(t2) * 9.0 + 1.0).sin());
            let frac = rng.range(0.15, 1.0).powf(0.6);
            let core = 1.0 - (dir - up * dir.dot(up)).length() * frac;
            if !in_air {
                // Nothing stops the gas: it rushes out at a few km/s, thinning until it is gone.
                let speed = (e.surface_speed * 0.4).min(rf / tt * 0.4) * frac * lump;
                out.push(ParticleSpec {
                    pos_km: pf,
                    vel_km_s: dir * speed + rng.unit_vector() * speed * 0.1,
                    birth: flash_birth,
                    life: rf / speed.max(1e-3) * rng.range(1.5, 4.0),
                    size0_km: rf * 0.05,
                    size1_km: rf * rng.range(0.5, 1.1),
                    temp0_k: rng.range(5000.0, 8500.0),
                    cool_time: tc * rng.range(0.1, 0.4),
                    albedo: Vec3::new(0.34, 0.30, 0.27),
                    opacity: 0.045,
                    kind: MotionKind::Ballistic,
                    drag_tau: 1.0,
                    seed: rng.f32(),
                    rise: 0.0,
                });
                continue;
            }
            // A quarter of the cloud is the stem: hot dust drawn up behind the rising cap.
            let stem = rng.f32() < 0.25;
            let frac = if stem { frac * 0.3 } else { frac };
            let rise = if stem { rng.range(0.0, 0.95) } else { 0.85 + 0.25 * core.max(0.0) };
            out.push(ParticleSpec {
                pos_km: pf,
                vel_km_s: dir * (rf / tt) * frac * lump + rng.unit_vector() * (rf / tt) * 0.08,
                birth: flash_birth,
                life: 16.0 * (rf / gsurf).sqrt().max(tc) * rng.range(0.5, 1.0),
                size0_km: rf * 0.10,
                size1_km: rf * rng.range(0.35, 0.75) * if stem { 0.7 } else { 1.0 },
                temp0_k: rng.range(5000.0, 8500.0),
                cool_time: tc * rng.range(0.15, 0.6),
                albedo: Vec3::new(0.34, 0.29, 0.25) * rng.range(0.6, 1.2),
                opacity: 0.22,
                kind: MotionKind::Plume,
                drag_tau: tt,
                seed: rng.f32(),
                rise: buoyancy * rise,
            });
        }
    }

    // ---- 5. Vapour plume (crater + high energy) ----
    if has_crater && e.energy_j > 1e21 {
        let count = (budget as f32 * 0.06) as usize;
        let vapour_origin = p_surface + up * rf * 0.3;
        for _ in 0..count {
            let hemi = hemisphere(&mut rng, up, t1, t2);
            let dir = (up * 0.7 + hemi).normalize();
            let speed = e.surface_speed * 0.55 * rng.f32().powi(2).max(0.02);
            out.push(ParticleSpec {
                pos_km: vapour_origin,
                vel_km_s: dir * speed,
                birth: rng.range(0.0, tt * 3.0),
                life: tt * rng.range(15.0, 60.0),
                size0_km: rf * 0.06,
                size1_km: rf * rng.range(0.2, 0.45),
                temp0_k: rng.range(2500.0, 4000.0),
                cool_time: rng.range(3.0, 25.0),
                albedo: Vec3::new(0.45, 0.4, 0.36),
                opacity: 0.05,
                kind: MotionKind::Ballistic,
                drag_tau: 1.0,
                seed: rng.f32(),
                rise: 0.0,
            });
        }
    }

    // ---- 6. Ejecta curtain (crater only) ----
    if has_crater {
        let count = (budget as f32 * ejecta_frac) as usize;
        out.extend(emit_ejecta(g, e, count, volumetric, &mut rng));
    }

    // ---- 7. Jets (crater + surface_speed > 10) ----
    if has_crater && e.surface_speed > 10.0 {
        let count = (budget as f32 * 0.05) as usize;
        let tf = e.formation_time;
        for _ in 0..count {
            let phi = rng.range(0.0, 2.0 * PI);
            let az = t1 * phi.cos() + t2 * phi.sin();
            let pos = surface_point(g, az, l * 0.5);
            let n = pos / pos.length();

            let el_deg = rng.range(8.0, 25.0);
            let el_rad = el_deg.to_radians();
            let h_raw = az - n * az.dot(n);
            let h_len = h_raw.length();
            let h = if h_len > 1e-8 { h_raw / h_len } else { t1 };

            let speed = e.surface_speed * rng.range(0.5, 1.3);
            let vel = (h * el_rad.cos() + n * el_rad.sin()) * speed;

            let life = ((2.0 * speed * el_rad.sin() / gsurf) * 1.1 + 2.0).min(7200.0);
            let size0 = (l * 0.03).max(0.005);

            out.push(ParticleSpec {
                pos_km: pos,
                vel_km_s: vel,
                birth: rng.range(0.0, (tf * 0.05).max(0.01)),
                life,
                size0_km: size0,
                size1_km: size0 * 2.0,
                temp0_k: rng.range(3000.0, 4500.0),
                cool_time: rng.range(2.0, 8.0),
                albedo: Vec3::splat(0.3),
                opacity: 0.0,
                kind: MotionKind::Ballistic,
                drag_tau: 1.0,
                seed: rng.f32(),
                rise: 0.0,
            });
        }
    }

    // ---- 9. Cataclysm ----
    match e.fate {
        Fate::Disrupted => {
            let count = (budget as f32 * 0.45) as usize;
            let vd_base = (g.gm / r).sqrt();
            for _ in 0..count {
                // Uniform position inside the ball
                let pos = rng.unit_vector() * r * rng.f32().cbrt();
                let n_pos = if pos.length_squared() > 1e-12 { pos / pos.length() } else { up };
                let vd = vd_base * rng.range(0.4, 1.6);
                // Many small pieces, a few mountain ranges.
                let size = r * (0.004 + 0.045 * rng.f32().powi(5));
                let vel = n_pos * vd + rng.unit_vector() * vd * 0.2;

                out.push(ParticleSpec {
                    pos_km: pos,
                    vel_km_s: vel,
                    birth: rng.range(0.0, 60.0),
                    life: rng.range(10800.0, 21600.0),
                    size0_km: size,
                    size1_km: size * 1.3,
                    temp0_k: rng.range(1700.0, 3000.0),
                    cool_time: rng.range(300.0, 1200.0),
                    albedo: Vec3::new(0.3, 0.26, 0.22),
                    opacity: 0.5,
                    kind: MotionKind::Plume,
                    drag_tau: 1.0e6,
                    seed: rng.f32(),
                    rise: 0.0,
                });
            }

            // Core glow (one Fixed particle at centre)
            out.push(ParticleSpec {
                pos_km: Vec3::ZERO,
                vel_km_s: Vec3::ZERO,
                birth: 0.0,
                life: 7200.0,
                size0_km: r * 1.5,
                size1_km: r * 3.0,
                temp0_k: 5000.0,
                cool_time: 120.0,
                albedo: Vec3::ONE,
                opacity: 0.0,
                kind: MotionKind::Fixed,
                drag_tau: 1.0,
                seed: rng.f32(),
                rise: 0.0,
            });
        }
        Fate::StronglyDisturbed => {
            let count = (budget as f32 * 0.30) as usize;
            let v_scale = (g.gm / r).sqrt();

            // Downrange tangent direction
            let dr_raw = g.travel_dir - up * g.travel_dir.dot(up);
            let dr_len = dr_raw.length();
            let tdir = if dr_len > 1e-6 { dr_raw / dr_len } else { t1 };

            for _ in 0..count {
                // Position near the impact point, clamped outside the surface
                let mut pos = p_surface + rng.unit_vector() * r * 0.15;
                let pl = pos.length();
                if pl < r {
                    pos = pos / pl * r * 1.01;
                }

                let vel = (tdir * rng.range(0.85, 1.2) + up * rng.range(0.0, 0.35) + rng.unit_vector() * 0.1) * v_scale;

                out.push(ParticleSpec {
                    pos_km: pos,
                    vel_km_s: vel,
                    birth: rng.range(0.0, e.formation_time),
                    life: 43200.0,
                    size0_km: r * rng.range(0.003, 0.01),
                    size1_km: r * rng.range(0.003, 0.01) * 2.0,
                    temp0_k: rng.range(1600.0, 2700.0),
                    cool_time: rng.range(600.0, 2400.0),
                    albedo: Vec3::new(0.34, 0.3, 0.26),
                    opacity: 0.45,
                    kind: MotionKind::Ballistic,
                    drag_tau: 1.0,
                    seed: rng.f32(),
                    rise: 0.0,
                });
            }
        }
        Fate::Intact => {} // No cataclysm particles
    }

    // Sprites blend in mesh order and are far too many to sort by depth every frame. A random order
    // mixes the layers evenly, instead of stacking a whole kind of particle over another.
    let airborne = &mut out[ground_dust..];
    for i in (1..airborne.len()).rev() {
        airborne.swap(i, (rng.next_u64() % (i as u64 + 1)) as usize);
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::impact::physics::Fate;

    fn earth_geometry() -> Geometry {
        let point = Vec3::Z;
        let travel_dir = Vec3::new(1.0, 0.0, -1.0).normalize();
        Geometry { radius_km: 6371.0, gm: 398600.4, point, travel_dir, atmosphere_top_km: Some(100.0) }
    }

    fn chicxulub_event() -> Event {
        Event {
            diameter_km: 15.0,
            entry_speed: 20.0,
            surface_speed: 20.0,
            breakup_alt_km: None,
            airburst_alt_km: None,
            transient_radius_km: 50.0,
            formation_time: 60.0,
            fireball_radius_km: Some(236.0),
            fireball_time: Some(11.8),
            energy_j: 1.6e24,
            fate: Fate::Intact,
            ocean: false,
        }
    }

    #[test]
    fn rng_deterministic() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
            assert_eq!(a.f32(), b.f32());
        }
    }

    #[test]
    fn rng_seed_zero_uses_golden_ratio() {
        let mut a = Rng::new(0);
        let mut b = Rng::new(0x9E37_79B9_7F4A_7C15);
        assert_eq!(a.next_u64(), b.next_u64());
    }

    #[test]
    fn rng_f32_in_range() {
        let mut rng = Rng::new(123);
        for _ in 0..1000 {
            let v = rng.f32();
            assert!((0.0..1.0).contains(&v), "f32() out of range: {}", v);
        }
    }

    #[test]
    fn all_values_finite_chicxulub() {
        let g = earth_geometry();
        let e = chicxulub_event();
        let particles = emit(&g, &e, 100_000, false, 42);

        assert!(particles.len() <= 100_004, "too many: {}", particles.len());
        assert!(particles.len() > 50_000, "too few: {}", particles.len());

        for p in &particles {
            assert!(p.pos_km.is_finite(), "non-finite pos");
            assert!(p.vel_km_s.is_finite(), "non-finite vel");
            assert!(p.birth.is_finite(), "non-finite birth");
            assert!(p.life > 0.0, "life must be positive: {}", p.life);
            assert!(p.size0_km.is_finite());
            assert!(p.size1_km.is_finite());
            assert!(p.temp0_k.is_finite());
            assert!(p.cool_time > 0.0, "cool_time must be positive");
            assert!(p.drag_tau > 0.0, "drag_tau must be positive");
            assert!(p.albedo.is_finite());
            assert!(p.opacity.is_finite());
        }
    }

    #[test]
    fn ejecta_within_angular_distance() {
        let g = earth_geometry();
        let e = chicxulub_event();
        let mut rng = Rng::new(99);
        let particles = emit_ejecta(&g, &e, 5000, false, &mut rng);

        assert!(!particles.is_empty(), "expected ejecta particles");

        let rt = e.transient_radius_km;
        let max_angular_dist = (rt / g.radius_km) * 1.01; // radians

        for p in &particles {
            let pos_norm = p.pos_km.normalize();
            let dot_val = pos_norm.dot(g.point).clamp(-1.0, 1.0);
            let angular_dist = dot_val.acos();
            assert!(
                angular_dist <= max_angular_dist + 0.01,
                "ejecta too far: angular_dist={} max={}",
                angular_dist,
                max_angular_dist
            );
        }
    }

    #[test]
    fn downrange_bias() {
        // 20° impact angle: travel_dir makes 70° with the outward normal
        let point = Vec3::Z;
        // Actually: theta = asin(-dot(travel_dir, up)) = 20° → dot(travel_dir, up) = -sin(20°)
        let sin_20 = (20.0f32).to_radians().sin();
        let travel_dir = Vec3::new((1.0 - sin_20 * sin_20).sqrt(), 0.0, -sin_20).normalize();

        let g = Geometry { radius_km: 6371.0, gm: 398600.4, point, travel_dir, atmosphere_top_km: Some(100.0) };
        let e = Event {
            diameter_km: 15.0,
            entry_speed: 20.0,
            surface_speed: 20.0,
            breakup_alt_km: None,
            airburst_alt_km: None,
            transient_radius_km: 50.0,
            formation_time: 60.0,
            fireball_radius_km: Some(236.0),
            fireball_time: Some(11.8),
            energy_j: 1.6e24,
            fate: Fate::Intact,
            ocean: false,
        };

        let mut rng = Rng::new(777);
        let particles = emit_ejecta(&g, &e, 10000, false, &mut rng);

        // Downrange tangent direction on the surface
        let up = g.point;
        let dr_raw = g.travel_dir - up * g.travel_dir.dot(up);
        let dr = dr_raw.normalize();

        let mut downrange_count = 0usize;
        let mut total = 0usize;

        for p in &particles {
            let n = p.pos_km.normalize();
            // Horizontal component of the launch azimuth direction
            let h_raw = p.vel_km_s - n * p.vel_km_s.dot(n);
            if h_raw.length_squared() < 1e-12 {
                continue;
            }
            let h = h_raw.normalize();
            total += 1;
            if h.dot(dr) > 0.0 {
                downrange_count += 1;
            }
        }

        assert!(total > 0, "no particles with horizontal velocity");
        assert!(
            downrange_count as f32 / total as f32 > 0.5,
            "expected more downrange than uprange: {}/{}",
            downrange_count,
            total
        );
    }

    #[test]
    fn airburst_no_ballistic() {
        let g = earth_geometry();
        let e = Event {
            diameter_km: 1.0,
            entry_speed: 15.0,
            surface_speed: 15.0,
            breakup_alt_km: Some(30.0),
            airburst_alt_km: Some(5.0),
            transient_radius_km: 0.0,
            formation_time: 0.0,
            fireball_radius_km: Some(1.0),
            fireball_time: Some(0.5),
            energy_j: 1e20,
            fate: Fate::Intact,
            ocean: false,
        };

        let particles = emit(&g, &e, 10_000, false, 42);
        for p in &particles {
            assert_ne!(p.kind, MotionKind::Ballistic, "airburst should produce no Ballistic particles");
        }
    }

    #[test]
    fn same_seed_identical_output() {
        let g = earth_geometry();
        let e = chicxulub_event();
        let a = emit(&g, &e, 10_000, false, 12345);
        let b = emit(&g, &e, 10_000, false, 12345);
        assert_eq!(a.len(), b.len());
        for (pa, pb) in a.iter().zip(b.iter()) {
            assert_eq!(pa.pos_km, pb.pos_km);
            assert_eq!(pa.vel_km_s, pb.vel_km_s);
            assert_eq!(pa.birth, pb.birth);
            assert_eq!(pa.life, pb.life);
            assert_eq!(pa.size0_km, pb.size0_km);
            assert_eq!(pa.temp0_k, pb.temp0_k);
            assert_eq!(pa.seed, pb.seed);
        }
    }

    #[test]
    fn different_seed_different_output() {
        let g = earth_geometry();
        let e = chicxulub_event();
        let a = emit(&g, &e, 10_000, false, 111);
        let b = emit(&g, &e, 10_000, false, 222);
        // At least one particle should differ
        assert_ne!(a.len(), 0);
        let differs = a.iter().zip(b.iter()).any(|(pa, pb)| pa.seed != pb.seed);
        assert!(differs, "different seeds should produce different output");
    }

    #[test]
    fn disrupted_has_core_glow() {
        let g = earth_geometry();
        let e = Event {
            diameter_km: 50.0,
            entry_speed: 25.0,
            surface_speed: 25.0,
            breakup_alt_km: None,
            airburst_alt_km: None,
            transient_radius_km: 200.0,
            formation_time: 120.0,
            fireball_radius_km: Some(500.0),
            fireball_time: Some(30.0),
            energy_j: 1e27,
            fate: Fate::Disrupted,
            ocean: false,
        };

        let particles = emit(&g, &e, 50_000, false, 42);
        let r = g.radius_km;

        // Exactly one particle with size0 >= R * 0.8 (the core glow)
        let core_count = particles.iter().filter(|p| p.size0_km >= r * 0.8).count();
        assert_eq!(core_count, 1, "expected exactly one core-glow particle");

        // Verify it's the right one
        let core = particles.iter().find(|p| p.size0_km >= r * 0.8).unwrap();
        assert_eq!(core.kind, MotionKind::Fixed);
    }

    #[test]
    fn tangent_basis_orthogonal() {
        let n = Vec3::new(1.0, 2.0, 3.0).normalize();
        let (t1, t2) = tangent_basis(n);
        assert!(t1.dot(n).abs() < 1e-5, "t1 not orthogonal to n");
        assert!(t2.dot(n).abs() < 1e-5, "t2 not orthogonal to n");
        assert!(t1.dot(t2).abs() < 1e-5, "t1 and t2 not orthogonal");
    }

    #[test]
    fn surface_point_on_sphere() {
        let g = earth_geometry();
        let (t1, _) = tangent_basis(g.point);
        let sp = surface_point(&g, t1, 100.0);
        assert!((sp.length() - g.radius_km).abs() < 0.01);
    }

    #[test]
    fn time_at_altitude_airless() {
        let g = Geometry {
            radius_km: 1000.0,
            gm: 100.0,
            point: Vec3::Z,
            travel_dir: Vec3::new(0.0, 0.0, -1.0),
            atmosphere_top_km: None,
        };
        let e = Event {
            diameter_km: 1.0,
            entry_speed: 10.0,
            surface_speed: 10.0,
            breakup_alt_km: None,
            airburst_alt_km: None,
            transient_radius_km: 10.0,
            formation_time: 5.0,
            fireball_radius_km: None,
            fireball_time: None,
            energy_j: 1e20,
            fate: Fate::Intact,
            ocean: false,
        };
        // At altitude 0, time should be 0 (impact point)
        let t = time_at_altitude(&g, &e, 0.0);
        assert!(t.abs() < 1e-3, "time at surface should be ~0, got {}", t);
    }
}
