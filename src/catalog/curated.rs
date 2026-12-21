//! Curated definitions. Physical values come from JPL SSD (planets: `ssd.jpl.nasa.gov/planets/phys_par.html`,
//! satellites: `ssd.jpl.nasa.gov/sats/phys_par/`), JPL SBDB for small bodies, and the IAU WGCCRE 2015 report
//! for orientation. Shapes of irregular bodies from published triaxial fits.

use std::collections::HashMap;

use bevy::math::DVec3;

use super::info::{BodyInfo, Feature, RingFeature, feat};
use super::*;
use crate::astro::rotation::iau_model;
use crate::astro::time::J2000_JD;

const TEX_SSS: &str = "Solar System Scope (CC BY 4.0), based on NASA mission data";

fn tex(color: &'static str) -> SurfaceSpec {
    SurfaceSpec::Textured { color, night: None, clouds: None, specular: None, normal: None, tint: [1.0; 3] }
}
fn tex_tint(color: &'static str, tint: [f32; 3]) -> SurfaceSpec {
    SurfaceSpec::Textured { color, night: None, clouds: None, specular: None, normal: None, tint }
}
fn procedural(color: [f32; 3], contrast: f32, crater_density: f32) -> SurfaceSpec {
    SurfaceSpec::Procedural { color, contrast, crater_density }
}

struct Ctx<'a> {
    bodies: Vec<Body>,
    sats: HashMap<String, &'a SatelliteRecord>,
}

impl<'a> Ctx<'a> {
    fn add(&mut self, mut b: Body) -> BodyId {
        b.id = self.bodies.len();
        self.bodies.push(b);
        self.bodies.len() - 1
    }
    fn id(&self, key: &str) -> BodyId {
        self.bodies.iter().position(|b| b.key == key).unwrap_or_else(|| panic!("curated body {key} missing"))
    }
}

/// A body with neutral defaults; callers override what they know.
fn body(key: &str, name: &str, kind: BodyKind, parent: Option<BodyId>, radii: [f64; 3]) -> Body {
    let r = DVec3::from_array(radii);
    Body {
        id: 0,
        key: key.to_lowercase(),
        name: name.to_string(),
        kind,
        parent,
        radii_km: r,
        mean_radius_km: (r.x * r.y * r.z).cbrt(),
        radius_known: true,
        gm_km3_s2: None,
        density_g_cm3: None,
        geometric_albedo: None,
        orbit: OrbitSpec::Fixed,
        rotation: RotationSpec::Synchronous,
        surface: procedural([0.5, 0.5, 0.5], 0.3, 1.0),
        photometry: Photometry::LunarLambert,
        shape: ShapeSpec::Ellipsoid,
        atmosphere: None,
        rings: None,
        major: true,
        info: BodyInfo::default(),
    }
}

fn sbdb(epoch_jd: f64, a_au: f64, e: f64, i: f64, node: f64, w: f64, m: f64, period_days: f64) -> OrbitSpec {
    OrbitSpec::Kepler(KeplerOrbit {
        a_km: a_au * crate::astro::AU_KM,
        e,
        i_deg: i,
        node_deg: node,
        arg_peri_deg: w,
        mean_anomaly_deg: m,
        epoch_jd,
        period_days,
        apsis_period_days: None,
        node_period_days: None,
        frame: OrbitFrame::Ecliptic,
    })
}

fn iau(name: &str) -> RotationSpec {
    RotationSpec::Iau(iau_model(name).unwrap_or_else(|| panic!("no IAU model for {name}")))
}

fn parent_pole(parent_key: &str) -> Option<(f64, f64)> {
    iau_model(parent_key).map(|m| {
        let (ra, dec, _) = m.evaluate(J2000_JD);
        (ra, dec)
    })
}

const ECLIPTIC_POLE: (f64, f64) = (270.0, 66.560_708_6);

pub(super) fn build(records: &[SatelliteRecord]) -> Result<Vec<Body>, String> {
    let mut cx = Ctx { bodies: Vec::new(), sats: HashMap::new() };
    for r in records {
        cx.sats.insert(r.name.to_lowercase(), r);
    }
    sun_and_planets(&mut cx);
    dwarfs_and_small_bodies(&mut cx);
    curated_moons(&mut cx)?;
    remaining_moons(&mut cx, records)?;
    Ok(cx.bodies)
}

