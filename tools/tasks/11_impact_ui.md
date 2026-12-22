# Task 11 — Impact window (`src/impact/ui.rs`)

ONE file: the egui UI of the impact simulator. Bevy 0.20.1 + bevy_egui 0.43 (egui 0.36). Two systems with
EXACTLY these signatures (they are registered in `EguiPrimaryContextPass` by the plugin, already written):

```rust
use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use crate::catalog::{BodyId, Catalog};
use crate::sim::BodyStates;
use crate::state::{CameraState, MainCamera, Selection};
use super::{ImpactScene, ImpactSettings, LaunchImpact, ResetImpacts, can_target, is_gas_giant, dir_from_lat_lon};
use super::physics::{self, CraterKind, Fate, Surface};

pub fn impact_window(
    mut contexts: EguiContexts,
    mut settings: ResMut<ImpactSettings>,
    mut scene: ResMut<ImpactScene>,
    selection: Res<Selection>,
    catalog: Option<Res<Catalog>>,
    mut launch: MessageWriter<LaunchImpact>,
    mut reset: MessageWriter<ResetImpacts>,
    keys: Res<ButtonInput<KeyCode>>,
) -> Result;

/// While aiming (or while the window is open), draws a crosshair at the impact point on screen.
pub fn aim_marker(
    mut contexts: EguiContexts,
    settings: Res<ImpactSettings>,
    catalog: Option<Res<Catalog>>,
    states: Option<Res<BodyStates>>,
    cam_state: Res<CameraState>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
) -> Result;
```

## The types you use (already exist in `super`, do not redefine)

```rust
pub struct ImpactSettings {
    pub open: bool, pub diameter_m: f64, pub density: f64, pub velocity_km_s: f64, pub angle_deg: f64,
    pub azimuth_deg: f64, pub lat_deg: f64, pub lon_deg: f64, pub ocean_depth_m: f64, pub aiming: bool,
    pub cinematic: bool, pub cinematic_pace: f64, pub rate: f64, pub particle_budget: usize,
    pub target: Option<BodyId>,
}
pub struct ImpactScene { pub clock: f64, pub playing: bool, pub active: Option<ActiveImpact>, pub last: Option<Report>, .. }
impl ImpactScene { pub fn active_time(&self) -> Option<f64> }   // impact time (s) of the playing impact
pub struct ActiveImpact { pub start: f64, pub end: f64, .. }    // impact-time bounds of the show
pub struct Report { pub body: BodyId, pub outcome: physics::Outcome, pub target: physics::Target, pub gas_giant: bool }
pub fn can_target(catalog: &Catalog, id: BodyId) -> bool;
pub fn is_gas_giant(catalog: &Catalog, id: BodyId) -> bool;
pub fn dir_from_lat_lon(lat_deg: f64, lon_deg: f64) -> DVec3;   // body-fixed unit vector
// Catalog: catalog.body(id).name: String, .key: String, .mean_radius_km: f64, .escape_velocity() -> Option<f64> (km/s)
// BodyStates: states.pos[id]: DVec3 (heliocentric km, ecliptic), states.orient[id]: DQuat (body-fixed → ecliptic)
// CameraState: .position: DVec3 (heliocentric km). Render space = crate::astro::frames::to_render(p - cam.position) (DVec3).
// Camera: camera.world_to_viewport(&GlobalTransform, Vec3) -> Result<Vec2, _> gives LOGICAL pixels;
//   egui points = logical px * window scale factor / ctx.pixels_per_point(). Use ctx.pixels_per_point() and assume
//   the window scale factor equals ctx.pixels_per_point() / ctx.zoom_factor() — i.e. compute
//   `pos_points = logical / ctx.zoom_factor()`.
// physics::Outcome fields: impactor_mass, entry_energy, entry (Entry: strength, breakup_altitude: Option<f64>,
//   airburst_altitude: Option<f64>, surface_velocity, dispersion_length), surface_energy, crater: Option<Crater>,
//   fireball_radius: Option<f64>, fireball_time, irradiation_time, richter: Option<f64>, blast_energy,
//   binding_energy, momentum_ratio, angular_momentum_ratio, volume_ratio, fate: Fate.
//   Crater fields: transient_diameter, transient_depth, final_diameter, final_depth, rim_height, kind, melt_volume,
//   formation_time. Methods: thermal_exposure(r, &target), effective_magnitude(r, &target) -> Option<f64>,
//   overpressure(r, &target), peak_wind(r, &target), radius_where(&target, threshold, |o, r, t| ...) -> Option<f64>.
//   physics::ignition::{CLOTHING, THIRD_DEGREE_BURNS, SECOND_DEGREE_BURNS, DECIDUOUS_TREES} (MJ/m^2 at 1 Mt),
//   physics::ignition_exposure(mj_at_1mt, energy_j) -> J/m^2, physics::blast_damage::{WINDOWS_SHATTER,
//   WOOD_BUILDINGS_COLLAPSE, WALL_BUILDINGS_COLLAPSE, STEEL_BUILDINGS_COLLAPSE} (Pa), physics::mercalli(m) -> &str,
//   physics::MEGATON_J.
```

