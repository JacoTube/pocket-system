//! Simulation clock and per-frame ephemeris evaluation for every catalogued body.

use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;

use crate::astro::{self, frames, moon, planets};
use crate::catalog::{BodyId, Catalog, OrbitSpec, RotationSpec, synchronous_orientation};

/// Simulated time. `jd` is a Julian Date in TDB.
#[derive(Resource, Debug, Clone)]
pub struct SimClock {
    pub jd: f64,
    /// Simulated seconds per real second (negative runs backwards).
    pub rate: f64,
    pub paused: bool,
}

impl SimClock {
    /// Current system time as JD (TDB).
    pub fn now_jd() -> f64 {
        let unix =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let jd_utc = 2_440_587.5 + unix / 86_400.0;
        astro::time::tdb_from_utc(jd_utc)
    }
}

impl Default for SimClock {
    fn default() -> Self {
        Self { jd: Self::now_jd(), rate: 1.0, paused: false }
    }
}

/// Evaluated state of every body at `SimClock::jd`, indexed by [`BodyId`].
#[derive(Resource, Debug, Clone, Default)]
pub struct BodyStates {
    pub jd: f64,
    /// Heliocentric position, km, ecliptic J2000.
    pub pos: Vec<DVec3>,
    /// Body-fixed → ecliptic J2000 rotation.
    pub orient: Vec<DQuat>,
    /// Point the body's drawn orbit is centred on (parent, or a barycentre).
    pub orbit_center: Vec<DVec3>,
}

impl BodyStates {}

/// Mass ratio Charon / (Pluto + Charon) from JPL GM values (106.1 / 975.4).
const CHARON_MASS_FRACTION: f64 = 106.1 / (869.3 + 106.1);

pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimClock>()
            .init_resource::<BodyStates>()
            .add_systems(PreUpdate, advance_clock)
            .add_systems(Update, update_states.in_set(SimSet));
    }
}

/// Systems that read [`BodyStates`] should run after this set.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimSet;

/// Earliest and latest dates the ephemerides are meant for (JPL Table 2a validity: 3000 BC – 3000 AD).
pub const JD_MIN: f64 = 625_673.5; // −3000-01-01
pub const JD_MAX: f64 = 2_816_787.5; // 3000-01-01

fn advance_clock(time: Res<Time<Real>>, mut clock: ResMut<SimClock>) {
    if !clock.paused {
        clock.jd += clock.rate * time.delta_secs_f64() / astro::time::SECONDS_PER_DAY;
        clock.jd = clock.jd.clamp(JD_MIN, JD_MAX);
    }
}

fn update_states(clock: Res<SimClock>, catalog: Option<Res<Catalog>>, mut states: ResMut<BodyStates>) {
    let Some(catalog) = catalog else { return };
    if states.pos.len() == catalog.bodies.len() && states.jd == clock.jd {
        return;
    }
    compute_states(&catalog, clock.jd, &mut states);
}

/// Evaluates all positions and orientations at `jd`.
pub fn compute_states(catalog: &Catalog, jd: f64, out: &mut BodyStates) {
    let n = catalog.bodies.len();
    out.jd = jd;
    out.pos.clear();
    out.pos.resize(n, DVec3::ZERO);
    out.orient.clear();
    out.orient.resize(n, DQuat::IDENTITY);
    out.orbit_center.clear();
    out.orbit_center.resize(n, DVec3::ZERO);

    let moon_geo = moon::geocentric_position(jd);
    let emb = planets::heliocentric_position(planets::Planet::EarthMoonBarycenter, jd);
    let earth_pos = emb - moon_geo * moon::MOON_MASS_FRACTION;

    // Pluto–Charon barycentre handling.
    let pluto = catalog.get("pluto");
    let charon = catalog.get("charon");
    let mut pluto_bary = DVec3::ZERO;

    for b in &catalog.bodies {
        let id = b.id;
        let parent_pos = b.parent.map_or(DVec3::ZERO, |p| out.pos[p]);
        let mut center = parent_pos;
        let pos = match &b.orbit {
            OrbitSpec::Fixed => DVec3::ZERO,
            OrbitSpec::Planet(p) => planets::heliocentric_position(*p, jd),
            OrbitSpec::Earth => {
                center = DVec3::ZERO;
                earth_pos
            }
            OrbitSpec::Moon => earth_pos + moon_geo,
            OrbitSpec::Kepler(k) => {
                let rel = k.position(jd);
                if Some(id) == pluto {
                    // Elements describe the barycentre; Pluto is displaced opposite to Charon.
                    pluto_bary = parent_pos + rel;
                    let charon_rel =
                        charon.and_then(|c| catalog.body(c).kepler().map(|ck| ck.position(jd))).unwrap_or(DVec3::ZERO);
                    pluto_bary - charon_rel * CHARON_MASS_FRACTION
                } else if b.parent == pluto && Some(id) != charon {
                    // Small Pluto moons orbit the system barycentre.
                    center = pluto_bary;
                    pluto_bary + rel
                } else {
                    parent_pos + rel
                }
            }
        };
        out.pos[id] = pos;
        out.orbit_center[id] = center;
        out.orient[id] = match b.rotation {
            RotationSpec::Iau(m) => m.orientation(jd),
            RotationSpec::Uniform { pole_ra_deg, pole_dec_deg, period_hours, w0_deg } => {
                let w = w0_deg + 360.0 * (jd - astro::time::J2000_JD) * 24.0 / period_hours;
                frames::body_orientation(pole_ra_deg, pole_dec_deg, w.rem_euclid(360.0))
            }
            RotationSpec::Synchronous => {
                let normal = match &b.orbit {
                    OrbitSpec::Kepler(k) => k.frame_to_ecliptic() * k.elements_at(jd).normal(),
                    _ => DVec3::Z,
                };
                if (pos - parent_pos).length_squared() > 0.0 {
                    synchronous_orientation(pos - parent_pos, normal)
                } else {
                    DQuat::IDENTITY
                }
            }
        };
    }
}

