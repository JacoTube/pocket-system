//! Impact physics: the Earth Impact Effects Program model of Collins, Melosh & Marcus (2005,
//! *Meteoritics & Planetary Science* **40**, 817), generalised to any target body.
//!
//! This module is deliberately free of any ECS (or other) dependency: every function is a pure
//! `f64` computation over plain data, which keeps the model testable in isolation and reusable from
//! any part of the simulation.
//!
//! All quantities are SI (m, kg, s, J, Pa) unless a name says otherwise. Equation numbers in the
//! documentation refer to the 2005 paper.

use std::f64::consts::{FRAC_1_PI, PI};

/// Energy of one megaton of TNT, in joules.
pub const MEGATON_J: f64 = 4.184e15;
/// Energy of one kiloton of TNT, in joules.
pub const KILOTON_J: f64 = 4.184e12;
/// Drag coefficient `C_D` used for the entry and pancake models.
pub const DRAG_COEFF: f64 = 2.0;
/// Pancake spreading factor `f_p` (Eq. 18).
pub const PANCAKE_FACTOR: f64 = 7.0;
/// Luminous (radiative) efficiency `eta` of the fireball.
pub const LUMINOUS_EFFICIENCY: f64 = 3e-3;
/// Stefan-Boltzmann constant, W m^-2 K^-4.
pub const STEFAN_BOLTZMANN: f64 = 5.67e-8;
/// Transparency (fireball) temperature `T*`, K.
pub const TRANSPARENCY_TEMP_K: f64 = 3000.0;
/// Newtonian gravitational constant, m^3 kg^-1 s^-2.
pub const G: f64 = 6.674e-11;
/// Earth's surface pressure, Pa.
pub const EARTH_SURFACE_PRESSURE_PA: f64 = 1.0e5;
/// Characteristic speed of the seismic surface wave, m/s (Eq. 42 uses 5 km/s).
pub const SURFACE_WAVE_SPEED: f64 = 5000.0;

/// Atmospheric entry state of an impactor (Eq. 8-20).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    /// Impact strength `Y_i`, Pa (Eq. 9).
    pub strength: f64,
    /// Fragmentation onset altitude `z*`, m; `None` when there is no atmosphere or the body stays
    /// intact all the way down.
    pub breakup_altitude: Option<f64>,
    /// Airburst altitude `z_b`, m; only `Some` when `z_b > 0`, i.e. when the energy is deposited in
    /// the air rather than at the surface.
    pub airburst_altitude: Option<f64>,
    /// Velocity `v_i` at the ground, m/s. For an airburst this is the residual swarm velocity.
    pub surface_velocity: f64,
    /// Pancake spreading length `l`, m (Eq. 16).
    pub dispersion_length: Option<f64>,
}

/// Surface type of the target body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface {
    /// Competent crystalline rock.
    Rock,
    /// Ice (or ice-rich) surface.
    Ice,
    /// Ocean (or other liquid) of the given depth.
    Water {
        /// Water depth, m.
        depth_m: f64,
    },
}

/// The body being hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// Radius, m.
    pub radius: f64,
    /// Mass, kg.
    pub mass: f64,
    /// Surface gravity, m/s^2.
    pub gravity: f64,
    /// Density `rho_t` of the surface rocks, kg/m^3 (2750 crystalline, 2500 sedimentary, 920 ice).
    pub density: f64,
    /// Surface type.
    pub surface: Surface,
    /// Atmosphere, if any.
    pub atmosphere: Option<Atmosphere>,
    /// Orbital speed of the target, m/s (Earth: 29_780), used for the momentum comparison.
    pub orbital_speed: f64,
    /// Spin angular momentum, kg m^2/s (Earth: 5.86e33).
    pub spin_angular_momentum: f64,
}

/// Atmosphere of the target (exponential density model, Eq. 5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Atmosphere {
    /// Surface density `rho_0`, kg/m^3 (Earth: 1.0 as in the paper).
    pub surface_density: f64,
    /// Density scale height `H`, m (Earth: 8000).
    pub scale_height: f64,
    /// Surface pressure `P_0`, Pa (Earth: 1e5).
    pub surface_pressure: f64,
    /// Sound speed `c_0`, m/s (Earth: 330).
    pub sound_speed: f64,
}

/// The impactor and its trajectory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impactor {
    /// Diameter `L_0`, m.
    pub diameter: f64,
    /// Density `rho_i`, kg/m^3.
    pub density: f64,
    /// Speed `v_0` at the top of the atmosphere, m/s.
    pub velocity: f64,
    /// Entry angle `theta` from the horizontal, degrees, in `(0, 90]`.
    pub angle_deg: f64,
}

/// Morphology of the final crater.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CraterKind {
    /// Simple bowl.
    Simple,
    /// Complex crater (central uplift, terraced rim).
    Complex,
    /// Basin-scale melt province.
    MeltProvince,
}

