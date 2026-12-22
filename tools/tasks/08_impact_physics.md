# Task 08 — Impact physics (`src/impact/physics.rs`)

Pure f64 module, no Bevy ECS (you may `use` nothing from bevy at all). Fully documented, with unit tests.
Produce ONE file: `src/impact/physics.rs`. It implements the Earth Impact Effects Program model of
Collins, Melosh & Marcus (2005, Meteoritics & Planetary Science 40:817), generalised to any target body.
Equation numbers below refer to that paper. ALL units SI (m, kg, s, J, Pa) unless a name says otherwise.

## Constants (use exactly these)

```rust
pub const MEGATON_J: f64 = 4.184e15;      // 1 Mt TNT
pub const KILOTON_J: f64 = 4.184e12;
pub const DRAG_COEFF: f64 = 2.0;           // C_D
pub const PANCAKE_FACTOR: f64 = 7.0;       // f_p
pub const LUMINOUS_EFFICIENCY: f64 = 3e-3; // eta
pub const STEFAN_BOLTZMANN: f64 = 5.67e-8;
pub const TRANSPARENCY_TEMP_K: f64 = 3000.0; // T*
pub const G: f64 = 6.674e-11;
pub const EARTH_SURFACE_PRESSURE_PA: f64 = 1.0e5;
pub const EARTH_SOUND_SPEED: f64 = 330.0;
pub const SURFACE_WAVE_SPEED: f64 = 5000.0; // m/s (Eq. 42 uses 5 km/s)
```

## Inputs

```rust
/// Atmosphere of the target (exponential model, Eq. 5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Atmosphere {
    pub surface_density: f64,  // rho_0, kg/m^3 (Earth: 1.0 as in the paper)
    pub scale_height: f64,     // H, m (Earth: 8000)
    pub surface_pressure: f64, // P_0, Pa (Earth: 1e5)
    pub sound_speed: f64,      // c_0, m/s (Earth: 330)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface { Rock, Ice, Water { depth_m: f64 } }

/// The body being hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub radius: f64,        // m
    pub mass: f64,          // kg
    pub gravity: f64,       // surface gravity, m/s^2
    pub density: f64,       // rho_t of the surface rocks, kg/m^3 (2750 crystalline, 2500 sedimentary, 920 ice)
    pub surface: Surface,
    pub atmosphere: Option<Atmosphere>,
    pub orbital_speed: f64, // m/s, for the momentum comparison (Earth 29_780)
    pub spin_angular_momentum: f64, // kg m^2/s (Earth 5.86e33)
}

/// The impactor and its trajectory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impactor {
    pub diameter: f64,  // L_0, m
    pub density: f64,   // rho_i, kg/m^3
    pub velocity: f64,  // v_0 at the top of the atmosphere, m/s
    pub angle_deg: f64, // theta, from the horizontal, (0, 90]
}
```

Also provide `impl Target { pub fn earth() -> Target }` with: radius 6.371e6, mass 5.972e24, gravity 9.81,
density 2750, Surface::Rock, atmosphere Some(rho0 1.0, H 8000, P0 1e5, c0 330), orbital_speed 29_780,
spin_angular_momentum 5.86e33.