/// A closed polyline approximating the body's current orbit relative to `orbit_center`, km, ecliptic.
pub fn orbit_path(catalog: &Catalog, id: BodyId, jd: f64, n: usize) -> Option<Vec<DVec3>> {
    let b = catalog.body(id);
    match &b.orbit {
        OrbitSpec::Fixed => None,
        OrbitSpec::Planet(p) => Some(planets::mean_elements(*p, jd).sample_orbit(n)),
        OrbitSpec::Earth => Some(planets::mean_elements(planets::Planet::EarthMoonBarycenter, jd).sample_orbit(n)),
        OrbitSpec::Moon => {
            // Sample the lunar theory over one sidereal month centred on `jd`.
            let period = 27.321_661;
            Some(
                (0..n)
                    .map(|k| {
                        let t = jd + period * (k as f64 / n as f64 - 0.5);
                        moon::geocentric_position(t)
                    })
                    .collect(),
            )
        }
        OrbitSpec::Kepler(k) => Some(k.path(jd, n)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        let json = std::fs::read_to_string("assets/data/satellites.json").expect("run tools/build_data.py first");
        Catalog::build(&json).expect("catalog")
    }

    #[test]
    fn catalog_builds_and_parents_precede_children() {
        let c = catalog();
        assert!(c.bodies.len() > 450);
        for b in &c.bodies {
            if let Some(p) = b.parent {
                assert!(p < b.id);
            }
        }
        assert!(c.get("titan").is_some());
        assert_eq!(c.body(c.get("titan").unwrap()).parent, c.get("saturn"));
    }

    #[test]
    fn moons_stay_near_their_planets() {
        let c = catalog();
        let mut s = BodyStates::default();
        compute_states(&c, astro::time::J2000_JD + 9000.0, &mut s);
        let d = |a: &str, b: &str| (s.pos[c.get(a).unwrap()] - s.pos[c.get(b).unwrap()]).length();
        assert!((d("moon", "earth") - 384_400.0).abs() < 30_000.0);
        assert!((d("titan", "saturn") - 1_221_900.0).abs() < 80_000.0);
        assert!((d("io", "jupiter") - 421_800.0).abs() < 5_000.0);
        assert!((d("triton", "neptune") - 354_800.0).abs() < 5_000.0);
        assert!((d("charon", "pluto") - 19_600.0).abs() < 300.0);
    }

    /// Titan's orbit lies close to Saturn's equator (inclination to the equator < 1°).
    #[test]
    fn titan_orbits_in_saturn_equatorial_plane() {
        let c = catalog();
        let t = c.get("titan").unwrap();
        let k = c.body(t).kepler().unwrap();
        let n = k.frame_to_ecliptic() * k.elements_at(astro::time::J2000_JD).normal();
        let pole = astro::rotation::iau_model("saturn").unwrap().pole(astro::time::J2000_JD);
        assert!(n.angle_between(pole).to_degrees() < 1.0);
    }
}