/// Crater geometry (Eq. 21-30, 48).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crater {
    /// Transient crater diameter `D_tc`, m (Eq. 21).
    pub transient_diameter: f64,
    /// Transient crater depth `d_tc = D_tc / (2 sqrt 2)`, m (Eq. 25).
    pub transient_depth: f64,
    /// Final crater diameter `D_fr`, m (equal to `D_tc` for a melt province).
    pub final_diameter: f64,
    /// Final crater depth `d_fr`, m.
    pub final_depth: f64,
    /// Rim height `h_fr`, m (Eq. 48).
    pub rim_height: f64,
    /// Crater morphology.
    pub kind: CraterKind,
    /// Melt volume `V_m`, m^3 (Eq. 30).
    pub melt_volume: f64,
    /// Crater formation (excavation) time, s.
    pub formation_time: f64,
}

/// Outcome of a whole impact event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    /// Impactor mass `m = pi/6 rho_i L_0^3`, kg.
    pub impactor_mass: f64,
    /// Entry kinetic energy `1/2 m v_0^2`, J.
    pub entry_energy: f64,
    /// Atmospheric entry solution.
    pub entry: Entry,
    /// Kinetic energy delivered to the surface, J (zero for an airburst).
    pub surface_energy: f64,
    /// Crater, if one was formed (`None` for an airburst).
    pub crater: Option<Crater>,
    /// Fireball (transparency cavity) radius `R_f`, m (Eq. 32).
    pub fireball_radius: Option<f64>,
    /// Fireball duration, s (Eq. 33).
    pub fireball_time: Option<f64>,
    /// Thermal irradiation time, s (Eq. 35).
    pub irradiation_time: Option<f64>,
    /// Local Richter magnitude (Eq. 40); `None` for an airburst.
    pub richter: Option<f64>,
    /// Energy used by the air-blast model: `entry_energy` for an airburst, else `surface_energy`, J.
    pub blast_energy: f64,
    /// Gravitational binding energy `U = 3 G M^2 / (5 R)`, J.
    pub binding_energy: f64,
    /// `m v_i / (M v_orb)`.
    pub momentum_ratio: f64,
    /// `m v_i R cos(theta) / L_spin`.
    pub angular_momentum_ratio: f64,
    /// `V_tc / V_planet` (zero when there is no crater).
    pub volume_ratio: f64,
    /// Global fate of the target.
    pub fate: Fate,
}

/// Global consequence class of an impact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// The target is essentially unaffected.
    Intact,
    /// The target is strongly disturbed (cratering, spin/orbit perturbation).
    StronglyDisturbed,
    /// The target is disrupted.
    Disrupted,
}

impl Target {
    /// Earth, with the parameters used by Collins, Melosh & Marcus (2005).
    #[cfg(test)]
    pub fn earth() -> Target {
        Target {
            radius: 6.371e6,
            mass: 5.972e24,
            gravity: 9.81,
            density: 2750.0,
            surface: Surface::Rock,
            atmosphere: Some(Atmosphere {
                surface_density: 1.0,
                scale_height: 8000.0,
                surface_pressure: EARTH_SURFACE_PRESSURE_PA,
                sound_speed: 330.0,
            }),
            orbital_speed: 29_780.0,
            spin_angular_momentum: 5.86e33,
        }
    }
}

/// Impact strength of a meteoroid, `Y_i`, Pa (Eq. 9).
///
/// `rho_i` is the bulk density of the impactor in kg/m^3.
#[must_use]
pub fn impact_strength(rho_i: f64) -> f64 {
    10f64.powf(2.107 + 0.0624 * rho_i.sqrt())
}

