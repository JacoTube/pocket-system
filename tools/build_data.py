#!/usr/bin/env python3
"""Builds the runtime data files in assets/data/ from public-domain sources.

Sources (download them into a directory and pass it as the first argument):
  sat_elem.html   https://ssd.jpl.nasa.gov/sats/elem/          (JPL planetary satellite mean elements)
  sat_phys.html   https://ssd.jpl.nasa.gov/sats/phys_par/      (JPL satellite physical parameters)
  belt.json       https://ssd-api.jpl.nasa.gov/sbdb_query.api?fields=a,e,i,om,w,ma,epoch,H,class&sb-kind=a&sb-ns=n&limit=60000&full-prec=1
  tno.json        https://ssd-api.jpl.nasa.gov/sbdb_query.api?fields=a,e,i,om,w,ma,epoch,H,class&sb-class=TNO&limit=5000
  bsc5.dat.gz     http://tdc-www.harvard.edu/catalogs/bsc5.dat.gz (Yale Bright Star Catalogue, 5th ed.)
  pps/*.TAB       https://pds-rings.seti.org/holdings/volumes/VG_28xx/VG_2801/EASYDATA/KM001/
                  (Voyager 2 PPS stellar occultation ring profiles, 1 km sampling)

Usage: build_data.py SOURCE_DIR OUTPUT_DIR
"""
import glob
import gzip
import html
import json
import math
import os
import re
import struct
import sys


def table_rows(path):
    text = open(path, encoding="utf-8").read()
    rows = []
    for tr in re.findall(r"<tr.*?</tr>", text, flags=re.S):
        cells = re.findall(r"<t[dh][^>]*>(.*?)</t[dh]>", tr, flags=re.S)
        rows.append([html.unescape(re.sub(r"<[^>]+>", "", c)).strip() for c in cells])
    return rows


def num(s):
    s = s.split("\n")[0].strip().replace("±", " ").split(" ")[0]
    try:
        return float(s)
    except ValueError:
        return None


def jd_from_epoch(s):
    # "2000-01-01.5" -> JD (TDB)
    y, m, d = s.split("-")
    y, m, d = int(y), int(m), float(d)
    if m <= 2:
        y -= 1
        m += 12
    a = y // 100
    b = 2 - a + a // 4
    return math.floor(365.25 * (y + 4716)) + math.floor(30.6001 * (m + 1)) + d + b - 1524.5


def build_satellites(src, out):
    phys = {}
    for r in table_rows(os.path.join(src, "sat_phys.html"))[2:]:
        if len(r) >= 6 and r[2].strip().isdigit():
            phys[int(r[2])] = {"gm": num(r[3]), "radius": num(r[4]), "density": num(r[5])}
    sats = []
    seen = set()
    for r in table_rows(os.path.join(src, "sat_elem.html"))[1:]:
        if len(r) < 19 or not r[0].strip().isdigit():
            continue
        code = int(r[3]) if r[3].strip().isdigit() else None
        key = (r[1], r[2])
        if key in seen:
            continue  # duplicated rows (alternative ephemerides): keep the first
        seen.add(key)
        s = {
            "name": r[2], "parent": r[1], "naif": code, "ephemeris": r[4], "frame": r[5].lower(),
            "epoch_jd": jd_from_epoch(r[6]),
            "a_km": num(r[7]), "e": num(r[8]), "arg_peri_deg": num(r[9]), "mean_anomaly_deg": num(r[10]),
            "inc_deg": num(r[11]), "node_deg": num(r[12]), "period_days": num(r[13]),
            "apsis_period_yr": num(r[14]), "node_period_yr": num(r[15]),
            "laplace_ra_deg": num(r[16]), "laplace_dec_deg": num(r[17]),
        }
        if code in phys:
            s.update({k: v for k, v in phys[code].items() if v is not None})
        sats.append(s)
    with open(os.path.join(out, "satellites.json"), "w", encoding="utf-8") as f:
        json.dump(sats, f, indent=0)
    print(f"satellites: {len(sats)} ({sum(1 for s in sats if 'radius' in s)} with measured radius)")


CLASS_CODES = {"MBA": 0, "IMB": 1, "OMB": 2, "MCA": 3, "APO": 4, "ATE": 5, "AMO": 6, "IEO": 7,
               "TJN": 8, "CEN": 9, "TNO": 10, "PAA": 11, "HYA": 12, "AST": 13}


