# Pocket System — the Solar System in real time

An interactive, scientifically accurate 3D model of the Solar System, written in Rust with
[Bevy](https://bevyengine.org). Fly from the Sun to the edge of the Kuiper Belt, travel through
6,000 years of time, and explore every planet, dwarf planet and all 460 known moons with real
orbits, real sizes, real maps and real light.

![Saturn, 2017](docs/saturn.png)

| | |
|---|---|
| ![Fifteen minutes after a 12 km asteroid hits Rome](docs/impact.jpg) | ![The crater a century later](docs/crater.jpg) |
| ![Earth](docs/earth.png) | ![Saturn's A ring and Encke gap](docs/rings.png) |
| ![Jupiter and Io](docs/io.png) | ![Inner Solar System with the asteroid belt and Trojans](docs/overview.jpg) |
| ![Halley's comet in February 1986](docs/comet.jpg) | ![The interface](docs/interface.jpg) |

## Quick start

You need:

- **Rust 1.97.1 or newer**, from [rustup.rs](https://rustup.rs). If you already have it, run `rustup update`.
- **A GPU with Vulkan, Metal or DirectX 12** and up-to-date drivers.
- **About 3 GB of free disk space**, almost all of it for the build. The clone downloads about 150 MB.
- **On Linux**, a C compiler and a few development packages:

  ```sh
  # Debian, Ubuntu
  sudo apt install build-essential pkg-config libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev
  # Fedora
  sudo dnf install gcc pkgconf-pkg-config alsa-lib-devel systemd-devel wayland-devel libxkbcommon-devel
  ```

  For other distributions see
  [Bevy's Linux setup](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md).

Then:

```sh
git clone https://github.com/JacoTube/pocket-system.git
cd pocket-system
cargo run --release
```

The first build takes a while (4 to 5 minutes on a 12-thread desktop); after that the program starts at once.
Keep `--release`: it is what makes it smooth. All maps and catalogues are in the repository, so once
built it works offline, with no account or API key.

It is developed on Linux. Bevy also supports Windows and macOS, but this project has not been tested there yet:
reports are welcome.

### First things to try

1. Press `3` to fly to Earth. Drag with the left button to turn around it, use the wheel to zoom.
2. Double-click another body to fly to it, or type a name in the Explorer on the left.
3. Press `]` a few times to speed up time and watch the planets turn; `N` returns to the present.
4. On Earth press `I`, click on the globe to choose a point, set the size of the asteroid and press **LAUNCH**.
5. Press `H` for the list of controls.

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

## Controls

| Input | Action |
|---|---|
| Left drag | Orbit around the focused body |
| Right drag | Look around |
| Mouse wheel | Zoom (by altitude above the surface) |
| Click / double-click | Select / fly to a body |
| Click on empty space, `Esc` | Deselect |
| `F` | Fly to the selected body |
| `0`–`9` | Sun, Mercury … Neptune, Pluto |
| `Home` | Overview of the Solar System |
| `Space` | Pause / resume time |
| `[` `]` or `,` `.` | Slower / faster time |
| `Backspace` | Reverse time |
| `N` | Back to now, real time |
| `I` | Impact window: click on the globe to aim, Shift+click to launch at once |
| `L` / `O` | Toggle labels / orbits |
| `Tab` | Hide the interface |
| `H` or `F1` | Help |

### Command line

Options go after `--`:

```sh
cargo run --release -- --focus saturn --date 2017-06-01           # start at a body and a date
cargo run --release -- --focus earth --date 2026-09-10T11:00      # date and UTC time
cargo run --release -- --focus saturn --ring 133500               # a region of the rings (radius in km)
cargo run --release -- --focus mars --feature 18.65,-133.8        # above a point (latitude, east longitude)
cargo run --release -- --focus earth --impact 41.9,12.5,500,3000,20,45
                       # impact: latitude, longitude, diameter (m), density (kg/m³), speed (km/s), angle (°)
cargo run --release -- --overview --no-ui --screenshot shot.png   # save one image and exit
cargo run --release -- --help                                     # all options
```

`BODY` is the English name in lower case: `mars`, `titan`, `ceres`, `halley`…

## Troubleshooting

- **`requires rustc 1.97.1`**, or `rustc … is not supported`: your Rust is too old. Run `rustup update`.
- **The build stops at `alsa-sys`, `libudev-sys` or `wayland-sys`, or cannot find `cc`**: the Linux packages
  above are missing.
- **`Unable to find a GPU`, or a crash at start**: update the graphics driver. On Linux check that `vulkaninfo`
  (package `vulkan-tools`) lists your GPU.
- **It is slow**: check that you used `--release` and that a laptop is not running on its integrated GPU. In the
  *View* panel you can turn off the small bodies and the atmospheres.
- **`cannot find the assets folder`**: the program looks for `assets/` in the current folder and beside its
  executable or in the folders above it. If you move the executable, take `assets/` with it.

For anything else, [open an issue](https://github.com/JacoTube/pocket-system/issues) with your system, your GPU
and what the terminal printed.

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

On a Radeon RX 6700 XT at 1600×900 it runs at 250–350 fps (`--no-vsync` to measure).

To work on the code: `cargo test`, `cargo clippy --all-targets` and `cargo fmt` must pass, as in CI. You need
the scripts in `tools/` only to rebuild `assets/` from the original sources: `build_data.py` for catalogues and
ring profiles, `build_textures.py` for maps (needs Pillow and NumPy). Each lists at the top what to download first.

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
