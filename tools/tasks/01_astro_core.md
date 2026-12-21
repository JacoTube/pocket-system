# Task 01 — `src/astro/` core math (pure Rust, no ECS)

Create these files. The only external crate allowed is `bevy::math` (re-export of glam):
`use bevy::math::{DVec3, DQuat, DMat3};`. Everything is f64. Angles in public structs are RADIANS
unless the name ends in `_deg`.

Files to produce:
- `src/astro/mod.rs`  — `pub mod time; pub mod kepler; pub mod frames; pub mod planets; pub mod rotation;` and
  `pub const AU_KM: f64 = 149_597_870.7;`
- `src/astro/time.rs`
- `src/astro/kepler.rs`
- `src/astro/frames.rs`
- `src/astro/planets.rs`
- `src/astro/rotation.rs`

## Conventions
- Simulation frame = **heliocentric ecliptic J2000**, right-handed: +X toward the vernal equinox,
  +Z toward ecliptic north. Distances in **km**.
- Time argument `jd` is a Julian Date in TDB. `d = jd - 2451545.0` (days), `t = d / 36525.0` (centuries).

## time.rs
```rust
pub const J2000_JD: f64 = 2451545.0;
pub const SECONDS_PER_DAY: f64 = 86400.0;
pub const DAYS_PER_CENTURY: f64 = 36525.0;
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalendarDate { pub year: i32, pub month: u32, pub day: u32, pub hour: u32, pub minute: u32, pub second: f64 }
pub fn jd_from_calendar(c: &CalendarDate) -> f64;   // Meeus "Astronomical Algorithms" ch.7: Gregorian calendar
                                                    // from 1582-10-15 on, Julian calendar before. Fractional day from h/m/s.
pub fn calendar_from_jd(jd: f64) -> CalendarDate;   // inverse (Meeus ch.7), handle rounding so seconds never reach 60.0
pub fn delta_t_seconds(year: f64) -> f64;           // TT-UTC
pub fn tdb_from_utc(jd_utc: f64) -> f64;            // jd_utc + delta_t/86400 (TDB≈TT here)
pub fn utc_from_tdb(jd_tdb: f64) -> f64;            // inverse (one fixed-point iteration is enough)
pub fn days_since_j2000(jd: f64) -> f64;
pub fn centuries_since_j2000(jd: f64) -> f64;
```
`delta_t_seconds`: piecewise-linear interpolation through these (year, seconds) points for
1950 ≤ year ≤ 2025: (1950, 29.07) (1960, 33.15) (1970, 40.18) (1980, 50.54) (1990, 56.86) (2000, 63.83)
(2010, 66.07) (2020, 69.36) (2025, 69.20). For 2025 < year ≤ 2100 return 69.20.
Otherwise use `-20.0 + 32.0 * u * u` with `u = (year - 1820.0) / 100.0`.
Tests: 2000-01-01 12:00:00 → 2451545.0; 1957-10-04 19:26:24 → 2436116.31; 333-01-27 12:00 → 1842713.0;
round trip calendar→jd→calendar for 5 dates.

## kepler.rs
```rust
/// Classical elements. Angles in radians, a in km.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitalElements { pub a: f64, pub e: f64, pub i: f64, pub raan: f64, pub arg_peri: f64, pub mean_anomaly: f64 }
pub fn solve_kepler(mean_anomaly: f64, e: f64) -> f64; // returns eccentric anomaly E. Wrap M into [-PI, PI].
   // Start E0 = M + e*sin(M) if e < 0.8 else PI*sign(M); Newton, max 50 iterations, stop when |dE| < 1e-13.
   // Valid for 0 <= e < 1.
impl OrbitalElements {
    /// Position in the reference frame of the elements (x toward reference direction, z = reference pole).
    pub fn position(&self) -> DVec3;
    /// Same, at a given eccentric anomaly.
    pub fn position_at_eccentric_anomaly(&self, ecc_anom: f64) -> DVec3;
    /// `n` points evenly spaced in eccentric anomaly over a full orbit (closed loop: no duplicate end point).
    pub fn sample_orbit(&self, n: usize) -> Vec<DVec3>;
    /// Unit normal of the orbital plane in the reference frame.
    pub fn normal(&self) -> DVec3;
}
/// Rotation matrix from the orbital plane (x' toward periapsis, y' 90° ahead in direction of motion)
/// to the reference frame: R = Rz(raan) * Rx(i) * Rz(arg_peri).
pub fn perifocal_to_reference(raan: f64, i: f64, arg_peri: f64) -> DMat3;
```
In-plane: x' = a(cos E − e), y' = a·sqrt(1−e²)·sin E, z' = 0.
Tests: e=0 → E=M; residual |E − e sin E − M| < 1e-12 for e in {0.1,0.5,0.9,0.97} and M in 12 values;
circular equatorial orbit a=1 at M=PI/2 → (0,1,0).

