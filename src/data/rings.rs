use crate::data::stars::DataError;

/// A ring profile consisting of inner radius, radial step, and optical depth samples.
#[derive(Debug, Clone, PartialEq)]
pub struct RingProfile {
    /// Inner radius of the first sample in km.
    pub r0_km: f32,
    /// Radial spacing between samples in km.
    pub dr_km: f32,
    /// Optical depth (τ) values for each radial bin.
    pub tau: Vec<f32>,
}

impl RingProfile {
    /// Outer radius of the last sample: `r0 + dr * (n - 1)`.
    pub fn r1_km(&self) -> f32 {
        if self.tau.is_empty() {
            return self.r0_km;
        }
        self.r0_km + self.dr_km * (self.tau.len() as f32 - 1.0)
    }

    /// Linearly interpolated optical depth at radius `r_km`.
    /// Returns 0 outside the range `[r0, r1]`.
    pub fn tau_at(&self, r_km: f32) -> f32 {
        if self.tau.is_empty() || self.dr_km <= 0.0 {
            return 0.0;
        }
        let r0 = self.r0_km;
        let r1 = self.r1_km();
        if r_km < r0 || r_km > r1 {
            return 0.0;
        }
        // Index into the sample array (fractional)
        let idx = (r_km - r0) / self.dr_km;
        let i = idx as usize;
        let frac = idx - i as f32;

        if i >= self.tau.len() - 1 {
            // Clamp to last sample
            return self.tau[self.tau.len() - 1];
        }
        // Linear interpolation between samples i and i+1
        self.tau[i] * (1.0 - frac) + self.tau[i + 1] * frac
    }

    /// Build a mip chain for GPU upload.
    ///
    /// Level 0 is the original τ values. Each subsequent level has `ceil(len_k / 2)` samples,
    /// computed as the transmission-preserving average of pairs:
    /// `τ = -ln((exp(-a) + exp(-b)) / 2)`.
    /// An odd trailing sample is copied unchanged. Stops when a level has ≤ 1 sample.
    pub fn mip_chain(&self) -> Vec<Vec<f32>> {
        let mut levels: Vec<Vec<f32>> = Vec::new();
        if self.tau.is_empty() {
            return levels;
        }
        levels.push(self.tau.clone());

        loop {
            let current = levels.last().unwrap();
            if current.len() <= 1 {
                break;
            }
            let mut next = Vec::with_capacity(current.len().div_ceil(2));
            let mut i = 0;
            while i < current.len() {
                if i + 1 < current.len() {
                    // Transmission-preserving average of two samples
                    let a = current[i];
                    let b = current[i + 1];
                    let val = -(((-a).exp() + (-b).exp()) / 2.0).ln();
                    next.push(val);
                } else {
                    // Odd last sample: copy
                    next.push(current[i]);
                }
                i += 2;
            }
            levels.push(next);
        }

        levels
    }

    /// Pack the mip chain into a single 2D texture buffer with `width` texels per row.
    ///
    /// Each level starts on a new row (padded to `width`). Returns:
    /// - `data`: row-major f32 buffer of size `width * rows`
    /// - `rows`: total number of rows
    /// - `level_offsets`: for each level k, `(first_row, len)` where `len` is the number of samples in that level
    pub fn pack(&self, width: usize) -> (Vec<f32>, usize, Vec<(u32, u32)>) {
        let width = width.max(1);
        let mut data: Vec<f32> = Vec::new();
        let mut offsets = Vec::new();
        let mut row = 0usize;
        for level in self.mip_chain() {
            let rows = level.len().div_ceil(width).max(1);
            offsets.push((row as u32, level.len() as u32));
            data.extend_from_slice(&level);
            data.resize((row + rows) * width, 0.0);
            row += rows;
        }
        (data, row, offsets)
    }
}