## impact_window behaviour

- `KeyCode::KeyI` just pressed and egui does not want keyboard input (`ctx.wants_keyboard_input()` false)
  → toggle `settings.open`. If `!settings.open` return Ok(()).
- Target: if `selection.selected` is Some(id) and `can_target`, set `settings.target = Some(id)`.
  Window `egui::Window::new("Impact")`, `.open(&mut open)` (write back to settings.open), default width 340,
  default_pos [12, 560], resizable, vscroll true.
- Header: "Target: <name>" (or a weak label "Select a planet, moon or asteroid" and return after drawing it).
  If the target is a gas giant: small weak note "No solid surface: the impactor explodes in the atmosphere".
- **Presets** row (small buttons, each sets diameter/density/velocity/angle):
  "Chelyabinsk" 19 m, 3300, 19 km/s, 18°; "Tunguska" 60 m, 2000, 20, 45°; "Barringer" 40 m, 7800, 20, 45°;
  "Chicxulub" 12 km, 2700, 20, 60°; "Theia" 6 000 km, 3500, 9, 45°; "Planet killer" 9 000 km, 5000, 40, 60°.
- **Impactor** (egui::Grid, 2 columns):
  - Diameter: `egui::Slider::new(&mut settings.diameter_m, 1.0..=10_000_000.0).logarithmic(true)` with a
    custom formatter showing "m" below 1000 and "km" above (e.g. "850 m", "12.0 km", "6 000 km").
  - Composition: `egui::ComboBox` with "Comet (ice, 600)", "Carbonaceous (1 500)", "Stony (3 000)",
    "Iron (7 800)" setting density; plus a DragValue for density (kg/m³, 100..=20 000).
  - Velocity: slider km/s, range `v_esc..=72.0` where v_esc = escape_velocity of the target (min 0.5);
    clamp settings.velocity_km_s into the range first. Hover text "Arrival speed at the top of the atmosphere.
    The minimum is the escape velocity; 72 km/s is the most a body bound to the Sun can have."
  - Angle: slider 5..=90 "°" (hover "Above the horizon. 45° is the most likely angle.").
  - From (azimuth): slider 0..=360 "°" (hover "Direction the impactor comes from, clockwise from north").
- **Impact point**: lat slider −90..=90, lon −180..=180, and a toggle button "🎯 Aim with mouse" bound to
  `settings.aiming` (label "Click on the surface…" while active). For Earth only (target key "earth"):
  checkbox "Ocean" that sets ocean_depth_m to 4000 when ticked / 0 when unticked, and when ticked a
  DragValue for the depth (10..=11 000 m).
- **Big red button**: `ui.add_sized([ui.available_width(), 32.0], egui::Button::new(RichText::new("☄ LAUNCH").strong().size(16.0)).fill(Color32::from_rgb(170, 40, 30)))`
  → `launch.write(LaunchImpact)`.
- **Playback** (only if `scene.active` is Some): line with "▶/⏸" button toggling `scene.playing`,
  impact time label formatted by `fmt_time(t)` (below), checkbox "Cinematic" (settings.cinematic),
  then if cinematic a slider "Pace" 0.2..=3.0 (settings.cinematic_pace) else a logarithmic slider
  "Speed" 0.01..=10_000.0 "×" (settings.rate). A thin `egui::ProgressBar` of (t - start)/(end - start)
  (clamped 0..1, log-free).
- Button "Reset all impacts" → `reset.write(ResetImpacts)`. Collapsing "Advanced": particle budget slider
  20_000..=400_000 (usize, logarithmic).
