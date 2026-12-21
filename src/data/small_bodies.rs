use crate::data::stars::DataError;

/// Classification of a small body orbit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SmallBodyClass {
    MainBelt,
    InnerMainBelt,
    OuterMainBelt,
    MarsCrosser,
    Apollo,
    Aten,
    Amor,
    Atira,
    JupiterTrojan,
    Centaur,
    TransNeptunian,
    ParabolicAsteroid,
    Hyperbolic,
    Other,
}

impl SmallBodyClass {
    /// Map a numeric code from the binary file to the corresponding enum variant.
    pub fn from_code(c: u32) -> Self {
        match c {
            0 => SmallBodyClass::MainBelt,
            1 => SmallBodyClass::InnerMainBelt,
            2 => SmallBodyClass::OuterMainBelt,
            3 => SmallBodyClass::MarsCrosser,
            4 => SmallBodyClass::Apollo,
            5 => SmallBodyClass::Aten,
            6 => SmallBodyClass::Amor,
            7 => SmallBodyClass::Atira,
            8 => SmallBodyClass::JupiterTrojan,
            9 => SmallBodyClass::Centaur,
            10 => SmallBodyClass::TransNeptunian,
            11 => SmallBodyClass::ParabolicAsteroid,
            12 => SmallBodyClass::Hyperbolic,
            _ => SmallBodyClass::Other,
        }
    }

    /// Human-readable label for this class.
    pub fn label(self) -> &'static str {
        match self {
            SmallBodyClass::MainBelt => "Main Belt",
            SmallBodyClass::InnerMainBelt => "Inner Main Belt",
            SmallBodyClass::OuterMainBelt => "Outer Main Belt",
            SmallBodyClass::MarsCrosser => "Mars Crosser",
            SmallBodyClass::Apollo => "Apollo",
            SmallBodyClass::Aten => "Aten",
            SmallBodyClass::Amor => "Amor",
            SmallBodyClass::Atira => "Atira",
            SmallBodyClass::JupiterTrojan => "Jupiter Trojan",
            SmallBodyClass::Centaur => "Centaur",
            SmallBodyClass::TransNeptunian => "Trans-Neptunian",
            SmallBodyClass::ParabolicAsteroid => "Parabolic Asteroid",
            SmallBodyClass::Hyperbolic => "Hyperbolic",
            SmallBodyClass::Other => "Other",
        }
    }

    /// Numeric code used in the binary file format.
    pub fn to_code(self) -> u32 {
        match self {
            SmallBodyClass::MainBelt => 0,
            SmallBodyClass::InnerMainBelt => 1,
            SmallBodyClass::OuterMainBelt => 2,
            SmallBodyClass::MarsCrosser => 3,
            SmallBodyClass::Apollo => 4,
            SmallBodyClass::Aten => 5,
            SmallBodyClass::Amor => 6,
            SmallBodyClass::Atira => 7,
            SmallBodyClass::JupiterTrojan => 8,
            SmallBodyClass::Centaur => 9,
            SmallBodyClass::TransNeptunian => 10,
            SmallBodyClass::ParabolicAsteroid => 11,
            SmallBodyClass::Hyperbolic => 12,
            SmallBodyClass::Other => u32::MAX,
        }
    }
}

/// A single small body record parsed from the ORB1 binary format.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmallBody {
    /// Semi-major axis in AU.
    pub a_au: f64,
    /// Eccentricity.
    pub e: f64,
    /// Inclination in degrees.
    pub i_deg: f64,
    /// Longitude of ascending node in degrees.
    pub node_deg: f64,
    /// Argument of perihelion in degrees.
    pub arg_peri_deg: f64,
    /// Mean anomaly at epoch in degrees.
    pub mean_anomaly_deg: f64,
    /// Epoch as Julian Date.
    pub epoch_jd: f64,
    /// Absolute magnitude H (may be NaN).
    pub h_mag: f64,
    /// Orbital class classification.
    pub class: SmallBodyClass,
}

