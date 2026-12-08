"""Validation croisée de tiff2map : compare des pixels d'une carte convertie
contre la moyenne de surface recomputée depuis le TIFF source.

Décodage des bandes via imagecodecs.lzw_decode (implémentation C
indépendante de la crate Rust `tiff`), prédicteur horizontal appliqué
manuellement.

Usage :
    python verify_conversion.py [source.tif] [sortie.jpg] [src_w] [src_h] [out_w] [out_h]
"""
import sys

import numpy as np
import tifffile
import imagecodecs

SRC = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\john\Documents\Xplanet\Earth-Color.tif"
OUT = sys.argv[2] if len(sys.argv) > 2 else r"C:\Users\john\Documents\Xplanet\rustPlanet\maps\earth-color.jpg"
SRC_W = int(sys.argv[3]) if len(sys.argv) > 3 else 43200
SRC_H = int(sys.argv[4]) if len(sys.argv) > 4 else 21600
OUT_W = int(sys.argv[5]) if len(sys.argv) > 5 else 16384
OUT_H = int(sys.argv[6]) if len(sys.argv) > 6 else 8192
SX = SRC_W / OUT_W
SY = SRC_H / OUT_H

POINTS = [(1000, 2000), (4000, 500), (6000, 3000), (OUT_W - 1, OUT_H - 1)]

tf = tifffile.TiffFile(SRC)
page = tf.pages[0]
RPS = page.rowsperstrip
assert page.predictor == 2 and page.compression == 5, (page.predictor, page.compression)
W = page.imagewidth


def read_rows(y0, y1):
    """Lit les lignes [y0, y1) du TIFF : bandes LZW + prédicteur horizontal."""
    s0, s1 = y0 // RPS, (y1 + RPS - 1) // RPS
    blocks = []
    for i in range(s0, s1):
        tf.filehandle.seek(page.dataoffsets[i])
        raw = tf.filehandle.read(page.databytecounts[i])
        arr = np.frombuffer(imagecodecs.lzw_decode(raw), np.uint8)
        arr = arr.reshape(-1, W, 3)
        # prédicteur horizontal : différences cumulées le long de la ligne
        arr = np.add.accumulate(arr, axis=1, dtype=np.uint8)
        blocks.append(arr)
    return np.concatenate(blocks)[y0 - s0 * RPS : y1 - s0 * RPS]


from PIL import Image

out = np.asarray(Image.open(OUT))
print(f"jpg {out.shape} — attendu {(OUT_H, OUT_W, 3)}")
assert out.shape == (OUT_H, OUT_W, 3), "dimensions inattendues"

ok = True
for ox, oy in POINTS:
    y0 = int(np.floor(oy * SY))
    y1 = int(np.ceil((oy + 1) * SY))
    x0 = int(np.floor(ox * SX))
    x1 = int(np.ceil((ox + 1) * SX))
    region = read_rows(y0, y1)[:, x0:x1]

    # moyenne de surface exacte
    acc = np.zeros(3, dtype=np.float64)
    wsum = 0.0
    for r in range(y0, y1):
        a = max(r, oy * SY)
        b = min(r + 1, (oy + 1) * SY)
        if b <= a:
            continue
        for c in range(x0, x1):
            ca = max(c, ox * SX)
            cb = min(c + 1, (ox + 1) * SX)
            if cb <= ca:
                continue
            w = (b - a) * (cb - ca)
            acc += region[r - y0, c - x0].astype(np.float64) * w
            wsum += w
    expected = acc / wsum
    actual = out[oy, ox].astype(np.float64)
    diff = np.abs(expected - actual)
    status = "OK" if np.all(diff <= 4) else "ECART"
    if np.any(diff > 4):
        ok = False
    print(f"({ox},{oy}) attendu={np.round(expected,1)} jpg={actual} ecart={np.round(diff,1)} {status}")

print("VALIDATION :", "REUSSIE" if ok else "ECHEC")
sys.exit(0 if ok else 1)
