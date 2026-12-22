# Pocket System — the Solar System in real time

An interactive, scientifically accurate 3D model of the Solar System, written in Rust with
[Bevy](https://bevyengine.org). Fly from the Sun to the edge of the Kuiper Belt, travel through
6,000 years of time, and explore every planet, dwarf planet and all 460 known moons with real
orbits, real sizes, real maps and real light.

![Saturn, 2017](docs/saturn.png)

| | |
|---|---|
| ![Earth](docs/earth.png) | ![Saturn's A ring and Encke gap](docs/rings.png) |
| ![Jupiter and Io](docs/io.png) | ![Inner Solar System with the asteroid belt and Trojans](docs/overview.png) |

## Highlights

**Accurate positions, at any date from 3000 BC to 3000 AD**
- Planets from JPL Keplerian elements with secular rates; the Moon from a truncated ELP-2000/82
  lunar theory; Earth offset from the Earth–Moon barycentre; Pluto and Charon around their
  common barycentre.
- 460 satellites from JPL mean elements, each in its own reference plane (ecliptic, Laplace plane
  or parent equator), with apsidal and nodal precession.
- Dwarf planets and comets from full-precision JPL SBDB osculating elements.
- 60,000 asteroids and 4,955 trans-Neptunian objects propagated **on the GPU**: Kepler's equation is
  solved in the vertex shader every frame. The main belt, Kirkwood gaps, Hildas and the two Jupiter
  Trojan swarms emerge on their own.
- Body orientations from the IAU WGCCRE 2015 rotation models; synchronous rotation for tidally
  locked moons. Day and night, seasons, polar night and eclipses all follow from the geometry.
- Time runs in TDB internally and is displayed in UTC, with ΔT applied.

**Real data, rendered physically**
- Real sizes and shapes: oblate giants, triaxial moons, irregular small bodies.
- Global maps from Solar System Scope and USGS Astrogeology, from Mercury to Pluto (see
  [CREDITS.md](CREDITS.md)). Bodies that have never been mapped get a procedural surface whose
  albedo and colour match measurements.
- One light source, the Sun, with physically based photometry: Lunar-Lambert regolith, Minnaert
  limb darkening on gas giants, ocean glint and city lights on Earth, moving clouds with shadows.
- Soft eclipse shadows from the finite solar disk: moon shadows on planets, planets eclipsing moons
  (Io really goes dark in Jupiter's shadow), and ring shadows on Saturn.
- Single-scattering atmospheres (Rayleigh, Mie and ozone) on Venus, Earth, Mars, the giant planets,
  Titan and Pluto, seen from space or from inside.
- **Saturn's rings from the Voyager 2 occultation profile.** The radial optical depth was measured
  at 1 km resolution as the star δ Scorpii passed behind the rings. It is stored as a
  transmission-preserving mip chain and lit with a single-scattering model of the ring particles:
  the lit and unlit faces, forward-scattering dust, the planet's shadow and Saturn-shine. The
  Cassini Division, Encke and Keeler gaps, plateaus in the C ring and density waves in the A ring
  all come straight from the data. Uranus' narrow rings use the same pipeline; Neptune's rings
  (with the Adams arcs) and Jupiter's dusty rings come from published profiles.
- HDR rendering with bloom, AgX tone mapping and automatic exposure. The Yale Bright Star
  Catalogue (9,096 stars, blackbody colours) and the Milky Way are placed in true galactic
  orientation. Comets grow a coma and ion and dust tails as they approach the Sun.

**Impacts**
- Throw an asteroid at any planet or moon: click on the globe (or pick one of 40 places) and choose
  diameter, density, speed, angle and direction, from the Chelyabinsk meteor to a planet killer.
- The outcome follows the published scaling laws of Collins, Melosh & Marcus (2005): entry, breakup
  and airburst, crater, fireball, air blast, earthquake, ejecta, tsunami in the open sea.
- A ray-marched explosion cloud lit by the Sun and by its own fire, shock dome, up to 160,000 GPU
  particles on ballistic orbits, wildfires, ejecta that glow as they fall back all over the world.
- The aftermath goes on for a century: winds spread the dust, sunlight fails, snow reaches the
  tropics, vegetation dies and returns. The crater stays, and ages with the simulated date.

**Explorable**
- *Right now* panel: apparent size from Earth and from the camera, phase, and live eclipse
  detection (which body is blocking the Sun and how much of its disk is left).
- Explorer tree with search: every planet, its moons grouped by dynamical family, dwarf planets,
  asteroids and comets.
- Info panel for every body: physical data (radii, mass, density, gravity, escape velocity, albedo),
  the current orbit and distances with light time, rotation and axial tilt, environment, discovery
  and exploration history.
- Surface features (Olympus Mons, Sputnik Planitia, Tycho, Valhalla, …) and ring features (Cassini
  Division, Encke gap, ε ring, …), each with a one-click fly-to.
- Cinematic fly-to transitions across 10 orders of magnitude of scale, with a floating origin, so
  you can skim a few kilometres above Phobos or frame the whole Solar System.

## Building

Requires Rust 1.85+ (edition 2024) and a GPU with Vulkan, Metal or DX12.

```sh
git clone <this repository> pocket-system && cd pocket-system
cargo run --release
```

It runs at 250–350 fps at 1600×900 on a Radeon RX 6700 XT (`--no-vsync` to measure).

On Linux you need the usual Bevy dependencies (ALSA, udev, X11/Wayland development headers). See
[Bevy's Linux setup](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md).

All data and textures are in `assets/`. The scripts in `tools/` regenerate them from the original
sources: `build_data.py` for catalogues and ring profiles, `build_textures.py` for maps.

## Controls

| Input | Action |
|---|---|
| Left drag | Orbit around the focused body |
| Right drag | Look around |
| Mouse wheel | Zoom (by altitude above the surface) |
| Click / double-click | Select / fly to a body |
| Click on empty space / `Esc` | Deselect |
| `F` | Fly to the selected body |
| `0`–`9` | Sun, Mercury … Neptune, Pluto |
| `Home` | Overview of the Solar System |
| `Space` | Pause / resume time |
| `[` `]` | Slower / faster time |
| `Backspace` | Reverse time |
| `N` | Back to now, real time |
| `I` | Impact window: click on the globe to aim, Shift+click to launch at once |
| `L` / `O` | Toggle labels / orbits |
| `Tab` | Hide the interface |
| `H` or `F1` | Help |
| `Esc` | Clear selection |

### Command line

```sh
pocket-system --focus saturn --date 2017-06-01              # start at a body and a date
pocket-system --focus saturn --ring 133500                  # look at a ring region (radius in km)
pocket-system --focus mars --feature 18.65,-133.8           # fly to a surface feature (lat, east lon)
pocket-system --overview --screenshot shot.png --no-ui      # render one image and exit
pocket-system --focus earth --date 2026-09-10T11:00          # date and UTC time
pocket-system --focus earth --view 12,42,0.5                 # look at a longitude and latitude, from closer
pocket-system --focus earth --impact 41.9,12.5,500,3000,20,45   # lat, lon, diameter m, density, km/s, angle
pocket-system --help                                        # all options
```

## How it works

See [ARCHITECTURE.md](ARCHITECTURE.md) for the coordinate frames, the precision strategy (f64
simulation, camera-relative f32 rendering, reverse-Z infinite projection) and the rendering
pipeline.

```
src/astro     time scales, frames, Kepler, planetary and lunar theories, IAU rotation models
src/catalog   every body: physical data, orbits, rotation, surface, atmosphere, rings, info text
src/sim       simulation clock and per-frame body states
src/camera.rs orbit camera, fly-to, floating origin, dynamic near plane
src/render    body, ring, atmosphere, sun, sky, belt and comet materials (WESL shaders in assets/)
src/impact    impacts: physics, explosion cloud, particles, climate aftermath, window
src/ui        egui interface: explorer, info panel, time controls, labels and picking
```

## Accuracy and limitations

- The analytic theories are accurate to arcminutes for the planets over the supported range. That
  is far better than the eye can see in the renderer, but this is not a mission-planning tool.
- Satellite mean elements ignore short-period perturbations, so irregular moons can be off by a few
  degrees along their orbits. Moons with unknown sizes are drawn with a nominal 2 km radius and
  marked as such.
- Some map regions were never imaged and are filled for display (see CREDITS). Titan's surface is
  hidden by its haze, as in reality: disable *Show atmospheres* to see the Cassini infrared map.

- Impacts are order-of-magnitude estimates, as the scaling laws themselves are. The look of the clouds,
  the spread of the dust and the regrowth of vegetation are illustrative; global dimming and cooling
  are fitted to published climate simulations (see CREDITS).

## License

Code: MIT or Apache-2.0, at your option. Data and maps keep their own licenses: see
[CREDITS.md](CREDITS.md) (CC BY 4.0 for Solar System Scope maps, public domain for NASA, USGS and
JPL data).