def build_small_bodies(src, out, name, fname):
    data = json.load(open(os.path.join(src, fname)))["data"]
    # record: a(au) e i om w ma (deg) epoch(jd) H  as f64 x8 + class u8 padded to 4 bytes
    buf = bytearray()
    n = 0
    for row in data:
        try:
            a, e, i, om, w, ma, ep, h = (float(x) if x not in (None, "") else float("nan") for x in row[:8])
        except ValueError:
            continue
        if not (0 < e < 1 and a > 0):
            continue
        buf += struct.pack("<8dI", a, e, i, om, w, ma, ep, h, CLASS_CODES.get(row[8], 13))
        n += 1
    with open(os.path.join(out, name), "wb") as f:
        f.write(struct.pack("<4sI", b"ORB1", n))
        f.write(buf)
    print(f"{name}: {n} bodies")


# Proper names for bright stars, keyed by BSC5 Bayer/Flamsteed designation (cols 8-14, normalised).
PROPER_NAMES = {
    "Alp CMa": "Sirius", "Alp Car": "Canopus", "Alp Boo": "Arcturus", "Alp Lyr": "Vega", "Alp Aur": "Capella",
    "Bet Ori": "Rigel", "Alp CMi": "Procyon", "Alp Ori": "Betelgeuse", "Alp Eri": "Achernar",
    "Bet Cen": "Hadar", "Alp Aql": "Altair", "Alp Tau": "Aldebaran", "Alp Vir": "Spica", "Alp Sco": "Antares",
    "Bet Gem": "Pollux", "Alp PsA": "Fomalhaut", "Alp Cyg": "Deneb", "Bet Cru": "Mimosa", "Alp Leo": "Regulus",
    "Eps CMa": "Adhara", "Alp Gem": "Castor", "Gam Cru": "Gacrux", "Lam Sco": "Shaula", "Gam Ori": "Bellatrix",
    "Bet Tau": "Elnath", "Bet Car": "Miaplacidus", "Eps Ori": "Alnilam", "Zet Ori": "Alnitak",
    "Alp Gru": "Alnair", "Eps UMa": "Alioth", "Alp UMa": "Dubhe", "Alp Per": "Mirfak", "Eta UMa": "Alkaid",
    "Del CMa": "Wezen", "Eps Sgr": "Kaus Australis", "Bet Aur": "Menkalinan", "Alp TrA": "Atria",
    "Gam Gem": "Alhena", "Alp Pav": "Peacock", "Alp UMi": "Polaris", "Alp Hya": "Alphard", "Alp Ari": "Hamal",
    "Bet Cet": "Diphda", "Alp And": "Alpheratz", "Bet And": "Mirach", "Alp Cas": "Schedar", "Bet Cas": "Caph",
    "Kap Ori": "Saiph", "Del Ori": "Mintaka", "Bet UMi": "Kochab", "Bet Leo": "Denebola", "Alp Oph": "Rasalhague",
    "Gam Dra": "Eltanin", "Alp CrB": "Alphecca", "Bet Per": "Algol", "Alp Peg": "Markab", "Bet Peg": "Scheat",
    "Zet UMa": "Mizar", "Bet UMa": "Merak", "Gam UMa": "Phecda", "Del UMa": "Megrez", "Alp Lib": "Zubenelgenubi",
    "Alp Ser": "Unukalhai", "Alp Col": "Phact", "Alp Lep": "Arneb", "Alp Cet": "Menkar", "Omi Cet": "Mira",
    "Eta Tau": "Alcyone", "Bet Lib": "Zubeneschamali", "Alp Cen": "Rigil Kentaurus", "Alp Cru": "Acrux",
    "Sig Sgr": "Nunki", "Bet Cyg": "Albireo", "Gam Cyg": "Sadr", "Alp Cep": "Alderamin", "Alp Aqr": "Sadalmelik",
    "Bet Aqr": "Sadalsuud", "Del Cap": "Deneb Algedi", "Gam Leo": "Algieba", "Bet Lyr": "Sheliak",
    "Gam Lyr": "Sulafat", "Zet Pup": "Naos", "Gam Vel": "Regor", "Eps Car": "Avior", "Lam Vel": "Suhail",
}


