"""Controle cible des bords de la carte convertie : coins et dernieres
lignes/colonnes, ou les effets de bord (JPEG, bandes extremes) se voient."""

import sys

import numpy as np
import tifffile
import imagecodecs
from PIL import Image

SRC, OUT = sys.argv[1], sys.argv[2]
SRC_W, SRC_H = int(sys.argv[3]), int(sys.argv[4])
OUT_W, OUT_H = int(sys.argv[5]), int(sys.argv[6])
SX, SY = SRC_W / OUT_W, SRC_H / OUT_H

tf = tifffile.TiffFile(SRC)
page = tf.pages[0]
RPS, W = page.rowsperstrip, page.imagewidth


def read_rows(y0, y1):
    s0, s1 = y0 // RPS, (y1 + RPS - 1) // RPS
    blocks = []
    for i in range(s0, s1):
        tf.filehandle.seek(page.dataoffsets[i])
        raw = tf.filehandle.read(page.databytecounts[i])
        arr = np.frombuffer(imagecodecs.lzw_decode(raw), np.uint8).reshape(-1, W, 3)
        blocks.append(np.add.accumulate(arr, axis=1, dtype=np.uint8))
    return np.concatenate(blocks)[y0 - s0 * RPS : y1 - s0 * RPS]


out = np.asarray(Image.open(OUT))

# Coins + voisins + bords haut/bas/gauche/droite
points = [
    (0, 0), (1, 1),
    (OUT_W - 1, 0), (OUT_W - 2, 1),
    (0, OUT_H - 1), (1, OUT_H - 2),
    (OUT_W - 1, OUT_H - 1), (OUT_W - 2, OUT_H - 2), (OUT_W - 2, OUT_H - 1), (OUT_W - 1, OUT_H - 2),
    (OUT_W // 2, OUT_H - 1), (OUT_W // 2, OUT_H - 2),
    (OUT_W - 1, OUT_H // 2), (OUT_W - 2, OUT_H // 2),
]

for ox, oy in points:
    y0, y1 = int(np.floor(oy * SY)), int(np.ceil((oy + 1) * SY))
    x0, x1 = int(np.floor(ox * SX)), int(np.ceil((ox + 1) * SX))
    region = read_rows(y0, y1)[:, x0:x1]
    acc, wsum = np.zeros(3), 0.0
    for r in range(y0, y1):
        a, b = max(r, oy * SY), min(r + 1, (oy + 1) * SY)
        if b <= a:
            continue
        for c in range(x0, x1):
            ca, cb = max(c, ox * SX), min(c + 1, (ox + 1) * SX)
            if cb <= ca:
                continue
            w = (b - a) * (cb - ca)
            acc += region[r - y0, c - x0].astype(float) * w
            wsum += w
    d = np.abs(acc / wsum - out[oy, ox]).max()
    flag = " <<<" if d > 4 else ""
    print(f"({ox:5d},{oy:5d}) attendu={np.round(acc / wsum, 1)} jpg={out[oy, ox]} ecart={d:.1f}{flag}")
