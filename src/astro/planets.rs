use crate::astro::AU_KM;
use crate::astro::kepler::OrbitalElements;
use bevy::math::DVec3;

/// The eight planets (plus the Earth–Moon barycentre) modelled by the
/// JPL approximate-positions algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Planet {
    Mercury,
    Venus,
    EarthMoonBarycenter,
    Mars,
    Jupiter,
    Saturn,
    Uranus,
    Neptune,
}

impl Planet {
    /// All eight planets in order.
    pub const ALL: [Planet; 8] = [
        Planet::Mercury,
        Planet::Venus,
        Planet::EarthMoonBarycenter,
        Planet::Mars,
        Planet::Jupiter,
        Planet::Saturn,
        Planet::Uranus,
        Planet::Neptune,
    ];
}

/// Raw element data from JPL Table 2a (Standish & Williams).
struct ElementData {
    a: f64,
    a_rate: f64,
    e: f64,
    e_rate: f64,
    i: f64,
    i_rate: f64,
    l: f64,
    l_rate: f64,
    varpi: f64,
    varpi_rate: f64,
    omega: f64,
    omega_rate: f64,
}

/// Extra periodic terms for mean anomaly (JPL Table 2b).
struct ExtraTerm {
    b: f64,
    c: f64,
    s: f64,
    f: f64,
}

fn element_data(p: Planet) -> ElementData {
    match p {
        Planet::Mercury => ElementData {
            a: 0.387_098_43,
            a_rate: 0.0,
            e: 0.205_636_61,
            e_rate: 0.000_021_23,
            i: 7.005_594_32,
            i_rate: -0.005_901_58,
            l: 252.251_667_24,
            l_rate: 149_472.674_866_23,
            varpi: 77.457_718_95,
            varpi_rate: 0.159_400_13,
            omega: 48.339_618_19,
            omega_rate: -0.122_141_82,
        },
        Planet::Venus => ElementData {
            a: 0.723_321_02,
            a_rate: -0.000_000_26,
            e: 0.006_763_99,
            e_rate: -0.000_051_07,
            i: 3.397_775_45,
            i_rate: 0.000_434_94,
            l: 181.979_708_50,
            l_rate: 58_517.815_602_60,
            varpi: 131.767_557_13,
            varpi_rate: 0.056_796_48,
            omega: 76.672_614_96,
            omega_rate: -0.272_741_74,
        },
        Planet::EarthMoonBarycenter => ElementData {
            a: 1.000_000_18,
            a_rate: -0.000_000_03,
            e: 0.016_731_63,
            e_rate: -0.000_036_61,
            i: -0.000_543_46,
            i_rate: -0.013_371_78,
            l: 100.466_915_72,
            l_rate: 35_999.373_063_29,
            varpi: 102.930_058_85,
            varpi_rate: 0.317_952_60,
            omega: -5.112_603_89,
            omega_rate: -0.241_238_56,
        },
        Planet::Mars => ElementData {
            a: 1.523_712_43,
            a_rate: 0.000_000_97,
            e: 0.093_365_11,
            e_rate: 0.000_091_49,
            i: 1.851_818_69,
            i_rate: -0.007_247_57,
            l: -4.568_131_64,
            l_rate: 19_140.299_342_43,
            varpi: -23.917_447_84,
            varpi_rate: 0.452_236_25,
            omega: 49.713_209_84,
            omega_rate: -0.268_524_31,
        },
        Planet::Jupiter => ElementData {
            a: 5.202_480_19,
            a_rate: -0.000_028_64,
            e: 0.048_535_90,
            e_rate: 0.000_180_26,
            i: 1.298_614_16,
            i_rate: -0.003_226_99,
            l: 34.334_791_52,
            l_rate: 3_034.903_717_57,
            varpi: 14.274_952_44,
            varpi_rate: 0.181_991_96,
            omega: 100.292_826_54,
            omega_rate: 0.130_246_19,
        },
        Planet::Saturn => ElementData {
            a: 9.541_498_83,
            a_rate: -0.000_030_65,
            e: 0.055_508_25,
            e_rate: -0.000_320_44,
            i: 2.494_241_02,
            i_rate: 0.004_519_69,
            l: 50.075_713_29,
            l_rate: 1_222.114_947_24,
            varpi: 92.861_360_63,
            varpi_rate: 0.541_794_78,
            omega: 113.639_987_02,
            omega_rate: -0.250_150_02,
        },
        Planet::Uranus => ElementData {
            a: 19.187_979_48,
            a_rate: -0.000_204_55,
            e: 0.046_857_40,
            e_rate: -0.000_015_50,
            i: 0.772_981_27,
            i_rate: -0.001_801_55,
            l: 314.202_766_25,
            l_rate: 428.495_125_95,
            varpi: 172.434_044_41,
            varpi_rate: 0.092_669_85,
            omega: 73.962_502_15,
            omega_rate: 0.057_396_99,
        },
        Planet::Neptune => ElementData {
            a: 30.069_527_52,
            a_rate: 0.000_064_47,
            e: 0.008_954_39,
            e_rate: 0.000_008_18,
            i: 1.770_055_20,
            i_rate: 0.000_224_00,
            l: 304.222_892_87,
            l_rate: 218.465_153_14,
            varpi: 46.681_587_24,
            varpi_rate: 0.010_099_38,
            omega: 131.786_358_53,
            omega_rate: -0.006_063_02,
        },
    }
}