/// Parse a byte slice in the "ORB1" binary format into a vector of [`SmallBody`] records.
///
/// # Format
/// - 4 bytes magic `b"ORB1"`
/// - 4 bytes `u32` LE record count
/// - `count` × 68-byte records:
///   - 9 × `f64` (a_au, e, i_deg, node_deg, arg_peri_deg, mean_anomaly_deg, epoch_jd, h_mag) — that's 8 f64s = 64 bytes
///   - Wait, let me recount: a_au(8) + e(8) + i_deg(8) + node_deg(8) + arg_peri_deg(8) + mean_anomaly_deg(8) + epoch_jd(8) + h_mag(8) = 64 bytes
///   - u32 class_code (4 bytes)
///   - Total: 68 bytes ✓
pub fn parse_small_bodies(bytes: &[u8]) -> Result<Vec<SmallBody>, DataError> {
    if bytes.len() < 8 {
        return Err(DataError::Truncated);
    }
    if &bytes[0..4] != b"ORB1" {
        return Err(DataError::BadMagic);
    }
    let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let record_size = 68usize;
    let needed = 8 + count * record_size;
    if bytes.len() < needed {
        return Err(DataError::Truncated);
    }

    let mut bodies = Vec::with_capacity(count);
    for i in 0..count {
        let off = 8 + i * record_size;
        let a_au = f64::from_le_bytes(bytes[off..off + 8].try_into().unwrap());
        let e = f64::from_le_bytes(bytes[off + 8..off + 16].try_into().unwrap());
        let i_deg = f64::from_le_bytes(bytes[off + 16..off + 24].try_into().unwrap());
        let node_deg = f64::from_le_bytes(bytes[off + 24..off + 32].try_into().unwrap());
        let arg_peri_deg = f64::from_le_bytes(bytes[off + 32..off + 40].try_into().unwrap());
        let mean_anomaly_deg = f64::from_le_bytes(bytes[off + 40..off + 48].try_into().unwrap());
        let epoch_jd = f64::from_le_bytes(bytes[off + 48..off + 56].try_into().unwrap());
        let h_mag = f64::from_le_bytes(bytes[off + 56..off + 64].try_into().unwrap());
        let class_code = u32::from_le_bytes(bytes[off + 64..off + 68].try_into().unwrap());

        bodies.push(SmallBody {
            a_au,
            e,
            i_deg,
            node_deg,
            arg_peri_deg,
            mean_anomaly_deg,
            epoch_jd,
            h_mag,
            class: SmallBodyClass::from_code(class_code),
        });
    }

    Ok(bodies)
}

/// Mean motion in degrees per day for a massless body orbiting at semi-major axis `a_au` (in AU).
///
/// Uses the Gaussian gravitational constant: `n = 0.9856076686 / a^1.5`.
pub fn mean_motion_deg_per_day(a_au: f64) -> f64 {
    0.985_607_668_6 / (a_au * a_au).sqrt() / a_au.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_round_trip_two_records() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"ORB1");
        buf.extend_from_slice(&2u32.to_le_bytes());

        // Record 1
        buf.extend_from_slice(&2.5f64.to_le_bytes()); // a_au
        buf.extend_from_slice(&0.1f64.to_le_bytes()); // e
        buf.extend_from_slice(&7.0f64.to_le_bytes()); // i_deg
        buf.extend_from_slice(&80.0f64.to_le_bytes()); // node_deg
        buf.extend_from_slice(&90.0f64.to_le_bytes()); // arg_peri_deg
        buf.extend_from_slice(&45.0f64.to_le_bytes()); // mean_anomaly_deg
        buf.extend_from_slice(&2460000.0f64.to_le_bytes()); // epoch_jd
        buf.extend_from_slice(&18.5f64.to_le_bytes()); // h_mag
        buf.extend_from_slice(&4u32.to_le_bytes()); // class_code = Apollo

        // Record 2
        buf.extend_from_slice(&40.0f64.to_le_bytes()); // a_au
        buf.extend_from_slice(&0.25f64.to_le_bytes()); // e
        buf.extend_from_slice(&14.0f64.to_le_bytes()); // i_deg
        buf.extend_from_slice(&100.0f64.to_le_bytes()); // node_deg
        buf.extend_from_slice(&200.0f64.to_le_bytes()); // arg_peri_deg
        buf.extend_from_slice(&300.0f64.to_le_bytes()); // mean_anomaly_deg
        buf.extend_from_slice(&2459000.0f64.to_le_bytes()); // epoch_jd
        buf.extend_from_slice(&f64::NAN.to_le_bytes()); // h_mag = NaN
        buf.extend_from_slice(&10u32.to_le_bytes()); // class_code = TransNeptunian

        assert_eq!(buf.len(), 8 + 2 * 68);

        let bodies = parse_small_bodies(&buf).unwrap();
        assert_eq!(bodies.len(), 2);

        // Check record 1
        assert!((bodies[0].a_au - 2.5).abs() < 1e-9);
        assert!((bodies[0].e - 0.1).abs() < 1e-9);
        assert_eq!(bodies[0].class, SmallBodyClass::Apollo);

        // Check record 2
        assert!((bodies[1].a_au - 40.0).abs() < 1e-9);
        assert!(bodies[1].h_mag.is_nan());
        assert_eq!(bodies[1].class, SmallBodyClass::TransNeptunian);
    }

    #[test]
    fn test_mean_motion_1au() {
        // At 1 AU, mean motion should be approximately 0.9856 deg/day
        let n = mean_motion_deg_per_day(1.0);
        assert!((n - 0.9856076686).abs() < 1e-9);
    }

    #[test]
    fn test_class_from_code() {
        assert_eq!(SmallBodyClass::from_code(0), SmallBodyClass::MainBelt);
        assert_eq!(SmallBodyClass::from_code(12), SmallBodyClass::Hyperbolic);
        assert_eq!(SmallBodyClass::from_code(99), SmallBodyClass::Other);
    }

    #[test]
    fn test_bad_magic() {
        let buf = b"XXXX\x00\x00\x00\x00";
        assert!(matches!(parse_small_bodies(buf), Err(DataError::BadMagic)));
    }
}