fn sun_and_planets(cx: &mut Ctx) {
    use crate::astro::planets::Planet as P;

    let mut sun = body("sun", "Sun", BodyKind::Star, None, [695_700.0; 3]);
    sun.gm_km3_s2 = Some(132_712_440_041.279);
    sun.density_g_cm3 = Some(1.408);
    sun.rotation = iau("sun");
    sun.surface = tex("textures/sun.jpg");
    sun.info = BodyInfo {
        summary: "A G2V main-sequence star 4.6 billion years old, holding 99.86% of the Solar System's mass. \
Hydrogen fuses into helium in its core at about 15.7 million K; the energy takes ~170,000 years to diffuse \
out through the radiative zone before convection carries it to the visible surface, the photosphere. \
It rotates differentially: about 25 days at the equator and ~35 days near the poles. Shown here with \
physically based limb darkening.",
        group: "G-type main-sequence star (G2V)".into(),
        discovery: "Known since prehistory".into(),
        surface_temperature: "Photosphere ≈ 5,772 K (effective); corona 1–3 million K; core ≈ 15.7 million K",
        atmosphere: "Photosphere, chromosphere, transition region and corona; ~73% H, 25% He by mass",
        exploration: "SOHO (1995–), Ulysses (1990–2009), SDO (2010–), Parker Solar Probe (2018–, closest approach \
6.1 million km in Dec 2024), Solar Orbiter (2020–), Aditya-L1 (2023–)",
        features: vec![],
        ring_features: vec![],
        map_credit: TEX_SSS,
    };
    cx.add(sun);
    let sun = 0;

    // ---------------- Mercury
    let mut b = body("mercury", "Mercury", BodyKind::Planet, Some(sun), [2440.53, 2440.53, 2438.26]);
    b.mean_radius_km = 2439.4;
    b.gm_km3_s2 = Some(22_031.868_551);
    b.density_g_cm3 = Some(5.4289);
    b.geometric_albedo = Some(0.106);
    b.orbit = OrbitSpec::Planet(P::Mercury);
    b.rotation = iau("mercury");
    b.surface = tex("textures/mercury.jpg");
    b.info = BodyInfo {
        summary: "The smallest planet and the closest to the Sun. Mercury is locked in a 3:2 spin–orbit resonance: \
it turns three times on its axis for every two orbits, so a solar day lasts 176 Earth days. An enormous iron \
core fills ~85% of its radius and sustains a weak global magnetic field. Its heavily cratered surface is \
crossed by lobate scarps — cliffs hundreds of km long formed as the planet cooled and contracted.",
        group: "Terrestrial planet".into(),
        discovery: "Known since antiquity".into(),
        surface_temperature: "−173 °C (night) to 427 °C (day)",
        atmosphere: "Tenuous exosphere (O, Na, H, He, K) — surface pressure < 0.5 nPa",
        exploration: "Mariner 10 (1974–75 flybys), MESSENGER (orbiter 2011–2015), BepiColombo (ESA/JAXA, orbit insertion 2026)",
        features: vec![
            feat(
                "Caloris Planitia",
                "Impact basin",
                30.5,
                170.2,
                1550.0,
                "One of the largest impact basins in the Solar System, flooded by lavas. Its antipode shows chaotic 'weird terrain' produced by focused seismic waves.",
            ),
            feat(
                "Rachmaninoff",
                "Peak-ring basin",
                -27.6,
                57.6,
                290.0,
                "A young double-ring basin whose floor hosts some of Mercury's most recent volcanic plains.",
            ),
            feat(
                "Hokusai",
                "Rayed crater",
                57.8,
                16.8,
                114.0,
                "A young crater whose bright rays extend more than 1,000 km.",
            ),
        ],
        ring_features: vec![],
        map_credit: TEX_SSS,
    };
    cx.add(b);

    // ---------------- Venus
    let mut b = body("venus", "Venus", BodyKind::Planet, Some(sun), [6051.8; 3]);
    b.gm_km3_s2 = Some(324_858.592);
    b.density_g_cm3 = Some(5.243);
    b.geometric_albedo = Some(0.65);
    b.orbit = OrbitSpec::Planet(P::Venus);
    b.rotation = iau("venus");
    b.surface = SurfaceSpec::Textured {
        color: "textures/venus_surface.jpg",
        night: None,
        clouds: Some("textures/venus_clouds.jpg"),
        specular: None,
        normal: None,
        tint: [1.0; 3],
    };
    b.photometry = Photometry::Lambert;
    b.atmosphere = Some(AtmosphereSpec {
        height_km: 140.0,
        rayleigh: [2.2e-3, 5.1e-3, 12.6e-3],
        rayleigh_scale_km: 15.9,
        mie: 2.0e-2,
        mie_scale_km: 6.0,
        mie_g: 0.72,
        mie_color: [1.0, 0.93, 0.76],
        absorption: [0.0, 0.0, 0.0],
    });
    b.info = BodyInfo {
        summary: "Earth's near-twin in size, wrapped in a crushing CO₂ atmosphere 92 times denser than ours. A runaway \
greenhouse effect makes it the hottest planet, hotter than Mercury. Unbroken clouds of sulfuric acid 48–70 km \
high reflect 65% of sunlight. Venus rotates backwards once every 243 days — longer than its 225-day year — while \
its upper atmosphere super-rotates around the planet in just 4 days. Toggle the cloud layer to see the radar \
surface mapped by Magellan.",
        group: "Terrestrial planet".into(),
        discovery: "Known since antiquity".into(),
        surface_temperature: "≈ 464 °C, nearly uniform day and night",
        atmosphere: "96.5% CO₂, 3.5% N₂; 9.2 MPa (92 bar) at the surface; clouds of H₂SO₄",
        exploration: "Venera 7 (first landing on another planet, 1970), Venera 9–14 (surface images), Pioneer Venus, \
Magellan (radar mapping 1990–94), Venus Express (2006–14), Akatsuki (2015–24). Planned: VERITAS, DAVINCI, EnVision",
        features: vec![
            feat(
                "Maxwell Montes",
                "Mountain range",
                65.2,
                3.3,
                853.0,
                "The highest mountains on Venus, rising about 11 km above the mean radius; radar-bright from metallic 'snow'.",
            ),
            feat(
                "Aphrodite Terra",
                "Highland",
                -5.8,
                104.8,
                10_000.0,
                "An equatorial highland the size of South America.",
            ),
            feat(
                "Ishtar Terra",
                "Highland",
                70.4,
                27.5,
                5_600.0,
                "Northern highland plateau that includes Lakshmi Planum and Maxwell Montes.",
            ),
        ],
        ring_features: vec![],
        map_credit: TEX_SSS,
    };
    cx.add(b);

    // ---------------- Earth
    let mut b = body("earth", "Earth", BodyKind::Planet, Some(sun), [6378.1366, 6378.1366, 6356.7519]);
    b.mean_radius_km = 6371.0084;
    b.gm_km3_s2 = Some(398_600.436);
    b.density_g_cm3 = Some(5.5134);
    b.geometric_albedo = Some(0.367);
    b.orbit = OrbitSpec::Earth;
    b.rotation = iau("earth");
    b.surface = SurfaceSpec::Textured {
        color: "textures/earth_day.jpg",
        night: Some("textures/earth_night.jpg"),
        clouds: Some("textures/earth_clouds.jpg"),
        specular: Some("textures/earth_specular.jpg"),
        normal: Some("textures/earth_normal.png"),
        tint: [1.0; 3],
    };
    b.photometry = Photometry::Lambert;
    b.atmosphere = Some(AtmosphereSpec {
        height_km: 100.0,
        rayleigh: [5.802e-3, 13.558e-3, 33.1e-3],
        rayleigh_scale_km: 8.0,
        mie: 3.996e-3,
        mie_scale_km: 1.2,
        mie_g: 0.8,
        mie_color: [1.0, 1.0, 1.0],
        absorption: [0.650e-3, 1.881e-3, 0.085e-3],
    });
    b.info = BodyInfo {
        summary: "The only world known to harbour life. Liquid water covers 71% of the surface, plate tectonics \
recycles the crust, and a magnetic field generated in the liquid outer core shields the atmosphere from the \
solar wind. Earth's axial tilt of 23.44° gives the seasons; its unusually large Moon stabilises that tilt. \
The night side shows city lights; the blue limb is Rayleigh scattering in a 100-km-thick atmosphere.",
        group: "Terrestrial planet".into(),
        discovery: "—".into(),
        surface_temperature: "Mean ≈ 15 °C (−89 °C to 57 °C recorded)",
        atmosphere: "78.1% N₂, 20.9% O₂, 0.93% Ar, 0.04% CO₂, variable H₂O; 101.3 kPa at sea level",
        exploration: "Thousands of Earth-observation satellites; the International Space Station (crewed since 2000)",
        features: vec![
            feat("Mount Everest", "Mountain", 27.988, 86.925, 8.849, "Highest point above sea level: 8,849 m."),
            feat(
                "Mariana Trench",
                "Ocean trench",
                11.35,
                142.2,
                2550.0,
                "Deepest known point of the oceans, Challenger Deep, ~10,935 m below sea level.",
            ),
            feat("Sahara", "Desert", 23.0, 13.0, 4800.0, "The largest hot desert, ~9 million km²."),
            feat(
                "Amazon Rainforest",
                "Rainforest",
                -3.5,
                -62.0,
                3000.0,
                "Largest tropical rainforest, ~5.5 million km².",
            ),
            feat(
                "Great Barrier Reef",
                "Coral reef",
                -18.3,
                147.7,
                2300.0,
                "The largest structure built by living organisms, visible from orbit.",
            ),
            feat(
                "Antarctic Ice Sheet",
                "Ice sheet",
                -82.0,
                45.0,
                4500.0,
                "Holds ~70% of Earth's fresh water; up to 4.8 km thick.",
            ),
        ],
        ring_features: vec![],
        map_credit: "Solar System Scope (CC BY 4.0), based on NASA Blue Marble / Black Marble",
    };
    cx.add(b);

    // ---------------- Mars
    let mut b = body("mars", "Mars", BodyKind::Planet, Some(sun), [3396.19, 3396.19, 3376.2]);
    b.mean_radius_km = 3389.5;
    b.gm_km3_s2 = Some(42_828.373_62);
    b.density_g_cm3 = Some(3.934);
    b.geometric_albedo = Some(0.150);
    b.orbit = OrbitSpec::Planet(P::Mars);
    b.rotation = iau("mars");
    b.surface = tex("textures/mars.jpg");
    b.photometry = Photometry::Lambert;
    b.atmosphere = Some(AtmosphereSpec {
        height_km: 80.0,
        rayleigh: [0.19e-3, 0.135e-3, 0.058e-3],
        rayleigh_scale_km: 11.1,
        mie: 1.6e-2,
        mie_scale_km: 11.1,
        mie_g: 0.72,
        mie_color: [1.0, 0.66, 0.42],
        absorption: [0.0, 0.0, 0.0],
    });
    b.info = BodyInfo {
        summary: "A cold desert world with the tallest volcano and the longest canyon in the Solar System. Its red \
colour comes from iron oxides in the dust. Ancient river valleys, deltas and minerals formed in water show that \
Mars was once warmer and wetter; today water survives as ice in the polar caps and below the surface. Global \
dust storms can envelop the planet for months; fine suspended dust gives its sky a butterscotch tint and its \
sunsets a blue glow.",
        group: "Terrestrial planet".into(),
        discovery: "Known since antiquity".into(),
        surface_temperature: "−153 °C to +20 °C; mean ≈ −63 °C",
        atmosphere: "95% CO₂, 2.8% N₂, 2% Ar; ≈ 0.6 kPa mean surface pressure",
        exploration: "Mariner 4 (1965 first flyby), Viking 1–2 (1976 landers), Mars Pathfinder, Spirit & Opportunity, \
Mars Reconnaissance Orbiter, Curiosity (2012–), InSight, Perseverance & Ingenuity (2021–), Tianwen-1/Zhurong, Hope",
        features: vec![
            feat(
                "Olympus Mons",
                "Shield volcano",
                18.65,
                -133.8,
                600.0,
                "The tallest volcano known: ~21.9 km above the Martian datum, with a summit caldera 85 km wide.",
            ),
            feat(
                "Valles Marineris",
                "Canyon system",
                -13.9,
                -59.2,
                4000.0,
                "A rift canyon system ~4,000 km long and up to 7 km deep — it would span the continental United States.",
            ),
            feat(
                "Hellas Planitia",
                "Impact basin",
                -42.4,
                70.5,
                2300.0,
                "Huge impact basin 7 km deep; the atmospheric pressure at its floor is the highest on Mars.",
            ),
            feat(
                "Tharsis Montes",
                "Volcanic province",
                1.5,
                -112.6,
                1500.0,
                "Arsia, Pavonis and Ascraeus Mons, aligned on the Tharsis bulge.",
            ),
            feat(
                "Gale Crater — Curiosity",
                "Landing site",
                -4.59,
                137.44,
                154.0,
                "NASA's Curiosity rover has climbed Aeolis Mons (Mount Sharp) since 2012, reading a record of ancient lakes.",
            ),
            feat(
                "Jezero Crater — Perseverance",
                "Landing site",
                18.44,
                77.45,
                45.0,
                "An ancient lake with a river delta. Perseverance collects samples for return to Earth; Ingenuity flew here 72 times.",
            ),
            feat(
                "Utopia Planitia",
                "Plain",
                46.7,
                117.5,
                3300.0,
                "Largest recognised impact basin in the Solar System; Viking 2 (1976) and China's Zhurong (2021) landed here.",
            ),
            feat(
                "Planum Boreum",
                "Polar ice cap",
                88.0,
                0.0,
                1000.0,
                "Northern residual cap of water ice, covered seasonally by CO₂ frost.",
            ),
        ],
        ring_features: vec![],
        map_credit: "Solar System Scope (CC BY 4.0), based on NASA Viking/MGS data",
    };
    cx.add(b);

    // ---------------- Jupiter
    let mut b = body("jupiter", "Jupiter", BodyKind::Planet, Some(sun), [71_492.0, 71_492.0, 66_854.0]);
    b.mean_radius_km = 69_911.0;
    b.gm_km3_s2 = Some(126_686_531.9);
    b.density_g_cm3 = Some(1.3262);
    b.geometric_albedo = Some(0.52);
    b.orbit = OrbitSpec::Planet(P::Jupiter);
    b.rotation = iau("jupiter");
    b.surface = tex("textures/jupiter.jpg");
    b.photometry = Photometry::Minnaert(0.88);
    b.atmosphere = Some(AtmosphereSpec {
        height_km: 400.0,
        rayleigh: [0.45e-3, 1.05e-3, 2.6e-3],
        rayleigh_scale_km: 27.0,
        mie: 0.6e-3,
        mie_scale_km: 40.0,
        mie_g: 0.6,
        mie_color: [1.0, 0.95, 0.85],
        absorption: [0.0, 0.0, 0.0],
    });
    b.rings = Some(RingSpec { inner_km: 92_000.0, outer_km: 226_000.0, source: RingSource::Jupiter });
    b.info = BodyInfo {
        summary: "The largest planet: 2.5 times the mass of all the other planets combined. Jupiter has no solid \
surface — hydrogen and helium grow denser with depth until hydrogen becomes a metallic liquid that drives the \
strongest planetary magnetic field. Fast rotation (9 h 56 min) stretches its clouds into zones and belts \
and flattens the planet by 6.5%. Its faint ring system is made of dust knocked off the small inner moons; it is \
visible only in forward-scattered light, as Voyager and Juno saw it from behind the planet.",
        group: "Gas giant".into(),
        discovery: "Known since antiquity".into(),
        surface_temperature: "≈ −108 °C at the 1-bar level",
        atmosphere: "≈ 90% H₂, 10% He (by molecules), traces of CH₄, NH₃, H₂O; NH₃ and NH₄SH cloud decks",
        exploration: "Pioneer 10/11, Voyager 1/2 (1979), Galileo (orbiter + probe 1995–2003), Cassini & New Horizons \
flybys, Juno (2016–), JUICE (arrival 2031), Europa Clipper (arrival 2030)",
        features: vec![
            Feature {
                name: "Great Red Spot",
                kind: "Anticyclone",
                lat_lon: None,
                size_km: Some(14_000.0),
                description: "A storm larger than Earth observed continuously since 1831 (possibly since 1665). It \
drifts in longitude, so its position is not fixed on the map; it has been shrinking for a century.",
            },
            Feature {
                name: "Belts and zones",
                kind: "Cloud bands",
                lat_lon: None,
                size_km: None,
                description: "Bright zones are rising ammonia-ice clouds; darker belts are regions of descending gas \
where deeper, warmer cloud layers are visible. Jet streams up to 150 m/s separate them.",
            },
        ],
        ring_features: vec![
            RingFeature {
                name: "Halo ring",
                inner_km: 92_000.0,
                outer_km: 122_500.0,
                description: "A thick torus of fine dust drawn out of the main ring by electromagnetic forces.",
            },
            RingFeature {
                name: "Main ring",
                inner_km: 122_500.0,
                outer_km: 129_000.0,
                description: "Narrow and thin; dust shed by Metis and Adrastea. Normal optical depth ~ 10⁻⁶.",
            },
            RingFeature {
                name: "Amalthea gossamer ring",
                inner_km: 129_000.0,
                outer_km: 182_000.0,
                description: "Extremely faint, fed by dust from Amalthea.",
            },
            RingFeature {
                name: "Thebe gossamer ring",
                inner_km: 129_000.0,
                outer_km: 226_000.0,
                description: "Fainter still; fed by Thebe, extending beyond its orbit.",
            },
        ],
        map_credit: "Solar System Scope (CC BY 4.0), based on Cassini imagery",
    };
    cx.add(b);

    // ---------------- Saturn
    let mut b = body("saturn", "Saturn", BodyKind::Planet, Some(sun), [60_268.0, 60_268.0, 54_364.0]);
    b.mean_radius_km = 58_232.0;
    b.gm_km3_s2 = Some(37_931_206.23);
    b.density_g_cm3 = Some(0.6871);
    b.geometric_albedo = Some(0.47);
    b.orbit = OrbitSpec::Planet(P::Saturn);
    b.rotation = iau("saturn");
    b.surface = tex("textures/saturn.jpg");
    b.photometry = Photometry::Minnaert(0.85);
    b.atmosphere = Some(AtmosphereSpec {
        height_km: 700.0,
        rayleigh: [0.25e-3, 0.58e-3, 1.4e-3],
        rayleigh_scale_km: 59.5,
        mie: 0.5e-3,
        mie_scale_km: 80.0,
        mie_g: 0.6,
        mie_color: [1.0, 0.92, 0.78],
        absorption: [0.0, 0.0, 0.0],
    });
    b.rings = Some(RingSpec { inner_km: 66_000.0, outer_km: 142_500.0, source: RingSource::SaturnPps });
    b.info = BodyInfo {
        summary: "The least dense planet — less dense than water — and the most oblate, flattened by almost 10% by \
its 10.6-hour rotation. Its rings are made of countless water-ice particles from microns to tens of metres; \
they span 280,000 km yet are typically only ~10 m thick. The ring profile shown here is the real radial \
optical depth measured at 1-km resolution by Voyager 2's photopolarimeter when the star δ Scorpii passed \
behind the rings on 26 August 1981, lit with a physically based single-scattering model: the unlit face \
glows where light diffuses through, and the rings brighten when backlit by the Sun.",
        group: "Gas giant".into(),
        discovery: "Known since antiquity; rings first seen by Galileo (1610), explained by Huygens (1655)".into(),
        surface_temperature: "≈ −139 °C at the 1-bar level",
        atmosphere: "≈ 96% H₂, 3% He, traces of CH₄, NH₃; ammonia-ice upper clouds",
        exploration: "Pioneer 11 (1979), Voyager 1/2 (1980–81), Cassini–Huygens (orbiter 2004–2017, Grand Finale \
dives between planet and rings). Planned: Dragonfly to Titan (launch 2028)",
        features: vec![
            feat(
                "North polar hexagon",
                "Jet stream",
                78.0,
                0.0,
                29_000.0,
                "A six-sided jet stream around the north pole, each side ~14,500 km long, stable since Voyager.",
            ),
            Feature {
                name: "Great White Spots",
                kind: "Storms",
                lat_lon: None,
                size_km: None,
                description: "Huge convective storms that erupt roughly once per Saturn year (29.5 years), most recently in 2010–11.",
            },
        ],
        ring_features: vec![
            RingFeature {
                name: "D ring",
                inner_km: 66_900.0,
                outer_km: 74_510.0,
                description: "Innermost, very faint ring; extends almost to the cloud tops.",
            },
            RingFeature {
                name: "C ring",
                inner_km: 74_658.0,
                outer_km: 92_000.0,
                description: "The 'crepe ring': darker and more transparent, with dense ringlets and plateaus.",
            },
            RingFeature {
                name: "Colombo Gap & Titan Ringlet",
                inner_km: 77_750.0,
                outer_km: 77_950.0,
                description: "Gap containing an eccentric ringlet locked in resonance with Titan.",
            },
            RingFeature {
                name: "Maxwell Gap",
                inner_km: 87_340.0,
                outer_km: 87_610.0,
                description: "A 270-km gap in the outer C ring hosting the eccentric Maxwell Ringlet.",
            },
            RingFeature {
                name: "B ring",
                inner_km: 92_000.0,
                outer_km: 117_580.0,
                description: "The brightest, most massive ring; optical depth above 5 in places — essentially opaque.",
            },
            RingFeature {
                name: "Cassini Division",
                inner_km: 117_580.0,
                outer_km: 122_170.0,
                description: "A 4,700-km region of low density cleared by the 2:1 resonance with Mimas; discovered by Cassini in 1675.",
            },
            RingFeature {
                name: "Huygens Gap",
                inner_km: 117_680.0,
                outer_km: 118_070.0,
                description: "Inner edge of the Cassini Division, shaped by the Mimas 2:1 resonance.",
            },
            RingFeature {
                name: "A ring",
                inner_km: 122_170.0,
                outer_km: 136_775.0,
                description: "Outer bright ring, full of density and bending waves raised by moon resonances.",
            },
            RingFeature {
                name: "Encke Gap",
                inner_km: 133_423.0,
                outer_km: 133_745.0,
                description: "A 325-km gap kept open by the moon Pan.",
            },
            RingFeature {
                name: "Keeler Gap",
                inner_km: 136_485.0,
                outer_km: 136_527.0,
                description: "A 42-km gap near the A ring's edge, cleared by Daphnis, which raises waves on its edges.",
            },
            RingFeature {
                name: "F ring",
                inner_km: 140_000.0,
                outer_km: 140_400.0,
                description: "Narrow, clumpy and braided ring shepherded by Prometheus and Pandora.",
            },
        ],
        map_credit: "Solar System Scope (CC BY 4.0), based on Cassini imagery; ring profile NASA PDS Rings Node (Voyager 2 PPS, public domain)",
    };
    cx.add(b);

    // ---------------- Uranus
    let mut b = body("uranus", "Uranus", BodyKind::Planet, Some(sun), [25_559.0, 25_559.0, 24_973.0]);
    b.mean_radius_km = 25_362.0;
    b.gm_km3_s2 = Some(5_793_951.3);
    b.density_g_cm3 = Some(1.270);
    b.geometric_albedo = Some(0.51);
    b.orbit = OrbitSpec::Planet(P::Uranus);
    b.rotation = iau("uranus");
    b.surface = tex("textures/uranus.jpg");
    b.photometry = Photometry::Minnaert(0.80);
    b.atmosphere = Some(AtmosphereSpec {
        height_km: 400.0,
        rayleigh: [0.9e-3, 2.1e-3, 5.2e-3],
        rayleigh_scale_km: 28.0,
        mie: 0.3e-3,
        mie_scale_km: 40.0,
        mie_g: 0.6,
        mie_color: [0.85, 1.0, 1.0],
        absorption: [0.0, 0.0, 0.0],
    });
    b.rings = Some(RingSpec { inner_km: 41_000.0, outer_km: 52_000.0, source: RingSource::UranusPps });
    b.info = BodyInfo {
        summary: "An ice giant tipped on its side: its spin axis lies 98° from its orbit's normal, probably the \
result of a giant collision. Each pole spends 42 years in continuous sunlight followed by 42 years of night. \
Methane in the upper atmosphere absorbs red light, giving the planet its pale cyan colour. Its 13 known rings \
are narrow and dark; the ones shown here use the radial profile measured by Voyager 2's photopolarimeter in 1986.",
        group: "Ice giant".into(),
        discovery: "William Herschel, 13 March 1781 — the first planet discovered with a telescope".into(),
        surface_temperature: "≈ −197 °C at the 1-bar level (coldest planetary atmosphere: −224 °C at the tropopause)",
        atmosphere: "≈ 83% H₂, 15% He, 2.3% CH₄",
        exploration: "Voyager 2 (flyby, January 1986) — the only visit so far",
        features: vec![],
        ring_features: vec![
            RingFeature {
                name: "Rings 6, 5, 4",
                inner_km: 41_837.0,
                outer_km: 42_570.0,
                description: "Three narrow inner rings, a few km wide.",
            },
            RingFeature {
                name: "α and β rings",
                inner_km: 44_718.0,
                outer_km: 45_661.0,
                description: "Two narrow rings 4–12 km wide.",
            },
            RingFeature {
                name: "η, γ, δ rings",
                inner_km: 47_175.0,
                outer_km: 48_300.0,
                description: "Narrow rings; γ and δ are dense, η has a broad faint component.",
            },
            RingFeature {
                name: "λ ring",
                inner_km: 50_023.0,
                outer_km: 50_024.0,
                description: "A faint dusty ring discovered by Voyager 2.",
            },
            RingFeature {
                name: "ε ring",
                inner_km: 51_149.0 - 48.0,
                outer_km: 51_149.0 + 48.0,
                description: "The densest and widest Uranian ring, 20–96 km wide, shepherded by Cordelia and Ophelia.",
            },
        ],
        map_credit: TEX_SSS,
    };
    cx.add(b);

    // ---------------- Neptune
    let mut b = body("neptune", "Neptune", BodyKind::Planet, Some(sun), [24_764.0, 24_764.0, 24_341.0]);
    b.mean_radius_km = 24_622.0;
    b.gm_km3_s2 = Some(6_835_099.97);
    b.density_g_cm3 = Some(1.638);
    b.geometric_albedo = Some(0.41);
    b.orbit = OrbitSpec::Planet(P::Neptune);
    b.rotation = RotationSpec::Iau(RotationModel::Neptune);
    b.surface = tex("textures/neptune.jpg");
    b.photometry = Photometry::Minnaert(0.80);
    b.atmosphere = Some(AtmosphereSpec {
        height_km: 400.0,
        rayleigh: [0.9e-3, 2.1e-3, 5.2e-3],
        rayleigh_scale_km: 20.0,
        mie: 0.3e-3,
        mie_scale_km: 30.0,
        mie_g: 0.6,
        mie_color: [0.85, 0.95, 1.0],
        absorption: [0.0, 0.0, 0.0],
    });
    b.rings = Some(RingSpec { inner_km: 40_900.0, outer_km: 63_000.0, source: RingSource::Neptune });
    b.info = BodyInfo {
        summary: "The outermost planet, found through mathematics before it was seen: its gravitational pull on \
Uranus led Le Verrier to predict its position. Neptune radiates 2.6 times more energy than it receives from \
the Sun, powering the fastest winds in the Solar System — up to 2,100 km/h. Like Uranus, its colour comes from \
methane; recent re-processing of Voyager data shows the two ice giants are actually similar pale blue-green hues.",
        group: "Ice giant".into(),
        discovery: "Johann Galle and Heinrich d'Arrest, 23 September 1846, from Urbain Le Verrier's prediction".into(),
        surface_temperature: "≈ −201 °C at the 1-bar level",
        atmosphere: "≈ 80% H₂, 19% He, 1.5% CH₄",
        exploration: "Voyager 2 (flyby, August 1989) — the only visit so far",
        features: vec![Feature {
            name: "Great Dark Spot",
            kind: "Anticyclone",
            lat_lon: None,
            size_km: Some(13_000.0),
            description: "An Earth-sized storm imaged by Voyager 2 in 1989 at 22°S; it had vanished when Hubble looked in 1994. New dark spots appear and fade every few years.",
        }],
        ring_features: vec![
            RingFeature {
                name: "Galle ring",
                inner_km: 40_900.0,
                outer_km: 42_900.0,
                description: "Broad, faint dusty ring.",
            },
            RingFeature {
                name: "Le Verrier ring",
                inner_km: 53_143.0,
                outer_km: 53_257.0,
                description: "Narrow ring, ~113 km wide.",
            },
            RingFeature {
                name: "Lassell ring",
                inner_km: 53_200.0,
                outer_km: 57_200.0,
                description: "A faint sheet of dust between Le Verrier and Arago.",
            },
            RingFeature {
                name: "Arago ring",
                inner_km: 57_150.0,
                outer_km: 57_250.0,
                description: "Faint narrow ring at the outer edge of the Lassell ring.",
            },
            RingFeature {
                name: "Adams ring and arcs",
                inner_km: 62_907.0,
                outer_km: 62_957.0,
                description: "Narrow ring containing the arcs Courage, Liberté, Égalité and Fraternité — clumps confined by a resonance with Galatea.",
            },
        ],
        map_credit: TEX_SSS,
    };
    cx.add(b);
}

