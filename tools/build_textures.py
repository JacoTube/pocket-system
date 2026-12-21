#!/usr/bin/env python3
"""Converts source maps into the runtime textures in assets/textures/.

Usage: build_textures.py SSS_DIR USGS_DIR OUT_DIR

SSS_DIR   Solar System Scope textures (CC BY 4.0, https://www.solarsystemscope.com/textures/)
USGS_DIR  USGS Astrogeology global mosaics (public domain, https://planetarymaps.usgs.gov/mosaic/)

Every output map is equirectangular, east-positive longitude, 0° at the centre, north up.
Requires Pillow and NumPy.
"""
import os
import sys

import numpy as np
from PIL import Image, ImageFilter

Image.MAX_IMAGE_PIXELS = None

SSS = {
    # output name: (source, width, mode)
    "sun.jpg": ("8k_sun.jpg", 4096, "RGB"),
    "mercury.jpg": ("8k_mercury.jpg", 8192, "RGB"),
    "venus_surface.jpg": ("8k_venus_surface.jpg", 4096, "RGB"),
    "venus_clouds.jpg": ("4k_venus_atmosphere.jpg", 4096, "RGB"),
    "earth_day.jpg": ("8k_earth_daymap.jpg", 8192, "RGB"),
    "earth_night.jpg": ("8k_earth_nightmap.jpg", 8192, "RGB"),
    "earth_clouds.jpg": ("8k_earth_clouds.jpg", 8192, "L"),
    "earth_specular.jpg": ("8k_earth_specular_map.tif", 4096, "L"),
    "earth_normal.png": ("8k_earth_normal_map.tif", 8192, "RGB"),
    "moon.jpg": ("8k_moon.jpg", 8192, "RGB"),
    "mars.jpg": ("8k_mars.jpg", 8192, "RGB"),
    "jupiter.jpg": ("8k_jupiter.jpg", 4096, "RGB"),
    "saturn.jpg": ("8k_saturn.jpg", 4096, "RGB"),
    "uranus.jpg": ("2k_uranus.jpg", 2048, "RGB"),
    "neptune.jpg": ("2k_neptune.jpg", 2048, "RGB"),
    "milky_way.jpg": ("8k_stars_milky_way.jpg", 8192, "RGB"),
}

USGS = {
    "io.jpg": ("Io_GalileoSSI-Voyager_Global_Mosaic_ClrMerge_1km.tif", 8192),
    "europa.jpg": ("Europa_Voyager_GalileoSSI_global_mosaic_500m.tif", 8192),
    "ganymede.jpg": ("Ganymede_Voyager_GalileoSSI_Global_ClrMosaic_1435m.tif", 8192),
    "callisto.jpg": ("Callisto_Voyager_GalileoSSI_global_mosaic_1km.tif", 8192),
    "ceres.jpg": ("Ceres_Dawn_FC_DLR_global_20ppd_Oct2015.tif", 4096),
    "charon.jpg": ("Charon_NewHorizons_Global_Mosaic_300m_Jul2017_8bit.tif", 4096),
    "dione.jpg": ("Dione_Cassini_Voyager_mosaic_global_154m.tif", 4096),
    "enceladus.jpg": ("Enceladus_Cassini_mosaic_global_110m.tif", 4096),
    "iapetus.jpg": ("Iapetus_Cassini_Voyager_mosaic_global_783m.tif", 4096),
    "pluto.jpg": ("Pluto_NewHorizons_Global_Mosaic_300m_Jul2017_8bit.tif", 8192),
    "rhea.jpg": ("Rhea_Cassini_Voyager_mosaic_global_417m.tif", 8192),
    "tethys.jpg": ("Tethys_Cassini_mosaic_global_293m.tif", 8192),
    "titan.jpg": ("Titan_ISS_P19658_Mosaic_Global_4km.tif", 4096),
    "triton.jpg": ("Triton_Voyager2_ClrMosaic_GlobalFill_600m.tif", 8192),
    "vesta.jpg": ("Vesta_Dawn_FC_HAMO_Mosaic_Global_74ppd.tif", 8192),
}

# Maps whose first column is longitude 0° (0..360 east, centred on 180°) instead of -180°
# (from the PDS labels: Pluto PositiveEast 0..360; Titan PositiveWest 0..360 centred on 180,
# which is the same east-positive layout).
ZERO_TO_360 = {"enceladus.jpg", "pluto.jpg", "titan.jpg"}

# Maps with unimaged areas (stored as black): fill them before colouring.
NO_DATA = {"pluto.jpg", "triton.jpg", "vesta.jpg"}