## frames.rs
```rust
pub const OBLIQUITY_J2000_RAD: f64 = 23.439_279_44_f64.to_radians(); // compute via const fn not possible: use a `pub fn obliquity()` or a literal 0.409_092_804_222_329 rad
pub fn ecliptic_from_equatorial() -> DMat3;   // rotation about +X by -obliquity (ICRF/EME2000 → ecliptic J2000)
pub fn equatorial_from_ecliptic() -> DMat3;   // inverse
/// Unit vector of a direction given by right ascension/declination (ICRF, degrees), expressed in ECLIPTIC J2000.
pub fn ecliptic_dir_from_radec_deg(ra_deg: f64, dec_deg: f64) -> DVec3;
/// Rotation taking vectors from a frame whose XY plane has pole (ra,dec) (ICRF, degrees) and whose +X points to the
/// ascending node of that plane on the ICRF equator, into ECLIPTIC J2000:
///   ecliptic_from_equatorial() * Rz(ra + 90°) * Rx(90° - dec)
pub fn ecliptic_from_pole_frame(ra_deg: f64, dec_deg: f64) -> DMat3;
/// Body orientation (body-fixed → ecliptic J2000) from IAU pole (ra, dec) and prime-meridian angle W (degrees):
///   ecliptic_from_pole_frame(ra, dec) * Rz(W)
pub fn body_orientation(ra_deg: f64, dec_deg: f64, w_deg: f64) -> DQuat;
/// Convert simulation (ecliptic, Z-up) to Bevy render axes (Y-up, right-handed): (x, y, z) -> (x, z, -y)
pub fn to_render(v: DVec3) -> DVec3;
pub fn to_render_quat(q: DQuat) -> DQuat; // same change of basis applied to a rotation: C * q * C^-1 where C maps sim→render
```
Use `DMat3::from_rotation_x/z`. Tests: the ICRF north pole (dec=90) in ecliptic has z = cos(obliquity) (0.917482...)
and y = sin(obliquity) (0.397777...); `to_render(DVec3::Z) == DVec3::Y`; to_render_quat consistent with to_render
(q·v then to_render equals to_render_quat(q)·to_render(v)).

## planets.rs — JPL approximate planet positions (Standish & Williams), Table 2a + 2b (3000 BC – 3000 AD)
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Planet { Mercury, Venus, EarthMoonBarycenter, Mars, Jupiter, Saturn, Uranus, Neptune }
impl Planet { pub const ALL: [Planet; 8]; }
/// Heliocentric osculating-like mean elements at `jd` (a in km, angles rad), ecliptic J2000.
pub fn mean_elements(p: Planet, jd: f64) -> crate::astro::kepler::OrbitalElements;
/// Heliocentric position (km, ecliptic J2000).
pub fn heliocentric_position(p: Planet, jd: f64) -> DVec3;
```
Table 2a: for each planet the six elements a [au], e [rad], I [deg], L [deg], ϖ (long.peri) [deg], Ω (long.node) [deg]
and their rates per Julian century (second line). Copy EXACTLY:
```
Mercury   0.38709843  0.20563661  7.00559432  252.25166724   77.45771895  48.33961819
          0.00000000  0.00002123 -0.00590158 149472.67486623 0.15940013  -0.12214182
Venus     0.72332102  0.00676399  3.39777545  181.97970850  131.76755713  76.67261496
         -0.00000026 -0.00005107  0.00043494  58517.81560260  0.05679648 -0.27274174
EM Bary   1.00000018  0.01673163 -0.00054346  100.46691572  102.93005885  -5.11260389
         -0.00000003 -0.00003661 -0.01337178  35999.37306329  0.31795260 -0.24123856