def build_stars(src, out):
    stars = []
    with gzip.open(os.path.join(src, "bsc5.dat.gz"), "rt", encoding="latin-1") as f:
        for line in f:
            line = line.rstrip("\n").ljust(197)
            if not line[75:77].strip() or not line[102:107].strip():
                continue
            ra_h = float(line[75:77]); ra_m = float(line[77:79]); ra_s = float(line[79:83])
            sign = -1.0 if line[83] == "-" else 1.0
            de_d = float(line[84:86]); de_m = float(line[86:88]); de_s = float(line[88:90])
            vmag = float(line[102:107])
            bv = float(line[109:114]) if line[109:114].strip() else 0.6
            ra = (ra_h + ra_m / 60 + ra_s / 3600) * 15.0
            dec = sign * (de_d + de_m / 60 + de_s / 3600)
            bayer = line[7:14].strip()
            key = re.sub(r"^\d*\s*", "", bayer)
            key = re.sub(r"(\w{3})\d?\s*(\w{3})$", r"\1 \2", key)
            name = PROPER_NAMES.get(key, "")
            stars.append((ra, dec, vmag, bv, name, int(line[0:4])))
    with open(os.path.join(out, "stars.bin"), "wb") as f:
        f.write(struct.pack("<4sI", b"STR1", len(stars)))
        for ra, dec, vmag, bv, name, hr in stars:
            nb = name.encode("utf-8")[:31]
            f.write(struct.pack("<4fI", ra, dec, vmag, bv, hr))
            f.write(bytes([len(nb)]) + nb.ljust(31, b"\0"))
    named = sum(1 for s in stars if s[4])
    print(f"stars: {len(stars)} ({named} named)")
    missing = set(PROPER_NAMES.values()) - {s[4] for s in stars}
    if missing:
        print("  WARNING proper names not matched:", sorted(missing))


def read_pps(path):
    rows = []
    for line in open(path, encoding="ascii"):
        parts = line.split(",")
        if len(parts) >= 6:
            rows.append((float(parts[0]), float(parts[3]), float(parts[4]), float(parts[5])))
    return rows


def build_saturn_rings(src, out):
    r0, r1 = 66000, 142500
    n = r1 - r0 + 1
    tau = [float("nan")] * n
    for path in sorted(glob.glob(os.path.join(src, "pps", "PS1P01*.TAB"))):
        for r, t, lo, hi in read_pps(path):
            k = int(round(r)) - r0
            if 0 <= k < n:
                # The B ring core saturates the photometer: when the 1-sigma upper limit is unbounded
                # (reported as a large number) treat it as opaque.
                # The photometer reports 99.0 for "no signal": clamp to tau = 5 (fully opaque).
                tau[k] = min(max(0.0, t), 5.0)
    # D ring (66,900-74,490 km): not covered by PPS. Faint, tau ~ 1e-3 per Cassini (Hedman et al. 2007).
    for k in range(n):
        r = r0 + k
        if math.isnan(tau[k]):
            tau[k] = 0.0012 if 66900 <= r < 74490 else 0.0
    with open(os.path.join(out, "saturn_rings_tau.bin"), "wb") as f:
        f.write(struct.pack("<4sIff", b"RNG1", n, float(r0), 1.0))
        f.write(struct.pack(f"<{n}f", *tau))
    print(f"saturn rings: {n} samples {r0}-{r1} km")


def build_generic_rings(src, out, prefix, fname, r0, r1):
    n = r1 - r0 + 1
    acc = [0.0] * n
    cnt = [0] * n
    for path in sorted(glob.glob(os.path.join(src, "pps", prefix + "*.TAB"))):
        for r, t, lo, hi in read_pps(path):
            k = int(round(r)) - r0
            if 0 <= k < n:
                acc[k] += max(0.0, t)
                cnt[k] += 1
    tau = [min(acc[k] / cnt[k], 5.0) if cnt[k] else 0.0 for k in range(n)]
    # Remove photometric noise between the narrow rings (noise floor ~0.02).
    tau = [t if t > 0.04 else 0.0 for t in tau]
    with open(os.path.join(out, fname), "wb") as f:
        f.write(struct.pack("<4sIff", b"RNG1", n, float(r0), 1.0))
        f.write(struct.pack(f"<{n}f", *tau))
    print(f"{fname}: {n} samples, {sum(1 for c in cnt if c)} covered")


def main():
    src, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    build_satellites(src, out)
    build_small_bodies(src, out, "asteroids.bin", "belt.json")
    build_small_bodies(src, out, "tnos.bin", "tno.json")
    build_stars(src, out)
    build_saturn_rings(src, out)
    build_generic_rings(src, out, "PU", "uranus_rings_tau.bin", 41000, 52000)


if __name__ == "__main__":
    main()