- **Report** (CollapsingHeader "Results", default open, only if `scene.last` is Some): show values with
  `fmt_energy`, `fmt_len` (below). Rows (Grid, striped):
  Energy (entry) — "X J · Y Mt TNT · Z× Hiroshima" (Hiroshima = 15 kt = 6.276e13 J);
  Impactor mass (kg, scientific with 2 decimals);
  If breakup_altitude: "Breaks up at" altitude; if airburst_altitude: "Airburst at" altitude, and a line
  "No crater: the energy is released in the air" in weak text; "Ground speed" (km/s, 1 decimal) and
  "Speed lost in the atmosphere" (percent of entry velocity, 0 decimals) — only if there is an atmosphere.
  If crater: "Crater" final diameter + kind ("simple"/"complex"/"melt province"), "Depth" final depth,
  "Transient crater" diameter, "Melt volume" (km³, 3 significant digits), "Forms in" formation_time (fmt_time).
  If fireball_radius: "Fireball radius" + "Irradiation lasts" (fmt_time).
  If richter: "Earthquake" "M x.x" with `physics::mercalli(m)` "MMI at epicentre".
  Then a sub-heading "Damage radii" (only if the target has an atmosphere or a fireball) listing, each only if
  `radius_where` returns Some: "Clothing ignites" (thermal ≥ ignition_exposure(CLOTHING, surface_energy)),
  "3rd-degree burns" (THIRD_DEGREE_BURNS), "Trees ignite" (DECIDUOUS_TREES), "Steel buildings collapse"
  (overpressure ≥ STEEL_BUILDINGS_COLLAPSE), "Wood houses collapse" (WOOD_BUILDINGS_COLLAPSE),
  "Windows shatter" (WINDOWS_SHATTER), "Felt as MMI ≥ VII (damage)" (effective_magnitude ≥ 6.0, use
  `o.effective_magnitude(r, t).unwrap_or(-10.0) - 6.0 + 1e-9 >= 0` style closure returning f64: radius_where takes
  a threshold and a closure f(&Outcome, r, &Target) -> f64 and finds where f >= threshold).
  Distances via `fmt_len`. Use `target` from the report.
  Global heading "Global effects": text chosen by rules:
  - fate Disrupted: "The planet is shattered: the impact energy exceeds its gravitational binding energy."
  - fate StronglyDisturbed: "Giant impact: the crust melts into a global magma ocean and debris is thrown into orbit."
  - else surface_energy > 1e23 J and not gas giant: "Mass extinction: ejecta re-entry ignites global fires, dust and
    soot darken the sky for months."
  - else surface_energy > 1e20 J: "Regional catastrophe; climate effects possible."
  - else "Local effects only."
  Also "Energy / binding energy" = surface_energy / binding_energy in scientific notation, and orbit/spin lines
  from Collins Table 5: momentum_ratio < 0.001 "No noticeable change in orbit", < 0.01 "Noticeable change in
  orbit", < 0.1 "Substantial change in orbit", else "Totally changes orbit"; angular_momentum_ratio < 0.01
  "No noticeable change in rotation", < 0.1 "Noticeable change in rotation period and axial tilt", < 1 "Substantial
  change in rotation", else "Totally changes rotation".
  Last line, small weak text: "Model: Collins, Melosh & Marcus (2005), Earth Impact Effects Program."

## Formatting helpers (pub(crate), with unit tests)
- `fmt_len(m: f64) -> String`: < 1 km → "{:.0} m"; < 100 km → "{:.1} km"; else "{:.0} km" with thin-space
  thousands separators (e.g. "12 742 km"; use '\u{202F}' between groups).
- `fmt_time(s: f64) -> String`: negative values get a leading "−" (U+2212) and use |s|; < 1 → "{:.2} s";
  < 60 → "{:.1} s"; < 3600 → "{m} min {s:02} s"; < 86400 → "{h} h {m:02} min"; else "{:.1} days".
- `fmt_energy(j: f64) -> String`: "{:.2e} J" style but formatted as mantissa "×10^" exponent with superscript
  digits, e.g. 1.5e21 → "1.50 × 10²¹ J".
- `fmt_sci(x: f64) -> String` same superscript style without unit.
Tests: fmt_len(850.0) == "850 m"; fmt_len(12_742_000.0) == "12\u{202F}742 km"; fmt_len(23_750.0) == "23.8 km";
fmt_time(-4.5) == "−4.5 s"; fmt_time(3725.0) == "1 h 02 min"; fmt_time(125.0) == "2 min 05 s";
fmt_energy(1.5e21) == "1.50 × 10²¹ J"; fmt_sci(2.24e-7) == "2.24 × 10⁻⁷".

## aim_marker
If `!settings.open` or no target → Ok(()). Compute the impact point in render space:
`local = dir_from_lat_lon(lat, lon) * body.mean_radius_km`; `ecl = states.orient[id] * local + states.pos[id]`;
`render = crate::astro::frames::to_render(ecl - cam_state.position).as_vec3()`. Skip if the point is on the far
side: `(ecl - states.pos[id]).dot(cam_state.position - ecl) < 0`. Project with `camera.world_to_viewport`; convert
to egui points (`/ ctx.zoom_factor()`), draw on `ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground,
egui::Id::new("impact_aim")))` a red crosshair: circle radius 9 stroke 1.5 rgb(255,80,60), and four 6-px ticks
outside it. When `settings.aiming`, also draw the text "click to set the impact point" 14 px below.