/// Atmospheric entry solution (Eqs. 8-20).
///
/// With no atmosphere the strength is still reported, but no fragmentation, dispersion or
/// deceleration occurs and [`Entry::surface_velocity`] equals `imp.velocity`.
#[must_use]
pub fn entry(imp: &Impactor, atm: Option<&Atmosphere>) -> Entry {
    let strength = impact_strength(imp.density);
    let Some(atm) = atm else {
        return Entry {
            strength,
            breakup_altitude: None,
            airburst_altitude: None,
            surface_velocity: imp.velocity,
            dispersion_length: None,
        };
    };

    let rho0 = atm.surface_density;
    let h = atm.scale_height;
    let c_d = DRAG_COEFF;
    let s = imp.angle_deg.to_radians().sin();
    let l0 = imp.diameter;
    let rho_i = imp.density;
    let v0 = imp.velocity;

    // Eq. 12: dimensionless fragmentation parameter.
    let i_f = 4.07 * c_d * h * strength / (rho_i * l0 * v0 * v0 * s);

    // Eq. 8: velocity after traversing one scale height of atmosphere.
    let intact_velocity = |z: f64| {
        let rho = rho0 * (-z / h).exp();
        v0 * (-3.0 * rho * c_d * h / (4.0 * rho_i * l0 * s)).exp()
    };

    if i_f >= 1.0 {
        // Strong enough to survive: no fragmentation.
        return Entry {
            strength,
            breakup_altitude: None,
            airburst_altitude: None,
            surface_velocity: intact_velocity(0.0),
            dispersion_length: None,
        };
    }

    // Eq. 11: altitude at which fragmentation begins.
    let z_star = -h * ((strength / (rho0 * v0 * v0)).ln() + 1.308 - 0.314 * i_f - 1.303 * (1.0 - i_f).sqrt());

    if z_star <= 0.0 {
        // Fragmentation would begin below the surface: treat as intact.
        return Entry {
            strength,
            breakup_altitude: None,
            airburst_altitude: None,
            surface_velocity: intact_velocity(0.0),
            dispersion_length: None,
        };
    }

    let rho_s = rho0 * (-z_star / h).exp();
    let v_s = intact_velocity(z_star);

    // Eq. 16: spreading (pancake) length of the fragment cloud.
    let l = l0 * s * (rho_i / (c_d * rho_s)).sqrt();
    // Eq. 18 geometry factor.
    let alpha = (PANCAKE_FACTOR * PANCAKE_FACTOR - 1.0).sqrt();

    // Eq. 18: altitude at which the cloud first "airbursts".
    let z_b = z_star - 2.0 * h * (1.0 + l / (2.0 * h) * alpha).ln();

    let u = z_star / h;
    let q = l / h;
    let j = if z_b > 0.0 {
        // Eq. 19: energy deposited above the ground.
        l * l0 * l0 / 24.0 * alpha * (8.0 * (3.0 + alpha * alpha) + 3.0 * alpha * q * (2.0 + alpha * alpha))
    } else {
        // Eq. 20: the swarm reaches the ground.
        h * h * h * l0 * l0 / (3.0 * l * l)
            * (3.0 * (4.0 + q * q) * u.exp() + 6.0 * (2.0 * u).exp() - 16.0 * (1.5 * u).exp() - 3.0 * q * q - 2.0)
    };

    // Eq. 17: residual velocity at the ground.
    let v_i = v_s * (-3.0 * c_d * rho_s / (4.0 * rho_i * l0 * l0 * l0 * s) * j).exp();

    Entry {
        strength,
        breakup_altitude: Some(z_star),
        airburst_altitude: if z_b > 0.0 { Some(z_b) } else { None },
        surface_velocity: v_i,
        dispersion_length: Some(l),
    }
}

/// Crater dimensions (Eq. 21-30, 48).
///
/// `v_i` is the impact velocity at the top of the target surface. For an ocean target the impactor
/// is first decelerated through the water column (Eq. 65) and the seafloor crater is reported.
#[must_use]
pub fn crater(imp: &Impactor, v_i: f64, target: &Target) -> Crater {
    let s = imp.angle_deg.to_radians().sin();
    let l0 = imp.diameter;
    let g = target.gravity;

    // Eq. 65: deceleration through the water column, if any.
    let (v_eff, rho_t, k) = match target.surface {
        Surface::Water { depth_m } => {
            (v_i * (-3.0 * 1000.0 * 0.877 * depth_m / (2.0 * imp.density * l0 * s)).exp(), 2700.0, 1.161)
        }
        Surface::Rock | Surface::Ice => (v_i, target.density, 1.161),
    };

    // Eq. 21: transient crater diameter.
    let d_tc = k
        * (imp.density / rho_t).powf(1.0 / 3.0)
        * l0.powf(0.78)
        * v_eff.powf(0.44)
        * g.powf(-0.22)
        * s.powf(1.0 / 3.0);

    // Eq. 25: transient depth.
    let d_tc_depth = d_tc / (2.0 * std::f64::consts::SQRT_2);

    // Eq. 30: melt volume (ten times larger on ice).
    let energy = 0.5 * impactor_mass(imp) * v_eff * v_eff;
    let ice_factor = if matches!(target.surface, Surface::Ice) { 10.0 } else { 1.0 };
    let melt_volume = 8.9e-12 * energy * s * ice_factor;

    // Melosh (1989) excavation time.
    let formation_time = 0.8 * (d_tc / g).sqrt();

    // Simple <-> complex transition diameter (scales inversely with gravity).
    let d_c = 3200.0 * (9.81 / g);

    if d_tc > 0.235 * target.radius {
        // Melt province: the transient cavity is the final basin.
        return Crater {
            transient_diameter: d_tc,
            transient_depth: d_tc_depth,
            final_diameter: d_tc,
            final_depth: 0.0,
            rim_height: 0.0,
            kind: CraterKind::MeltProvince,
            melt_volume,
            formation_time,
        };
    }

    if d_tc * 1.25 < d_c {
        // Simple crater: Eq. 22, 48, 23, 24, 26.
        let d_fr = 1.25 * d_tc;
        let h_fr = 0.07 * d_tc.powi(4) / d_fr.powi(3);
        let v_br = 0.032 * d_fr.powi(3);
        let t_br = 2.8 * v_br * (d_tc_depth + h_fr) / (d_tc_depth * d_fr * d_fr);
        let d_fr_depth = d_tc_depth + h_fr - t_br;
        return Crater {
            transient_diameter: d_tc,
            transient_depth: d_tc_depth,
            final_diameter: d_fr,
            final_depth: d_fr_depth,
            rim_height: h_fr,
            kind: CraterKind::Simple,
            melt_volume,
            formation_time,
        };
    }

    // Complex crater: Eq. 27 and 28 are tabulated in kilometres.
    let d_tc_km = d_tc / 1000.0;
    let d_c_km = d_c / 1000.0;
    let d_fr_km = 1.17 * d_tc_km.powf(1.13) / d_c_km.powf(0.13);
    let d_fr_depth_km = 0.4 * d_fr_km.powf(0.3);
    let d_fr = d_fr_km * 1000.0;
    let h_fr = 0.07 * d_tc.powi(4) / d_fr.powi(3);
    Crater {
        transient_diameter: d_tc,
        transient_depth: d_tc_depth,
        final_diameter: d_fr,
        final_depth: d_fr_depth_km * 1000.0,
        rim_height: h_fr,
        kind: CraterKind::Complex,
        melt_volume,
        formation_time,
    }
}

