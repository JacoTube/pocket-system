use std::fmt;

/// Errors that can occur when parsing binary data files.
#[derive(Debug)]
pub enum DataError {
    /// The file header magic bytes do not match the expected value.
    BadMagic,
    /// The byte slice is too short to contain all declared records.
    Truncated,
    /// A name field contains invalid UTF-8.
    Utf8,
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DataError::BadMagic => write!(f, "bad magic bytes in file header"),
            DataError::Truncated => write!(f, "file truncated: not enough data for declared record count"),
            DataError::Utf8 => write!(f, "invalid UTF-8 in name field"),
        }
    }
}

impl std::error::Error for DataError {}

/// A single star record parsed from the STR1 binary format.
#[derive(Debug, Clone, PartialEq)]
pub struct Star {
    /// Right ascension in degrees (J2000).
    pub ra_deg: f32,
    /// Declination in degrees (J2000).
    pub dec_deg: f32,
    /// Visual apparent magnitude.
    pub vmag: f32,
    /// B−V colour index.
    pub b_minus_v: f32,
    /// Henry Draper catalogue number.
    pub hr: u32,
    /// Star name (UTF-8, zero-padded in file).
    pub name: String,
}

/// Parse a byte slice in the "STR1" binary format into a vector of [`Star`] records.
///
/// # Format
/// - 4 bytes magic `b"STR1"`
/// - 4 bytes `u32` LE record count
/// - `count` × 52-byte records:
///   - `f32 ra_deg`, `f32 dec_deg`, `f32 vmag`, `f32 b_minus_v`
///   - `u32 hr_number`
///   - `u8 name_len`
///   - `[u8; 31] name_utf8` (zero-padded)
pub fn parse_stars(bytes: &[u8]) -> Result<Vec<Star>, DataError> {
    if bytes.len() < 8 {
        return Err(DataError::Truncated);
    }
    if &bytes[0..4] != b"STR1" {
        return Err(DataError::BadMagic);
    }
    let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let record_size = 52usize;
    let needed = 8 + count * record_size;
    if bytes.len() < needed {
        return Err(DataError::Truncated);
    }

    let mut stars = Vec::with_capacity(count);
    for i in 0..count {
        let off = 8 + i * record_size;
        let ra_deg = f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
        let dec_deg = f32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap());
        let vmag = f32::from_le_bytes(bytes[off + 8..off + 12].try_into().unwrap());
        let b_minus_v = f32::from_le_bytes(bytes[off + 12..off + 16].try_into().unwrap());
        let hr = u32::from_le_bytes(bytes[off + 16..off + 20].try_into().unwrap());
        let name_len = bytes[off + 20] as usize;
        let name_bytes = &bytes[off + 21..off + 52];
        let name_slice = if name_len <= 31 { &name_bytes[..name_len] } else { &name_bytes[..31] };
        let name = std::str::from_utf8(name_slice).map_err(|_| DataError::Utf8)?.to_string();

        stars.push(Star { ra_deg, dec_deg, vmag, b_minus_v, hr, name });
    }

    Ok(stars)
}

/// Estimate effective temperature (K) from B−V colour index using the
/// Ballesteros (2012) approximation:
///
/// `T = 4600 * (1 / (0.92*bv + 1.7) + 1 / (0.92*bv + 0.62))`
pub fn temperature_from_bv(bv: f32) -> f32 {
    let x = 0.92 * bv;
    4600.0 * (1.0 / (x + 1.7) + 1.0 / (x + 0.62))
}

/// Compute the linear-sRGB colour of a black body at temperature `t` kelvin,
/// normalised so the maximum channel equals 1.0.
///
/// Integrates Planck's law over visible wavelengths (380–780 nm, 5 nm steps)
/// weighted by CIE 1931 colour matching functions approximated via the
/// Wyman–Sloan–Shirley (2013) multi-lobe Gaussian fit.
pub fn blackbody_linear_srgb(t: f32) -> [f32; 3] {
    let c2: f64 = 1.4387769e-2; // second radiation constant, m·K
    let t_f = t as f64;

    let mut x_sum = 0.0f64;
    let mut y_sum = 0.0f64;
    let mut z_sum = 0.0f64;

    let mut lam_nm = 380i32;
    while lam_nm <= 780 {
        let lam_m = (lam_nm as f64) * 1e-9;
        let exponent = c2 / (lam_m * t_f);
        let planck = 1.0 / (lam_m.powi(5) * (exponent.exp() - 1.0));

        let lam = lam_nm as f64;
        x_sum += planck * cie_xbar(lam);
        y_sum += planck * cie_ybar(lam);
        z_sum += planck * cie_zbar(lam);

        lam_nm += 5;
    }

    // XYZ → linear sRGB matrix
    let mut r = 3.2404542 * x_sum - 1.5371385 * y_sum - 0.4985314 * z_sum;
    let mut g = -0.9692660 * x_sum + 1.8760108 * y_sum + 0.0415560 * z_sum;
    let mut b = 0.0556434 * x_sum - 0.2040259 * y_sum + 1.0572252 * z_sum;

    // Clamp negatives to zero
    if r < 0.0 {
        r = 0.0;
    }
    if g < 0.0 {
        g = 0.0;
    }
    if b < 0.0 {
        b = 0.0;
    }

    // Normalise so max channel is 1.0
    let max_ch = r.max(g).max(b);
    if max_ch > 0.0 {
        r /= max_ch;
        g /= max_ch;
        b /= max_ch;
    }

    [r as f32, g as f32, b as f32]
}

