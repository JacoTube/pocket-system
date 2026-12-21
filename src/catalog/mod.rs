//! Catalogue of every simulated body: physical data, orbit model, rotation model, appearance and
//! descriptive information.
//!
//! Curated bodies (Sun, planets, dwarf planets, notable moons and small bodies) are defined in
//! [`curated`]; every other planetary satellite comes from `assets/data/satellites.json`
//! (JPL SSD mean elements, see `tools/build_data.py`). Curated moons take their orbital elements
//! from the same file, so all moons share one consistent source.

mod curated;
mod info;

use std::collections::HashMap;

use bevy::math::{DMat3, DQuat, DVec3};
use bevy::prelude::Resource;
use serde::Deserialize;

use crate::astro::{frames, kepler::OrbitalElements, planets::Planet, rotation::RotationModel};

pub use info::BodyInfo;

/// Index into [`Catalog::bodies`]. Parents always have a smaller id than their children.
pub type BodyId = usize;

/// Newtonian constant of gravitation in km³ kg⁻¹ s⁻² (CODATA 2018).
pub const G_KM3_KG_S2: f64 = 6.674_30e-20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BodyKind {
    Star,
    Planet,
    DwarfPlanet,
    Moon,
    Asteroid,
    Comet,
}

impl BodyKind {
    pub fn label(self) -> &'static str {
        match self {
            BodyKind::Star => "Star",
            BodyKind::Planet => "Planet",
            BodyKind::DwarfPlanet => "Dwarf planet",
            BodyKind::Moon => "Moon",
            BodyKind::Asteroid => "Asteroid",
            BodyKind::Comet => "Comet",
        }
    }
}

/// Reference plane of a set of orbital elements.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OrbitFrame {
    /// Ecliptic and equinox J2000.
    Ecliptic,
    /// Plane with the given ICRF pole; node measured from its ascending node on the ICRF equator
    /// (JPL convention for Laplace-plane and planet-equator elements).
    Pole { ra_deg: f64, dec_deg: f64 },
}

/// Mean Keplerian orbit with optional uniform apsidal and nodal precession.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeplerOrbit {
    pub a_km: f64,
    pub e: f64,
    pub i_deg: f64,
    pub node_deg: f64,
    pub arg_peri_deg: f64,
    pub mean_anomaly_deg: f64,
    pub epoch_jd: f64,
    /// Sidereal period in days.
    pub period_days: f64,
    /// Period of the argument of periapsis (advance), days.
    pub apsis_period_days: Option<f64>,
    /// Period of the node (regression), days.
    pub node_period_days: Option<f64>,
    pub frame: OrbitFrame,
}

impl KeplerOrbit {
    /// Elements at `jd`, in the orbit's own reference frame.
    pub fn elements_at(&self, jd: f64) -> OrbitalElements {
        let dt = jd - self.epoch_jd;
        let m = self.mean_anomaly_deg + 360.0 * dt / self.period_days;
        let w = self.arg_peri_deg + self.apsis_period_days.map_or(0.0, |p| 360.0 * dt / p);
        let node = self.node_deg - self.node_period_days.map_or(0.0, |p| 360.0 * dt / p);
        OrbitalElements {
            a: self.a_km,
            e: self.e,
            i: self.i_deg.to_radians(),
            raan: node.rem_euclid(360.0).to_radians(),
            arg_peri: w.rem_euclid(360.0).to_radians(),
            mean_anomaly: m.rem_euclid(360.0).to_radians(),
        }
    }

    /// Rotation from the orbit's reference frame to ecliptic J2000.
    pub fn frame_to_ecliptic(&self) -> DMat3 {
        match self.frame {
            OrbitFrame::Ecliptic => DMat3::IDENTITY,
            OrbitFrame::Pole { ra_deg, dec_deg } => frames::ecliptic_from_pole_frame(ra_deg, dec_deg),
        }
    }

    /// Position relative to the parent body, km, ecliptic J2000.
    pub fn position(&self, jd: f64) -> DVec3 {
        self.frame_to_ecliptic() * self.elements_at(jd).position()
    }

    /// Closed polyline of the orbit at `jd` (relative to the parent, ecliptic J2000).
    pub fn path(&self, jd: f64, n: usize) -> Vec<DVec3> {
        let r = self.frame_to_ecliptic();
        self.elements_at(jd).sample_orbit(n).into_iter().map(|p| r * p).collect()
    }
}

/// How a body moves.
#[derive(Debug, Clone, PartialEq)]
pub enum OrbitSpec {
    /// The Sun: fixed at the origin of the heliocentric frame.
    Fixed,
    /// JPL Standish planetary elements (Earth is handled through the barycentre).
    Planet(Planet),
    /// Earth: Earth–Moon barycentre minus the Moon's share.
    Earth,
    /// Earth's Moon: truncated ELP-2000/82 (geocentric).
    Moon,
    /// Mean Keplerian elements relative to the parent body.
    Kepler(KeplerOrbit),
}

