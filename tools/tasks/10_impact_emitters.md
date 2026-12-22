# Task 10 — Impact particle emitters (`src/impact/emitters.rs`)

ONE file. Generates the particles of an impact as `Vec<ParticleSpec>` (type from `crate::impact::particles`,
given below). Pure functions over `bevy::math::{Vec3}` (f32) — no ECS. Deterministic for a given seed.
No new dependencies: implement a tiny RNG yourself (xorshift64*).

```rust
// Already exists in crate::impact::particles (do not redefine):
pub enum MotionKind { Ballistic = 0, Plume = 1, Fixed = 2, Dragged = 3 }
pub struct ParticleSpec {
    pub pos_km: Vec3, pub vel_km_s: Vec3, pub birth: f32, pub life: f32,
    pub size0_km: f32, pub size1_km: f32, pub temp0_k: f32, pub cool_time: f32,
    pub albedo: Vec3, pub opacity: f32, pub kind: MotionKind, pub drag_tau: f32, pub seed: f32,
}
// From crate::impact::physics:
pub enum Fate { Intact, StronglyDisturbed, Disrupted }
```
Positions are body-fixed km from the body centre; velocities km/s; times s of impact time (0 = contact).

## Inputs

```rust
#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub radius_km: f32,
    pub gm: f32,               // km^3/s^2
    pub point: Vec3,           // unit vector to the impact point (body-fixed)
    pub travel_dir: Vec3,      // unit direction of the impactor's motion; dot(travel_dir, point) < 0
    pub atmosphere_top_km: Option<f32>, // altitude where the entry glow starts (None: airless)
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub diameter_km: f32,            // impactor L0
    pub entry_speed: f32,            // v0, km/s
    pub surface_speed: f32,          // v_i, km/s
    pub breakup_alt_km: Option<f32>,
    pub airburst_alt_km: Option<f32>,// Some → no crater
    pub transient_radius_km: f32,    // D_tc / 2 (0 if airburst)
    pub final_radius_km: f32,        // D_fr / 2
    pub formation_time: f32,         // s
    pub fireball_radius_km: Option<f32>,
    pub fireball_time: Option<f32>,  // s
    pub energy_j: f32,               // blast energy (entry energy for airbursts)
    pub mass_ratio: f32,             // impactor mass / body mass
    pub fate: Fate,
    pub ocean: bool,
}
```
Helpers you must write (pub(crate) is fine):
- `struct Rng(u64)` with `new(seed)` (seed 0 → use 0x9E3779B97F4A7C15), `next_u64` (xorshift64*:
  x ^= x >> 12; x ^= x << 25; x ^= x >> 27; return x * 0x2545F4914F6CDD1D), `f32() -> [0,1)` from the top 24 bits,
  `range(a,b)`, `unit_vector()` (uniform on the sphere), `normal()` (Box–Muller).
- `tangent_basis(n: Vec3) -> (Vec3, Vec3)`: two unit vectors orthogonal to n and each other
  (use `n.any_orthonormal_pair()` from glam).
- `surface_point(g, azimuth_dir: Vec3, dist_km) -> Vec3`: point on the sphere at great-circle distance
  `dist_km` from `g.point` toward the unit tangent `azimuth_dir`: angle a = dist/R,
  `R * (point * cos a + azimuth_dir * sin a)`.
- Impactor path: `path_pos(g, e, t) = point*R - travel_dir * (e.entry_speed * (-t))` for t <= 0 (straight
  line ending at the impact point at t = 0; use entry_speed for simplicity). `altitude(p) = |p| - R`.
  `time_at_altitude(g, e, h) -> f32`: solve |path_pos(t)| = R + h for the root with t <= 0 closest to 0
  (quadratic in t; return 0 if none).

## `pub fn emit(g: &Geometry, e: &Event, budget: usize, seed: u64) -> Vec<ParticleSpec>`

Fractions of `budget` per emitter (round down; skip emitters that do not apply, do NOT redistribute):
trail 0.06, fragments 0.03, fireball 0.08, vapour 0.06, ejecta 0.50, jets 0.05, dust 0.12,
cataclysm 0.30 (when fate != Intact, the ejecta fraction becomes 0.20). Plus at most 4 flash particles.
Every particle: `seed` = rng.f32(); `life > 0`; `cool_time > 0`; `drag_tau > 0` (use 1.0 when unused).
Let `R = g.radius_km`, `gsurf = g.gm / (R*R)` (km/s²), `P = g.point * R`, `L = e.diameter_km`,
`up = g.point`, `(t1, t2) = tangent_basis(up)`.