fn dwarfs_and_small_bodies(cx: &mut Ctx) {
    let sun = 0;

    let mut b = body("ceres", "Ceres", BodyKind::DwarfPlanet, Some(sun), [482.2, 482.1, 445.9]);
    b.gm_km3_s2 = Some(62.6284);
    b.density_g_cm3 = Some(2.162);
    b.geometric_albedo = Some(0.090);
    b.orbit = sbdb(
        2_461_200.5,
        2.765_552_595_034_094,
        0.079_692_295_148_165_86,
        10.588_027_801_834_62,
        80.248_626_820_432_21,
        73.294_214_530_215_87,
        274.419_346_376_134_2,
        1_679.853_119_758_983,
    );
    b.rotation = iau("ceres");
    b.surface = tex_tint("textures/ceres.jpg", [0.98, 0.96, 0.93]);
    b.info = BodyInfo {
        summary: "The largest object in the asteroid belt and the only dwarf planet in the inner Solar System, holding \
about a quarter of the belt's mass. Ceres is a mix of rock and ice with a briny interior. Its brightest spots, \
in Occator crater, are sodium-carbonate salts left behind when salty water reached the surface — evidence of a \
deep reservoir of brine.",
        group: "Dwarf planet (main asteroid belt)".into(),
        discovery: "Giuseppe Piazzi, Palermo, 1 January 1801".into(),
        surface_temperature: "≈ −105 °C (day maximum −38 °C)",
        atmosphere: "Transient water-vapour exosphere",
        exploration: "Dawn (orbiter 2015–2018)",
        features: vec![
            feat(
                "Occator",
                "Crater with salt deposits",
                19.82,
                -120.67,
                92.0,
                "Home of Cerealia and Vinalia Faculae, the brightest areas on Ceres: salts deposited by brines from below.",
            ),
            feat(
                "Ahuna Mons",
                "Cryovolcano",
                -10.48,
                -43.8,
                17.0,
                "A lone 4-km-high dome, probably a cryovolcano that erupted muddy brine.",
            ),
            feat(
                "Kerwan",
                "Impact basin",
                -10.8,
                123.98,
                280.0,
                "Ceres' largest well-preserved impact basin, smoothed by its icy crust.",
            ),
        ],
        ring_features: vec![],
        map_credit: "USGS / DLR, NASA Dawn Framing Camera (public domain)",
    };
    cx.add(b);

    let mut b = body("vesta", "Vesta", BodyKind::Asteroid, Some(sun), [286.3, 278.6, 223.2]);
    b.gm_km3_s2 = Some(17.288_284_4);
    b.density_g_cm3 = Some(3.456);
    b.geometric_albedo = Some(0.42);
    b.orbit = sbdb(
        2_461_200.5,
        2.361_365_965_127_599,
        0.090_203_743_828_343_95,
        7.143_925_545_058_711,
        103.701_293_265_032,
        151.468_647_822_156_4,
        81.190_156_076_869_03,
        1_325.389_042_911_101,
    );
    b.rotation = iau("vesta");
    b.surface = tex_tint("textures/vesta.jpg", [1.0, 0.96, 0.9]);
    b.shape = ShapeSpec::Irregular { roughness: 0.05 };
    b.info = BodyInfo {
        summary: "The second most massive asteroid and the brightest seen from Earth. Vesta is a differentiated \
protoplanet with an iron core, a mantle and a basaltic crust. A giant impact excavated the Rheasilvia basin \
near its south pole, launching the HED meteorites — about 6% of all meteorites that fall on Earth come from Vesta.",
        group: "Main-belt asteroid (protoplanet)".into(),
        discovery: "Heinrich Wilhelm Olbers, 29 March 1807".into(),
        surface_temperature: "−188 °C to −18 °C",
        atmosphere: "None",
        exploration: "Dawn (orbiter 2011–2012)",
        features: vec![feat(
            "Rheasilvia",
            "Impact basin",
            -75.0,
            301.0 - 360.0,
            505.0,
            "A 505-km basin with a central peak ~22 km high, among the tallest mountains in the Solar System.",
        )],
        ring_features: vec![],
        map_credit: "USGS Astrogeology / DLR, Dawn Framing Camera HAMO mosaic (public domain; unimaged north filled)",
    };
    cx.add(b);

    let mut b = body("pallas", "Pallas", BodyKind::Asteroid, Some(sun), [284.0, 266.0, 224.0]);
    b.gm_km3_s2 = Some(13.63);
    b.density_g_cm3 = Some(2.89);
    b.geometric_albedo = Some(0.101);
    b.orbit = sbdb(
        2_461_200.5,
        2.769_559_010_737_709,
        0.230_700_099_564_854_7,
        34.932_793_218_515_42,
        172.886_619_335_769_4,
        310.969_916_165_213_6,
        254.249_652_174_273_4,
        1_683.504_809_564_834,
    );
    b.rotation =
        RotationSpec::Uniform { pole_ra_deg: 33.0, pole_dec_deg: -3.0, period_hours: 7.813_221_4, w0_deg: 0.0 };
    b.surface = procedural([0.47, 0.47, 0.47], 0.35, 1.2);
    b.shape = ShapeSpec::Irregular { roughness: 0.08 };
    b.info = BodyInfo {
        summary: "The third-largest asteroid, on a strongly inclined (35°) orbit that makes it hard to reach. \
Its pocked surface suggests a violent collisional history.",
        group: "Main-belt asteroid (B-type)".into(),
        discovery: "Heinrich Wilhelm Olbers, 28 March 1802".into(),
        surface_temperature: "≈ −109 °C",
        atmosphere: "None",
        exploration: "Not yet visited",
        features: vec![],
        ring_features: vec![],
        map_credit: "Procedural surface",
    };
    cx.add(b);

    let mut b = body("hygiea", "Hygiea", BodyKind::Asteroid, Some(sun), [222.0, 208.0, 202.0]);
    b.gm_km3_s2 = Some(7.0);
    b.geometric_albedo = Some(0.0717);
    b.orbit = sbdb(
        2_461_200.5,
        3.150_974_033_963_701,
        0.106_709_274_124_096_3,
        3.829_529_946_447_122,
        283.119_892_750_859_4,
        312.424_238_734_470_4,
        252.034_424_235_964_9,
        2_042.987_283_349_627,
    );
    b.rotation = RotationSpec::Uniform { pole_ra_deg: 300.0, pole_dec_deg: 35.0, period_hours: 13.828, w0_deg: 0.0 };
    b.surface = procedural([0.36, 0.35, 0.34], 0.3, 1.0);
    b.info = BodyInfo {
        summary: "The fourth-largest asteroid, a dark carbonaceous C-type body. VLT observations in 2019 found it \
nearly spherical, making it a candidate dwarf planet.",
        group: "Main-belt asteroid (C-type)".into(),
        discovery: "Annibale de Gasparis, 12 April 1849".into(),
        surface_temperature: "≈ −109 °C",
        atmosphere: "None",
        exploration: "Not yet visited",
        features: vec![],
        ring_features: vec![],
        map_credit: "Procedural surface",
    };
    cx.add(b);

    // Pluto: SBDB elements describe the Pluto–Charon barycentre; the simulation offsets Pluto from it.
    let mut b = body("pluto", "Pluto", BodyKind::DwarfPlanet, Some(sun), [1188.3; 3]);
    b.gm_km3_s2 = Some(869.3);
    b.density_g_cm3 = Some(1.853);
    b.geometric_albedo = Some(0.52);
    b.orbit = sbdb(
        2_457_588.5,
        39.588_629_385_171_24,
        0.251_837_877_857_689_2,
        17.147_711_409_991_14,
        110.292_384_054_305_7,
        113.709_001_515_856_5,
        38.683_663_473_181_84,
        90_981.716_477_183_45,
    );
    b.rotation = iau("pluto");
    b.surface = tex("textures/pluto.jpg");
    b.photometry = Photometry::Lambert;
    b.atmosphere = Some(AtmosphereSpec {
        height_km: 250.0,
        rayleigh: [0.0, 0.0, 0.0],
        rayleigh_scale_km: 50.0,
        mie: 2.5e-5,
        mie_scale_km: 50.0,
        mie_g: 0.55,
        mie_color: [0.55, 0.75, 1.0],
        absorption: [0.0, 0.0, 0.0],
    });
    b.info = BodyInfo {
        summary: "The best-known Kuiper Belt object, reclassified as a dwarf planet in 2006. New Horizons revealed a \
geologically active world: Sputnik Planitia, a 1,000-km basin of convecting nitrogen ice, glaciers flowing \
from water-ice mountains, and layered blue hazes in a thin nitrogen atmosphere. Pluto and Charon orbit a \
barycentre that lies outside Pluto, so the pair is often called a double dwarf planet.",
        group: "Dwarf planet (Kuiper Belt, plutino in 2:3 resonance with Neptune)".into(),
        discovery: "Clyde Tombaugh, Lowell Observatory, 18 February 1930".into(),
        surface_temperature: "≈ −230 °C (≈ 40 K)",
        atmosphere: "N₂ with CH₄ and CO; ≈ 1 Pa surface pressure; layered photochemical hazes",
        exploration: "New Horizons (flyby, 14 July 2015)",
        features: vec![
            feat(
                "Sputnik Planitia",
                "Nitrogen-ice basin",
                20.0,
                180.0,
                1050.0,
                "The western lobe of the 'heart': a basin of slowly convecting nitrogen ice divided into cells tens of km across.",
            ),
            feat(
                "Tombaugh Regio",
                "Bright region",
                0.0,
                180.0,
                1590.0,
                "The heart-shaped bright region named after Pluto's discoverer.",
            ),
            feat(
                "Wright Mons",
                "Possible cryovolcano",
                -21.0,
                173.0,
                150.0,
                "A 4-km-high mountain with a deep central depression.",
            ),
            feat(
                "Cthulhu Macula",
                "Dark region",
                -5.0,
                120.0,
                2990.0,
                "A long dark equatorial region coloured by tholins.",
            ),
        ],
        ring_features: vec![],
        map_credit: "USGS Astrogeology, New Horizons LORRI/MVIC mosaic (public domain); colourised from MVIC, unimaged south filled",
    };
    cx.add(b);

    let mut b = body("eris", "Eris", BodyKind::DwarfPlanet, Some(sun), [1163.0; 3]);
    b.gm_km3_s2 = Some(1108.0);
    b.density_g_cm3 = Some(2.43);
    b.geometric_albedo = Some(0.96);
    b.orbit = sbdb(
        2_461_200.5,
        67.933_946_878_535_66,
        0.438_238_534_797_167_2,
        43.925_827_947_179_1,
        36.004_770_444_172_49,
        150.794_923_584_031_2,
        211.774_434_275_007,
        204_516.662_943_073_2,
    );
    b.rotation = RotationSpec::Uniform {
        pole_ra_deg: ECLIPTIC_POLE.0,
        pole_dec_deg: ECLIPTIC_POLE.1,
        period_hours: 15.786 * 24.0,
        w0_deg: 0.0,
    };
    b.surface = procedural([0.93, 0.92, 0.90], 0.15, 0.1);
    b.info = BodyInfo {
        summary: "The most massive known dwarf planet, about 27% more massive than Pluto. Its discovery triggered the \
2006 IAU definition of 'planet'. Eris reflects 96% of the light it receives, probably from a fresh nitrogen/methane \
frost. It currently lies near aphelion, ~96 au from the Sun, and appears tidally locked to its moon Dysnomia. \
No images resolve its surface; the appearance here is only indicative.",
        group: "Dwarf planet (scattered disc)".into(),
        discovery: "M. Brown, C. Trujillo, D. Rabinowitz, Palomar, images of 21 October 2003, announced 2005".into(),
        surface_temperature: "≈ −243 °C to −217 °C",
        atmosphere: "Possibly a seasonal N₂ atmosphere near perihelion",
        exploration: "Not visited",
        features: vec![],
        ring_features: vec![],
        map_credit: "Unknown surface — procedural",
    };
    cx.add(b);

    let mut b = body("haumea", "Haumea", BodyKind::DwarfPlanet, Some(sun), [1161.0, 852.0, 513.0]);
    b.gm_km3_s2 = Some(267.4);
    b.density_g_cm3 = Some(1.885);
    b.geometric_albedo = Some(0.51);
    b.orbit = sbdb(
        2_461_200.5,
        43.060_290_236_509_52,
        0.194_443_014_889_879_8,
        28.208_473_930_403_64,
        121.786_056_132_942_5,
        240.690_547_250_866_1,
        223.210_411_881_229_9,
        103_208.117_340_361_8,
    );
    b.rotation = RotationSpec::Uniform {
        pole_ra_deg: ECLIPTIC_POLE.0,
        pole_dec_deg: ECLIPTIC_POLE.1,
        period_hours: 3.915_341,
        w0_deg: 0.0,
    };
    b.surface = procedural([0.86, 0.86, 0.86], 0.2, 0.1);
    b.rings = None;
    b.info = BodyInfo {
        summary: "A fast-spinning dwarf planet: one rotation every 3.9 hours, the fastest of any known large body, \
which stretches it into an elongated ellipsoid about twice as long as it is wide. A 2017 stellar occultation \
revealed a ring ~70 km wide at 2,287 km from its centre. Haumea has two moons, Hiʻiaka and Namaka, and a \
collisional family of icy fragments. The pole orientation used here is approximate.",
        group: "Dwarf planet (Kuiper Belt)".into(),
        discovery: "Disputed: M. Brown et al. (Palomar, Dec 2004) and J. L. Ortiz et al. (Sierra Nevada, 2005)".into(),
        surface_temperature: "≈ −241 °C",
        atmosphere: "None detected",
        exploration: "Not visited",
        features: vec![],
        ring_features: vec![RingFeature {
            name: "Ring",
            inner_km: 2252.0,
            outer_km: 2322.0,
            description: "Discovered by a stellar occultation on 21 January 2017; in a 3:1 resonance with Haumea's rotation.",
        }],
        map_credit: "Unknown surface — procedural",
    };
    cx.add(b);

    let mut b = body("makemake", "Makemake", BodyKind::DwarfPlanet, Some(sun), [717.0, 717.0, 710.0]);
    b.gm_km3_s2 = Some(206.9);
    b.geometric_albedo = Some(0.81);
    b.orbit = sbdb(
        2_461_200.5,
        45.570_933_173_000_52,
        0.158_888_995_399_252_3,
        29.027_856_032_276_14,
        79.294_833_820_940_6,
        297.092_273_339_720_7,
        169.937_996_204_823_2,
        112_364.806_876_286_9,
    );
    b.rotation = RotationSpec::Uniform {
        pole_ra_deg: ECLIPTIC_POLE.0,
        pole_dec_deg: ECLIPTIC_POLE.1,
        period_hours: 22.8266,
        w0_deg: 0.0,
    };
    b.surface = procedural([0.85, 0.68, 0.55], 0.25, 0.1);
    b.info = BodyInfo {
        summary: "A bright, reddish dwarf planet in the Kuiper Belt whose surface is covered in methane ice, \
coloured by tholins. Named after the creator deity of the Rapa Nui. It has one small known moon, nicknamed MK2.",
        group: "Dwarf planet (Kuiper Belt, classical)".into(),
        discovery: "M. Brown, C. Trujillo, D. Rabinowitz, Palomar, 31 March 2005".into(),
        surface_temperature: "≈ −243 °C",
        atmosphere: "None detected (stellar occultation 2011)",
        exploration: "Not visited",
        features: vec![],
        ring_features: vec![],
        map_credit: "Unknown surface — procedural",
    };
    cx.add(b);

    let mut b = body("sedna", "Sedna", BodyKind::DwarfPlanet, Some(sun), [500.0; 3]);
    b.radius_known = false;
    b.orbit = sbdb(
        2_461_200.5,
        543.719_528_910_473_2,
        0.859_882_458_518_761_8,
        11.925_275_828_474_76,
        144.506_166_267_373_9,
        311.098_772_593_975_1,
        358.595_694_400_542_8,
        4_630_851.183_590_915,
    );
    b.rotation = RotationSpec::Uniform {
        pole_ra_deg: ECLIPTIC_POLE.0,
        pole_dec_deg: ECLIPTIC_POLE.1,
        period_hours: 10.273,
        w0_deg: 0.0,
    };
    b.surface = procedural([0.75, 0.42, 0.30], 0.25, 0.1);
    b.info = BodyInfo {
        summary: "One of the reddest objects in the Solar System, on an extreme orbit that takes it from 76 au to \
about 1,000 au from the Sun every ~11,400 years. Its perihelion, too distant to be explained by Neptune, hints \
at a passing star in the Sun's birth cluster or an undiscovered planet. It reaches perihelion in 2076. \
Its diameter (~1,000 km) is an estimate.",
        group: "Detached object / sednoid".into(),
        discovery: "M. Brown, C. Trujillo, D. Rabinowitz, 14 November 2003".into(),
        surface_temperature: "≈ −261 °C",
        atmosphere: "None",
        exploration: "Not visited",
        features: vec![],
        ring_features: vec![],
        map_credit: "Unknown surface — procedural",
    };
    cx.add(b);

    let mut b = body("halley", "1P/Halley", BodyKind::Comet, Some(sun), [7.5, 4.0, 4.0]);
    b.geometric_albedo = Some(0.04);
    b.orbit = sbdb(
        2_439_875.5,
        17.928_635_048_569_23,
        0.967_935_995_695_321_1,
        162.190_530_043_912_9,
        59.098_947_206_124_37,
        112.241_431_463_776_4,
        274.382_337_136_679_2,
        27_728.046_087_904_21,
    );
    b.rotation = RotationSpec::Uniform {
        pole_ra_deg: ECLIPTIC_POLE.0,
        pole_dec_deg: ECLIPTIC_POLE.1,
        period_hours: 52.8,
        w0_deg: 0.0,
    };
    b.surface = procedural([0.12, 0.11, 0.10], 0.3, 0.0);
    b.shape = ShapeSpec::Irregular { roughness: 0.25 };
    b.info = BodyInfo {
        summary: "The most famous periodic comet, returning every ~76 years on a retrograde orbit. Its nucleus is one \
of the darkest objects known, reflecting only 4% of light. Edmond Halley predicted its 1758 return; recorded \
apparitions go back to 240 BC. It last passed perihelion in February 1986, reached aphelion in December 2023 \
and will return in July 2061. The orbit here uses JPL's 1986-epoch osculating elements, without planetary \
perturbations.",
        group: "Halley-type comet".into(),
        discovery: "Observed since antiquity; periodicity recognised by Edmond Halley (1705)".into(),
        surface_temperature: "≈ 30–100 °C on the sunlit nucleus near perihelion",
        atmosphere: "Coma and tails of gas and dust near perihelion",
        exploration: "Halley Armada 1986: Giotto (ESA, 596 km from the nucleus), Vega 1/2, Suisei, Sakigake",
        features: vec![],
        ring_features: vec![],
        map_credit: "Procedural nucleus",
    };
    cx.add(b);

    let mut b = body("encke", "2P/Encke", BodyKind::Comet, Some(sun), [2.4; 3]);
    b.geometric_albedo = Some(0.046);
    b.orbit = sbdb(
        2_460_742.5,
        2.218_215_658_344_824,
        0.847_081_415_706_569_8,
        11.342_779_513_664_12,
        334.013_514_902_697_4,
        187.280_581_512_705_1,
        149.892_070_020_987_8,
        1_206.713_237_278_341,
    );
    b.rotation = RotationSpec::Uniform {
        pole_ra_deg: ECLIPTIC_POLE.0,
        pole_dec_deg: ECLIPTIC_POLE.1,
        period_hours: 11.083,
        w0_deg: 0.0,
    };
    b.surface = procedural([0.12, 0.11, 0.10], 0.3, 0.0);
    b.shape = ShapeSpec::Irregular { roughness: 0.2 };
    b.info = BodyInfo {
        summary: "The comet with the shortest known period of any bright comet: 3.3 years. Its debris stream \
produces the Taurid meteor showers every autumn.",
        group: "Encke-type comet".into(),
        discovery: "Pierre Méchain, 1786; periodicity computed by Johann Franz Encke (1819)".into(),
        surface_temperature: "—",
        atmosphere: "Coma near perihelion",
        exploration: "CONTOUR (2002) failed before arrival",
        features: vec![],
        ring_features: vec![],
        map_credit: "Procedural nucleus",
    };
    cx.add(b);
}