/// How a body rotates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RotationSpec {
    /// IAU WGCCRE model.
    Iau(RotationModel),
    /// Tidally locked: +X (prime meridian) faces the parent, +Z along the orbit normal.
    Synchronous,
    /// Uniform rotation about a fixed pole (ICRF ra/dec), `w0` at J2000. Negative period = retrograde.
    Uniform { pole_ra_deg: f64, pole_dec_deg: f64, period_hours: f64, w0_deg: f64 },
}

/// Photometric (reflectance) model used by the surface shader.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Photometry {
    /// McEwen's Lunar–Lambert: airless regolith surfaces (flat-looking full disk).
    LunarLambert,
    /// Lambertian scattering with an atmosphere layer on top.
    Lambert,
    /// Minnaert limb darkening with exponent k (gas and ice giants).
    Minnaert(f32),
}

/// Surface maps or procedural surface parameters.
#[derive(Debug, Clone, PartialEq)]
pub enum SurfaceSpec {
    /// Equirectangular maps, longitude 0 at the centre, east to the right, north up.
    Textured {
        color: &'static str,
        night: Option<&'static str>,
        clouds: Option<&'static str>,
        specular: Option<&'static str>,
        normal: Option<&'static str>,
        /// Treat a grayscale map as albedo and tint it with this colour.
        tint: [f32; 3],
    },
    /// No global map exists: procedural regolith with craters, tinted.
    Procedural { color: [f32; 3], contrast: f32, crater_density: f32 },
}

