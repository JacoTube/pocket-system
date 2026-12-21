use crate::astro::frames;
use crate::astro::time::J2000_JD;
use bevy::math::{DQuat, DVec3};

/// IAU WGCCRE 2015 rotation model for a solar-system body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RotationModel {
    /// Linear pole precession and prime-meridian drift:
    /// α₀ = ra0 + ra_t·T, δ₀ = dec0 + dec_t·T, W = w0 + w_d·d
    /// (degrees; T in Julian centuries, d in days since J2000 TDB).
    Linear { ra0: f64, ra_t: f64, dec0: f64, dec_t: f64, w0: f64, w_d: f64 },
    /// Earth's Moon — periodic-term model (IAU 2015 Report 3).
    Moon,
    /// Neptune — N-term model.
    Neptune,
}

impl RotationModel {
    /// Evaluate the rotation model at Julian Date *jd* (TDB).
    ///
    /// Returns `(ra_deg, dec_deg, w_deg)` with W normalised to [0, 360).
    pub fn evaluate(&self, jd: f64) -> (f64, f64, f64) {
        match self {
            Self::Linear { ra0, ra_t, dec0, dec_t, w0, w_d } => {
                let t = (jd - J2000_JD) / 36525.0;
                let d = jd - J2000_JD;
                let ra = ra0 + ra_t * t;
                let dec = dec0 + dec_t * t;
                let w = (w0 + w_d * d).rem_euclid(360.0);
                (ra, dec, w)
            }
            Self::Moon => {
                let t = (jd - J2000_JD) / 36525.0;
                let d = jd - J2000_JD;

                let e1 = deg_sin(125.045 - 0.052_992_1 * d);
                let e2 = deg_sin(250.089 - 0.105_984_2 * d);
                let e3 = deg_sin(260.008 + 13.012_000_9 * d);
                let e4 = deg_sin(176.625 + 13.340_715_4 * d);
                let e5 = deg_sin(357.529 + 0.985_600_3 * d);
                let e6 = deg_sin(311.589 + 26.405_708_4 * d);
                let e7 = deg_sin(134.963 + 13.064_993_0 * d);
                let e8 = deg_sin(276.617 + 0.328_714_6 * d);
                let e9 = deg_sin(34.226 + 1.748_487_7 * d);
                let e10 = deg_sin(15.134 - 0.158_976_3 * d);
                let e11 = deg_sin(119.743 + 0.003_609_6 * d);
                let e12 = deg_sin(239.961 + 0.164_357_3 * d);
                let e13 = deg_sin(25.053 + 12.959_008_8 * d);

                let ra = 269.994_9 + 0.003_1 * t - 3.878_7 * e1 - 0.120_4 * e2 + 0.070_0 * e3 - 0.017_2 * e4
                    + 0.007_2 * e6
                    - 0.005_2 * e10
                    + 0.004_3 * e13;

                let dec = 66.539_2
                    + 0.013_0 * t
                    + 1.541_9 * deg_cos(125.045 - 0.052_992_1 * d)
                    + 0.023_9 * deg_cos(250.089 - 0.105_984_2 * d)
                    - 0.027_8 * deg_cos(260.008 + 13.012_000_9 * d)
                    + 0.006_8 * deg_cos(176.625 + 13.340_715_4 * d)
                    - 0.002_9 * deg_cos(311.589 + 26.405_708_4 * d)
                    + 0.000_9 * deg_cos(134.963 + 13.064_993_0 * d)
                    + 0.000_8 * deg_cos(15.134 - 0.158_976_3 * d)
                    - 0.000_9 * deg_cos(25.053 + 12.959_008_8 * d);

                let w = (38.321_3 + 13.176_358_15 * d - 1.4e-12 * d * d + 3.561_0 * e1 + 0.120_8 * e2 - 0.064_2 * e3
                    + 0.015_8 * e4
                    + 0.025_2 * e5
                    - 0.006_6 * e6
                    - 0.004_7 * e7
                    - 0.004_6 * e8
                    + 0.002_8 * e9
                    + 0.005_2 * e10
                    + 0.004_0 * e11
                    + 0.001_9 * e12
                    - 0.004_4 * e13)
                    .rem_euclid(360.0);

                (ra, dec, w)
            }
            Self::Neptune => {
                let t = (jd - J2000_JD) / 36525.0;
                let d = jd - J2000_JD;

                let n_deg = 357.85 + 52.316 * t;
                let sin_n = deg_sin(n_deg);
                let cos_n = deg_cos(n_deg);

                let ra = 299.36 + 0.70 * sin_n;
                let dec = 43.46 - 0.51 * cos_n;
                let w = (249.978 + 541.139_775_7 * d - 0.48 * sin_n).rem_euclid(360.0);

                (ra, dec, w)
            }
        }
    }