## Atmospheric entry — `pub fn entry(imp: &Impactor, atm: Option<&Atmosphere>) -> Entry`

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub strength: f64,            // Y_i, Pa
    pub breakup_altitude: Option<f64>, // z*, m (None if no atmosphere or it stays intact)
    pub airburst_altitude: Option<f64>, // z_b, m, only when z_b > 0 (energy deposited in the air)
    pub surface_velocity: f64,    // v_i at the ground, m/s (residual swarm velocity for an airburst)
    pub dispersion_length: Option<f64>, // l, m
}
```
θ in radians = angle_deg.to_radians(), s = sin θ. No atmosphere → strength computed, everything None,
surface_velocity = v_0. Otherwise with ρ0 = surface_density, H = scale_height, C_D = DRAG_COEFF:
- Eq. 9: `Y_i = 10^(2.107 + 0.0624 * sqrt(rho_i))`.
- Eq. 12: `I_f = 4.07 * C_D * H * Y_i / (rho_i * L0 * v0^2 * s)`.
- If `I_f >= 1` (intact), Eq. 8 at z = 0: `v_i = v0 * exp(-3 rho0 C_D H / (4 rho_i L0 s))`; breakup None.
- Else Eq. 11: `z* = -H * ( ln(Y_i / (rho0 v0^2)) + 1.308 - 0.314 I_f - 1.303 sqrt(1 - I_f) )`.
  If z* <= 0 treat as intact (use the intact formula). Otherwise:
  - `rho_s = rho0 * exp(-z*/H)`;
  - Eq. 8 at z*: `v_s = v0 * exp(-3 rho_s C_D H / (4 rho_i L0 s))`;
  - Eq. 16: `l = L0 * s * sqrt(rho_i / (C_D * rho_s))`;
  - `alpha = sqrt(f_p^2 - 1)`;
  - Eq. 18: `z_b = z* - 2 H ln(1 + l/(2H) * alpha)`;
  - The integral `J`:
    - if z_b > 0 (airburst), Eq. 19: `J = l L0^2 / 24 * alpha * (8 (3 + alpha^2) + 3 alpha (l/H) (2 + alpha^2))`;
    - else (swarm reaches the ground), Eq. 20 with `U = z*/H`, `q = l/H`:
      `J = H^3 L0^2 / (3 l^2) * ( 3 (4 + q^2) e^U + 6 e^(2U) - 16 e^(1.5 U) - 3 q^2 - 2 )`.
  - Eq. 17: `v_i = v_s * exp( -3 C_D rho_s / (4 rho_i L0^3 s) * J )`.
  - airburst_altitude = Some(z_b) only if z_b > 0.

## Crater — `pub fn crater(imp: &Impactor, v_i: f64, target: &Target) -> Crater`

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CraterKind { Simple, Complex, MeltProvince }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crater {
    pub transient_diameter: f64, // D_tc, m
    pub transient_depth: f64,    // d_tc = D_tc / (2 sqrt 2), m (Eq. 25)
    pub final_diameter: f64,     // D_fr, m (for MeltProvince: = D_tc)
    pub final_depth: f64,        // d_fr, m
    pub rim_height: f64,         // h_fr, m
    pub kind: CraterKind,
    pub melt_volume: f64,        // m^3
    pub formation_time: f64,     // s
}
```
- Eq. 21: `D_tc = K * (rho_i/rho_t)^(1/3) * L0^0.78 * v_i^0.44 * g^-0.22 * s^(1/3)` with K = 1.161 for Rock and
  Ice, 1.365 for Water. For `Surface::Water{depth_m}` first slow the impactor through the water with Eq. 65:
  `v_floor = v_i * exp(-3 * 1000 * 0.877 * depth / (2 * rho_i * L0 * s))` and compute the crater in the
  SEAFLOOR with K = 1.161, rho_t = 2700 and v = v_floor (this is the crater we report).
- Transition diameter `D_c = 3200 * (9.81 / g)` m (simple↔complex transition scales inversely with gravity).
- Melt province if `D_tc > 0.235 * target.radius` (paper: D_tc > 1500 km on Earth): kind MeltProvince,
  final_diameter = D_tc, final_depth = 0, rim_height = 0.
- Else if `D_tc * 1.25 < D_c`: Simple. Eq. 22 `D_fr = 1.25 D_tc`; Eq. 48 `h_fr = 0.07 D_tc^4 / D_fr^3`;
  Eq. 23 `V_br = 0.032 D_fr^3`; Eq. 24 `t_br = 2.8 V_br (d_tc + h_fr) / (d_tc D_fr^2)`;
  Eq. 26 `d_fr = d_tc + h_fr - t_br`.
- Else Complex. Eq. 27 in KILOMETRES: `D_fr_km = 1.17 * D_tc_km^1.13 / D_c_km^0.13`; Eq. 28 `d_fr_km = 0.4 * D_fr_km^0.3`;
  h_fr from Eq. 48 (in metres). Convert back to metres.
- Eq. 30: `melt_volume = 8.9e-12 * E * s` where E = ½ m v_i² (use v_floor for water); ×10 for Surface::Ice.
- formation_time = `0.8 * sqrt(D_tc / g)` (Melosh 1989 excavation time).

## Whole event — `pub fn simulate(imp: &Impactor, target: &Target) -> Outcome`

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    pub impactor_mass: f64,        // m = pi/6 rho_i L0^3
    pub entry_energy: f64,         // ½ m v0^2, J
    pub entry: Entry,
    pub surface_energy: f64,       // ½ m v_i^2 (0 for an airburst), J
    pub crater: Option<Crater>,    // None for an airburst
    pub fireball_radius: Option<f64>, // Eq. 32: 0.002 E^(1/3) when v_i > 15_000 and there is a crater
    pub fireball_time: Option<f64>,   // Eq. 33: R_f / v_i
    pub irradiation_time: Option<f64>,// Eq. 35: eta E / (2 pi R_f^2 sigma T*^4)
    pub richter: Option<f64>,      // Eq. 40: 0.67 log10(E) - 5.87, E = surface energy (None for airburst)
    pub blast_energy: f64,         // energy for the air blast: entry_energy for an airburst, else surface_energy
    pub binding_energy: f64,       // U = 3 G M^2 / (5 R)
    pub momentum_ratio: f64,       // m v_i / (M v_orb)
    pub angular_momentum_ratio: f64, // m v_i R cos(theta) / spin_angular_momentum
    pub volume_ratio: f64,         // V_tc / V_planet; V_tc = pi D_tc^3 / (16 sqrt 2), V = 4/3 pi R^3 (0 if no crater)
    pub fate: Fate,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate { Intact, StronglyDisturbed, Disrupted }