/// Impactor mass `m = pi/6 rho_i L_0^3`, kg.
#[must_use]
pub fn impactor_mass(imp: &Impactor) -> f64 {
    PI / 6.0 * imp.density * imp.diameter.powi(3)
}

/// Full impact simulation: entry, crater and the derived effects.
#[must_use]
pub fn simulate(imp: &Impactor, target: &Target) -> Outcome {
    let mass = impactor_mass(imp);
    let entry_energy = 0.5 * mass * imp.velocity * imp.velocity;
    let entry = entry(imp, target.atmosphere.as_ref());

    let airburst = entry.airburst_altitude.is_some();
    let v_i = entry.surface_velocity;
    let surface_energy = if airburst { 0.0 } else { 0.5 * mass * v_i * v_i };

    let crater = if airburst { None } else { Some(crater(imp, v_i, target)) };

    // Eq. 32/33: fireball (transparency cavity) and its duration.
    let (fireball_radius, fireball_time) = match crater {
        Some(_) if v_i > 15_000.0 => {
            let r_f = 0.002 * surface_energy.cbrt();
            (Some(r_f), Some(r_f / v_i))
        }
        _ => (None, None),
    };

    // Eq. 35: thermal irradiation time.
    let irradiation_time = fireball_radius.map(|r_f| {
        LUMINOUS_EFFICIENCY * surface_energy / (2.0 * PI * r_f * r_f * STEFAN_BOLTZMANN * TRANSPARENCY_TEMP_K.powi(4))
    });

    // Eq. 40: local Richter magnitude.
    let richter = if surface_energy > 0.0 { Some(0.67 * surface_energy.log10() - 5.87) } else { None };

    let binding_energy = 3.0 * G * target.mass * target.mass / (5.0 * target.radius);

    let theta = imp.angle_deg.to_radians();
    let momentum_ratio = mass * v_i / (target.mass * target.orbital_speed);
    let angular_momentum_ratio = mass * v_i * target.radius * theta.cos() / target.spin_angular_momentum;

    // Transient cavity volume vs. planet volume.
    let volume_ratio = match crater {
        Some(c) => {
            let v_tc = PI * c.transient_diameter.powi(3) / (16.0 * std::f64::consts::SQRT_2);
            let v_planet = 4.0 / 3.0 * PI * target.radius.powi(3);
            v_tc / v_planet
        }
        None => 0.0,
    };

    let fate = if volume_ratio > 0.5 || surface_energy >= binding_energy {
        Fate::Disrupted
    } else if volume_ratio > 0.1 || surface_energy >= 0.01 * binding_energy {
        Fate::StronglyDisturbed
    } else {
        Fate::Intact
    };

    Outcome {
        impactor_mass: mass,
        entry_energy,
        entry,
        surface_energy,
        crater,
        fireball_radius,
        fireball_time,
        irradiation_time,
        richter,
        blast_energy: if airburst { entry_energy } else { surface_energy },
        binding_energy,
        momentum_ratio,
        angular_momentum_ratio,
        volume_ratio,
        fate,
    }
}

