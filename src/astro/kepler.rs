use bevy::math::{DMat3, DVec3};
use std::f64::consts::PI;

/// Classical Keplerian orbital elements.
///
/// All angles are in **radians**; `a` is the semi-major axis in **km**.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitalElements {
    /// Semi-major axis (km).
    pub a: f64,
    /// Eccentricity (0 ≤ e < 1).
    pub e: f64,
    /// Inclination.
    pub i: f64,
    /// Right ascension of the ascending node (RAAN).
    pub raan: f64,
    /// Argument of periapsis.
    pub arg_peri: f64,
    /// Mean anomaly at epoch.
    pub mean_anomaly: f64,
}

/// Solve Kepler's equation `M = E − e sin E` for the eccentric anomaly *E*.
///
/// Uses Newton–Raphson iteration (max 50 steps, tolerance 1 × 10⁻¹³).
/// The mean anomaly is first wrapped into [−π, π].
/// Valid for `0 ≤ e < 1`.
pub fn solve_kepler(mean_anomaly: f64, e: f64) -> f64 {
    // Wrap M into [-PI, PI]
    let mut m = mean_anomaly % (2.0 * PI);
    if m > PI {
        m -= 2.0 * PI;
    } else if m < -PI {
        m += 2.0 * PI;
    }

    // Initial guess
    let mut ecc_anom = if e < 0.8 { m + e * m.sin() } else { PI * m.signum() };

    for _ in 0..50 {
        let sin_e = ecc_anom.sin();
        let cos_e = ecc_anom.cos();
        let f = ecc_anom - e * sin_e - m;
        let fp = 1.0 - e * cos_e;
        let delta = f / fp;
        ecc_anom -= delta;
        if delta.abs() < 1e-13 {
            break;
        }
    }

    ecc_anom
}

impl OrbitalElements {
    /// Heliocentric position in the reference frame of these elements,
    /// computed from the stored mean anomaly.
    pub fn position(&self) -> DVec3 {
        let e = solve_kepler(self.mean_anomaly, self.e);
        self.position_at_eccentric_anomaly(e)
    }

    /// Heliocentric position at a given eccentric anomaly *E*.
    ///
    /// In-plane coordinates: `x' = a(cos E − e)`, `y' = a√(1−e²) sin E`.
    pub fn position_at_eccentric_anomaly(&self, ecc_anom: f64) -> DVec3 {
        let cos_e = ecc_anom.cos();
        let sin_e = ecc_anom.sin();
        let x_p = self.a * (cos_e - self.e);
        let y_p = self.a * (1.0 - self.e * self.e).sqrt() * sin_e;

        // Rotate from perifocal to reference frame using the three Euler angles.
        let c_o = self.raan.cos();
        let s_o = self.raan.sin();
        let c_i = self.i.cos();
        let s_i = self.i.sin();
        let c_w = self.arg_peri.cos();
        let s_w = self.arg_peri.sin();

        // R = Rz(raan) · Rx(i) · Rz(arg_peri), applied to (x', y', 0).
        let x1 = c_w * x_p - s_w * y_p;
        let y1 = s_w * x_p + c_w * y_p;

        DVec3::new(c_o * x1 - s_o * c_i * y1, s_o * x1 + c_o * c_i * y1, s_i * y1)
    }

    /// Sample *n* points evenly spaced in eccentric anomaly over one full orbit.
    ///
    /// The last point is **not** a duplicate of the first (closed loop).
    pub fn sample_orbit(&self, n: usize) -> Vec<DVec3> {
        if n == 0 {
            return Vec::new();
        }
        (0..n)
            .map(|i| {
                let e = 2.0 * PI * i as f64 / n as f64;
                self.position_at_eccentric_anomaly(e)
            })
            .collect()
    }

    /// Unit normal to the orbital plane, expressed in the reference frame.
    pub fn normal(&self) -> DVec3 {
        let c_o = self.raan.cos();
        let s_o = self.raan.sin();
        let c_i = self.i.cos();
        let s_i = self.i.sin();
        DVec3::new(s_o * s_i, -c_o * s_i, c_i)
    }
}

/// Rotation matrix from the **perifocal** frame (x′ toward periapsis,
/// y′ 90° ahead in the direction of motion) to a reference frame:
///
/// `R = Rz(raan) · Rx(i) · Rz(arg_peri)`
pub fn perifocal_to_reference(raan: f64, i: f64, arg_peri: f64) -> DMat3 {
    let rz_o = DMat3::from_rotation_z(raan);
    let rx_i = DMat3::from_rotation_x(i);
    let rz_w = DMat3::from_rotation_z(arg_peri);
    rz_o * rx_i * rz_w
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2 as PI_2;

    #[test]
    fn circular_orbit_e_equals_zero() {
        // For e = 0, E should equal M.
        for k in -6..=6 {
            let m = k as f64 * PI_2 / 3.0;
            let e = solve_kepler(m, 0.0);
            assert!((e - m).abs() < 1e-12, "e=0: E={} M={}", e, m);
        }
    }

    #[test]
    fn kepler_residual_various_eccentricities() {
        let eccentricities = [0.1_f64, 0.5, 0.9, 0.97];
        for &ecc in &eccentricities {
            for k in -6..=6 {
                let m_raw = k as f64 * PI_2 / 3.0;
                // Wrap M into [-PI, PI] to match solve_kepler's convention.
                let mut m = m_raw % (2.0 * PI);
                if m > PI {
                    m -= 2.0 * PI;
                } else if m < -PI {
                    m += 2.0 * PI;
                }
                let e = solve_kepler(m, ecc);
                let residual = (e - ecc * e.sin() - m).abs();
                assert!(residual < 1e-12, "ecc={ecc} M={m}: E={e}, residual={residual}");
            }
        }
    }

    #[test]
    fn circular_equatorial_orbit_at_quarter() {
        // a = 1 km, e = 0, i = 0, raan = 0, arg_peri = 0, M = PI/2 → (0, 1, 0)
        let oe = OrbitalElements { a: 1.0, e: 0.0, i: 0.0, raan: 0.0, arg_peri: 0.0, mean_anomaly: PI_2 };
        let pos = oe.position();
        assert!(pos.x.abs() < 1e-12, "x = {}", pos.x);
        assert!((pos.y - 1.0).abs() < 1e-12, "y = {}", pos.y);
        assert!(pos.z.abs() < 1e-12, "z = {}", pos.z);
    }

    #[test]
    fn sample_orbit_closed_loop_no_duplicate() {
        let oe = OrbitalElements { a: 1.0, e: 0.5, i: 0.3, raan: 0.1, arg_peri: 0.2, mean_anomaly: 0.0 };
        let pts = oe.sample_orbit(100);
        assert_eq!(pts.len(), 100);
        // First and last should not be the same (closed loop).
        let first = pts[0];
        let last = pts[99];
        let dist = (first - last).length();
        assert!(dist > 1e-6, "first and last points are too close: {}", dist);
    }

    #[test]
    fn normal_is_unit_length() {
        let oe = OrbitalElements { a: 1.0, e: 0.5, i: 0.7, raan: 1.2, arg_peri: 0.3, mean_anomaly: 0.0 };
        let n = oe.normal();
        assert!((n.length() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn perifocal_to_reference_identity() {
        // With all angles zero, the matrix should be the identity.
        let m = perifocal_to_reference(0.0, 0.0, 0.0);
        for i in 0..3 {
            for j in 0..3 {
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!((m.col(j)[i] - expected).abs() < 1e-15);
            }
        }
    }
}