```
Fate: `Disrupted` if volume_ratio > 0.5 or surface_energy >= binding_energy; `StronglyDisturbed` if
volume_ratio > 0.1 or surface_energy >= 0.01 * binding_energy; else Intact. For an airburst, surface_energy = 0
and v_i is the residual swarm velocity (still report it in entry.surface_velocity).

## Effects at a distance (r = distance along the surface from the impact point, m)

```rust
impl Outcome {
    /// Eq. 34, 36, 37: thermal exposure, J/m^2. 0 if no fireball. If r <= R_f return f64::INFINITY
    /// (inside the fireball). Delta = r/R; h = (1 - cos Delta) R; if h >= R_f → 0;
    /// delta = acos(h/R_f); f = (2/pi)(delta - (h/R_f) sin delta); Phi = f eta E / (2 pi r^2).
    pub fn thermal_exposure(&self, r: f64, target: &Target) -> f64;
    /// Eq. 41 a/b/c with r_km = r/1000 and Delta = r/R in RADIANS:
    /// r_km < 60: M - 0.0238 r_km; 60 <= r_km < 700: M - 0.0048 r_km - 1.1644; else M - 1.66 log10(Delta) - 6.399.
    /// None if richter is None.
    pub fn effective_magnitude(&self, r: f64, target: &Target) -> Option<f64>;
    /// Eq. 47: D_tc^4 / (112 r^3), m. 0 when there is no crater or r < D_fr/2. The paper limits the ejecta
    /// range to the fireball radius when the energy is below 200 Mt: if surface_energy < 200 Mt and
    /// (there is no fireball or r > R_f) → 0.
    pub fn ejecta_thickness(&self, r: f64) -> f64;
    /// Eqs. 49-52, ballistic arrival time of ejecta (s), Some only when ve^2/(g R) <= 1 and there is a crater:
    /// Delta = r/R; ve2 = 2 g R tan(Delta/2) / (1 + tan(Delta/2)); x = ve2/(g R);
    /// e = -sqrt(0.5 ((x - 1)^2 + 1)) (negative because x <= 1); a = ve2 / (2 g (1 - e^2));
    /// T = 2 a^1.5 / sqrt(g R^2) * ( 2 atan( sqrt((1-e)/(1+e)) tan(Delta/4) ) - e sqrt(1-e^2) sin(Delta/2) / (1 + e cos(Delta/2)) ).
    pub fn ejecta_arrival(&self, r: f64, target: &Target) -> Option<f64>;
    /// Peak overpressure (Pa) of the air blast. 0 without atmosphere. Earth calibration, Eqs. 54-58, applied to
    /// other atmospheres with Sachs scaling: let k = P0_target / EARTH_SURFACE_PRESSURE_PA,
    /// E_kt = blast_energy / KILOTON_J, r1 = r * k^(1/3) / E_kt^(1/3), result = p_earth(r1) * k.
    /// p_earth(r1): surface burst (no airburst): Eq. 54 with p_x = 75000, r_x = 290:
    ///   p = p_x r_x / (4 r1) * (1 + 3 (r_x / r1)^1.3).
    /// Airburst at z_b: z_b1 = z_b * k^(1/3) / E_kt^(1/3); r_x = 289 + 0.65 z_b1;
    ///   r_m1 = 550 z_b1 / (1.2 (550 - z_b1)) if z_b1 < 550 else +infinity (Eq. 58);
    ///   if r1 < r_m1: Eq. 55/56: p = 3.14e11 z_b1^-2.6 * exp(-34.87 z_b1^-1.73 * r1); else Eq. 54 with this r_x.
    pub fn overpressure(&self, r: f64, target: &Target) -> f64;
    /// Eq. 59: u = (5 p / (7 P0)) * c0 / (1 + 6 p / (7 P0))^0.5 with the target's P0 and c0. 0 without atmosphere.
    pub fn peak_wind(&self, r: f64, target: &Target) -> f64;
    /// Eq. 64 r / c0 (None without atmosphere); Eq. 42 seismic arrival r / SURFACE_WAVE_SPEED.
    pub fn blast_arrival(&self, r: f64, target: &Target) -> Option<f64>;
    pub fn seismic_arrival(&self, r: f64) -> f64;
    /// Largest r in [1 m, pi R] with f(r) >= threshold, by bisection on a monotonically decreasing f
    /// (60 iterations on log(r)); None if f(1 m) < threshold. Used for damage radii.
    pub fn radius_where(&self, target: &Target, threshold: f64, f: impl Fn(&Outcome, f64, &Target) -> f64) -> Option<f64>;
}
```

Also `pub fn ignition_exposure(mj_per_m2_at_1mt: f64, energy_j: f64) -> f64` (Eq. 39):
`mj * 1e6 * (energy_j / MEGATON_J)^(1/6)` J/m², and these Table 1 constants (MJ/m² at 1 Mt):
`CLOTHING 1.0, PLYWOOD 0.67, GRASS 0.38, NEWSPAPER 0.33, DECIDUOUS_TREES 0.25, THIRD_DEGREE_BURNS 0.42,
SECOND_DEGREE_BURNS 0.25, FIRST_DEGREE_BURNS 0.13` as `pub const` in a `pub mod ignition`.
And Table 4 overpressures (Pa) in `pub mod blast_damage`: `VEHICLES_DISPLACED 426_000, STEEL_BUILDINGS_COLLAPSE 273_000,
TRUSS_BRIDGES_COLLAPSE 121_000, WALL_BUILDINGS_COLLAPSE 42_600, WOOD_BUILDINGS_COLLAPSE 26_800, WINDOWS_SHATTER 6_900`.

And `pub fn mercalli(effective_magnitude: f64) -> &'static str` from Table 2:
`<1 "–", <2 "I", <3 "I–II", <4 "III–IV", <5 "IV–V", <6 "VI–VII", <7 "VII–VIII", <8 "IX–X", <9 "X–XI", else "XII"`.