Mars      1.52371243  0.09336511  1.85181869   -4.56813164  -23.91744784  49.71320984
          0.00000097  0.00009149 -0.00724757  19140.29934243  0.45223625 -0.26852431
Jupiter   5.20248019  0.04853590  1.29861416   34.33479152   14.27495244 100.29282654
         -0.00002864  0.00018026 -0.00322699   3034.90371757  0.18199196   0.13024619
Saturn    9.54149883  0.05550825  2.49424102   50.07571329   92.86136063 113.63998702
         -0.00003065 -0.00032044  0.00451969   1222.11494724  0.54179478  -0.25015002
Uranus   19.18797948  0.04685740  0.77298127  314.20276625  172.43404441  73.96250215
         -0.00020455 -0.00001550 -0.00180155    428.49512595  0.09266985   0.05739699
Neptune  30.06952752  0.00895439  1.77005520  304.22289287   46.68158724 131.78635853
          0.00006447  0.00000818  0.00022400    218.46515314  0.01009938  -0.00606302
```
Table 2b extra terms for M (Jupiter..Neptune only), columns b, c, s, f:
```
Jupiter  -0.00012452  0.06064060  -0.35635438  38.35125000
Saturn    0.00025899 -0.13434469   0.87320147  38.35125000
Uranus    0.00058331 -0.97731848   0.17689245   7.67025000
Neptune  -0.00041348  0.68346318  -0.10162547   7.67025000
```
Algorithm (T = centuries since J2000, TDB):
1. each element = value + rate·T.
2. ω = ϖ − Ω ; M = L − ϖ + b·T² + c·cos(f·T) + s·sin(f·T) (all degrees; f·T in degrees → convert to rad for cos/sin).
3. OrbitalElements { a: a·AU_KM, e, i: I, raan: Ω, arg_peri: ω, mean_anomaly: M } (convert to rad), position() gives
   ecliptic J2000 directly.
Tests: Earth-Moon barycenter at J2000 is ≈ (−0.1771, 0.9672, 0.0000) au (tolerance 0.001 au);
heliocentric distance of every planet at J2000 within [a(1−e), a(1+e)].

## rotation.rs — IAU WGCCRE 2015 rotation models
```rust
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RotationModel {
    /// α0 = ra0 + ra_t·T, δ0 = dec0 + dec_t·T, W = w0 + w_d·d (degrees; T centuries, d days since J2000 TDB)
    Linear { ra0: f64, ra_t: f64, dec0: f64, dec_t: f64, w0: f64, w_d: f64 },
    /// Earth's Moon with periodic terms (see below)
    Moon,
    /// Neptune with its N-term (see below)
    Neptune,
}
impl RotationModel {
    /// Returns (ra_deg, dec_deg, w_deg) at jd (TDB). W normalised to [0,360).
    pub fn evaluate(&self, jd: f64) -> (f64, f64, f64);
    /// Body-fixed → ecliptic J2000 orientation, via frames::body_orientation.
    pub fn orientation(&self, jd: f64) -> DQuat;
    /// Pole direction (unit, ecliptic J2000).
    pub fn pole(&self, jd: f64) -> DVec3;
}
/// Look-up by lowercase English body name: returns None if no IAU model is listed here.
pub fn iau_model(name: &str) -> Option<RotationModel>;
```
Linear table — (name: ra0, ra_t, dec0, dec_t, w0, w_d):
```
sun:       286.13, 0, 63.87, 0, 84.176, 14.1844000
mercury:   281.0103, -0.0328, 61.4155, -0.0049, 329.5988, 6.1385108
venus:     272.76, 0, 67.16, 0, 160.20, -1.4813688
earth:     0.00, -0.641, 90.00, -0.557, 190.147, 360.9856235
mars:      317.269202, -0.10927547, 54.432516, -0.05827105, 176.049863, 350.891982443297
jupiter:   268.056595, -0.006499, 64.495303, 0.002413, 284.95, 870.5360000
saturn:    40.589, -0.036, 83.537, -0.004, 38.90, 810.7939024
uranus:    257.311, 0, -15.175, 0, 203.81, -501.1600928
pluto:     132.993, 0, -6.163, 0, 302.695, 56.3625225
charon:    132.993, 0, -6.163, 0, 122.695, 56.3625225
ceres:     291.418, 0, 66.764, 0, 170.650, 952.1532
vesta:     309.031, 0, 42.235, 0, 285.39, 1617.3329428
phobos:    317.68, -0.108, 52.90, -0.061, 35.06, 1128.8445850
deimos:    316.65, -0.108, 53.52, -0.061, 79.41, 285.1618970
io:        268.05, -0.009, 64.50, 0.003, 200.39, 203.4889538
europa:    268.08, -0.009, 64.51, 0.003, 36.022, 101.3747235
ganymede:  268.20, -0.009, 64.57, 0.003, 44.064, 50.3176081
callisto:  268.72, -0.009, 64.83, 0.003, 259.51, 21.5710715
mimas:     40.66, -0.036, 83.52, -0.004, 333.46, 381.9945550
enceladus: 40.66, -0.036, 83.52, -0.004, 6.32, 262.7318996
tethys:    40.66, -0.036, 83.52, -0.004, 8.95, 190.6979085
dione:     40.66, -0.036, 83.52, -0.004, 357.6, 131.5349316
rhea:      40.38, -0.036, 83.55, -0.004, 235.16, 79.6900478
titan:     39.4827, 0, 83.4279, 0, 186.5855, 22.5769768
iapetus:   318.16, -3.949, 75.03, -1.143, 355.2, 4.5379572
miranda:   257.43, 0, -15.08, 0, 30.70, -254.6906892
ariel:     257.43, 0, -15.10, 0, 156.22, -142.8356681
umbriel:   257.43, 0, -15.10, 0, 108.05, -86.8688923
titania:   257.43, 0, -15.10, 0, 77.74, -41.3514316
oberon:    257.43, 0, -15.10, 0, 6.77, -26.7394932
triton:    299.36, 0, 41.17, 0, 296.53, -61.2572637
```
Neptune: N = 357.85 + 52.316·T (deg); α0 = 299.36 + 0.70 sin N; δ0 = 43.46 − 0.51 cos N; W = 249.978 + 541.1397757·d − 0.48 sin N.

Moon (d days, T centuries): angles in degrees
```
E1 = 125.045 -  0.0529921 d   E2 = 250.089 -  0.1059842 d   E3 = 260.008 + 13.0120009 d
E4 = 176.625 + 13.3407154 d   E5 = 357.529 +  0.9856003 d   E6 = 311.589 + 26.4057084 d
E7 = 134.963 + 13.0649930 d   E8 = 276.617 +  0.3287146 d   E9 =  34.226 +  1.7484877 d
E10 = 15.134 -  0.1589763 d   E11 = 119.743 + 0.0036096 d   E12 = 239.961 + 0.1643573 d
E13 = 25.053 + 12.9590088 d
α0 = 269.9949 + 0.0031 T − 3.8787 sinE1 − 0.1204 sinE2 + 0.0700 sinE3 − 0.0172 sinE4 + 0.0072 sinE6
     − 0.0052 sinE10 + 0.0043 sinE13
δ0 = 66.5392 + 0.0130 T + 1.5419 cosE1 + 0.0239 cosE2 − 0.0278 cosE3 + 0.0068 cosE4 − 0.0029 cosE6
     + 0.0009 cosE7 + 0.0008 cosE10 − 0.0009 cosE13
W  = 38.3213 + 13.17635815 d − 1.4e-12 d² + 3.5610 sinE1 + 0.1208 sinE2 − 0.0642 sinE3 + 0.0158 sinE4
     + 0.0252 sinE5 − 0.0066 sinE6 − 0.0047 sinE7 − 0.0046 sinE8 + 0.0028 sinE9 + 0.0052 sinE10
     + 0.0040 sinE11 + 0.0019 sinE12 − 0.0044 sinE13
```
Tests: Earth pole at J2000 ≈ ICRF north pole; Saturn's pole in ecliptic has obliquity to its orbit normal of
about 26.7° (compute angle between `iau_model("saturn").pole(J2000)` and `planets::mean_elements(Saturn,J2000).normal()`,
must be within 26.73 ± 0.3°); Uranus obliquity 97.77 ± 0.5°; Earth 23.44 ± 0.05°.