/// Parse a byte slice in the "RNG1" binary format into a [`RingProfile`].
///
/// # Format
/// - 4 bytes magic `b"RNG1"`
/// - 4 bytes `u32` LE sample count `n`
/// - 4 bytes `f32` LE `r0_km`
/// - 4 bytes `f32` LE `dr_km`
/// - `n` × 4 bytes `f32` LE optical depth values
pub fn parse_ring_profile(bytes: &[u8]) -> Result<RingProfile, DataError> {
    if bytes.len() < 16 {
        return Err(DataError::Truncated);
    }
    if &bytes[0..4] != b"RNG1" {
        return Err(DataError::BadMagic);
    }
    let n = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let r0_km = f32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let dr_km = f32::from_le_bytes(bytes[12..16].try_into().unwrap());

    let needed = 16 + n * 4;
    if bytes.len() < needed {
        return Err(DataError::Truncated);
    }

    let mut tau = Vec::with_capacity(n);
    for i in 0..n {
        let off = 16 + i * 4;
        tau.push(f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()));
    }

    Ok(RingProfile { r0_km, dr_km, tau })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mip_two_zeros() {
        let profile = RingProfile { r0_km: 0.0, dr_km: 1.0, tau: vec![0.0, 0.0] };
        let chain = profile.mip_chain();
        assert_eq!(chain.len(), 2);
        assert!((chain[1][0] - 0.0).abs() < 1e-6, "mip of [0,0] should be 0, got {}", chain[1][0]);
    }

    #[test]
    fn test_mip_zero_and_large() {
        let profile = RingProfile { r0_km: 0.0, dr_km: 1.0, tau: vec![0.0, 50.0] };
        let chain = profile.mip_chain();
        assert_eq!(chain.len(), 2);
        // -ln((exp(0) + exp(-50)) / 2) ≈ -ln(1/2) = ln(2) ≈ 0.6931
        let expected = (2.0f64).ln() as f32;
        assert!((chain[1][0] - expected).abs() < 1e-3, "expected ~{}, got {}", expected, chain[1][0]);
    }

    #[test]
    fn test_pack_level_on_next_row() {
        let profile = RingProfile {
            r0_km: 100.0,
            dr_km: 1.0,
            tau: vec![1.0, 2.0, 3.0, 4.0], // 4 samples → level 1 has 2 samples
        };
        let width = 8;
        let (data, rows, offsets) = profile.pack(width);

        // Level 0: 4 samples, starts at row 0
        assert_eq!(offsets[0], (0, 4));
        // Level 1: 2 samples, starts at row 1
        assert_eq!(offsets[1], (1, 2));
        // Levels 4 → 2 → 1 samples: three rows in total
        assert_eq!(rows, 3);
        assert_eq!(offsets[2], (2, 1));
        // Data size = width * rows = 16
        assert_eq!(data.len(), width * rows);

        // Verify level 0 data is in first row
        assert!((data[0] - 1.0).abs() < 1e-6);
        assert!((data[3] - 4.0).abs() < 1e-6);
    }

    #[test]
    fn test_tau_at_interpolation() {
        let profile = RingProfile { r0_km: 10.0, dr_km: 2.0, tau: vec![1.0, 3.0, 5.0] };
        // At r=10 (first sample): should be 1.0
        assert!((profile.tau_at(10.0) - 1.0).abs() < 1e-6);
        // At r=12 (second sample): should be 3.0
        assert!((profile.tau_at(12.0) - 3.0).abs() < 1e-6);
        // At r=11 (midpoint): should be 2.0
        assert!((profile.tau_at(11.0) - 2.0).abs() < 1e-6);
        // Outside range: 0
        assert_eq!(profile.tau_at(5.0), 0.0);
        assert_eq!(profile.tau_at(20.0), 0.0);
    }

    #[test]
    fn test_r1_km() {
        let profile = RingProfile {
            r0_km: 100.0,
            dr_km: 5.0,
            tau: vec![1.0; 10], // 10 samples
        };
        // r1 = 100 + 5*(10-1) = 145
        assert!((profile.r1_km() - 145.0).abs() < 1e-3);
    }

    #[test]
    fn test_parse_ring_profile_round_trip() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"RNG1");
        buf.extend_from_slice(&3u32.to_le_bytes()); // n=3
        buf.extend_from_slice(&50.0f32.to_le_bytes()); // r0_km
        buf.extend_from_slice(&2.5f32.to_le_bytes()); // dr_km
        buf.extend_from_slice(&0.1f32.to_le_bytes());
        buf.extend_from_slice(&0.5f32.to_le_bytes());
        buf.extend_from_slice(&1.2f32.to_le_bytes());

        let profile = parse_ring_profile(&buf).unwrap();
        assert!((profile.r0_km - 50.0).abs() < 1e-4);
        assert!((profile.dr_km - 2.5).abs() < 1e-4);
        assert_eq!(profile.tau.len(), 3);
        assert!((profile.tau[2] - 1.2).abs() < 1e-4);
    }
}
