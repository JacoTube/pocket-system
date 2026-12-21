# Task 02 — binary data loaders and GPU point meshes

Crates available: `bevy` 0.20.1 (use `bevy::prelude::*`, `bevy::math::*`, `bevy::mesh::{Indices, PrimitiveTopology}`,
`bevy::asset::RenderAssetUsages`). No other crates. All binary data is little-endian.

Produce:
- `src/data/mod.rs`  — `pub mod stars; pub mod small_bodies; pub mod rings;`
- `src/data/stars.rs`
- `src/data/small_bodies.rs`
- `src/data/rings.rs`
- `src/render/point_meshes.rs`

Use `crate::astro::frames::{ecliptic_dir_from_radec_deg, to_render}` (signatures:
`fn ecliptic_dir_from_radec_deg(ra_deg: f64, dec_deg: f64) -> DVec3`, `fn to_render(v: DVec3) -> DVec3`).

## 1. `src/data/stars.rs`
File format "STR1": header `[u8;4] magic = b"STR1"`, `u32 count`; then `count` records of 52 bytes:
`f32 ra_deg, f32 dec_deg, f32 vmag, f32 b_minus_v, u32 hr_number, u8 name_len, [u8;31] name_utf8 (zero padded)`.
```rust
#[derive(Debug, Clone, PartialEq)]
pub struct Star { pub ra_deg: f32, pub dec_deg: f32, pub vmag: f32, pub b_minus_v: f32, pub hr: u32, pub name: String }
#[derive(Debug)]
pub enum DataError { BadMagic, Truncated, Utf8 }   // implement Display + std::error::Error
pub fn parse_stars(bytes: &[u8]) -> Result<Vec<Star>, DataError>;
/// Effective temperature from B−V (Ballesteros 2012): T = 4600 * (1/(0.92*bv + 1.7) + 1/(0.92*bv + 0.62))
pub fn temperature_from_bv(bv: f32) -> f32;
/// Linear-sRGB colour of a black body at temperature `t` kelvin, normalised so the max channel is 1.0.
pub fn blackbody_linear_srgb(t: f32) -> [f32; 3];
```
`blackbody_linear_srgb`: integrate Planck's law B(λ,T) = 1/(λ⁵ (exp(c2/(λT)) − 1)) with c2 = 1.4387769e-2 m·K
over λ = 380..780 nm in 5 nm steps, weighting with the CIE 1931 colour matching functions approximated by
Wyman–Sloan–Shirley (2013) multi-lobe fit (λ in nm):
```
g(x, mu, s1, s2) = exp(-0.5 * ((x - mu) / (if x < mu {s1} else {s2}))^2)
xbar = 1.056*g(λ,599.8,37.9,31.0) + 0.362*g(λ,442.0,16.0,26.7) - 0.065*g(λ,501.1,20.4,26.2)
ybar = 0.821*g(λ,568.8,46.9,40.5) + 0.286*g(λ,530.9,16.3,31.1)
zbar = 1.217*g(λ,437.0,11.8,36.0) + 0.681*g(λ,459.0,26.0,13.8)
```
Then XYZ → linear sRGB:
```
r =  3.2404542*X - 1.5371385*Y - 0.4985314*Z
g = -0.9692660*X + 1.8760108*Y + 0.0415560*Z
b =  0.0556434*X - 0.2040259*Y + 1.0572252*Z
```
clamp negatives to 0, divide by the max channel. Tests: 5800 K is nearly white (all channels > 0.75);
3000 K has r == 1.0 and b < 0.5; 15000 K has b == 1.0 and r < 0.9; temperature_from_bv(0.65) within 5700..5900.