fn extra_term(p: Planet) -> Option<ExtraTerm> {
    match p {
        Planet::Jupiter => Some(ExtraTerm { b: -0.000_124_52, c: 0.060_640_60, s: -0.356_354_38, f: 38.351_25 }),
        Planet::Saturn => Some(ExtraTerm { b: 0.000_258_99, c: -0.134_344_69, s: 0.873_201_47, f: 38.351_25 }),
        Planet::Uranus => Some(ExtraTerm { b: 0.000_583_31, c: -0.977_318_48, s: 0.176_892_45, f: 7.670_25 }),
        Planet::Neptune => Some(ExtraTerm { b: -0.000_413_48, c: 0.683_463_18, s: -0.101_625_47, f: 7.670_25 }),
        _ => None,
    }
}

/// Heliocentric osculating-like mean elements at Julian Date *jd* (TDB),
/// in ecliptic J2000 coordinates. Semi-major axis is in km; angles in radians.
pub fn mean_elements(p: Planet, jd: f64) -> OrbitalElements {
    let t = (jd - crate::astro::time::J2000_JD) / crate::astro::time::DAYS_PER_CENTURY;
    let d = element_data(p);

    // Linear rates.
    let a_au = d.a + d.a_rate * t;
    let e = d.e + d.e_rate * t;
    let i_deg = d.i + d.i_rate * t;
    let l_deg = d.l + d.l_rate * t;
    let varpi_deg = d.varpi + d.varpi_rate * t;
    let omega_deg = d.omega + d.omega_rate * t;

    // Mean anomaly (degrees).
    let mut m_deg = l_deg - varpi_deg;

    // Extra periodic terms for Jupiter through Neptune.
    if let Some(extra) = extra_term(p) {
        m_deg += extra.b * t * t;
        let f_rad = (extra.f * t).to_radians();
        m_deg += extra.c * f_rad.cos() + extra.s * f_rad.sin();
    }

    // Argument of periapsis.
    let arg_peri_deg = varpi_deg - omega_deg;

    OrbitalElements {
        a: a_au * AU_KM,
        e,
        i: i_deg.to_radians(),
        raan: omega_deg.to_radians(),
        arg_peri: arg_peri_deg.to_radians(),
        mean_anomaly: m_deg.to_radians(),
    }
}

/// Heliocentric position of a planet at Julian Date *jd* (TDB),
/// in km, ecliptic J2000 frame.
pub fn heliocentric_position(p: Planet, jd: f64) -> DVec3 {
    mean_elements(p, jd).position()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::astro::time::J2000_JD;

    #[test]
    fn earth_moon_barycenter_at_j2000() {
        let pos = heliocentric_position(Planet::EarthMoonBarycenter, J2000_JD);
        let pos_au = pos / AU_KM;
        // Expected ≈ (−0.1771, 0.9672, 0.0000) au within 0.001 au.
        assert!((pos_au.x - (-0.1771)).abs() < 0.001, "x = {} au", pos_au.x);
        assert!((pos_au.y - 0.9672).abs() < 0.001, "y = {} au", pos_au.y);
        assert!(pos_au.z.abs() < 0.001, "z = {} au", pos_au.z);
    }

    #[test]
    fn all_planets_within_perihelion_aphelion_at_j2000() {
        for p in Planet::ALL {
            let oe = mean_elements(p, J2000_JD);
            let pos = heliocentric_position(p, J2000_JD);
            let r = pos.length();
            let r_min = oe.a * (1.0 - oe.e);
            let r_max = oe.a * (1.0 + oe.e);
            assert!(r >= r_min && r <= r_max, "{:?}: r = {:.3e} km, expected [{:.3e}, {:.3e}]", p, r, r_min, r_max);
        }
    }

    #[test]
    fn planet_all_has_eight_entries() {
        assert_eq!(Planet::ALL.len(), 8);
    }

    #[test]
    fn semi_major_axis_reasonable_at_j2000() {
        // Mercury should be roughly 0.39 au, Neptune roughly 30 au.
        let merc = mean_elements(Planet::Mercury, J2000_JD);
        assert!(merc.a > 0.38 * AU_KM && merc.a < 0.40 * AU_KM);
        let nept = mean_elements(Planet::Neptune, J2000_JD);
        assert!(nept.a > 29.0 * AU_KM && nept.a < 31.0 * AU_KM);
    }

    #[test]
    fn eccentricities_in_valid_range() {
        for p in Planet::ALL {
            let oe = mean_elements(p, J2000_JD);
            assert!(oe.e >= 0.0 && oe.e < 1.0, "{:?}: e = {}", p, oe.e);
        }
    }
}