1. **Trail** (only if `atmosphere_top_km` is Some and `entry_speed > 0`): end altitude `h_end` =
   airburst_alt or 0. `tb0 = time_at_altitude(top)`, `tb1 = time_at_altitude(h_end)`. For each particle:
   `birth = range(tb0, tb1)`, `pos = path_pos(birth) + rng.unit_vector() * (L * 0.5)`,
   `vel = g.travel_dir * entry_speed * 0.02 + rng.unit_vector() * 0.3`, kind Dragged, drag_tau 1.5,
   temp0 range(4500, 7500), cool range(0.4, 1.5), life range(4, 14),
   size0 = max(L * 1.5, 0.03), size1 = size0 * range(6, 14), albedo (0.5, 0.5, 0.5), opacity 0.25.
2. **Fragments** (only if breakup_alt is Some): `tb = time_at_altitude(breakup)`; origin `path_pos(tb)`;
   `vel = travel_dir * surface_speed.max(entry_speed*0.5) + (t1*rng.normal() + t2*rng.normal()) * entry_speed * 0.06`,
   kind Dragged, drag_tau 8, birth tb, life = max(-tb * 1.6, 0.5), temp0 range(4000, 6500), cool range(0.5, 2),
   size0 = max(L * 0.08, 0.01), size1 = size0 * 3, albedo (0.4,0.4,0.4), opacity 0.1.
3. **Flash**: at `Pf` = airburst point `path_pos(time_at_altitude(airburst))` or `P`. Radius
   `rf = fireball_radius_km.unwrap_or(0.002 * energy_j.powf(1/3) / 1000)` (km). Two Fixed particles:
   (size0 = rf*2.5, size1 = rf*4, temp0 15000, cool = max(fireball_time.unwrap_or(0.2)*0.6, 0.05), life = max(fireball_time*6, 1.5)),
   (size0 = rf*8, size1 = rf*12, temp0 7000, cool same*3, life same*2) — opacity 0, birth 0.
   For an airburst, birth = time_at_altitude(airburst).
4. **Fireball** (always, even airburst): Plume, origin Pf. Direction: crater → cosine-weighted hemisphere about
   `up` (`dir = normalize(up * sqrt(u1) + (t1*cos(2πu2) + t2*sin(2πu2)) * sqrt(1-u1))`); airburst → full sphere.
   `tt = fireball_time.unwrap_or(0.3).max(0.05)`, speed = (rf / tt) * range(0.3, 1.0), drag_tau = tt,
   temp0 range(7000, 11000), cool tt * range(2, 5), life = max(tt * 40, 8) * range(0.6, 1),
   size0 = rf*0.15, size1 = rf*0.7, albedo (0.36, 0.31, 0.27), opacity 0.18, birth = flash birth.
5. **Vapour plume** (only with a crater and energy_j > 1e21): Ballistic from `P + up * rf * 0.3`,
   dir = cosine hemisphere narrowed: `normalize(up * 2.0 + hemisphere_dir)`, speed = surface_speed * range(0.05, 0.5),
   birth range(0, tt*3), temp0 range(2500, 4000), cool range(10, 40), life range(1800, 5400),
   size0 = rf*0.05, size1 = rf*0.35, albedo (0.45,0.4,0.36), opacity 0.22.
6. **Ejecta curtain** (only with a crater). `Rt = transient_radius_km`, `tf = formation_time`.
   For each: launch distance `x = Rt * sqrt(range(0.0225, 1.0))`; azimuth: draw `phi = range(0, 2π)`, tangent
   `az = t1*cos(phi) + t2*sin(phi)`; obliquity: let `dr` = unit downrange tangent = normalize(travel_dir - up*dot(travel_dir, up))
   (if degenerate, skip the weighting); impact angle from horizontal `theta = asin(-dot(travel_dir, up))` (degrees);
   `k = clamp((45 - theta)/45, 0, 1) * 2`; accept with probability `(1 + k*dot(az, dr)) / (1 + k)`, and if theta < 15°
   also reject when `dot(az, dr) < -cos((15 - theta) * 4°)` (uprange forbidden zone); retry up to 8 times, then accept.
   `birth = tf * (x/Rt)^2.8`; `speed = min(0.8 * sqrt(gsurf * Rt) * (x/Rt)^(-1.82), 0.5 * surface_speed)`;
   elevation `el = (45 + 7*rng.normal())°` clamped to [20°, 70°]; horizontal dir at the launch point:
   `pos = surface_point(g, az, x)`, `n = pos/|pos|`, `h = normalize(az - n*dot(az, n))`;
   `vel = (h*cos(el) + n*sin(el)) * speed`, kind Ballistic.
   Hot melt if `x < 0.4*Rt`: temp0 range(1800, 2600), cool range(20, 60) * max(Rt/10, 1); else temp0 300, cool 1.
   Flight time estimate `tfl = 2*speed*sin(el)/gsurf`; life = if speed > sqrt(2*g.gm/R) {21600} else {min(tfl*1.15 + 5, 14400)}.
   size0 = Rt * range(0.004, 0.012), size1 = size0 * 2.5; albedo = (0.32, 0.28, 0.24) * range(0.7, 1.2)
   (ocean: (0.75, 0.8, 0.85) and speed *= 0.7); opacity 0.55.
