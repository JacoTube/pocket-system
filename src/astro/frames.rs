use bevy::math::{DMat3, DQuat, DVec3};
use std::f64::consts::FRAC_PI_2 as PI_2;

/// Obliquity of the ecliptic at J2000.0 in radians (≈ 23.439°).
pub fn obliquity() -> f64 {
    0.409_092_804_222_329
}

/// Rotation matrix from the ICRF/equatorial frame to ecliptic J2000.
///
/// This is a rotation about +X by −ε (obliquity).
pub fn ecliptic_from_equatorial() -> DMat3 {
    DMat3::from_rotation_x(-obliquity())
}

/// Rotation matrix from ecliptic J2000 to the ICRF/equatorial frame.
///
/// This is a rotation about +X by +ε (obliquity).
pub fn equatorial_from_ecliptic() -> DMat3 {
    DMat3::from_rotation_x(obliquity())
}

/// Convert a direction given by right ascension and declination (ICRF, degrees)
/// to a unit vector in ecliptic J2000 coordinates.
pub fn ecliptic_dir_from_radec_deg(ra_deg: f64, dec_deg: f64) -> DVec3 {
    let ra = ra_deg.to_radians();
    let dec = dec_deg.to_radians();
    // Equatorial unit vector (X toward vernal equinox, Z toward north pole).
    let eq = DVec3::new(dec.cos() * ra.cos(), dec.cos() * ra.sin(), dec.sin());
    ecliptic_from_equatorial() * eq
}

/// Rotation matrix from a "pole frame" into ecliptic J2000.
///
/// The pole frame has its XY plane perpendicular to the direction (ra, dec)
/// in ICRF coordinates, and its +X axis points toward the ascending node of
/// that plane on the ICRF equator.
///
/// `R = ecliptic_from_equatorial() · Rz(ra + 90°) · Rx(90° − dec)`
pub fn ecliptic_from_pole_frame(ra_deg: f64, dec_deg: f64) -> DMat3 {
    let ra = (ra_deg + 90.0).to_radians();
    let theta = (90.0 - dec_deg).to_radians();
    ecliptic_from_equatorial() * DMat3::from_rotation_z(ra) * DMat3::from_rotation_x(theta)
}

/// Body-fixed → ecliptic J2000 orientation quaternion, from IAU pole
/// coordinates (ra, dec) and prime-meridian angle W, all in degrees.
///
/// `R = ecliptic_from_pole_frame(ra, dec) · Rz(W)`
pub fn body_orientation(ra_deg: f64, dec_deg: f64, w_deg: f64) -> DQuat {
    let rz_w = DMat3::from_rotation_z(w_deg.to_radians());
    let r = ecliptic_from_pole_frame(ra_deg, dec_deg) * rz_w;
    DQuat::from_mat3(&r)
}

/// Convert a vector from simulation axes (ecliptic, Z-up) to Bevy render
/// axes (Y-up, right-handed): `(x, y, z) → (x, z, −y)`.
pub fn to_render(v: DVec3) -> DVec3 {
    DVec3::new(v.x, v.z, -v.y)
}

/// Rotation of a mesh whose local axes are body-fixed sim axes (+Z = north pole), given the
/// body-fixed → ecliptic orientation `q`: local → ecliptic → render, i.e. `C · q` where `C`
/// maps sim → render axes. Meshes are authored in body-fixed axes, so no `C⁻¹` on the right.
pub fn to_render_quat(q: DQuat) -> DQuat {
    // The sim→render matrix is a rotation about X by −90°: (x, y, z) → (x, z, −y).
    DQuat::from_rotation_x(-PI_2) * q
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icrf_north_pole_in_ecliptic() {
        // The ICRF north pole (dec = 90°) in ecliptic J2000 should have:
        //   z = cos(ε) ≈ 0.917482
        //   y = sin(ε) ≈ 0.397777
        let v = ecliptic_dir_from_radec_deg(0.0, 90.0);
        assert!((v.z - obliquity().cos()).abs() < 1e-6, "z = {} expected {}", v.z, obliquity().cos());
        assert!((v.y - obliquity().sin()).abs() < 1e-6, "y = {} expected {}", v.y, obliquity().sin());
    }

    #[test]
    fn to_render_z_becomes_y() {
        let result = to_render(DVec3::Z);
        assert!((result - DVec3::Y).length_squared() < 1e-20);
    }

    #[test]
    fn to_render_quat_consistent_with_to_render() {
        // For any orientation q and body-fixed vector v:
        //   to_render(q · v) == to_render_quat(q) · v
        let q = DQuat::from_rotation_y(1.0) * DQuat::from_rotation_z(0.4);
        let v = DVec3::new(1.0, 2.0, 3.0);

        let lhs = to_render(q * v);
        let rhs = to_render_quat(q) * v;

        assert!((lhs - rhs).length_squared() < 1e-20, "lhs={:?} rhs={:?}", lhs, rhs);
    }

    #[test]
    fn ecliptic_equatorial_are_inverses() {
        let fwd = ecliptic_from_equatorial();
        let inv = equatorial_from_ecliptic();
        let product = fwd * inv;
        for i in 0..3 {
            for j in 0..3 {
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!(
                    (product.col(j)[i] - expected).abs() < 1e-12,
                    "({},{}) = {} expected {}",
                    i,
                    j,
                    product.col(j)[i],
                    expected
                );
            }
        }
    }

    #[test]
    fn body_orientation_is_unit_quat() {
        let q = body_orientation(281.0103, 61.4155, 329.5988);
        assert!((q.length() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn to_render_quat_is_unit() {
        let q = DQuat::from_rotation_x(0.5);
        let qr = to_render_quat(q);
        assert!((qr.length() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn ecliptic_from_pole_frame_orthogonal() {
        // The matrix should be orthogonal (det = 1, M·M^T = I).
        let m = ecliptic_from_pole_frame(281.0, 61.4);
        let mt = m.transpose();
        let product = m * mt;
        for i in 0..3 {
            for j in 0..3 {
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!((product.col(j)[i] - expected).abs() < 1e-12, "({},{}) = {}", i, j, product.col(j)[i]);
            }
        }
    }
}
