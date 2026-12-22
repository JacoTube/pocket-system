# Credits and data sources

Pocket System bundles only data that is public domain or openly licensed. Each body's map credit is also
shown in its Info panel.

## Ephemerides and physical data
- **Planetary orbits** — E. M. Standish, *Keplerian Elements for Approximate Positions of the Major
  Planets*, JPL Solar System Dynamics (Tables 2a/2b, 3000 BC – 3000 AD).
- **Moon** — J. Meeus, *Astronomical Algorithms* (2nd ed.), ch. 47 (truncated ELP-2000/82).
- **Satellites** — JPL SSD *Planetary Satellite Mean Elements* and *Planetary Satellite Physical
  Parameters* (460 moons).
- **Dwarf planets, asteroids, comets, TNOs** — JPL Small-Body Database (SBDB) API.
- **Rotation models** — Archinal et al. (2018), *Report of the IAU Working Group on Cartographic
  Coordinates and Rotational Elements: 2015*, Celest. Mech. Dyn. Astr. 130:22.
- **Saturn and Uranus ring profiles** — Voyager 2 Photopolarimeter (PPS) stellar occultations,
  NASA PDS Ring-Moon Systems Node (public domain).
- **Stars** — Yale Bright Star Catalogue, 5th revised ed. (Hoffleit & Warren 1991), via CDS.

## Impacts
- **Impact effects** — G. S. Collins, H. J. Melosh & R. A. Marcus (2005), *Earth Impact Effects
  Program*, Meteoritics & Planetary Science 40, 817–840.
- **Climate aftermath**, used to anchor a simplified model — L. Dai & A. Timmermann (2025), climatic and
  ecological response to a Bennu-type collision, Science Advances; J. Brugger, G. Feulner & S. Petri (2017),
  *Baby, it's cold outside*, Geophysical Research Letters 44, 419–427; C. G. Bardeen et al. (2017), *On
  transient climate change at the Cretaceous–Paleogene boundary due to atmospheric soot injections*,
  PNAS 114, E7415–E7424.

## Maps (textures)
- **Solar System Scope** (https://www.solarsystemscope.com/textures/) — Sun, Mercury, Venus, Earth
  (day, night, clouds, specular), Moon, Mars, Jupiter, Saturn, Uranus, Neptune, Milky Way.
  Licensed **CC BY 4.0**; based on NASA, ESA/ESO and mission data.
- **USGS Astrogeology Science Center** (https://planetarymaps.usgs.gov/mosaic/) — public domain global
  mosaics: Io, Europa, Ganymede, Callisto (Galileo SSI / Voyager), Ceres and Vesta (Dawn FC, DLR),
  Dione, Enceladus, Iapetus, Rhea, Tethys (Cassini ISS / Voyager), Titan (Cassini ISS near-IR),
  Triton (Voyager 2), Pluto and Charon (New Horizons LORRI/MVIC).

Processing applied by `tools/build_textures.py` (documented in the script): resampling to 2:1,
longitude re-centring, filling of unimaged polar regions (Pluto south, Triton north, Vesta north),
colourisation of Pluto from its MVIC albedo–colour relation, toned-down Triton colours, and
reconstruction of the Iapetus albedo dichotomy and Charon's Mordor Macula. These areas are
illustrative, not measurements.

## Software
Bevy (MIT/Apache-2.0), bevy_egui (MIT/Apache-2.0), egui (MIT/Apache-2.0), serde (MIT/Apache-2.0).