7. **Jets** (crater and surface_speed > 10): from `surface_point(g, az, L*0.5)` with random az (no obliquity
   weighting), elevation range(8°, 25°), speed = surface_speed * range(0.5, 1.3), birth range(0, max(tf*0.05, 0.01)),
   Ballistic, temp0 range(3000, 4500), cool range(2, 8), life = min(2*speed*sin(el)/gsurf*1.1 + 2, 7200),
   size0 = max(L*0.03, 0.005), size1 = size0*2, albedo (0.3,0.3,0.3), opacity 0.
8. **Dust** (crater): Plume from `surface_point(g, az, Rt * range(0.3, 1.6)) + up * Rt * range(0, 0.1)`,
   vel = (az * range(0.05, 0.3) + up * range(0.02, 0.15)) * sqrt(gsurf * Rt), drag_tau = 30 * max(Rt/10, 0.2),
   birth = tf * range(0.2, 1.0), life range(3600, 10800), temp0 300, cool 1, size0 = Rt*0.05, size1 = Rt*0.45,
   albedo ocean → (0.85,0.87,0.9) (steam) else (0.42, 0.37, 0.31), opacity 0.12.
9. **Cataclysm**:
   - `Disrupted`: positions `rng.unit_vector() * R * cbrt(rng.f32())` (uniform in the ball); `vd = sqrt(2 * e.energy_j / (body mass))`
     is not available — use `vd = sqrt(g.gm / R) * range(0.4, 1.6)` (km/s, of order the escape speed);
     vel = normalize(pos) * vd + rng.unit_vector() * vd * 0.2, kind Plume with drag_tau 1.0e6 (≈ straight lines),
     birth range(0, 60), temp0 range(2500, 5000), cool range(300, 1200), life range(10800, 21600),
     size0 = R * range(0.004, 0.02), size1 = size0 * 1.5, albedo (0.3,0.26,0.22), opacity 0.5.
     Plus one Fixed core glow at the centre: size0 R*0.9, size1 R*1.4, temp0 6000, cool 600, life 7200, opacity 0.
   - `StronglyDisturbed` (giant impact, debris disk): positions `P + rng.unit_vector() * R * 0.15` (clamped
     outside the surface: if |pos| < R, pos = pos/|pos| * R * 1.01); tangential direction
     `tdir = normalize(travel_dir - up*dot(travel_dir, up))` (fallback t1), velocity
     `(tdir * range(0.85, 1.2) + up * range(0.0, 0.35) + rng.unit_vector()*0.1) * sqrt(g.gm / R)`, Ballistic,
     birth range(0, tf), temp0 range(2000, 3500), cool range(600, 2400), life 43200,
     size0 = R * range(0.003, 0.01), size1 = size0*2, albedo (0.34,0.3,0.26), opacity 0.45.

## Tests (`#[cfg(test)]`)
Earth: R = 6371, gm = 398600.4, point = Vec3::Z, travel_dir = normalize((1, 0, -1)) (45°), top Some(100).
- Chicxulub-like crater event (L 15, v0 20, vi 20, breakup None, airburst None, Rt 50, Rf 90, tf 60,
  fireball Some(236), fireball_time Some(11.8), energy 1.6e24, ratio 2.6e-13, Intact, ocean false), budget 100_000:
  len <= 100_004 and > 50_000; all values finite; all life > 0; every Ballistic ejecta launch point (temp0 300 or
  hot, kind Ballistic, birth <= 60) lies within angular distance Rt/R*1.01 of the impact point — test this on the
  ejecta only by tagging: expose `pub fn emit_ejecta(...)` used by `emit` and test it directly.
- Downrange bias: in `emit_ejecta` at 20° impact angle, more launch azimuths point downrange than uprange.
- Airburst event (airburst Some(5), Rt 0): no Ballistic particles at all.
- Same seed → identical output; different seed → different output.
- Disrupted: contains exactly one particle with size0 >= R*0.8.