## 2. `src/data/small_bodies.rs`
File format "ORB1": `[u8;4] b"ORB1"`, `u32 count`, then records of 68 bytes:
`f64 a_au, f64 e, f64 i_deg, f64 node_deg, f64 arg_peri_deg, f64 mean_anomaly_deg, f64 epoch_jd, f64 h_mag, u32 class_code`.
(`h_mag` may be NaN.)
```rust
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmallBody { pub a_au: f64, pub e: f64, pub i_deg: f64, pub node_deg: f64, pub arg_peri_deg: f64,
                       pub mean_anomaly_deg: f64, pub epoch_jd: f64, pub h_mag: f64, pub class: SmallBodyClass }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SmallBodyClass { MainBelt, InnerMainBelt, OuterMainBelt, MarsCrosser, Apollo, Aten, Amor, Atira,
                          JupiterTrojan, Centaur, TransNeptunian, ParabolicAsteroid, Hyperbolic, Other }
// codes: 0 MainBelt,1 InnerMainBelt,2 OuterMainBelt,3 MarsCrosser,4 Apollo,5 Aten,6 Amor,7 Atira,8 JupiterTrojan,
//        9 Centaur,10 TransNeptunian,11 ParabolicAsteroid,12 Hyperbolic, anything else Other
impl SmallBodyClass { pub fn from_code(c: u32) -> Self; pub fn label(self) -> &'static str; }
pub fn parse_small_bodies(bytes: &[u8]) -> Result<Vec<SmallBody>, crate::data::stars::DataError>;
/// Mean motion in degrees/day: 0.985_607_668_6 / a_au^1.5 (Gaussian constant, massless body)
pub fn mean_motion_deg_per_day(a_au: f64) -> f64;
```
Tests: round-trip — build a byte buffer for two records by hand with `to_le_bytes` and parse it back.

## 3. `src/data/rings.rs`
File format "RNG1": `[u8;4] b"RNG1"`, `u32 n`, `f32 r0_km`, `f32 dr_km`, then `n` × `f32 tau` (normal optical depth).
```rust
#[derive(Debug, Clone, PartialEq)]
pub struct RingProfile { pub r0_km: f32, pub dr_km: f32, pub tau: Vec<f32> }
impl RingProfile {
    pub fn r1_km(&self) -> f32;                  // r0 + dr*(n-1)
    /// Linear interpolation; 0 outside the range.
    pub fn tau_at(&self, r_km: f32) -> f32;
    /// Build a mip chain for GPU upload. Level 0 = tau itself. Level k+1 has ceil(len_k/2) samples, each the
    /// "transmission-preserving" average of two samples of level k:  tau = -ln( (exp(-a) + exp(-b)) / 2 ).
    /// (an odd last sample is copied). Stop when a level has <= 1 sample.
    pub fn mip_chain(&self) -> Vec<Vec<f32>>;
    /// Pack the mip chain into one 2D texture with `width` texels per row. Each level starts on a new row.
    /// Returns (data as Vec<f32> row-major of size width*rows, rows, level_offsets) where level_offsets[k] =
    /// (first_row, len) for level k.
    pub fn pack(&self, width: usize) -> (Vec<f32>, usize, Vec<(u32, u32)>);
}
pub fn parse_ring_profile(bytes: &[u8]) -> Result<RingProfile, crate::data::stars::DataError>;
```
Tests: mip of [0,0] is [0]; mip of [0, +inf-like 50.0] ≈ ln 2 (0.693) within 1e-3; pack puts level 1 on the row after level 0.

## 4. `src/render/point_meshes.rs`
Billboard meshes expanded in the vertex shader (the shader is written separately). Each point becomes a quad of
4 vertices with corners (−1,−1), (1,−1), (1,1), (−1,1) in `Mesh::ATTRIBUTE_UV_0`, and 6 indices (0,1,2, 0,2,3)
offset per quad, `Indices::U32`. `PrimitiveTopology::TriangleList`, `RenderAssetUsages::RENDER_WORLD`.

```rust
/// Stars: POSITION = to_render(ecliptic_dir_from_radec_deg(ra,dec)) as Vec3 (unit vector, same for the 4 corners);
/// COLOR (Mesh::ATTRIBUTE_COLOR, [f32;4]) = blackbody_linear_srgb(temperature_from_bv(bv)) in rgb, and
/// alpha = 10^(-0.4 * vmag) (relative flux, Vega = 1).
pub fn star_mesh(stars: &[crate::data::stars::Star]) -> Mesh;

/// Small bodies, elements packed for GPU propagation (all f32):
///   POSITION = [a_au, e, i_rad]
///   NORMAL   = [node_rad, arg_peri_rad, mean_anomaly_at_epoch_rad]
///   COLOR    = [mean_motion_rad_per_day, (epoch_jd - 2451545.0) as f32, class_code as f32, h_mag (NaN -> 99.0)]
///   UV_0     = corner
pub fn small_body_mesh(bodies: &[crate::data::small_bodies::SmallBody]) -> Mesh;
```
Class code for COLOR.z: the same numeric codes as the file. Write a test that `star_mesh` of 3 stars has 12 vertices
and 18 indices.
