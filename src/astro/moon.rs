//! Geocentric position of Earth's Moon.
//!
//! Truncated ELP-2000/82 series as given by J. Meeus, *Astronomical Algorithms* (2nd ed.), ch. 47,
//! keeping every longitude/distance term with amplitude ≥ 0.004° / 8 km and every latitude term
//! ≥ 0.004°. Accuracy is about 0.01° in longitude and ≈ 60 km in distance over several centuries
//! around J2000, i.e. well below one pixel at any sensible zoom level when looking at the
//! Earth–Moon system.

use bevy::math::DVec3;

/// Fraction of the Earth–Moon mass that belongs to the Moon: 1 / (1 + 81.300568).
pub const MOON_MASS_FRACTION: f64 = 1.0 / (1.0 + 81.300_568);

/// (D, M, M', F, Σl [1e-6 deg], Σr [1e-3 km]) — Meeus Table 47.A
const LR_TERMS: &[(i8, i8, i8, i8, f64, f64)] = &[
    (0, 0, 1, 0, 6_288_774.0, -20_905_355.0),
    (2, 0, -1, 0, 1_274_027.0, -3_699_111.0),
    (2, 0, 0, 0, 658_314.0, -2_955_968.0),
    (0, 0, 2, 0, 213_618.0, -569_925.0),
    (0, 1, 0, 0, -185_116.0, 48_888.0),
    (0, 0, 0, 2, -114_332.0, -3_149.0),
    (2, 0, -2, 0, 58_793.0, 246_158.0),
    (2, -1, -1, 0, 57_066.0, -152_138.0),
    (2, 0, 1, 0, 53_322.0, -170_733.0),
    (2, -1, 0, 0, 45_758.0, -204_586.0),
    (0, 1, -1, 0, -40_923.0, -129_620.0),
    (1, 0, 0, 0, -34_720.0, 108_743.0),
    (0, 1, 1, 0, -30_383.0, 104_755.0),
    (2, 0, 0, -2, 15_327.0, 10_321.0),
    (0, 0, 1, 2, -12_528.0, 0.0),
    (0, 0, 1, -2, 10_980.0, 79_661.0),
    (4, 0, -1, 0, 10_675.0, -34_782.0),
    (0, 0, 3, 0, 10_034.0, -23_210.0),
    (4, 0, -2, 0, 8_548.0, -21_636.0),
    (2, 1, -1, 0, -7_888.0, 24_208.0),
    (2, 1, 0, 0, -6_766.0, 30_824.0),
    (1, 0, -1, 0, -5_163.0, -8_379.0),
    (1, 1, 0, 0, 4_987.0, -16_675.0),
    (2, -1, 1, 0, 4_036.0, -12_831.0),
];

/// (D, M, M', F, Σb [1e-6 deg]) — Meeus Table 47.B
const B_TERMS: &[(i8, i8, i8, i8, f64)] = &[
    (0, 0, 0, 1, 5_128_122.0),
    (0, 0, 1, 1, 280_602.0),
    (0, 0, 1, -1, 277_693.0),
    (2, 0, 0, -1, 173_237.0),
    (2, 0, -1, 1, 55_413.0),
    (2, 0, -1, -1, 46_271.0),
    (2, 0, 0, 1, 32_573.0),
    (0, 0, 2, 1, 17_198.0),
    (2, 0, 1, -1, 9_266.0),
    (0, 0, 2, -1, 8_822.0),
    (2, -1, 0, -1, 8_216.0),
    (2, 0, -2, -1, 4_324.0),
    (2, 0, 1, 1, 4_200.0),
];

/// Geocentric position of the Moon in km, ecliptic and equinox **J2000** (the series gives the
/// ecliptic of date; the accumulated general precession in longitude is removed).
pub fn geocentric_position(jd: f64) -> DVec3 {
    let t = (jd - 2_451_545.0) / 36_525.0;
    let lp = 218.316_447_7 + 481_267.881_234_21 * t;
    let d = 297.850_192_1 + 445_267.111_403_4 * t;
    let m = 357.529_109_2 + 35_999.050_290_9 * t;
    let mp = 134.963_396_4 + 477_198.867_505_5 * t;
    let f = 93.272_095_0 + 483_202.017_523_3 * t;
    // Eccentricity of Earth's orbit decreases: terms containing M are scaled by E (or E² for 2M).
    let e = 1.0 - 0.002_516 * t - 0.000_007_4 * t * t;

    let arg = |cd: i8, cm: i8, cmp: i8, cf: i8| -> (f64, f64) {
        let a = (cd as f64 * d + cm as f64 * m + cmp as f64 * mp + cf as f64 * f).to_radians();
        let scale = match cm.abs() {
            1 => e,
            2 => e * e,
            _ => 1.0,
        };
        (a, scale)
    };

    let (mut sl, mut sr) = (0.0, 0.0);
    for &(cd, cm, cmp, cf, l, r) in LR_TERMS {
        let (a, s) = arg(cd, cm, cmp, cf);
        sl += l * s * a.sin();
        sr += r * s * a.cos();
    }
    let mut sb = 0.0;
    for &(cd, cm, cmp, cf, b) in B_TERMS {
        let (a, s) = arg(cd, cm, cmp, cf);
        sb += b * s * a.sin();
    }
    // Additive terms (Venus, Jupiter, flattening of the Earth)
    let a1 = (119.75 + 131.849 * t).to_radians();
    let a2 = (53.09 + 479_264.290 * t).to_radians();
    let a3 = (313.45 + 481_266.484 * t).to_radians();
    let (lp_r, f_r, mp_r) = (lp.to_radians(), f.to_radians(), mp.to_radians());
    sl += 3958.0 * a1.sin() + 1962.0 * (lp_r - f_r).sin() + 318.0 * a2.sin();
    sb += -2235.0 * lp_r.sin()
        + 382.0 * a3.sin()
        + 175.0 * (a1 - f_r).sin()
        + 175.0 * (a1 + f_r).sin()
        + 127.0 * (lp_r - mp_r).sin()
        - 115.0 * (lp_r + mp_r).sin();

    // Ecliptic of date → J2000: remove general precession in longitude (5029.0966"/cy).
    let precession = 1.396_971_3 * t + 0.000_308_8 * t * t;
    let lon = (lp + sl * 1e-6 - precession).to_radians();
    let lat = (sb * 1e-6).to_radians();
    let dist = 385_000.56 + sr * 1e-3;
    DVec3::new(dist * lat.cos() * lon.cos(), dist * lat.cos() * lon.sin(), dist * lat.sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Meeus example 47.a: 1992 April 12, 0h TD → λ = 133.162655°, β = −3.229126°, Δ = 368 409.7 km
    /// (ecliptic of date). We compare distance and latitude, and longitude after re-adding precession.
    #[test]
    fn meeus_example_47a() {
        let jd = 2_448_724.5;
        let p = geocentric_position(jd);
        let dist = p.length();
        assert!((dist - 368_409.7).abs() < 60.0, "distance {dist}");
        let lat = (p.z / dist).asin().to_degrees();
        assert!((lat + 3.229_126).abs() < 1e-3, "latitude {lat}");
        let t = (jd - 2_451_545.0) / 36_525.0;
        let lon = p.y.atan2(p.x).to_degrees() + 1.396_971_3 * t + 0.000_308_8 * t * t;
        let lon = lon.rem_euclid(360.0);
        assert!((lon - 133.162_655).abs() < 2e-3, "longitude {lon}");
    }
}