/// Curated moon data: (key, radii, albedo, surface, photometry, shape, info). Orbits come from satellites.json.
fn curated_moons(cx: &mut Ctx) -> Result<(), String> {
    let earth = cx.id("earth");
    let mars = cx.id("mars");
    let jupiter = cx.id("jupiter");
    let saturn = cx.id("saturn");
    let uranus = cx.id("uranus");
    let neptune = cx.id("neptune");
    let pluto = cx.id("pluto");

    // ---------------- Moon (ELP)
    let mut b = body("moon", "Moon", BodyKind::Moon, Some(earth), [1738.1, 1738.1, 1736.0]);
    b.mean_radius_km = 1737.4;
    b.gm_km3_s2 = Some(4902.800);
    b.density_g_cm3 = Some(3.344);
    b.geometric_albedo = Some(0.12);
    b.orbit = OrbitSpec::Moon;
    b.rotation = RotationSpec::Iau(RotationModel::Moon);
    b.surface = tex("textures/moon.jpg");
    b.info = BodyInfo {
        summary: "Earth's only natural satellite, probably formed from debris of a collision between the proto-Earth \
and a Mars-sized body 4.5 billion years ago. Tidally locked, it always shows the same face, though libration \
lets us see 59% of its surface over time. The dark maria are basaltic lava plains that flooded giant impact \
basins; the bright highlands are anorthosite crust. The Moon recedes from Earth by 3.8 cm per year.",
        group: "Natural satellite of Earth".into(),
        discovery: "Known since prehistory".into(),
        surface_temperature: "−173 °C (night) to 127 °C (day); −247 °C in permanently shadowed polar craters",
        atmosphere: "Surface-bounded exosphere (He, Ar, Na, K)",
        exploration: "Luna 2 (first impact, 1959), Luna 9 & Surveyor 1 (soft landings, 1966), Apollo 11–17 (12 astronauts \
walked on it, 1969–72), Lunokhod rovers, Clementine, LRO (2009–), Chang'e 3–6 (far-side landing 2019, far-side sample \
return 2024), Chandrayaan-3 (south-polar landing 2023), SLIM, Artemis programme",
        features: vec![
            feat(
                "Mare Tranquillitatis",
                "Mare",
                8.5,
                31.4,
                873.0,
                "The Sea of Tranquility, a basalt plain in an old impact basin.",
            ),
            feat(
                "Apollo 11 — Tranquility Base",
                "Landing site",
                0.674,
                23.473,
                0.0,
                "Neil Armstrong and Buzz Aldrin landed here on 20 July 1969.",
            ),
            feat(
                "Apollo 17 — Taurus–Littrow",
                "Landing site",
                20.19,
                30.77,
                0.0,
                "The last crewed landing (December 1972); geologist Harrison Schmitt found the famous orange soil.",
            ),
            feat(
                "Tycho",
                "Rayed crater",
                -43.31,
                -11.36,
                85.0,
                "A young (~108 million years) crater whose bright rays cross much of the near side.",
            ),
            feat(
                "Copernicus",
                "Complex crater",
                9.62,
                -20.08,
                93.0,
                "Terraced walls and central peaks; ~800 million years old.",
            ),
            feat(
                "Mare Imbrium",
                "Mare",
                32.8,
                -15.6,
                1146.0,
                "Sea of Showers, filling one of the largest basins on the Moon.",
            ),
            feat(
                "Mare Orientale",
                "Multi-ring basin",
                -19.4,
                -92.8,
                327.0,
                "A spectacular bull's-eye basin on the western limb.",
            ),
            feat(
                "South Pole–Aitken basin",
                "Impact basin",
                -53.0,
                -169.0,
                2500.0,
                "One of the largest and oldest impact basins in the Solar System, on the far side.",
            ),
            feat(
                "Chang'e 4 — Von Kármán",
                "Landing site",
                -45.44,
                177.6,
                186.0,
                "First soft landing on the far side (3 January 2019), with the Yutu-2 rover.",
            ),
            feat(
                "Shackleton crater",
                "Polar crater",
                -89.67,
                129.78,
                21.0,
                "Its permanently shadowed floor may hold water ice; a candidate region for Artemis landings.",
            ),
        ],
        ring_features: vec![],
        map_credit: "Solar System Scope (CC BY 4.0), based on NASA LRO imagery",
    };
    cx.add(b);

    struct M {
        key: &'static str,
        name: &'static str,
        parent: BodyId,
        radii: [f64; 3],
        albedo: f64,
        surface: SurfaceSpec,
        photometry: Photometry,
        irregular: Option<f32>,
        rotation: Option<RotationSpec>,
        info: BodyInfo,
    }
    let usgs = |p: &'static str, tint: [f32; 3]| tex_tint(p, tint);
    let info = |summary: &'static str,
                group: &str,
                discovery: &str,
                extra: (&'static str, &'static str, &'static str),
                features: Vec<Feature>,
                credit: &'static str| BodyInfo {
        summary,
        group: group.to_string(),
        discovery: discovery.to_string(),
        surface_temperature: extra.0,
        atmosphere: extra.1,
        exploration: extra.2,
        features,
        ring_features: vec![],
        map_credit: credit,
    };
    let none = "None";
    let rocky = [0.45, 0.43, 0.41];
    let icy = [0.85, 0.85, 0.85];

    let moons = vec![
        M {
            key: "phobos",
            name: "Phobos",
            parent: mars,
            radii: [13.0, 11.4, 9.1],
            albedo: 0.071,
            surface: procedural([0.30, 0.27, 0.25], 0.35, 1.6),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.18),
            rotation: Some(iau("phobos")),
            info: info(
                "The larger and inner moon of Mars, orbiting only 6,000 km above the surface — faster than Mars \
rotates, so it rises in the west. Tidal forces are pulling it inward by ~2 m per century; in 30–50 million \
years it will break up into a ring or crash into Mars. Its surface is dominated by the 9-km crater Stickney \
and long parallel grooves.",
                "Regular moon of Mars",
                "Asaph Hall, 18 August 1877",
                (
                    "≈ −40 °C average",
                    none,
                    "Mariner 9, Viking orbiters, Phobos 2 (1989), Mars Express flybys; JAXA's MMX sample-return mission (launch 2026)",
                ),
                vec![feat(
                    "Stickney",
                    "Impact crater",
                    1.0,
                    -49.0,
                    9.0,
                    "A crater almost half the moon's width; the impact nearly shattered Phobos.",
                )],
                "Procedural surface",
            ),
        },
        M {
            key: "deimos",
            name: "Deimos",
            parent: mars,
            radii: [7.8, 6.0, 5.1],
            albedo: 0.068,
            surface: procedural([0.34, 0.31, 0.28], 0.25, 0.8),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.15),
            rotation: Some(iau("deimos")),
            info: info(
                "The smaller, outer moon of Mars, smooth-looking because regolith fills most of its craters. \
Its origin — captured asteroid or debris from a giant impact on Mars — is still debated.",
                "Regular moon of Mars",
                "Asaph Hall, 12 August 1877",
                ("≈ −40 °C", none, "Viking orbiters, Mars Express, Hope (close flyby 2023)"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "io",
            name: "Io",
            parent: jupiter,
            radii: [1829.4, 1819.4, 1815.7],
            albedo: 0.63,
            surface: usgs("textures/io.jpg", [1.0, 1.0, 1.0]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("io")),
            info: info(
                "The most volcanically active body in the Solar System. Tidal flexing driven by its orbital \
resonance with Europa and Ganymede heats its interior; more than 400 active volcanoes resurface it with sulfur \
and silicate lavas, some erupting plumes 400 km high. Io has almost no impact craters.",
                "Galilean moon",
                "Galileo Galilei, 7–8 January 1610",
                (
                    "≈ −143 °C average; lava up to 1,600 °C",
                    "Thin SO₂ atmosphere, ~1 nbar, collapsing in Jupiter's shadow",
                    "Voyager 1/2, Galileo, Juno (close flybys 2023–24)",
                ),
                vec![
                    feat(
                        "Loki Patera",
                        "Lava lake",
                        12.6,
                        51.2,
                        200.0,
                        "The most powerful volcano in the Solar System: a 200-km lava lake that overturns periodically.",
                    ),
                    feat(
                        "Pele",
                        "Volcano",
                        -18.7,
                        104.7,
                        30.0,
                        "Source of a 300-km-high plume that paints a red ring of sulfur 1,200 km across.",
                    ),
                    feat(
                        "Prometheus",
                        "Volcano",
                        -1.6,
                        -153.0,
                        28.0,
                        "A long-lived plume volcano active since Voyager.",
                    ),
                    feat(
                        "Tvashtar Paterae",
                        "Volcano",
                        63.0,
                        -124.0,
                        300.0,
                        "A chain of calderas whose 330-km plume was imaged by New Horizons in 2007.",
                    ),
                ],
                "USGS (Galileo SSI / Voyager colour merge)",
            ),
        },
        M {
            key: "europa",
            name: "Europa",
            parent: jupiter,
            radii: [1562.6, 1560.3, 1559.5],
            albedo: 0.67,
            surface: usgs("textures/europa.jpg", [0.98, 0.90, 0.80]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("europa")),
            info: info(
                "An ice-covered ocean world: beneath a crust 15–25 km thick lies a global salty ocean holding \
about twice as much water as all of Earth's oceans. Its young surface is crossed by reddish fractures and \
'chaos terrain' where the ice has broken and refrozen. Europa is a prime target in the search for life.",
                "Galilean moon",
                "Galileo Galilei, 8 January 1610",
                (
                    "≈ −160 °C at the equator",
                    "Tenuous O₂ exosphere",
                    "Voyager, Galileo, Juno flyby (2022); Europa Clipper (arrival 2030), JUICE flybys",
                ),
                vec![
                    feat(
                        "Conamara Chaos",
                        "Chaos terrain",
                        9.7,
                        86.3,
                        80.0,
                        "Rafts of ice that broke apart, drifted and refroze — evidence of warm ice or water near the surface.",
                    ),
                    feat(
                        "Pwyll",
                        "Impact crater",
                        -25.2,
                        88.6,
                        26.0,
                        "A young crater with bright rays extending over 1,000 km.",
                    ),
                    feat(
                        "Thera Macula",
                        "Chaos terrain",
                        -47.0,
                        179.0,
                        70.0,
                        "A dark region possibly above a lens of liquid water within the ice shell.",
                    ),
                ],
                "USGS (Voyager / Galileo SSI mosaic), tinted",
            ),
        },
        M {
            key: "ganymede",
            name: "Ganymede",
            parent: jupiter,
            radii: [2631.2; 3],
            albedo: 0.43,
            surface: usgs("textures/ganymede.jpg", [1.0, 1.0, 1.0]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("ganymede")),
            info: info(
                "The largest moon in the Solar System, bigger than Mercury, and the only one with its own \
magnetic field, which produces auroras. Dark, ancient cratered regions alternate with bright grooved terrain. \
A saltwater ocean is thought to lie ~150 km below the surface, sandwiched between layers of ice.",
                "Galilean moon",
                "Galileo Galilei, 7 January 1610",
                (
                    "−183 °C to −113 °C",
                    "Tenuous O₂ exosphere",
                    "Voyager, Galileo, Juno flyby (2021); JUICE (orbit 2034)",
                ),
                vec![
                    feat(
                        "Galileo Regio",
                        "Dark terrain",
                        35.0,
                        -145.0,
                        3200.0,
                        "The largest ancient dark region, ~4 billion years old, crossed by furrows.",
                    ),
                    feat("Osiris", "Rayed crater", -38.0, -166.0, 107.0, "A bright young crater with long rays."),
                ],
                "USGS (Voyager / Galileo SSI colour mosaic)",
            ),
        },
        M {
            key: "callisto",
            name: "Callisto",
            parent: jupiter,
            radii: [2410.3; 3],
            albedo: 0.22,
            surface: usgs("textures/callisto.jpg", [0.90, 0.82, 0.72]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("callisto")),
            info: info(
                "The most heavily cratered object known; its surface may be 4 billion years old. Callisto is \
only partially differentiated and lies outside the Laplace resonance, so it receives little tidal heating. \
Magnetometer data from Galileo suggest a subsurface ocean.",
                "Galilean moon",
                "Galileo Galilei, 7 January 1610",
                ("≈ −139 °C", "Tenuous CO₂ and O₂", "Voyager, Galileo; JUICE flybys"),
                vec![
                    feat(
                        "Valhalla",
                        "Multi-ring basin",
                        14.7,
                        -56.0,
                        3800.0,
                        "A bright 600-km centre surrounded by rings out to 1,900 km — the largest multi-ring structure in the Solar System.",
                    ),
                    feat(
                        "Asgard",
                        "Multi-ring basin",
                        32.0,
                        -140.0,
                        1700.0,
                        "The second-largest multi-ring basin on Callisto.",
                    ),
                ],
                "USGS (Voyager / Galileo SSI mosaic), tinted",
            ),
        },
        M {
            key: "amalthea",
            name: "Amalthea",
            parent: jupiter,
            radii: [125.0, 73.0, 64.0],
            albedo: 0.09,
            surface: procedural([0.55, 0.30, 0.20], 0.3, 1.0),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.12),
            rotation: None,
            info: info(
                "The reddest object in the Solar System, probably coloured by sulfur from Io. Its low density \
means it is a porous rubble pile, possibly icy, that may have formed farther from Jupiter.",
                "Inner (Amalthea) group",
                "E. E. Barnard, 9 September 1892 — the last moon discovered by direct visual observation",
                ("≈ −153 °C", none, "Voyager, Galileo (flyby at 160 km, 2002)"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "thebe",
            name: "Thebe",
            parent: jupiter,
            radii: [58.0, 49.0, 42.0],
            albedo: 0.047,
            surface: procedural([0.45, 0.30, 0.22], 0.3, 1.0),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.15),
            rotation: None,
            info: info(
                "A dark irregular inner moon whose dust feeds the outer gossamer ring.",
                "Inner (Amalthea) group",
                "Stephen Synnott, Voyager 1 images, 1979",
                ("—", none, "Voyager, Galileo"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "metis",
            name: "Metis",
            parent: jupiter,
            radii: [30.0, 20.0, 17.0],
            albedo: 0.061,
            surface: procedural([0.4, 0.33, 0.27], 0.3, 1.0),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.15),
            rotation: None,
            info: info(
                "The innermost moon of Jupiter, orbiting inside the synchronous orbit within the main ring, which it helps to feed.",
                "Inner (Amalthea) group",
                "Stephen Synnott, Voyager 1 images, 1979",
                ("—", none, "Voyager, Galileo"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "adrastea",
            name: "Adrastea",
            parent: jupiter,
            radii: [10.0, 8.0, 7.0],
            albedo: 0.1,
            surface: procedural([0.4, 0.33, 0.27], 0.3, 1.0),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.15),
            rotation: None,
            info: info(
                "Tiny moon at the outer edge of the main ring, the main source of its dust.",
                "Inner (Amalthea) group",
                "David Jewitt and Edward Danielson, Voyager 2 images, 1979",
                ("—", none, "Voyager, Galileo"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "himalia",
            name: "Himalia",
            parent: jupiter,
            radii: [85.0, 85.0, 85.0],
            albedo: 0.057,
            surface: procedural([0.35, 0.34, 0.33], 0.25, 1.0),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.12),
            rotation: Some(RotationSpec::Uniform {
                pole_ra_deg: ECLIPTIC_POLE.0,
                pole_dec_deg: ECLIPTIC_POLE.1,
                period_hours: 7.782,
                w0_deg: 0.0,
            }),
            info: info(
                "The largest irregular moon of Jupiter, probably a captured asteroid; parent of the prograde Himalia family.",
                "Himalia group (prograde irregular)",
                "Charles Dillon Perrine, Lick Observatory, 1904",
                ("≈ −149 °C", none, "Imaged by Cassini (2000) and New Horizons (2007)"),
                vec![],
                "Procedural surface",
            ),
        },
        // ---- Saturn
        M {
            key: "mimas",
            name: "Mimas",
            parent: saturn,
            radii: [207.8, 196.7, 190.6],
            albedo: 0.962,
            surface: procedural(icy, 0.25, 1.4),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("mimas")),
            info: info(
                "A small icy moon dominated by the 139-km crater Herschel, which gives it a resemblance to the Death \
Star. Mimas' gravity clears the Cassini Division in the rings through a 2:1 resonance. In 2024 Cassini data \
revealed a young ocean hidden under its cratered ice shell.",
                "Major moon of Saturn",
                "William Herschel, 17 September 1789",
                ("≈ −209 °C", none, "Voyager, Cassini"),
                vec![feat(
                    "Herschel",
                    "Impact crater",
                    1.6,
                    -111.8,
                    139.0,
                    "A crater one third of Mimas' diameter, with walls 5 km high and a central peak.",
                )],
                "Procedural surface",
            ),
        },
        M {
            key: "enceladus",
            name: "Enceladus",
            parent: saturn,
            radii: [256.6, 251.4, 248.3],
            albedo: 1.375,
            surface: usgs("textures/enceladus.jpg", [0.97, 0.98, 1.0]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("enceladus")),
            info: info(
                "The most reflective body in the Solar System. Geysers at its south pole vent water vapour and \
ice grains from a global subsurface ocean, feeding Saturn's E ring. Cassini flew through the plumes and found \
salts, silica, organic molecules and molecular hydrogen — the ingredients for a habitable environment.",
                "Major moon of Saturn",
                "William Herschel, 28 August 1789",
                (
                    "≈ −198 °C; 'tiger stripes' up to −93 °C",
                    "Water vapour plumes over the south pole",
                    "Voyager, Cassini (23 flybys, closest 25 km)",
                ),
                vec![
                    feat(
                        "Tiger stripes",
                        "Active fractures",
                        -82.0,
                        0.0,
                        130.0,
                        "Four parallel fractures (Alexandria, Cairo, Baghdad, Damascus Sulci) venting the plumes.",
                    ),
                    feat(
                        "Baghdad Sulcus",
                        "Active fracture",
                        -82.0,
                        -30.0,
                        130.0,
                        "The most active of the tiger stripes.",
                    ),
                ],
                "USGS (Cassini ISS mosaic)",
            ),
        },
        M {
            key: "tethys",
            name: "Tethys",
            parent: saturn,
            radii: [538.4, 528.3, 526.3],
            albedo: 1.229,
            surface: usgs("textures/tethys.jpg", [0.97, 0.97, 0.97]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("tethys")),
            info: info(
                "Almost pure water ice. A 445-km impact basin, Odysseus, and a canyon system 2,000 km long, \
Ithaca Chasma, mark its surface. Two Trojan moons, Telesto and Calypso, share its orbit.",
                "Major moon of Saturn",
                "Giovanni Domenico Cassini, 21 March 1684",
                ("≈ −187 °C", none, "Voyager, Cassini"),
                vec![
                    feat(
                        "Odysseus",
                        "Impact basin",
                        32.8,
                        -128.9,
                        445.0,
                        "A huge, relaxed crater two fifths of Tethys' diameter.",
                    ),
                    feat(
                        "Ithaca Chasma",
                        "Canyon system",
                        -3.0,
                        0.0,
                        2000.0,
                        "A valley up to 100 km wide and 3 km deep, running three quarters around the moon.",
                    ),
                ],
                "USGS Astrogeology, Cassini ISS / Voyager mosaic (public domain)",
            ),
        },
        M {
            key: "dione",
            name: "Dione",
            parent: saturn,
            radii: [563.4, 561.3, 559.6],
            albedo: 0.998,
            surface: usgs("textures/dione.jpg", [0.95, 0.95, 0.95]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("dione")),
            info: info(
                "An icy moon whose trailing hemisphere is cut by bright ice cliffs hundreds of metres high — the \
'wispy terrain'. Cassini detected a thin oxygen exosphere and gravity hints of a deep ocean.",
                "Major moon of Saturn",
                "Giovanni Domenico Cassini, 21 March 1684",
                ("≈ −186 °C", "Very thin O₂⁺ exosphere", "Voyager, Cassini"),
                vec![feat(
                    "Wispy terrain",
                    "Ice cliffs",
                    0.0,
                    90.0,
                    1000.0,
                    "Bright tectonic fractures (chasmata) on the trailing hemisphere.",
                )],
                "USGS (Cassini / Voyager mosaic)",
            ),
        },
        M {
            key: "rhea",
            name: "Rhea",
            parent: saturn,
            radii: [765.0, 763.1, 762.4],
            albedo: 0.949,
            surface: usgs("textures/rhea.jpg", [0.95, 0.95, 0.95]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("rhea")),
            info: info(
                "Saturn's second-largest moon, a cold, heavily cratered ball of ice and rock. Like Dione it has \
bright wispy cliffs on its trailing side and a tenuous oxygen–CO₂ exosphere.",
                "Major moon of Saturn",
                "Giovanni Domenico Cassini, 23 December 1672",
                ("≈ −174 °C (day)", "Tenuous O₂ and CO₂ exosphere", "Voyager, Cassini"),
                vec![feat(
                    "Inktomi",
                    "Rayed crater",
                    -14.1,
                    -112.1,
                    48.0,
                    "Young bright-rayed crater, nicknamed 'the Splat'.",
                )],
                "USGS Astrogeology, Cassini ISS / Voyager mosaic (public domain)",
            ),
        },
        M {
            key: "titan",
            name: "Titan",
            parent: saturn,
            radii: [2574.76; 3],
            albedo: 0.22,
            surface: usgs("textures/titan.jpg", [0.80, 0.62, 0.42]),
            photometry: Photometry::Lambert,
            irregular: None,
            rotation: Some(iau("titan")),
            info: info(
                "The only moon with a dense atmosphere — 1.5 times Earth's surface pressure — and the only place \
besides Earth with stable liquid on its surface: seas of methane and ethane near the poles. An orange \
photochemical haze hides the surface in visible light. Rain, rivers, dunes and lakes form a methane cycle that \
mirrors Earth's water cycle; a water ocean lies beneath the icy crust.",
                "Major moon of Saturn",
                "Christiaan Huygens, 25 March 1655",
                (
                    "≈ −179 °C (94 K)",
                    "≈ 95% N₂, 5% CH₄; 146.7 kPa at the surface; thick organic haze",
                    "Pioneer 11, Voyager 1, Cassini (127 flybys), Huygens probe (landed 14 January 2005). Dragonfly rotorcraft (arrival 2034)",
                ),
                vec![
                    feat(
                        "Kraken Mare",
                        "Hydrocarbon sea",
                        68.0,
                        -50.0,
                        1170.0,
                        "The largest sea, ~400,000 km² of liquid methane and ethane.",
                    ),
                    feat(
                        "Ligeia Mare",
                        "Hydrocarbon sea",
                        79.0,
                        -248.0 + 360.0,
                        500.0,
                        "Second-largest sea, mostly methane; Cassini radar measured depths of 160 m.",
                    ),
                    feat(
                        "Huygens landing site",
                        "Landing site",
                        -10.25,
                        167.66,
                        0.0,
                        "Where the Huygens probe touched down on a plain of icy pebbles.",
                    ),
                    feat(
                        "Shangri-La",
                        "Dune field",
                        -10.0,
                        -165.0,
                        2000.0,
                        "A dark equatorial sea of longitudinal dunes of organic sand.",
                    ),
                ],
                "USGS Astrogeology, Cassini ISS near-infrared mosaic (public domain); hide atmospheres to see the surface",
            ),
        },
        M {
            key: "hyperion",
            name: "Hyperion",
            parent: saturn,
            radii: [180.1, 133.0, 102.7],
            albedo: 0.3,
            surface: procedural([0.62, 0.55, 0.45], 0.5, 2.5),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.30),
            rotation: Some(RotationSpec::Uniform {
                pole_ra_deg: 40.6,
                pole_dec_deg: 83.5,
                period_hours: 13.0 * 24.0,
                w0_deg: 0.0,
            }),
            info: info(
                "A porous, sponge-like moon that tumbles chaotically: its rotation is unpredictable because of \
its elongated shape and the 4:3 resonance with Titan. Its low density means it is about 40% empty space. The \
rotation shown is illustrative.",
                "Major moon of Saturn",
                "William Cranch Bond, George Phillips Bond and William Lassell, 1848",
                ("≈ −180 °C", none, "Voyager 2, Cassini"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "iapetus",
            name: "Iapetus",
            parent: saturn,
            radii: [745.7, 745.7, 712.1],
            albedo: 0.6,
            surface: usgs("textures/iapetus.jpg", [1.0, 0.94, 0.84]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("iapetus")),
            info: info(
                "The 'yin-yang' moon: its leading hemisphere (Cassini Regio) is as dark as coal while the trailing \
side is as bright as snow, a contrast amplified by thermal migration of ice. An equatorial ridge up to 20 km \
high gives it a walnut shape. Its orbit is inclined 15° to Saturn's equator. The dichotomy has been \
re-applied to the albedo-normalised USGS mosaic.",
                "Major moon of Saturn",
                "Giovanni Domenico Cassini, 25 October 1671",
                ("−143 °C (dark side) to −183 °C", none, "Voyager, Cassini (close flyby 2007)"),
                vec![
                    feat(
                        "Cassini Regio",
                        "Dark region",
                        0.0,
                        -90.0,
                        3000.0,
                        "Dark reddish material covering the leading hemisphere.",
                    ),
                    feat(
                        "Equatorial ridge",
                        "Mountain ridge",
                        0.0,
                        -180.0,
                        1300.0,
                        "A ridge up to 20 km high along the equator.",
                    ),
                    feat("Turgis", "Impact basin", 17.0, -28.0, 580.0, "One of the largest basins on Iapetus."),
                ],
                "USGS (Cassini / Voyager mosaic) with reconstructed albedo dichotomy",
            ),
        },
        M {
            key: "phoebe",
            name: "Phoebe",
            parent: saturn,
            radii: [109.4, 108.5, 101.8],
            albedo: 0.081,
            surface: procedural([0.28, 0.27, 0.26], 0.3, 1.5),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.10),
            rotation: Some(RotationSpec::Uniform {
                pole_ra_deg: 356.9,
                pole_dec_deg: 78.0,
                period_hours: 9.273_6,
                w0_deg: 0.0,
            }),
            info: info(
                "A dark retrograde moon, probably a captured Kuiper Belt object. Dust from Phoebe forms a vast, \
tilted ring that extends to millions of km and coats Iapetus' leading face.",
                "Norse group (retrograde irregular)",
                "William Henry Pickering, 1899 — the first moon found photographically",
                ("≈ −198 °C", none, "Cassini (flyby 2004)"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "pan",
            name: "Pan",
            parent: saturn,
            radii: [17.2, 15.4, 10.4],
            albedo: 0.5,
            surface: procedural([0.75, 0.72, 0.68], 0.2, 0.2),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.20),
            rotation: None,
            info: info(
                "A walnut-shaped moon orbiting inside the Encke Gap, which it keeps clear. Its equatorial ridge is \
built from ring particles.",
                "Ring moon of Saturn",
                "Mark Showalter, in Voyager 2 images, 1990",
                ("—", none, "Cassini"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "daphnis",
            name: "Daphnis",
            parent: saturn,
            radii: [4.9, 4.2, 2.8],
            albedo: 0.5,
            surface: procedural([0.75, 0.72, 0.68], 0.2, 0.2),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.2),
            rotation: None,
            info: info(
                "A 8-km moon in the Keeler Gap; its slightly inclined orbit raises waves on the gap's edges that \
cast shadows near equinox.",
                "Ring moon of Saturn",
                "Cassini Imaging Team, 2005",
                ("—", none, "Cassini"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "atlas",
            name: "Atlas",
            parent: saturn,
            radii: [20.4, 17.7, 9.3],
            albedo: 0.4,
            surface: procedural([0.75, 0.72, 0.68], 0.2, 0.2),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.2),
            rotation: None,
            info: info(
                "A flying-saucer-shaped moon just outside the A ring.",
                "Ring moon of Saturn",
                "Richard Terrile, Voyager 1 images, 1980",
                ("—", none, "Voyager, Cassini"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "prometheus",
            name: "Prometheus",
            parent: saturn,
            radii: [68.2, 41.6, 28.2],
            albedo: 0.6,
            surface: procedural([0.75, 0.72, 0.68], 0.25, 0.6),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.2),
            rotation: None,
            info: info(
                "Inner shepherd of the F ring; every 14.7 hours its gravity pulls streamers out of the ring.",
                "Ring moon of Saturn",
                "Stewart Collins and others, Voyager 1, 1980",
                ("—", none, "Voyager, Cassini"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "pandora",
            name: "Pandora",
            parent: saturn,
            radii: [52.2, 40.8, 31.5],
            albedo: 0.5,
            surface: procedural([0.75, 0.72, 0.68], 0.25, 0.8),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.2),
            rotation: None,
            info: info(
                "Outer shepherd of the F ring.",
                "Ring moon of Saturn",
                "Stewart Collins and others, Voyager 1, 1980",
                ("—", none, "Voyager, Cassini"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "janus",
            name: "Janus",
            parent: saturn,
            radii: [101.7, 93.0, 76.3],
            albedo: 0.71,
            surface: procedural([0.72, 0.70, 0.66], 0.25, 1.0),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.12),
            rotation: None,
            info: info(
                "Janus and Epimetheus share almost the same orbit: every four years, as the inner one catches up, \
they swap orbits without ever colliding — a unique co-orbital dance.",
                "Co-orbital moon of Saturn",
                "Audouin Dollfus, 15 December 1966",
                ("≈ −195 °C", none, "Voyager, Cassini"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "epimetheus",
            name: "Epimetheus",
            parent: saturn,
            radii: [64.9, 57.3, 53.0],
            albedo: 0.73,
            surface: procedural([0.72, 0.70, 0.66], 0.25, 1.0),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.12),
            rotation: None,
            info: info(
                "Co-orbital partner of Janus; the two swap orbits every four years.",
                "Co-orbital moon of Saturn",
                "Richard Walker, 18 December 1966 (confirmed 1978)",
                ("≈ −195 °C", none, "Voyager, Cassini"),
                vec![],
                "Procedural surface",
            ),
        },
        // ---- Uranus
        M {
            key: "miranda",
            name: "Miranda",
            parent: uranus,
            radii: [240.4, 234.2, 232.9],
            albedo: 0.32,
            surface: procedural([0.62, 0.62, 0.62], 0.45, 0.8),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("miranda")),
            info: info(
                "A patchwork world of grooved 'coronae' and cliffs, including Verona Rupes, which at up to 20 km \
may be the tallest cliff in the Solar System. Its geology suggests tidal heating in the past.",
                "Major moon of Uranus",
                "Gerard Kuiper, 16 February 1948",
                ("≈ −187 °C", none, "Voyager 2 (1986)"),
                vec![feat(
                    "Verona Rupes",
                    "Cliff",
                    -18.3,
                    347.8 - 360.0,
                    116.0,
                    "A fault scarp 5–20 km high; a rock dropped from the top would fall for ~12 minutes.",
                )],
                "Procedural surface",
            ),
        },
        M {
            key: "ariel",
            name: "Ariel",
            parent: uranus,
            radii: [581.1, 577.9, 577.7],
            albedo: 0.53,
            surface: procedural([0.62, 0.61, 0.60], 0.35, 0.9),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("ariel")),
            info: info(
                "The brightest and possibly youngest surface among Uranus' major moons, with networks of rift \
valleys and smooth plains — signs of past cryovolcanism.",
                "Major moon of Uranus",
                "William Lassell, 24 October 1851",
                ("≈ −213 °C", none, "Voyager 2 (1986)"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "umbriel",
            name: "Umbriel",
            parent: uranus,
            radii: [584.7; 3],
            albedo: 0.26,
            surface: procedural([0.40, 0.40, 0.40], 0.3, 1.3),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("umbriel")),
            info: info(
                "The darkest large Uranian moon, old and heavily cratered. A bright ring, Wunda, sits on the floor \
of a crater near its equator.",
                "Major moon of Uranus",
                "William Lassell, 24 October 1851",
                ("≈ −198 °C", none, "Voyager 2 (1986)"),
                vec![feat(
                    "Wunda",
                    "Crater with bright ring",
                    -7.9,
                    273.6 - 360.0,
                    131.0,
                    "A crater with an unexplained bright annulus on its floor.",
                )],
                "Procedural surface",
            ),
        },
        M {
            key: "titania",
            name: "Titania",
            parent: uranus,
            radii: [788.9; 3],
            albedo: 0.35,
            surface: procedural([0.55, 0.53, 0.52], 0.35, 1.0),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("titania")),
            info: info(
                "Uranus' largest moon, with huge fault canyons such as Messina Chasma, 1,500 km long, formed as its \
interior expanded on freezing.",
                "Major moon of Uranus",
                "William Herschel, 11 January 1787",
                ("≈ −203 °C", none, "Voyager 2 (1986)"),
                vec![feat(
                    "Messina Chasma",
                    "Canyon",
                    -33.3,
                    335.0 - 360.0,
                    1490.0,
                    "The largest fault valley on Titania.",
                )],
                "Procedural surface",
            ),
        },
        M {
            key: "oberon",
            name: "Oberon",
            parent: uranus,
            radii: [761.4; 3],
            albedo: 0.31,
            surface: procedural([0.50, 0.47, 0.45], 0.35, 1.3),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("oberon")),
            info: info(
                "The outermost major moon of Uranus, old and heavily cratered, with dark material on crater floors \
and a mountain ~11 km high on the limb.",
                "Major moon of Uranus",
                "William Herschel, 11 January 1787",
                ("≈ −198 °C", none, "Voyager 2 (1986)"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "puck",
            name: "Puck",
            parent: uranus,
            radii: [81.0; 3],
            albedo: 0.104,
            surface: procedural([0.35, 0.35, 0.35], 0.3, 1.2),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.08),
            rotation: None,
            info: info(
                "The largest of Uranus' small inner moons, dark and cratered.",
                "Inner moon of Uranus (Portia group)",
                "Stephen Synnott, Voyager 2 images, 30 December 1985",
                ("—", none, "Voyager 2"),
                vec![],
                "Procedural surface",
            ),
        },
        // ---- Neptune
        M {
            key: "triton",
            name: "Triton",
            parent: neptune,
            radii: [1352.6; 3],
            albedo: 0.719,
            surface: usgs("textures/triton.jpg", [1.0, 1.0, 1.0]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("triton")),
            info: info(
                "The only large moon on a retrograde orbit, almost certainly a captured Kuiper Belt object. Voyager 2 \
saw nitrogen geysers rising 8 km and a young surface including 'cantaloupe terrain'. Tides are slowly dragging \
Triton toward Neptune, where it will be torn apart in ~3.6 billion years.",
                "Major moon of Neptune (retrograde)",
                "William Lassell, 10 October 1846 — 17 days after Neptune itself",
                (
                    "≈ −235 °C (38 K), among the coldest surfaces measured",
                    "Thin N₂ atmosphere, ~1.4 Pa",
                    "Voyager 2 (1989)",
                ),
                vec![feat(
                    "Cantaloupe terrain",
                    "Terrain",
                    20.0,
                    330.0 - 360.0,
                    1000.0,
                    "Dimpled terrain possibly formed by diapirism in the ice crust.",
                )],
                "USGS Astrogeology, Voyager 2 colour mosaic (public domain; colours toned down, unimaged north filled)",
            ),
        },
        M {
            key: "nereid",
            name: "Nereid",
            parent: neptune,
            radii: [170.0; 3],
            albedo: 0.155,
            surface: procedural([0.45, 0.45, 0.45], 0.3, 1.0),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.1),
            rotation: Some(RotationSpec::Uniform {
                pole_ra_deg: ECLIPTIC_POLE.0,
                pole_dec_deg: ECLIPTIC_POLE.1,
                period_hours: 11.594,
                w0_deg: 0.0,
            }),
            info: info(
                "One of the most eccentric orbits of any moon (e = 0.75): its distance from Neptune varies \
between 1.4 and 9.6 million km.",
                "Irregular moon of Neptune",
                "Gerard Kuiper, 1 May 1949",
                ("—", none, "Voyager 2 (distant)"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "proteus",
            name: "Proteus",
            parent: neptune,
            radii: [212.0, 195.0, 198.0],
            albedo: 0.096,
            surface: procedural([0.35, 0.35, 0.35], 0.3, 1.5),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.12),
            rotation: None,
            info: info(
                "Among the largest bodies that are not round: almost as big as a body can be before gravity pulls it into a sphere.",
                "Inner moon of Neptune",
                "Voyager 2 images, June 1989",
                ("≈ −222 °C", none, "Voyager 2"),
                vec![],
                "Procedural surface",
            ),
        },
        // ---- Pluto
        M {
            key: "charon",
            name: "Charon",
            parent: pluto,
            radii: [606.0; 3],
            albedo: 0.41,
            surface: usgs("textures/charon.jpg", [1.0, 0.97, 0.94]),
            photometry: Photometry::LunarLambert,
            irregular: None,
            rotation: Some(iau("charon")),
            info: info(
                "Half Pluto's size, so large that the pair orbit a point in space between them and each keeps the \
same face toward the other. Its north pole is stained red by tholins made from methane escaping Pluto. A belt \
of canyons longer than the Grand Canyon girdles the moon.",
                "Moon of Pluto",
                "James Christy, 22 June 1978",
                ("≈ −220 °C", none, "New Horizons (flyby 2015)"),
                vec![
                    feat(
                        "Mordor Macula",
                        "Polar red region",
                        85.0,
                        0.0,
                        475.0,
                        "Dark red tholins condensed from Pluto's escaping methane.",
                    ),
                    feat(
                        "Serenity Chasma",
                        "Canyon",
                        3.0,
                        30.0,
                        1100.0,
                        "Part of a chain of canyons ~1,800 km long and up to 7.5 km deep.",
                    ),
                ],
                "USGS (New Horizons LORRI/MVIC mosaic), red polar tint added",
            ),
        },
        M {
            key: "nix",
            name: "Nix",
            parent: pluto,
            radii: [25.0, 17.5, 16.5],
            albedo: 0.56,
            surface: procedural([0.75, 0.73, 0.72], 0.2, 0.5),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.15),
            rotation: Some(RotationSpec::Uniform {
                pole_ra_deg: ECLIPTIC_POLE.0,
                pole_dec_deg: ECLIPTIC_POLE.1,
                period_hours: 43.9,
                w0_deg: 0.0,
            }),
            info: info(
                "A small moon that tumbles chaotically in the shifting gravity of the Pluto–Charon pair.",
                "Moon of Pluto",
                "Hubble Space Telescope Pluto Companion Search Team, 2005",
                ("—", none, "New Horizons"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "hydra",
            name: "Hydra",
            parent: pluto,
            radii: [25.5, 18.0, 15.5],
            albedo: 0.83,
            surface: procedural([0.80, 0.80, 0.80], 0.2, 0.5),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.15),
            rotation: Some(RotationSpec::Uniform {
                pole_ra_deg: ECLIPTIC_POLE.0,
                pole_dec_deg: ECLIPTIC_POLE.1,
                period_hours: 10.3,
                w0_deg: 0.0,
            }),
            info: info(
                "The outermost known moon of Pluto, with a surface of nearly pure water ice; it spins every 10 hours.",
                "Moon of Pluto",
                "Hubble Space Telescope Pluto Companion Search Team, 2005",
                ("—", none, "New Horizons"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "kerberos",
            name: "Kerberos",
            parent: pluto,
            radii: [9.5, 5.0, 4.5],
            albedo: 0.56,
            surface: procedural([0.7, 0.7, 0.7], 0.2, 0.3),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.2),
            rotation: Some(RotationSpec::Uniform {
                pole_ra_deg: ECLIPTIC_POLE.0,
                pole_dec_deg: ECLIPTIC_POLE.1,
                period_hours: 5.31,
                w0_deg: 0.0,
            }),
            info: info(
                "A double-lobed small moon between Nix and Hydra.",
                "Moon of Pluto",
                "Mark Showalter et al., Hubble, 2011",
                ("—", none, "New Horizons"),
                vec![],
                "Procedural surface",
            ),
        },
        M {
            key: "styx",
            name: "Styx",
            parent: pluto,
            radii: [8.0, 4.5, 4.0],
            albedo: 0.65,
            surface: procedural([0.7, 0.7, 0.7], 0.2, 0.3),
            photometry: Photometry::LunarLambert,
            irregular: Some(0.2),
            rotation: Some(RotationSpec::Uniform {
                pole_ra_deg: ECLIPTIC_POLE.0,
                pole_dec_deg: ECLIPTIC_POLE.1,
                period_hours: 77.2,
                w0_deg: 0.0,
            }),
            info: info(
                "The smallest and innermost of Pluto's small moons.",
                "Moon of Pluto",
                "Mark Showalter et al., Hubble, 2012",
                ("—", none, "New Horizons"),
                vec![],
                "Procedural surface",
            ),
        },
    ];
    let _ = rocky;

    for m in moons {
        let parent_key = cx.bodies[m.parent].key.clone();
        let rec = cx.sats.get(m.key).ok_or_else(|| format!("satellites.json has no entry for {}", m.key))?;
        let orbit = rec.orbit(parent_pole(&parent_key)).ok_or_else(|| format!("incomplete elements for {}", m.key))?;
        let mut b = body(m.key, m.name, BodyKind::Moon, Some(m.parent), m.radii);
        b.gm_km3_s2 = rec.gm.filter(|g| *g > 0.0);
        b.density_g_cm3 = rec.density;
        if let Some(r) = rec.radius {
            b.mean_radius_km = r;
        }
        b.geometric_albedo = Some(m.albedo);
        b.orbit = OrbitSpec::Kepler(orbit);
        b.rotation = m.rotation.unwrap_or(RotationSpec::Synchronous);
        b.surface = m.surface;
        b.photometry = m.photometry;
        if let Some(r) = m.irregular {
            b.shape = ShapeSpec::Irregular { roughness: r };
        }
        b.info = m.info;
        if m.key == "titan" {
            // Haze optical depth ≈ 3 in the visible (Tomasko et al. 2005) hides the surface. The tholin
            // haze absorbs strongly in the blue: its single-scattering albedo falls from ≈0.95 in the
            // red to ≈0.6 in the blue (Tomasko et al. 2008). The shader's absorption follows the
            // Rayleigh profile, so that profile is given the haze scale height and the absorption is
            // chosen to keep the extinction grey while the scattering albedo carries the colour.
            b.atmosphere = Some(AtmosphereSpec {
                height_km: 600.0,
                rayleigh: [0.6e-4, 1.3e-4, 3.2e-4],
                rayleigh_scale_km: 55.0,
                mie: 5.0e-2,
                mie_scale_km: 55.0,
                mie_g: 0.65,
                mie_color: [1.0, 0.55, 0.24],
                absorption: [0.0, 0.025, 0.042],
            });
        }
        cx.add(b);
    }
    Ok(())
}

/// Classification of the remaining moons by orbit, following the usual dynamical groups.
fn moon_group(parent: &str, k: &KeplerOrbit) -> &'static str {
    let retro = k.i_deg > 90.0;
    let a = k.a_km;
    match parent {
        "jupiter" => {
            if a < 250_000.0 {
                "Inner (Amalthea) group"
            } else if retro {
                if k.i_deg > 160.0 {
                    "Carme group (retrograde irregular)"
                } else if a < 22_000_000.0 {
                    "Ananke group (retrograde irregular)"
                } else {
                    "Pasiphae group (retrograde irregular)"
                }
            } else if (10_000_000.0..13_500_000.0).contains(&a) {
                "Himalia group (prograde irregular)"
            } else if a < 9_000_000.0 {
                "Themisto (prograde irregular)"
            } else if k.i_deg > 45.0 {
                "Carpo group (prograde irregular)"
            } else {
                "Prograde irregular"
            }
        }
        "saturn" => {
            if a < 500_000.0 {
                if a < 200_000.0 { "Ring moon / inner moonlet" } else { "Inner moon (Alkyonides / Trojan)" }
            } else if retro {
                "Norse group (retrograde irregular)"
            } else if k.i_deg > 40.0 && k.i_deg < 52.0 {
                "Inuit group (prograde irregular)"
            } else if k.i_deg > 30.0 && k.i_deg <= 40.0 {
                "Gallic group (prograde irregular)"
            } else {
                "Prograde irregular"
            }
        }
        "uranus" => {
            if a < 100_000.0 {
                "Inner moon (Portia group)"
            } else if retro {
                "Retrograde irregular"
            } else {
                "Prograde irregular"
            }
        }
        "neptune" => {
            if a < 150_000.0 {
                "Inner regular moon"
            } else if retro {
                "Retrograde irregular"
            } else {
                "Prograde irregular"
            }
        }
        "pluto" => "Moon of Pluto",
        "mars" => "Moon of Mars",
        _ => "Moon",
    }
}

fn remaining_moons(cx: &mut Ctx, records: &[SatelliteRecord]) -> Result<(), String> {
    for rec in records {
        let key = rec.name.to_lowercase();
        if cx.bodies.iter().any(|b| b.key == key) {
            continue;
        }
        let parent_key = rec.parent.to_lowercase();
        let Some(parent) = cx.bodies.iter().position(|b| b.key == parent_key) else { continue };
        let Some(orbit) = rec.orbit(parent_pole(&parent_key)) else { continue };
        let (radius, known) = match rec.radius {
            Some(r) if r > 0.0 => (r, true),
            _ => (2.0, false),
        };
        let mut b = body(&key, &rec.name, BodyKind::Moon, Some(parent), [radius; 3]);
        b.radius_known = known;
        b.gm_km3_s2 = rec.gm.filter(|g| *g > 0.0);
        b.density_g_cm3 = rec.density;
        b.orbit = OrbitSpec::Kepler(orbit);
        b.major = false;
        b.shape = ShapeSpec::Irregular { roughness: if radius < 50.0 { 0.22 } else { 0.12 } };
        let regular = orbit.a_km < 3_000_000.0 && orbit.i_deg < 20.0;
        b.rotation = if regular {
            RotationSpec::Synchronous
        } else {
            // Rotation periods of most irregular moons are unknown; most measured ones spin in 5–15 h.
            RotationSpec::Uniform {
                pole_ra_deg: ECLIPTIC_POLE.0,
                pole_dec_deg: ECLIPTIC_POLE.1,
                period_hours: 10.0,
                w0_deg: 0.0,
            }
        };
        let gray = 0.30 + 0.25 * ((orbit.a_km.ln() * 7.0).sin() * 0.5 + 0.5) as f32;
        b.surface = procedural([gray, gray * 0.97, gray * 0.93], 0.3, 1.2);
        b.info.group = moon_group(&parent_key, &orbit).to_string();
        b.info.map_credit = "Procedural surface";
        cx.add(b);
    }
    Ok(())
}
