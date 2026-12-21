# Task 07 — Observational geometry (`src/astro/geometry.rs`)

Pure f64 functions (use `bevy::math::DVec3`), fully documented, with unit tests. No Bevy ECS. Produce one file.

```rust
/// Fraction of the solar disk visible from `p` past one spherical occluder (centre `occ`, radius `occ_r`),
/// with the Sun at `sun` (radius `sun_r`). Exact area of overlap of two circles in angular space
/// (angular radii a_s = asin(sun_r/|sun-p|), a_o = asin(occ_r/|occ-p|), separation θ between directions).
/// Returns 1.0 when the occluder is farther than the Sun or behind the observer (dot <= 0).
/// Cases: θ >= a_s + a_o → 1; θ <= |a_s - a_o| → if a_o >= a_s {0} else {1 - a_o²/a_s²};
/// otherwise use the standard lens-area formula
///   A = a_s² acos(d1/a_s) - d1 sqrt(a_s²-d1²) + a_o² acos(d2/a_o) - d2 sqrt(a_o²-d2²),
///   d1 = (θ² + a_s² - a_o²) / (2θ), d2 = θ - d1, result 1 - A/(π a_s²).  (small-angle, planar)
pub fn sunlight_fraction(p: DVec3, sun: DVec3, sun_r: f64, occ: DVec3, occ_r: f64) -> f64;

/// Phase angle (radians) at `body` between the directions to the Sun and to the observer.
pub fn phase_angle(body: DVec3, sun: DVec3, observer: DVec3) -> f64;

/// Illuminated fraction of the disk: (1 + cos(phase)) / 2.
pub fn illuminated_fraction(phase: f64) -> f64;

/// Apparent angular diameter (radians) of a sphere of radius r at distance d: 2 asin(r/d) (π if d <= r).
pub fn angular_diameter(r: f64, d: f64) -> f64;

/// Formats an angle in radians as "1° 23′ 45″" (d >= 1°), "12′ 34.5″" (>= 1′) or "12.3″".
pub fn format_angle(rad: f64) -> String;
```
Tests (all must be numerically correct — compute expectations by hand in comments):
- sunlight_fraction: no occluder in the way → 1; occluder much larger and centred → 0; occluder of half the
  Sun's angular radius centred → 0.75; occluder behind the observer → 1; partial overlap result strictly in (0,1).
- phase_angle: sun and observer in the same direction → 0; perpendicular → π/2.
- illuminated_fraction(0)=1, (π)=0, (π/2)=0.5.
- angular_diameter(1, 2) = 2·asin(0.5) = π/3.
- format_angle(1° = 0.017453292519943295 rad) == "1° 0′ 0″"; format_angle of 30″ → "30.0″".