impl Outcome {
    /// Thermal exposure (fluence) at distance `r` along the surface, J/m^2 (Eqs. 34, 36, 37).
    ///
    /// Returns [`f64::INFINITY`] inside the fireball and `0.0` when there is no fireball or when
    /// the point is geometrically shielded (below the horizon of the fireball).
    #[must_use]
    pub fn thermal_exposure(&self, r: f64, target: &Target) -> f64 {
        let Some(r_f) = self.fireball_radius else {
            return 0.0;
        };
        if r <= r_f {
            return f64::INFINITY;
        }
        // Height of the target point above the tangent plane at the impact point.
        let delta = r / target.radius;
        let h = (1.0 - delta.cos()) * target.radius;
        if h >= r_f {
            return 0.0;
        }
        let x = h / r_f;
        let delta_ang = x.acos();
        let f = FRAC_1_PI * 2.0 * (delta_ang - x * delta_ang.sin());
        f * LUMINOUS_EFFICIENCY * self.surface_energy / (2.0 * PI * r * r)
    }

    /// Effective (distance-corrected) Richter magnitude at distance `r`, Eq. 41 a/b/c.
    ///
    /// `None` when the impact produced no surface energy (e.g. an airburst).
    #[must_use]
    pub fn effective_magnitude(&self, r: f64, target: &Target) -> Option<f64> {
        let m = self.richter?;
        let r_km = r / 1000.0;
        let delta = r / target.radius;
        Some(if r_km < 60.0 {
            m - 0.0238 * r_km
        } else if r_km < 700.0 {
            m - 0.0048 * r_km - 1.1644
        } else {
            m - 1.66 * delta.log10() - 6.399
        })
    }

    /// Ejecta thickness at distance `r` along the surface, m (Eq. 47).
    ///
    /// Zero inside the final crater, when there is no crater, and — following the paper's limit for
    /// low-energy events — beyond the fireball radius when the surface energy is below 200 Mt.
    #[must_use]
    pub fn ejecta_thickness(&self, r: f64) -> f64 {
        let Some(c) = self.crater else {
            return 0.0;
        };
        if r < c.final_diameter / 2.0 {
            return 0.0;
        }
        if self.surface_energy < 200.0 * MEGATON_J {
            match self.fireball_radius {
                Some(r_f) if r <= r_f => {}
                _ => return 0.0,
            }
        }
        c.transient_diameter.powi(4) / (112.0 * r.powi(3))
    }

    /// Ballistic arrival time of ejecta launched to distance `r`, s (Eqs. 49-52).
    ///
    /// `None` when there is no crater or when the required launch speed exceeds the escape speed
    /// (`v_e^2 / (g R) > 1`).
    #[must_use]
    pub fn ejecta_arrival(&self, r: f64, target: &Target) -> Option<f64> {
        self.crater?;
        if r <= 0.0 {
            return None;
        }
        let g = target.gravity;
        let radius = target.radius;
        let delta = r / radius;
        if delta >= PI {
            return None;
        }
        let tan_half = (delta / 2.0).tan();
        let v_e2 = 2.0 * g * radius * tan_half / (1.0 + tan_half);
        let x = v_e2 / (g * radius);
        if x > 1.0 {
            return None;
        }
        // Negative root of the eccentricity quadratic (x <= 1).
        let e = -((0.5 * ((x - 1.0) * (x - 1.0) + 1.0)).sqrt());
        let a = v_e2 / (2.0 * g * (1.0 - e * e));
        let half_delta = delta / 2.0;
        let quarter_delta = delta / 4.0;
        let term1 = 2.0 * (((1.0 - e) / (1.0 + e)).sqrt() * quarter_delta.tan()).atan();
        let term2 = e * (1.0 - e * e).sqrt() * half_delta.sin() / (1.0 + e * half_delta.cos());
        Some(2.0 * a.powf(1.5) / (g.sqrt() * radius) * (term1 - term2))
    }

    /// Peak overpressure of the air blast at distance `r` along the surface, Pa (Eqs. 54-58).
    ///
    /// Zero when there is no atmosphere. The Earth calibration is applied to other atmospheres with
    /// Sachs scaling: distances and energies are reduced by `k^(1/3)` with
    /// `k = P_0 / EARTH_SURFACE_PRESSURE_PA`, and the result is multiplied by `k`.
    #[must_use]
    pub fn overpressure(&self, r: f64, target: &Target) -> f64 {
        let Some(atm) = target.atmosphere else {
            return 0.0;
        };
        if self.blast_energy <= 0.0 || r <= 0.0 {
            return 0.0;
        }
        let k = atm.surface_pressure / EARTH_SURFACE_PRESSURE_PA;
        let e_kt = self.blast_energy / KILOTON_J;
        // Sachs-scaled distance and (scaled) burst altitude, in kiloton-equivalent units.
        let r1 = r * k.cbrt() / e_kt.cbrt();
        let p_earth = match self.entry.airburst_altitude {
            Some(z_b) => {
                let z_b1 = z_b * k.cbrt() / e_kt.cbrt();
                // Eq. 58: start of the Mach region; bursts above 550 m (scaled) never form one.
                let r_m1 = if z_b1 < 550.0 { 550.0 * z_b1 / (1.2 * (550.0 - z_b1)) } else { f64::INFINITY };
                if r1 < r_m1 {
                    // Eqs. 55/56: regular reflection region below the burst.
                    3.14e11 * z_b1.powf(-2.6) * (-34.87 * z_b1.powf(-1.73) * r1).exp()
                } else {
                    // Eq. 54 with the airburst-derived crossover distance.
                    let r_x = 289.0 + 0.65 * z_b1;
                    75_000.0 * r_x / (4.0 * r1) * (1.0 + 3.0 * (r_x / r1).powf(1.3))
                }
            }
            // Surface burst: Eq. 54 with the Earth calibration constants.
            None => {
                let p_x = 75_000.0;
                let r_x = 290.0;
                p_x * r_x / (4.0 * r1) * (1.0 + 3.0 * (r_x / r1).powf(1.3))
            }
        };
        p_earth * k
    }