def lonlat_grid(w, h):
    lon = (np.arange(w) + 0.5) / w * 360.0 - 180.0
    lat = 90.0 - (np.arange(h) + 0.5) / h * 180.0
    return np.meshgrid(np.radians(lon), np.radians(lat))


def iapetus_dichotomy(img):
    """The USGS mosaic is albedo-normalised; re-apply the two-tone dichotomy.

    Cassini Regio (albedo ~0.03-0.05) is centred on the apex of motion (0°N, 90°W) and bounded by
    an irregular margin roughly 60-75° from it; the trailing hemisphere and poles are bright (~0.5-0.6).
    """
    a = np.asarray(img, dtype=np.float32) / 255.0
    h, w = a.shape[:2]
    lon, lat = lonlat_grid(w, h)
    apex = np.array([0.0, -1.0, 0.0])  # 90°W on the equator (east-positive: -90°)
    p = np.stack([np.cos(lat) * np.cos(lon), np.cos(lat) * np.sin(lon), np.sin(lat)], -1)
    ang = np.degrees(np.arccos(np.clip(p @ apex, -1, 1)))
    rng = np.random.default_rng(7)
    noise = Image.fromarray((rng.random((h // 64 + 1, w // 64 + 1)) * 255).astype(np.uint8)).resize((w, h), Image.BICUBIC)
    noise = np.asarray(noise, dtype=np.float32) / 255.0 - 0.5
    edge = 68.0 + 14.0 * noise - 18.0 * np.abs(np.sin(lat)) ** 2
    dark = 1.0 / (1.0 + np.exp((ang - edge) / 3.0))
    albedo = 1.0 * (1 - dark) + 0.09 * dark
    if a.ndim == 3:
        albedo = albedo[..., None]
    out = np.clip(a * albedo, 0, 1)
    return Image.fromarray((out * 255).astype(np.uint8))


def charon_mordor(img):
    """Tint Mordor Macula, Charon's red north polar cap (tholins), absent from the 8-bit mosaic."""
    a = np.asarray(img.convert("RGB"), dtype=np.float32) / 255.0
    h, w = a.shape[:2]
    _, lat = lonlat_grid(w, h)
    m = 1.0 / (1.0 + np.exp(-(np.degrees(lat) - 66.0) / 3.0))
    tint = np.array([0.62, 0.42, 0.33])
    out = a * (1 - m[..., None]) + a * tint * 1.15 * m[..., None]
    return Image.fromarray((np.clip(out, 0, 1) * 255).astype(np.uint8))


def fill_no_data(img):
    """Fill unimaged (black) areas with a blurred, latitude-wise extension of the imaged terrain.

    Iteratively diffuses valid pixels into the holes on a downsampled grid, then adds faint
    noise so the filled region is not perfectly smooth. Purely cosmetic: the README notes it.
    """
    a = np.asarray(img.convert("RGB"), dtype=np.float32)
    h, w = a.shape[:2]
    valid = a.max(axis=2) > 10.0
    # Mosaic borders carry a dark seam: shrink the valid area a little before filling.
    valid = np.asarray(Image.fromarray((valid * 255).astype(np.uint8)).filter(ImageFilter.MinFilter(9))) > 127

    def diffuse(sa, sv, iters):
        acc = sa * sv[..., None]
        wgt = sv.copy()
        for _ in range(iters):
            acc = (acc + np.roll(acc, 1, 1) + np.roll(acc, -1, 1) + np.vstack([acc[:1], acc[:-1]]) + np.vstack([acc[1:], acc[-1:]])) / 5.0
            wgt = (wgt + np.roll(wgt, 1, 1) + np.roll(wgt, -1, 1) + np.vstack([wgt[:1], wgt[:-1]]) + np.vstack([wgt[1:], wgt[-1:]])) / 5.0
            acc = np.where(sv[..., None] > 0.99, sa, acc)
            wgt = np.where(sv > 0.99, 1.0, wgt)
        return acc / np.maximum(wgt, 1e-9)[..., None]

    # Coarse-to-fine: a 64×32 diffusion reaches every hole, finer levels restore local detail.
    fill = None
    for sw in (64, 256, 1024):
        sh = sw // 2
        sa = np.asarray(Image.fromarray(a.astype(np.uint8)).resize((sw, sh), Image.BOX), dtype=np.float32)
        sv = np.asarray(Image.fromarray((valid * 255).astype(np.uint8)).resize((sw, sh), Image.BOX), dtype=np.float32) / 255.0
        if fill is not None:
            prior = np.asarray(Image.fromarray(np.clip(fill, 0, 255).astype(np.uint8)).resize((sw, sh), Image.BICUBIC), dtype=np.float32)
            sa = sa * sv[..., None] + prior * (1 - sv[..., None])
            sv = np.where(sv > 0.99, 1.0, 0.0) + 0.0
            sv = np.maximum(sv, 0.02)
        fill = diffuse(sa, sv, 400 if sw == 64 else 60)
    fill = np.asarray(Image.fromarray(np.clip(fill, 0, 255).astype(np.uint8)).resize((w, h), Image.BICUBIC), dtype=np.float32)
    rng = np.random.default_rng(11)
    noise = np.asarray(Image.fromarray((rng.random((h // 8, w // 8)) * 255).astype(np.uint8)).resize((w, h), Image.BICUBIC), dtype=np.float32) / 255.0 - 0.5
    fill = fill * (1.0 + 0.12 * noise[..., None])
    # Feather the seam over a few pixels.
    vmask = Image.fromarray((valid * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(6))
    m = np.asarray(vmask, dtype=np.float32)[..., None] / 255.0
    m = np.where(valid[..., None], np.maximum(m, 0.5) * 0 + 1.0, m)
    out = a * m + fill * (1.0 - m)
    return Image.fromarray(np.clip(out, 0, 255).astype(np.uint8))


def pluto_colour(img):
    """Colourise the panchromatic LORRI mosaic with Pluto's MVIC colours.

    New Horizons colour imaging shows a strong albedo–colour correlation: the dark equatorial
    belt (Cthulhu) is dark red-brown (tholins), mid-albedo terrains are tan-orange, and the bright
    nitrogen ice of Sputnik Planitia and the northern terrains is pale cream with a slight peach
    tint. Map luminance through that palette (MVIC enhanced → natural colour, approximate).
    """
    l = np.asarray(img.convert("L"), dtype=np.float32) / 255.0
    stops = np.array([0.0, 0.18, 0.45, 0.75, 1.0])
    cols = np.array([[0.20, 0.10, 0.06], [0.38, 0.20, 0.11], [0.68, 0.50, 0.36], [0.90, 0.80, 0.68], [1.0, 0.96, 0.90]])
    rgb = np.stack([np.interp(l, stops, cols[:, c]) for c in range(3)], -1)
    return Image.fromarray((np.clip(rgb, 0, 1) * 255).astype(np.uint8))


def triton_colour(img):
    """The Voyager 2 colour mosaic is enhanced (green-yellow cast). Triton's true colour is a pale,
    slightly pink-grey: keep 30% of the chroma and tint toward the observed reflectance spectrum."""
    a = np.asarray(img.convert("RGB"), dtype=np.float32) / 255.0
    l = a @ np.array([0.2126, 0.7152, 0.0722])
    out = l[..., None] * np.array([1.0, 0.93, 0.89]) * 0.7 + a * 0.3
    return Image.fromarray((np.clip(out, 0, 1) * 255).astype(np.uint8))


def save(img, path):
    if path.endswith(".png"):
        img.save(path, optimize=True)
    else:
        # Bevy's JPEG loader expects 3-channel images: expand grayscale maps.
        img.convert("RGB").save(path, quality=92, subsampling=0, optimize=True)
    print(f"{os.path.basename(path)}: {img.size[0]}x{img.size[1]} {img.mode}  {os.path.getsize(path)//1024} KiB")


def main():
    sss, usgs, out = sys.argv[1], sys.argv[2], sys.argv[3]
    os.makedirs(out, exist_ok=True)
    for name, (src, width, mode) in SSS.items():
        path = os.path.join(out, name)
        if os.path.exists(path):
            continue
        img = Image.open(os.path.join(sss, src))
        if img.mode not in ("RGB", "L"):
            img = img.convert("RGB")
        img = img.convert(mode)
        if img.size[0] != width:
            img = img.resize((width, width // 2), Image.LANCZOS)
        save(img, path)
    for name, (src, width) in USGS.items():
        path = os.path.join(out, name)
        if os.path.exists(path):
            continue
        img = Image.open(os.path.join(usgs, src))
        if img.mode not in ("RGB", "L"):
            img = img.convert("RGB")
        # Some mosaics have an odd extra column/row: force exact 2:1.
        img = img.resize((width, width // 2), Image.LANCZOS)
        if name in ZERO_TO_360:
            a = np.asarray(img)
            img = Image.fromarray(np.roll(a, width // 2, axis=1))
        if name == "iapetus.jpg":
            img = iapetus_dichotomy(img)
        if name == "charon.jpg":
            img = charon_mordor(img)
        if name in NO_DATA:
            img = fill_no_data(img)
        if name == "pluto.jpg":
            img = pluto_colour(img)
        if name == "triton.jpg":
            img = triton_colour(img)
        save(img, path)


if __name__ == "__main__":
    main()
