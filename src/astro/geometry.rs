//! Observational geometry helpers for Pocket System.
//!
//! Pure `f64` functions (using [`DVec3`] from Bevy math) that compute angular relationships
//! between the Sun, an occluder, and an observer.  No ECS — every function is a standalone
//! mathematical utility suitable for unit testing in isolation.

use bevy::math::DVec3;

// ---------------------------------------------------------------------------
// sunlight_fraction
// ---------------------------------------------------------------------------

/// Fraction of the solar disk visible from `p` past one spherical occluder (centre `occ`, radius `occ_r`),
/// with the Sun at `sun` (radius `sun_r`). Exact area of overlap of two circles in angular space
/// (angular radii a_s = asin(sun_r/|sun-p|), a_o = asin(occ_r/|occ-p|), separation θ between directions).
/// Returns 1.0 when the occluder is farther than the Sun or behind the observer (dot <= 0).
/// Cases: θ >= a_s + a_o → 1; θ <= |a_s - a_o| → if a_o >= a_s {0} else {1 - a_o²/a_s²};
/// otherwise use the standard lens-area formula
///   A = a_s² acos(d1/a_s) - d1 sqrt(a_s²-d1²) + a_o² acos(d2/a_o) - d2 sqrt(a_o²-d2²),
///   d1 = (θ² + a_s² - a_o²) / (2θ), d2 = θ - d1, result 1 - A/(π a_s²).  (small-angle, planar)
pub fn sunlight_fraction(p: DVec3, sun: DVec3, sun_r: f64, occ: DVec3, occ_r: f64) -> f64 {
    let to_sun = sun - p;
    let to_occ = occ - p;

    let d_sun = to_sun.length();
    let d_occ = to_occ.length();

    // Degenerate: observer at the Sun or occluder — treat as fully visible.
    if d_sun < f64::EPSILON || d_occ < f64::EPSILON {
        return 1.0;
    }

    // Occluder behind the observer (dot product of directions <= 0).
    let dot = to_sun.dot(to_occ);
    if dot <= 0.0 {
        return 1.0;
    }
    // Occluder beyond the Sun cannot block it.
    if d_occ > d_sun {
        return 1.0;
    }

    // Angular radii via asin(r / distance), clamped for numerical safety.
    let sin_a_s = (sun_r / d_sun).clamp(-1.0, 1.0);
    let sin_a_o = (occ_r / d_occ).clamp(-1.0, 1.0);
    let a_s = sin_a_s.asin();
    let a_o = sin_a_o.asin();

    // Angular separation between the two directions.
    let cos_theta = (dot / (d_sun * d_occ)).clamp(-1.0, 1.0);
    let theta = cos_theta.acos();

    // No overlap — full disk visible.
    if theta >= a_s + a_o {
        return 1.0;
    }

    // One circle fully inside the other.
    if theta <= (a_s - a_o).abs() {
        if a_o >= a_s {
            // Occluder covers the entire Sun.
            return 0.0;
        } else {
            // Small-angle approximation for the uncovered ring: area ratio ≈ a_o²/a_s².
            return 1.0 - (a_o * a_o) / (a_s * a_s);
        }
    }

    // Partial overlap — standard lens-area formula (small-angle, planar).
    let d1 = (theta * theta + a_s * a_s - a_o * a_o) / (2.0 * theta);
    let d2 = theta - d1;

    let term1 = a_s * a_s * (d1 / a_s).clamp(-1.0, 1.0).acos() - d1 * (a_s * a_s - d1 * d1).max(0.0).sqrt();
    let term2 = a_o * a_o * (d2 / a_o).clamp(-1.0, 1.0).acos() - d2 * (a_o * a_o - d2 * d2).max(0.0).sqrt();

    let overlap_area = term1 + term2;
    let sun_area = std::f64::consts::PI * a_s * a_s;

    (1.0 - overlap_area / sun_area).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// phase_angle
// ---------------------------------------------------------------------------

/// Phase angle (radians) at `body` between the directions to the Sun and to the observer.
pub fn phase_angle(body: DVec3, sun: DVec3, observer: DVec3) -> f64 {
    let to_sun = sun - body;
    let to_obs = observer - body;

    let len_s = to_sun.length();
    let len_o = to_obs.length();

    if len_s < f64::EPSILON || len_o < f64::EPSILON {
        return 0.0;
    }

    let cos_angle = (to_sun.dot(to_obs) / (len_s * len_o)).clamp(-1.0, 1.0);
    cos_angle.acos()
}

// ---------------------------------------------------------------------------
// illuminated_fraction
// ---------------------------------------------------------------------------

/// Illuminated fraction of the disk: (1 + cos(phase)) / 2.
pub fn illuminated_fraction(phase: f64) -> f64 {
    (1.0 + phase.cos()) / 2.0
}

// ---------------------------------------------------------------------------
// angular_diameter
// ---------------------------------------------------------------------------

/// Apparent angular diameter (radians) of a sphere of radius r at distance d: 2 asin(r/d) (π if d <= r).
pub fn angular_diameter(r: f64, d: f64) -> f64 {
    if d <= r {
        return std::f64::consts::PI;
    }
    let ratio = (r / d).clamp(-1.0, 1.0);
    2.0 * ratio.asin()
}

// ---------------------------------------------------------------------------
// format_angle
// ---------------------------------------------------------------------------

/// Formats an angle in radians as "1° 23' 45\"" (d >= 1°), "12' 34.5\"" (>= 1') or "12.3\"".
pub fn format_angle(rad: f64) -> String {
    // Work in tenths of an arcsecond, rounded once, so that 59.96\" never prints as "60.0\"".
    let tenths = (rad.abs().to_degrees() * 36_000.0).round() as i64;
    let sign = if rad < 0.0 && tenths > 0 { "-" } else { "" };
    let (deg, rem) = (tenths / 36_000, tenths % 36_000);
    let (min, sec_tenths) = (rem / 600, rem % 600);
    if deg > 0 {
        // Whole arcseconds above one degree, rounded before splitting.
        let secs = (tenths + 5) / 10;
        format!("{sign}{}° {}' {}\"", secs / 3600, secs % 3600 / 60, secs % 60)
    } else if min > 0 {
        format!("{sign}{min}' {:.1}\"", sec_tenths as f64 / 10.0)
    } else {
        format!("{sign}{:.1}\"", sec_tenths as f64 / 10.0)
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    // -----------------------------------------------------------------------
    // sunlight_fraction
    // -----------------------------------------------------------------------

    #[test]
    fn test_sunlight_no_occluder_in_way() {
        // Observer at origin, Sun at (10, 0, 0) with r=1.
        // Occluder placed far to the side so it does not overlap the Sun's disk.
        let p = DVec3::ZERO;
        let sun = DVec3::new(10.0, 0.0, 0.0);
        let occ = DVec3::new(5.0, 100.0, 0.0); // far off-axis
        let result = sunlight_fraction(p, sun, 1.0, occ, 1.0);
        assert!((result - 1.0).abs() < 1e-12, "Expected ~1.0 when occluder is off-axis, got {result}");
    }

    #[test]
    fn test_sunlight_occluder_much_larger_centred() {
        // Observer at origin, Sun at (10, 0, 0) with r=1.
        // Occluder at (5, 0, 0) with r=10 — much larger and centred on the line of sight.
        let p = DVec3::ZERO;
        let sun = DVec3::new(10.0, 0.0, 0.0);
        let occ = DVec3::new(5.0, 0.0, 0.0);
        let result = sunlight_fraction(p, sun, 1.0, occ, 10.0);
        assert!((result - 0.0).abs() < 1e-12, "Expected ~0.0 when occluder is much larger and centred, got {result}");
    }

    #[test]
    fn test_sunlight_occluder_half_angular_radius_centred() {
        // Observer at origin, Sun at (10, 0, 0) with r=1.
        // a_s = asin(1/10) ≈ 0.100167 rad.
        // Occluder at (5, 0, 0) with r chosen so that a_o = a_s / 2.
        //   sin(a_s/2) = occ_r / 5  =>  occ_r = 5 * sin(a_s/2).
        // When the occluder is centred and fully inside the Sun's disk,
        // the uncovered fraction ≈ 1 - a_o²/a_s² = 1 - (a_s/2)²/a_s² = 3/4.
        let p = DVec3::ZERO;
        let sun = DVec3::new(10.0, 0.0, 0.0);
        let a_s = (1.0_f64 / 10.0).asin(); // ≈ 0.100167
        let occ_r = 5.0 * (a_s / 2.0).sin();
        let occ = DVec3::new(5.0, 0.0, 0.0);
        let result = sunlight_fraction(p, sun, 1.0, occ, occ_r);
        // Expected: 1 - (a_o/a_s)² = 1 - 1/4 = 0.75
        assert!((result - 0.75).abs() < 1e-6, "Expected ~0.75 for half-angular-radius centred occluder, got {result}");
    }

    #[test]
    fn test_sunlight_occluder_behind_observer() {
        // Observer at origin, Sun at (10, 0, 0), occluder at (-5, 0, 0) — behind observer.
        let p = DVec3::ZERO;
        let sun = DVec3::new(10.0, 0.0, 0.0);
        let occ = DVec3::new(-5.0, 0.0, 0.0);
        let result = sunlight_fraction(p, sun, 1.0, occ, 2.0);
        assert!((result - 1.0).abs() < 1e-12, "Expected ~1.0 when occluder is behind observer, got {result}");
    }

    #[test]
    fn test_sunlight_partial_overlap_strictly_between_0_and_1() {
        // Observer at origin, Sun at (10, 0, 0) with r=1.
        // Occluder at (5, 0.3, 0) with r=0.5 — partial overlap.
        let p = DVec3::ZERO;
        let sun = DVec3::new(10.0, 0.0, 0.0);
        let occ = DVec3::new(5.0, 0.3, 0.0);
        let result = sunlight_fraction(p, sun, 1.0, occ, 0.5);
        assert!(result > 0.0 && result < 1.0, "Expected partial overlap in (0,1), got {result}");
    }

    // -----------------------------------------------------------------------
    // phase_angle
    // -----------------------------------------------------------------------

    #[test]
    fn test_phase_angle_same_direction() {
        // Body at origin, Sun and observer both along +x → angle = 0.
        let body = DVec3::ZERO;
        let sun = DVec3::new(10.0, 0.0, 0.0);
        let observer = DVec3::new(5.0, 0.0, 0.0);
        let result = phase_angle(body, sun, observer);
        assert!(result.abs() < 1e-12, "Expected ~0 when Sun and observer are in the same direction, got {result}");
    }

    #[test]
    fn test_phase_angle_perpendicular() {
        // Body at origin, Sun along +x, observer along +y → angle = π/2.
        let body = DVec3::ZERO;
        let sun = DVec3::new(10.0, 0.0, 0.0);
        let observer = DVec3::new(0.0, 5.0, 0.0);
        let result = phase_angle(body, sun, observer);
        assert!((result - PI / 2.0).abs() < 1e-12, "Expected ~π/2 for perpendicular directions, got {result}");
    }

    // -----------------------------------------------------------------------
    // illuminated_fraction
    // -----------------------------------------------------------------------

    #[test]
    fn test_illuminated_fraction_zero_phase() {
        // cos(0) = 1 → (1+1)/2 = 1.0
        let result = illuminated_fraction(0.0);
        assert!((result - 1.0).abs() < 1e-15, "Expected 1.0 for phase=0, got {result}");
    }

    #[test]
    fn test_illuminated_fraction_pi_phase() {
        // cos(π) = -1 → (1-1)/2 = 0.0
        let result = illuminated_fraction(PI);
        assert!(result.abs() < 1e-15, "Expected 0.0 for phase=π, got {result}");
    }

    #[test]
    fn test_illuminated_fraction_half_pi_phase() {
        // cos(π/2) = 0 → (1+0)/2 = 0.5
        let result = illuminated_fraction(PI / 2.0);
        assert!((result - 0.5).abs() < 1e-15, "Expected 0.5 for phase=π/2, got {result}");
    }

    // -----------------------------------------------------------------------
    // angular_diameter
    // -----------------------------------------------------------------------

    #[test]
    fn test_angular_diameter_basic() {
        // r=1, d=2 → 2·asin(0.5) = 2·(π/6) = π/3 ≈ 1.0472
        let result = angular_diameter(1.0, 2.0);
        assert!((result - PI / 3.0).abs() < 1e-12, "Expected π/3 for r=1,d=2, got {result}");
    }

    #[test]
    fn test_angular_diameter_inside_sphere() {
        // d <= r → π
        let result = angular_diameter(5.0, 3.0);
        assert!((result - PI).abs() < 1e-12, "Expected π when d<=r, got {result}");
    }

    // -----------------------------------------------------------------------
    // format_angle
    // -----------------------------------------------------------------------

    #[test]
    fn test_format_angle_one_degree() {
        let one_deg_rad = 0.017453292519943295_f64; // exactly 1° in radians
        let result = format_angle(one_deg_rad);
        assert_eq!(result, "1° 0' 0\"");
    }

    #[test]
    fn test_format_angle_30_arcseconds() {
        // 30 arcseconds = 30/3600 degrees ≈ 0.008333… degrees < 1 arcmin → "30.0\""
        let thirty_arcsec_rad = (30.0 / 3600.0) * PI / 180.0;
        let result = format_angle(thirty_arcsec_rad);
        assert_eq!(result, "30.0\"");
    }

    #[test]
    fn test_format_angle_arcminutes() {
        // 2 arcminutes and 30 arcseconds → total_deg = 2/60 + 30/3600 = 2.5 arcmin
        let two_and_a_half_arcmin_rad = (2.5 / 60.0) * PI / 180.0;
        let result = format_angle(two_and_a_half_arcmin_rad);
        assert_eq!(result, "2' 30.0\"");
    }

    #[test]
    fn test_format_angle_degrees_minutes_seconds() {
        // 1° 23' 45\" → total = 1 + 23/60 + 45/3600 degrees
        let deg = 1.0_f64;
        let min = 23.0_f64;
        let sec = 45.0_f64;
        let total_deg = deg + min / 60.0 + sec / 3600.0;
        let rad = total_deg * PI / 180.0;
        let result = format_angle(rad);
        assert_eq!(result, "1° 23' 45\"");
    }
}