    /// Body-fixed → ecliptic J2000 orientation quaternion at Julian Date *jd*.
    pub fn orientation(&self, jd: f64) -> DQuat {
        let (ra, dec, w) = self.evaluate(jd);
        frames::body_orientation(ra, dec, w)
    }

    /// Direction of the spin angular momentum (unit, ecliptic J2000): the IAU pole, flipped for
    /// retrograde rotators (Venus, Uranus, Pluto, …).
    /// Rate of the prime-meridian angle W (degrees per day), by central difference.
    pub fn w_rate(&self, jd: f64) -> f64 {
        let h = 1e-3;
        let (_, _, w1) = self.evaluate(jd - h);
        let (_, _, w2) = self.evaluate(jd + h);
        let d = (w2 - w1 + 180.0).rem_euclid(360.0) - 180.0;
        d / (2.0 * h)
    }

    pub fn spin_axis(&self, jd: f64) -> DVec3 {
        let retrograde = matches!(self, Self::Linear { w_d, .. } if *w_d < 0.0);
        if retrograde { -self.pole(jd) } else { self.pole(jd) }
    }

    /// Pole direction (unit vector in ecliptic J2000 coordinates) at *jd*.
    pub fn pole(&self, jd: f64) -> DVec3 {
        let (ra, dec, _) = self.evaluate(jd);
        frames::ecliptic_dir_from_radec_deg(ra, dec)
    }
}