    /// Peak wind speed of the air blast at distance `r`, m/s (Eq. 59).
    ///
    /// Zero when there is no atmosphere or when the overpressure is zero.
    #[must_use]
    pub fn peak_wind(&self, r: f64, target: &Target) -> f64 {
        let Some(atm) = target.atmosphere else {
            return 0.0;
        };
        let p = self.overpressure(r, target);
        if p <= 0.0 {
            return 0.0;
        }
        let q = p / (7.0 * atm.surface_pressure);
        5.0 * q * atm.sound_speed / (1.0 + 6.0 * q).sqrt()
    }

    /// Arrival time of the air blast at distance `r`, s (Eq. 64: `r / c_0`).
    ///
    /// `None` when there is no atmosphere.
    #[must_use]
    pub fn blast_arrival(&self, r: f64, target: &Target) -> Option<f64> {
        let atm = target.atmosphere?;
        Some(r / atm.sound_speed)
    }

    /// Arrival time of the seismic surface wave at distance `r`, s (Eq. 42).
    #[must_use]
    pub fn seismic_arrival(&self, r: f64) -> f64 {
        r / SURFACE_WAVE_SPEED
    }

    /// Largest distance `r` in `[1 m, pi R]` at which `f` is still at least `threshold`.
    ///
    /// `f` must be monotonically decreasing in `r`; the search bisects on `log(r)` for 60
    /// iterations. Returns `None` when even `f(1 m)` is below `threshold`.
    #[must_use]
    pub fn radius_where(
        &self,
        target: &Target,
        threshold: f64,
        f: impl Fn(&Outcome, f64, &Target) -> f64,
    ) -> Option<f64> {
        let r_max = PI * target.radius;
        if f(self, 1.0, target) < threshold {
            return None;
        }
        let mut lo = 1.0f64.ln();
        let mut hi = r_max.ln();
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if f(self, mid.exp(), target) >= threshold {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Some(lo.exp())
    }
}

/// Thermal exposure needed to ignite a material, J/m^2 (Eq. 39).
///
/// `mj_per_m2_at_1mt` is the ignition threshold in MJ/m^2 for a 1 Mt burst (see [`ignition`] and
/// Table 1 of the paper); `energy_j` is the radiated (or total, as appropriate) energy in joules.
#[must_use]
pub fn ignition_exposure(mj_per_m2_at_1mt: f64, energy_j: f64) -> f64 {
    mj_per_m2_at_1mt * 1e6 * (energy_j / MEGATON_J).powf(1.0 / 6.0)
}

/// Ignition thresholds in MJ/m^2 for a 1 Mt burst (Table 1 of Collins, Melosh & Marcus 2005).
pub mod ignition {
    /// Threshold for igniting clothing.
    pub const CLOTHING: f64 = 1.0;
    /// Threshold for igniting deciduous trees.
    pub const DECIDUOUS_TREES: f64 = 0.25;
    /// Exposure causing third-degree burns.
    pub const THIRD_DEGREE_BURNS: f64 = 0.42;
    /// Exposure causing second-degree burns.
    pub const SECOND_DEGREE_BURNS: f64 = 0.25;
    /// Exposure causing first-degree burns.
    pub const FIRST_DEGREE_BURNS: f64 = 0.13;
}

/// Overpressure damage thresholds in Pa (Table 4 of Collins, Melosh & Marcus 2005).
pub mod blast_damage {
    /// Threshold for displacing vehicles.
    pub const VEHICLES_DISPLACED: f64 = 426_000.0;
    /// Threshold for collapsing steel-frame buildings.
    pub const STEEL_BUILDINGS_COLLAPSE: f64 = 273_000.0;
    /// Threshold for collapsing truss bridges.
    pub const TRUSS_BRIDGES_COLLAPSE: f64 = 121_000.0;
    /// Threshold for collapsing wall-bearing buildings.
    pub const WALL_BUILDINGS_COLLAPSE: f64 = 42_600.0;
    /// Threshold for collapsing wood-frame buildings.
    pub const WOOD_BUILDINGS_COLLAPSE: f64 = 26_800.0;
    /// Threshold for shattering windows.
    pub const WINDOWS_SHATTER: f64 = 6_900.0;
}

/// Modified Mercalli intensity description of an effective magnitude (Table 2).
#[must_use]
pub fn mercalli(effective_magnitude: f64) -> &'static str {
    if effective_magnitude < 1.0 {
        "–"
    } else if effective_magnitude < 2.0 {
        "I"
    } else if effective_magnitude < 3.0 {
        "I–II"
    } else if effective_magnitude < 4.0 {
        "III–IV"
    } else if effective_magnitude < 5.0 {
        "IV–V"
    } else if effective_magnitude < 6.0 {
        "VI–VII"
    } else if effective_magnitude < 7.0 {
        "VII–VIII"
    } else if effective_magnitude < 8.0 {
        "IX–X"
    } else if effective_magnitude < 9.0 {
        "X–XI"
    } else {
        "XII"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Earth with the given surface density, as used by the reference cases.
    fn earth_with_density(density: f64) -> Target {
        let mut t = Target::earth();
        t.density = density;
        t
    }

    fn assert_close(actual: f64, expected: f64, tol: f64, label: &str) {
        assert!((actual - expected).abs() <= tol, "{label}: got {actual}, expected {expected} ±{tol}");
    }

    /// Test 1 — "Barringer": iron, 40 m, 8000 kg/m^3, sedimentary target.
    #[test]
    fn barringer() {
        let imp = Impactor { diameter: 40.0, density: 8000.0, velocity: 20_000.0, angle_deg: 45.0 };
        let target = earth_with_density(2500.0);
        let out = simulate(&imp, &target);

        // Entry: fragmented but not an airburst.
        assert!(out.entry.airburst_altitude.is_none());
        let z_star = out.entry.breakup_altitude.expect("should fragment");
        assert_close(z_star, 16_697.0, 50.0, "breakup altitude");
        assert_close(out.entry.surface_velocity, 9_957.0, 30.0, "surface velocity");

        // Crater: simple.
        let c = out.crater.expect("surface impact forms a crater");
        assert_eq!(c.kind, CraterKind::Simple);
        assert_close(c.final_diameter, 1_180.0, 20.0, "final diameter");

        // Richter magnitude.
        let m = out.richter.expect("surface energy present");
        assert_close(m, 4.93, 0.02, "richter");

        // Air blast at 200 km.
        assert_close(out.overpressure(200_000.0, &target), 400.0, 15.0, "overpressure");
        let wind = out.peak_wind(200_000.0, &target);
        assert!((0.955..=1.0).contains(&wind), "peak wind: got {wind}, expected about 0.96");

        // No fireball: v_i < 15 km/s.
        assert!(out.fireball_radius.is_none());
    }

    /// Test 2 — "Ries": stony, 1750 m, 2700 kg/m^3, crystalline target.
    #[test]
    fn ries() {
        let imp = Impactor { diameter: 1750.0, density: 2700.0, velocity: 20_000.0, angle_deg: 45.0 };
        let target = Target::earth();
        let out = simulate(&imp, &target);

        assert_close(out.entry.surface_velocity, 19_924.0, 20.0, "surface velocity");

        let c = out.crater.expect("crater");
        assert_eq!(c.kind, CraterKind::Complex);
        assert_close(c.final_diameter, 23_750.0, 150.0, "final diameter");

        let r_f = out.fireball_radius.expect("fireball");
        assert_close(r_f, 22_900.0, 200.0, "fireball radius");
        let t_f = out.fireball_time.expect("fireball time");
        assert_close(t_f, 1.15, 0.02, "fireball time");

        assert_close(out.thermal_exposure(200_000.0, &target), 14.8e6, 0.3e6, "thermal exposure");
        let t_irr = out.irradiation_time.expect("irradiation time");
        assert_close(t_irr, 298.0, 3.0, "irradiation time");

        assert_close(out.richter.expect("richter"), 8.32, 0.02, "richter");
        assert_close(out.overpressure(200_000.0, &target), 79_700.0, 800.0, "overpressure");
        assert_close(out.peak_wind(200_000.0, &target), 144.8, 1.5, "peak wind");
        let t_ej = out.ejecta_arrival(200_000.0, &target).expect("ejecta arrival");
        assert_close(t_ej, 205.6, 1.0, "ejecta arrival");
        assert_close(out.ejecta_thickness(200_000.0), 0.081, 0.003, "ejecta thickness");
    }

    /// Test 3 — "Chicxulub": stony, 18 km.
    #[test]
    fn chicxulub() {
        let imp = Impactor { diameter: 18_000.0, density: 2700.0, velocity: 20_000.0, angle_deg: 45.0 };
        let target = Target::earth();
        let out = simulate(&imp, &target);

        let c = out.crater.expect("crater");
        assert_close(c.final_diameter, 185_600.0, 1000.0, "final diameter");
        let r_f = out.fireball_radius.expect("fireball");
        assert_close(r_f, 236_200.0, 1500.0, "fireball radius");
        assert_close(out.richter.expect("richter"), 10.36, 0.02, "richter");

        // 200 km is inside the fireball.
        assert_eq!(out.thermal_exposure(200_000.0, &target), f64::INFINITY);

        assert_eq!(out.fate, Fate::Intact);
    }

    /// Test 4 — "Tunguska": stony airburst, no crater.
    #[test]
    fn tunguska() {
        let imp = Impactor { diameter: 75.0, density: 2000.0, velocity: 20_000.0, angle_deg: 45.0 };
        let target = Target::earth();
        let out = simulate(&imp, &target);

        let z_star = out.entry.breakup_altitude.expect("should fragment");
        assert_close(z_star, 68_198.0, 200.0, "breakup altitude");
        let z_b = out.entry.airburst_altitude.expect("airburst");
        assert_close(z_b, 4_812.0, 50.0, "airburst altitude");

        assert!(out.crater.is_none());
        assert!(out.richter.is_none());
        assert_eq!(out.blast_energy, out.entry_energy);
    }

    /// Test 5 — no atmosphere: the impactor arrives at full speed and there is no blast.
    #[test]
    fn no_atmosphere() {
        let imp = Impactor { diameter: 1750.0, density: 2700.0, velocity: 20_000.0, angle_deg: 45.0 };
        let mut target = Target::earth();
        target.atmosphere = None;
        let out = simulate(&imp, &target);

        assert_eq!(out.entry.surface_velocity, imp.velocity);
        assert_eq!(out.overpressure(200_000.0, &target), 0.0);
    }

    /// Test 6 — giant impacts on Earth: binding energy and fate classification.
    #[test]
    fn giant_impacts() {
        let target = Target::earth();
        // Binding energy of the Earth with these parameters.
        assert_close(3.0 * G * target.mass * target.mass / (5.0 * target.radius), 2.2417e32, 2.3e29, "binding energy");

        let small = Impactor { diameter: 3_000_000.0, density: 3000.0, velocity: 20_000.0, angle_deg: 45.0 };
        let out_small = simulate(&small, &target);
        assert_close(out_small.entry_energy, 8.48e30, 1e29, "entry energy");
        assert_eq!(out_small.crater.expect("crater").kind, CraterKind::MeltProvince);
        assert_eq!(out_small.fate, Fate::StronglyDisturbed);

        let big = Impactor { diameter: 6_000_000.0, density: 3000.0, velocity: 40_000.0, angle_deg: 45.0 };
        let out_big = simulate(&big, &target);
        assert_close(out_big.entry_energy, 2.7e32, 1e31, "entry energy");
        assert_eq!(out_big.fate, Fate::Disrupted);
    }

    /// Test 7 — an ocean target slows the impactor and shrinks the crater.
    #[test]
    fn ocean_crater_smaller() {
        let imp = Impactor { diameter: 1750.0, density: 2700.0, velocity: 20_000.0, angle_deg: 45.0 };
        let mut ocean = Target::earth();
        ocean.surface = Surface::Water { depth_m: 4000.0 };
        let rock = simulate(&imp, &Target::earth());
        let water = simulate(&imp, &ocean);

        assert!(water.crater.expect("crater").final_diameter < rock.crater.expect("crater").final_diameter);
    }

    /// Test 8 — `radius_where` finds the window-shattering radius for the Ries case.
    #[test]
    fn radius_where_windows() {
        let imp = Impactor { diameter: 1750.0, density: 2700.0, velocity: 20_000.0, angle_deg: 45.0 };
        let target = Target::earth();
        let out = simulate(&imp, &target);

        let r = out
            .radius_where(&target, blast_damage::WINDOWS_SHATTER, |o, d, t| o.overpressure(d, t))
            .expect("windows shatter somewhere");
        let p = out.overpressure(r, &target);
        assert_close(p, blast_damage::WINDOWS_SHATTER, 69.0, "overpressure at threshold radius");
    }

    /// A small, high airburst (Chelyabinsk) has a finite, modest blast on the ground.
    #[test]
    fn high_airburst_blast() {
        let imp = Impactor { diameter: 19.0, density: 3300.0, velocity: 19_000.0, angle_deg: 18.0 };
        let target = Target::earth();
        let out = simulate(&imp, &target);
        assert!(out.entry.airburst_altitude.expect("airburst") > 15_000.0);
        let p = out.overpressure(1_000.0, &target);
        assert!(p.is_finite() && p > 50.0 && p < 20_000.0, "overpressure {p}");
    }

    /// Test 9 — Mercalli scale and the ignition-exposure scaling law.
    #[test]
    fn mercalli_and_ignition() {
        assert_eq!(mercalli(8.3), "X–XI");
        assert_close(ignition_exposure(1.0, MEGATON_J), 1e6, 1e-3, "ignition exposure at 1 Mt");
    }
}