## Tests (reference values computed independently; tolerances as given)

Use `Target::earth()` but with `density` as stated. Angle 45°, v0 = 20_000.
1. Iron, L0 = 40, rho_i = 8000, target density 2500 ("Barringer"):
   entry not intact, breakup ≈ 16_697 m (±50), not an airburst; surface_velocity ≈ 9_957 (±30);
   crater Simple, final_diameter ≈ 1_180 (±20); richter ≈ 4.93 (±0.02); overpressure at 200 km ≈ 400 Pa (±15);
   peak wind at 200 km ≈ 0.96 m/s (±0.01); no fireball (v_i < 15 km/s).
2. Stony, L0 = 1750, rho_i = 2700, density 2750 ("Ries"): surface_velocity ≈ 19_924 (±20); Complex;
   final_diameter ≈ 23_750 (±150); fireball_radius ≈ 22_900 (±200); fireball_time ≈ 1.15 (±0.02);
   thermal_exposure(200 km) ≈ 14.8e6 (±0.3e6); irradiation_time ≈ 298 (±3); richter ≈ 8.32 (±0.02);
   overpressure(200 km) ≈ 79_700 (±800); peak_wind(200 km) ≈ 144.8 (±1.5);
   ejecta_arrival(200 km) ≈ 205.6 (±1.0); ejecta_thickness(200 km) ≈ 0.081 (±0.003).
3. Stony, L0 = 18_000, same ("Chicxulub"): final_diameter ≈ 185_600 (±1000); fireball ≈ 236_200 (±1500);
   richter ≈ 10.36 (±0.02); thermal_exposure(200 km) is infinite (inside the fireball); fate Intact.
4. "Tunguska": L0 = 75, rho_i = 2000: breakup ≈ 68_198 (±200); airburst_altitude ≈ 4_812 (±50);
   crater None; richter None; blast_energy == entry_energy.
5. No atmosphere (Target::earth() with atmosphere None): surface_velocity == v0; overpressure == 0.
6. Giant impacts on Earth (rho_i = 3000, 45°): L0 = 3_000_000, v0 = 20_000 → E ≈ 8.48e30 J, crater kind MeltProvince,
   fate StronglyDisturbed (E ≈ 0.038 U). L0 = 6_000_000, v0 = 40_000 → fate Disrupted (E ≈ 2.7e32 J ≥ U).
   binding_energy within 0.1% of 2.2417e32 J.
7. Ocean: Surface::Water{depth_m: 4000}, L0 = 1750, rho_i = 2700 → crater final_diameter strictly smaller than in test 2.
8. radius_where with overpressure and WINDOWS_SHATTER for test 2 returns Some(r) with overpressure(r) within 1% of 6900.
9. mercalli(8.3) == "X–XI"; ignition_exposure(1.0, MEGATON_J) == 1e6.