/// Single-scattering atmosphere parameters (all per km, at the surface).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtmosphereSpec {
    pub height_km: f32,
    pub rayleigh: [f32; 3],
    pub rayleigh_scale_km: f32,
    pub mie: f32,
    pub mie_scale_km: f32,
    pub mie_g: f32,
    pub mie_color: [f32; 3],
    /// Ozone-like absorption (per km at peak), Earth only.
    pub absorption: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RingSource {
    /// Voyager 2 PPS occultation (assets/data/saturn_rings_tau.bin)
    SaturnPps,
    /// Voyager 2 PPS occultation (assets/data/uranus_rings_tau.bin)
    UranusPps,
    /// Analytic: Neptune's faint rings
    Neptune,
    /// Analytic: Jupiter's halo, main and gossamer rings
    Jupiter,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RingSpec {
    pub inner_km: f64,
    pub outer_km: f64,
    pub source: RingSource,
}

/// Mesh shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShapeSpec {
    Ellipsoid,
    /// Ellipsoid with low-frequency noise displacement (small moons, asteroids, comet nuclei).
    Irregular {
        roughness: f32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    pub id: BodyId,
    /// Lower-case unique key, e.g. "saturn", "s/2004 s 12".
    pub key: String,
    pub name: String,
    pub kind: BodyKind,
    pub parent: Option<BodyId>,
    /// Semi-axes in body-fixed axes (x, y = equatorial, z = polar), km.
    pub radii_km: DVec3,
    /// Volumetric mean radius, km.
    pub mean_radius_km: f64,
    /// False when the size is unknown and a nominal value is displayed.
    pub radius_known: bool,
    pub gm_km3_s2: Option<f64>,
    pub density_g_cm3: Option<f64>,
    pub geometric_albedo: Option<f64>,
    pub orbit: OrbitSpec,
    pub rotation: RotationSpec,
    pub surface: SurfaceSpec,
    pub photometry: Photometry,
    pub shape: ShapeSpec,
    pub atmosphere: Option<AtmosphereSpec>,
    pub rings: Option<RingSpec>,
    /// Featured body: always listed prominently, label and orbit shown by default.
    pub major: bool,
    pub info: BodyInfo,
}

impl Body {
    pub fn mass_kg(&self) -> Option<f64> {
        self.gm_km3_s2.map(|gm| gm / G_KM3_KG_S2)
    }
    /// Surface gravity at the equator (m/s²), ignoring rotation.
    pub fn surface_gravity(&self) -> Option<f64> {
        self.gm_km3_s2.map(|gm| gm / (self.radii_km.x * self.radii_km.x) * 1000.0)
    }
    /// Escape velocity at the mean radius (km/s).
    pub fn escape_velocity(&self) -> Option<f64> {
        self.gm_km3_s2.map(|gm| (2.0 * gm / self.mean_radius_km).sqrt())
    }
    /// Semi-major axis in km, when the orbit is Keplerian or planetary.
    pub fn kepler(&self) -> Option<&KeplerOrbit> {
        match &self.orbit {
            OrbitSpec::Kepler(k) => Some(k),
            _ => None,
        }
    }
}

/// JSON record produced by `tools/build_data.py` for one satellite.
#[derive(Debug, Clone, Deserialize)]
pub struct SatelliteRecord {
    pub name: String,
    pub parent: String,
    /// NAIF/SPICE ID, kept for cross-referencing the catalogue with JPL Horizons.
    #[allow(dead_code)]
    pub naif: Option<i64>,
    pub frame: String,
    pub epoch_jd: f64,
    pub a_km: Option<f64>,
    pub e: Option<f64>,
    pub arg_peri_deg: Option<f64>,
    pub mean_anomaly_deg: Option<f64>,
    pub inc_deg: Option<f64>,
    pub node_deg: Option<f64>,
    pub period_days: Option<f64>,
    pub apsis_period_yr: Option<f64>,
    pub node_period_yr: Option<f64>,
    pub laplace_ra_deg: Option<f64>,
    pub laplace_dec_deg: Option<f64>,
    pub gm: Option<f64>,
    pub radius: Option<f64>,
    pub density: Option<f64>,
}

impl SatelliteRecord {
    /// Converts the record into a [`KeplerOrbit`], given the IAU pole of the parent planet
    /// (used for "equatorial" elements).
    pub fn orbit(&self, parent_pole: Option<(f64, f64)>) -> Option<KeplerOrbit> {
        let frame = match self.frame.as_str() {
            "ecliptic" => OrbitFrame::Ecliptic,
            "laplace" => OrbitFrame::Pole { ra_deg: self.laplace_ra_deg?, dec_deg: self.laplace_dec_deg? },
            "equatorial" => {
                let (ra, dec) = parent_pole?;
                OrbitFrame::Pole { ra_deg: ra, dec_deg: dec }
            }
            _ => return None,
        };
        let yr = 365.25;
        let pos = |v: Option<f64>| v.filter(|p| p.abs() > 1e-9).map(|p| p * yr);
        Some(KeplerOrbit {
            a_km: self.a_km?,
            e: self.e?,
            i_deg: self.inc_deg?,
            node_deg: self.node_deg?,
            arg_peri_deg: self.arg_peri_deg?,
            mean_anomaly_deg: self.mean_anomaly_deg?,
            epoch_jd: self.epoch_jd,
            period_days: self.period_days?,
            apsis_period_days: pos(self.apsis_period_yr),
            node_period_days: pos(self.node_period_yr),
            frame,
        })
    }
}

#[derive(Resource, Debug, Clone)]
pub struct Catalog {
    pub bodies: Vec<Body>,
    by_key: HashMap<String, BodyId>,
    children: Vec<Vec<BodyId>>,
}

impl Catalog {
    /// Builds the catalogue from the curated definitions plus the satellite JSON text.
    pub fn build(satellites_json: &str) -> Result<Self, String> {
        let records: Vec<SatelliteRecord> =
            serde_json::from_str(satellites_json).map_err(|e| format!("satellites.json: {e}"))?;
        let bodies = curated::build(&records)?;
        let mut by_key = HashMap::new();
        let mut children = vec![Vec::new(); bodies.len()];
        for b in &bodies {
            debug_assert!(b.parent.is_none_or(|p| p < b.id), "parent must precede child");
            by_key.insert(b.key.clone(), b.id);
            if let Some(p) = b.parent {
                children[p].push(b.id);
            }
        }
        // Children sorted by orbital distance.
        let dist = |id: BodyId| -> f64 {
            match &bodies[id].orbit {
                OrbitSpec::Kepler(k) => k.a_km,
                OrbitSpec::Planet(p) => crate::astro::planets::mean_elements(*p, crate::astro::time::J2000_JD).a,
                OrbitSpec::Earth => crate::astro::AU_KM,
                OrbitSpec::Moon => 384_400.0,
                OrbitSpec::Fixed => 0.0,
            }
        };
        for c in &mut children {
            c.sort_by(|&a, &b| dist(a).total_cmp(&dist(b)));
        }
        Ok(Self { bodies, by_key, children })
    }

    pub fn get(&self, key: &str) -> Option<BodyId> {
        self.by_key.get(&key.to_lowercase()).copied()
    }

    pub fn children(&self, id: BodyId) -> &[BodyId] {
        &self.children[id]
    }

    pub fn body(&self, id: BodyId) -> &Body {
        &self.bodies[id]
    }

    /// Chain of ancestors from the body itself up to the Sun.
    pub fn ancestors(&self, id: BodyId) -> Vec<BodyId> {
        let mut v = vec![id];
        let mut cur = id;
        while let Some(p) = self.bodies[cur].parent {
            v.push(p);
            cur = p;
        }
        v
    }
}

/// Orientation for a synchronously rotating body: +X toward the parent, +Z along the orbit normal.
/// `rel_pos` and `rel_vel_dir` are the body's position and velocity relative to its parent.
pub fn synchronous_orientation(rel_pos: DVec3, orbit_normal: DVec3) -> DQuat {
    let x = (-rel_pos).normalize();
    let y = orbit_normal.cross(x).normalize();
    let z = x.cross(y);
    DQuat::from_mat3(&DMat3::from_cols(x, y, z))
}
