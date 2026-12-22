# Pocket System — architecture

## Coordinate systems and units
| Space | Axes | Units | Precision | Used by |
|---|---|---|---|---|
| **Simulation** | heliocentric ecliptic J2000, +X vernal equinox, +Z ecliptic north | km | f64 | `astro`, `sim`, picking, UI |
| **Body-fixed** | IAU: +Z north pole, +X prime meridian | km | f64 / f32 | meshes, shaders (local space) |
| **Render** | Bevy right-handed Y-up, **origin = camera** (floating origin) | km | f32 | `Transform`s |

`astro::frames::to_render` maps simulation axes to render axes: `(x, y, z) → (x, z, −y)`.
Every frame `render::bodies::update_body_transforms` writes `Transform.translation = to_render(body_pos − camera_pos)`.
Because the camera sits at the origin, nearby geometry always has full f32 precision; Bevy's
reverse-Z infinite projection keeps depth precise from 1 m to 10¹⁰ km.

Body meshes are unit spheres in body-fixed axes (four LODs from an icosphere to a 1024×512 UV
sphere, chosen by projected size; irregular moons get a seeded procedural shape). `Transform.scale` holds the three radii
(equatorial, equatorial, polar — or triaxial), `Transform.rotation = to_render_quat(orientation)`, i.e. `Rx(−90°)·q`: the body-fixed → ecliptic
rotation followed by the ecliptic → render axis swap.

The camera's near plane is dynamic (0.4 × distance to the nearest surface or ring plane), so one
can skim a surface at 1 km and still see Neptune's orbit behind.

## Time
`sim::SimClock` holds the Julian Date in TDB (`jd`), a rate (simulated seconds per real second)
and a pause flag. UTC shown in the UI is derived through ΔT (`astro::time`).

## Ephemerides
| Bodies | Model |
|---|---|
| Planets | JPL Standish & Williams Keplerian elements + rates (Table 2a/2b, 3000 BC–3000 AD) |
| Earth / Moon | Earth = EMB − Moon·μ, Moon from mean elements + main periodic terms |
| 460 satellites | JPL SSD mean elements (ecliptic / Laplace-plane / equatorial frames) with apsidal and nodal precession |
| Dwarf planets, comets | JPL SBDB osculating elements (full precision) |
| 60 000 asteroids, 4 955 TNOs | JPL SBDB elements, propagated **on the GPU** (Kepler solved in the vertex shader) |
| Orientation | IAU WGCCRE 2015 rotation models; synchronous rotation for other moons |

## Rendering
All solar-system lighting is computed analytically in custom WESL shaders (no Bevy lights):
- per-material uniform carries the Sun position **relative to the body** (body-fixed axes), occluders for
  eclipse shadows, ring parameters; it only changes when simulated time changes.
- planets: day/night/cloud/specular maps sampled per-pixel from body-fixed coordinates (no UV seams),
  Lunar-Lambert for airless bodies, Minnaert for giants, ocean glint, cloud shadows, city lights,
  soft eclipse shadows (finite solar disk), ring shadows.
- atmospheres: ray-marched single scattering (Rayleigh + Mie + absorption; 24 view × 6 light
  samples with interleaved-gradient jitter) on a shell mesh, front faces from outside and back
  faces from inside, plus an isotropic multiple-scattering term for optically thick hazes
  (Venus, Titan). Sunlight reaching the surface is reddened by the same optical depth.
- Saturn's rings: radial optical-depth profile from the **Voyager 2 PPS δ Sco occultation (1 km)**,
  physically based single-scattering ring photometry (lit & unlit faces), planet shadow, mip-filtered.
  The profile is stored in an `Rgba32Float` texture whose mip chain preserves *transmission*
  (averaging e^−τ, not τ), so gaps stay visible at every distance; sub-kilometre noise adds detail
  below the data resolution. Uranus uses the same pipeline; Neptune and Jupiter use analytic profiles.
- the Sun: limb-darkened, granulated photosphere plus an additive camera-facing corona/glare quad
  whose size and brightness follow the viewing distance.
- comets: activity ∝ r⁻⁴, fading out between 6 and 10 AU, drives a 1/ρ coma billboard and two tails
  made of soft 3D sprites placed on the GPU: straight anti-solar ion rays and a Finson–Probstein fan
  of dust, visible from every direction.
- orbits: one GPU ribbon per body with an analytic antialiased profile and a trail fade; vertex positions
  are split into high and low parts for precision. Edge-on, oversized and unrelated orbits are faded
  continuously, so nothing pops while the camera moves.
- stars: Yale Bright Star Catalogue, magnitude → flux, B−V → colour; Milky Way panorama in the
  galactic frame. Sky and belt entities are sorted behind everything in the transparent pass.
- HDR + bloom + AgX tonemapping; auto-exposure follows the focused body's heliocentric distance.

## Impacts
- `impact::physics` implements Collins, Melosh & Marcus (2005) in SI units and knows nothing of Bevy.
- `ImpactScene.clock` counts seconds. While an impact plays the simulation is paused and the clock runs at
  an exponential pace; the simulated date follows by whole days (after a sunrise if it was night). When
  nothing plays, the clock follows the simulated date, so that scars age and vanish on date jumps.
- Everything is a function of that clock: `cloud::Explosion::at(t)` gives the shape of the ray-marched
  cloud, `aftermath::Aftermath::at(age)` dust, sunlight, temperature and vegetation; particles move
  in the vertex shader. Jumping to any moment therefore needs no simulation of what came before.
- Scars (up to 4 per body) and the climate are uniforms of the body material; `body.wesl` draws crater,
  ejecta, blast, fires, tsunami, snow and dust veil.
- `direct_camera` steers the camera through `CameraRig::steer` until the user moves it.

## Modules
```
src/
  main.rs            app assembly
  astro/             pure math: time, kepler, frames, planets, rotation, moon
  catalog/           body definitions (curated data + satellites.json)
  sim/               SimClock, ephemeris systems → BodyState
  render/            body, ring, atmosphere, sun, sky, belt, comet and orbit rendering; mipmaps
    impact/            impact physics, cloud, particles, aftermath, window
  camera.rs          orbit / fly-to camera
  ui/                egui panels, labels, picking
assets/
  data/              generated by tools/build_data.py
  shaders/           WESL
  textures/          see CREDITS.md (rebuilt by tools/build_textures.py)
tools/
  build_data.py      downloads and packs catalogues, ring profiles and stars
  build_textures.py  downloads USGS mosaics and converts them to equirectangular maps
  qwen.py, tasks/    the task specs used for delegated implementation
```