/// Look up an IAU rotation model by lowercase English body name.
///
/// Returns `None` if no model is listed here.
pub fn iau_model(name: &str) -> Option<RotationModel> {
    let m = |ra0, ra_t, dec0, dec_t, w0, w_d| RotationModel::Linear { ra0, ra_t, dec0, dec_t, w0, w_d };
    match name {
        "sun" => Some(m(286.13, 0.0, 63.87, 0.0, 84.176, 14.184_4)),
        "mercury" => Some(m(281.010_3, -0.032_8, 61.415_5, -0.004_9, 329.598_8, 6.138_510_8)),
        "venus" => Some(m(272.76, 0.0, 67.16, 0.0, 160.20, -1.481_368_8)),
        "earth" => Some(m(0.0, -0.641, 90.0, -0.557, 190.147, 360.985_623_5)),
        "mars" => Some(m(317.269_202, -0.109_275_47, 54.432_516, -0.058_271_05, 176.049_863, 350.891_982_443_297)),
        "jupiter" => Some(m(268.056_595, -0.006_499, 64.495_303, 0.002_413, 284.95, 870.536)),
        "saturn" => Some(m(40.589, -0.036, 83.537, -0.004, 38.90, 810.793_902_4)),
        "uranus" => Some(m(257.311, 0.0, -15.175, 0.0, 203.81, -501.160_092_8)),
        "pluto" => Some(m(132.993, 0.0, -6.163, 0.0, 302.695, 56.362_522_5)),
        "charon" => Some(m(132.993, 0.0, -6.163, 0.0, 122.695, 56.362_522_5)),
        "ceres" => Some(m(291.418, 0.0, 66.764, 0.0, 170.650, 952.153_2)),
        "vesta" => Some(m(309.031, 0.0, 42.235, 0.0, 285.39, 1_617.332_942_8)),
        "phobos" => Some(m(317.68, -0.108, 52.90, -0.061, 35.06, 1_128.844_585)),
        "deimos" => Some(m(316.65, -0.108, 53.52, -0.061, 79.41, 285.161_897_0)),
        "io" => Some(m(268.05, -0.009, 64.50, 0.003, 200.39, 203.488_953_8)),
        "europa" => Some(m(268.08, -0.009, 64.51, 0.003, 36.022, 101.374_723_5)),
        "ganymede" => Some(m(268.20, -0.009, 64.57, 0.003, 44.064, 50.317_608_1)),
        "callisto" => Some(m(268.72, -0.009, 64.83, 0.003, 259.51, 21.571_071_5)),
        "mimas" => Some(m(40.66, -0.036, 83.52, -0.004, 333.46, 381.994_555_0)),
        "enceladus" => Some(m(40.66, -0.036, 83.52, -0.004, 6.32, 262.731_899_6)),
        "tethys" => Some(m(40.66, -0.036, 83.52, -0.004, 8.95, 190.697_908_5)),
        "dione" => Some(m(40.66, -0.036, 83.52, -0.004, 357.6, 131.534_931_6)),
        "rhea" => Some(m(40.38, -0.036, 83.55, -0.004, 235.16, 79.690_047_8)),
        "titan" => Some(m(39.482_7, 0.0, 83.427_9, 0.0, 186.585_5, 22.576_976_8)),
        "iapetus" => Some(m(318.16, -3.949, 75.03, -1.143, 355.2, 4.537_957_2)),
        "miranda" => Some(m(257.43, 0.0, -15.08, 0.0, 30.70, -254.690_689_2)),
        "ariel" => Some(m(257.43, 0.0, -15.10, 0.0, 156.22, -142.835_668_1)),
        "umbriel" => Some(m(257.43, 0.0, -15.10, 0.0, 108.05, -86.868_892_3)),
        "titania" => Some(m(257.43, 0.0, -15.10, 0.0, 77.74, -41.351_431_6)),
        "oberon" => Some(m(257.43, 0.0, -15.10, 0.0, 6.77, -26.739_493_2)),
        "triton" => Some(m(299.36, 0.0, 41.17, 0.0, 296.53, -61.257_263_7)),
        "moon" => Some(RotationModel::Moon),
        "neptune" => Some(RotationModel::Neptune),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// sin of an angle given in degrees.
fn deg_sin(deg: f64) -> f64 {
    deg.to_radians().sin()
}

/// cos of an angle given in degrees.
fn deg_cos(deg: f64) -> f64 {
    deg.to_radians().cos()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::astro::planets;

    #[test]
    fn earth_pole_at_j2000_is_icrf_north_pole() {
        // Earth's ICRF pole is (ra=0, dec=90°). At J2000 the model gives
        // ra ≈ 0, dec ≈ 90°, so the ecliptic pole direction should match.
        let model = iau_model("earth").expect("earth model");
        let pole = model.pole(J2000_JD);
        let icrf_north = frames::ecliptic_dir_from_radec_deg(0.0, 90.0);
        assert!((pole - icrf_north).length() < 1e-3, "pole={:?} vs icrf_north={:?}", pole, icrf_north);
    }

    #[test]
    fn saturn_obliquity_about_26_7_degrees() {
        let model = iau_model("saturn").expect("saturn model");
        let pole = model.pole(J2000_JD);
        let orbit_normal = planets::mean_elements(planets::Planet::Saturn, J2000_JD).normal();
        let cos_angle = pole.dot(orbit_normal).clamp(-1.0, 1.0);
        let angle_deg = cos_angle.acos().to_degrees();
        assert!((angle_deg - 26.73).abs() < 0.3, "Saturn obliquity = {:.3}°", angle_deg);
    }

    #[test]
    fn uranus_obliquity_about_97_77_degrees() {
        let model = iau_model("uranus").expect("uranus model");
        // The IAU pole is the geometric north pole; Uranus spins retrograde, so the spin axis is
        // the opposite direction.
        let pole = -model.pole(J2000_JD);
        let orbit_normal = planets::mean_elements(planets::Planet::Uranus, J2000_JD).normal();
        let cos_angle = pole.dot(orbit_normal).clamp(-1.0, 1.0);
        let angle_deg = cos_angle.acos().to_degrees();
        assert!((angle_deg - 97.77).abs() < 0.5, "Uranus obliquity = {:.3}°", angle_deg);
    }

    #[test]
    fn earth_obliquity_about_23_44_degrees() {
        let model = iau_model("earth").expect("earth model");
        let pole = model.pole(J2000_JD);
        let orbit_normal = planets::mean_elements(planets::Planet::EarthMoonBarycenter, J2000_JD).normal();
        let cos_angle = pole.dot(orbit_normal).clamp(-1.0, 1.0);
        let angle_deg = cos_angle.acos().to_degrees();
        assert!((angle_deg - 23.44).abs() < 0.05, "Earth obliquity = {:.3}°", angle_deg);
    }

    #[test]
    fn w_normalised_to_0_360() {
        for name in ["sun", "mercury", "earth", "mars", "jupiter", "moon", "neptune"] {
            let model = iau_model(name).expect(name);
            for jd in [J2000_JD, J2000_JD + 1000.0, J2000_JD - 500.0] {
                let (_, _, w) = model.evaluate(jd);
                assert!((0.0..360.0).contains(&w), "{}: w={} at jd={}", name, w, jd);
            }
        }
    }

    #[test]
    fn unknown_body_returns_none() {
        assert!(iau_model("xyzzy").is_none());
        assert!(iau_model("").is_none());
    }

    #[test]
    fn orientation_is_unit_quaternion() {
        for name in ["sun", "earth", "mars", "moon", "neptune"] {
            let model = iau_model(name).expect(name);
            let q = model.orientation(J2000_JD);
            assert!((q.length() - 1.0).abs() < 1e-10, "{}: |q| = {}", name, q.length());
        }
    }

    #[test]
    fn moon_model_produces_reasonable_values() {
        let model = iau_model("moon").expect("moon");
        let (ra, dec, w) = model.evaluate(J2000_JD);
        // RA should be near 270°, dec near 66.5°.
        assert!(ra > 260.0 && ra < 280.0, "moon ra={}", ra);
        assert!(dec > 60.0 && dec < 73.0, "moon dec={}", dec);
        assert!((0.0..360.0).contains(&w), "moon w={}", w);
    }

    #[test]
    fn neptune_model_produces_reasonable_values() {
        let model = iau_model("neptune").expect("neptune");
        let (ra, dec, _w) = model.evaluate(J2000_JD);
        assert!(ra > 295.0 && ra < 305.0, "neptune ra={}", ra);
        assert!(dec > 40.0 && dec < 47.0, "neptune dec={}", dec);
    }

    #[test]
    fn all_bodies_have_models() {
        let names = [
            "sun",
            "mercury",
            "venus",
            "earth",
            "mars",
            "jupiter",
            "saturn",
            "uranus",
            "pluto",
            "charon",
            "ceres",
            "vesta",
            "phobos",
            "deimos",
            "io",
            "europa",
            "ganymede",
            "callisto",
            "mimas",
            "enceladus",
            "tethys",
            "dione",
            "rhea",
            "titan",
            "iapetus",
            "miranda",
            "ariel",
            "umbriel",
            "titania",
            "oberon",
            "triton",
            "moon",
            "neptune",
        ];
        for name in &names {
            assert!(iau_model(name).is_some(), "missing model for {}", name);
        }
    }
}