/// Gaussian multi-lobe helper (Wyman–Sloan–Shirley 2013).
fn gauss(x: f64, mu: f64, s1: f64, s2: f64) -> f64 {
    let sigma = if x < mu { s1 } else { s2 };
    let d = (x - mu) / sigma;
    (-0.5 * d * d).exp()
}

/// CIE 1931 x̄(λ) approximation, λ in nm.
fn cie_xbar(lam: f64) -> f64 {
    1.056 * gauss(lam, 599.8, 37.9, 31.0) + 0.362 * gauss(lam, 442.0, 16.0, 26.7)
        - 0.065 * gauss(lam, 501.1, 20.4, 26.2)
}

/// CIE 1931 ȳ(λ) approximation, λ in nm.
fn cie_ybar(lam: f64) -> f64 {
    0.821 * gauss(lam, 568.8, 46.9, 40.5) + 0.286 * gauss(lam, 530.9, 16.3, 31.1)
}

/// CIE 1931 z̄(λ) approximation, λ in nm.
fn cie_zbar(lam: f64) -> f64 {
    1.217 * gauss(lam, 437.0, 11.8, 36.0) + 0.681 * gauss(lam, 459.0, 26.0, 13.8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_temperature_from_bv_solar() {
        let t = temperature_from_bv(0.65);
        assert!((5700.0..=5900.0).contains(&t), "got {}", t);
    }

    #[test]
    fn test_blackbody_5800k_is_white() {
        let [r, g, b] = blackbody_linear_srgb(5800.0);
        assert!(r > 0.75, "r={} for 5800K", r);
        assert!(g > 0.75, "g={} for 5800K", g);
        assert!(b > 0.75, "b={} for 5800K", b);
    }

    #[test]
    fn test_blackbody_3000k_is_red() {
        let [r, _g, b] = blackbody_linear_srgb(3000.0);
        assert!((r - 1.0).abs() < 1e-4, "r={} for 3000K", r);
        assert!(b < 0.5, "b={} for 3000K", b);
    }

    #[test]
    fn test_blackbody_15000k_is_blue() {
        let [_r, _g, b] = blackbody_linear_srgb(15000.0);
        assert!((b - 1.0).abs() < 1e-4, "b={} for 15000K", b);
    }

    #[test]
    fn test_parse_stars_round_trip() {
        // Build a minimal STR1 file with one star
        let mut buf = Vec::new();
        buf.extend_from_slice(b"STR1");
        buf.extend_from_slice(&1u32.to_le_bytes());
        // ra_deg=180.0, dec_deg=45.0, vmag=1.5, b_minus_v=0.7
        buf.extend_from_slice(&180.0f32.to_le_bytes());
        buf.extend_from_slice(&45.0f32.to_le_bytes());
        buf.extend_from_slice(&1.5f32.to_le_bytes());
        buf.extend_from_slice(&0.7f32.to_le_bytes());
        // hr_number=1234
        buf.extend_from_slice(&1234u32.to_le_bytes());
        // name_len=3, name="Sir"
        buf.push(3u8);
        let mut name_field = [0u8; 31];
        name_field[..3].copy_from_slice(b"Sir");
        buf.extend_from_slice(&name_field);

        assert_eq!(buf.len(), 8 + 52);

        let stars = parse_stars(&buf).unwrap();
        assert_eq!(stars.len(), 1);
        assert!((stars[0].ra_deg - 180.0).abs() < 1e-3);
        assert!((stars[0].dec_deg - 45.0).abs() < 1e-3);
        assert_eq!(stars[0].hr, 1234);
        assert_eq!(stars[0].name, "Sir");
    }

    #[test]
    fn test_parse_stars_bad_magic() {
        let buf = b"XXXX\x00\x00\x00\x00";
        assert!(matches!(parse_stars(buf), Err(DataError::BadMagic)));
    }

    #[test]
    fn test_parse_stars_truncated() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"STR1");
        buf.extend_from_slice(&2u32.to_le_bytes()); // claims 2 records but none follow
        assert!(matches!(parse_stars(&buf), Err(DataError::Truncated)));
    }

    #[test]
    fn test_blackbody_15000k_r_less_than_09() {
        let [r, _g, _b] = blackbody_linear_srgb(15000.0);
        assert!(r < 0.9, "r={} for 15000K expected < 0.9", r);
    }
}
