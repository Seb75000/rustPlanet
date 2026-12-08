"""Controle sur grille aleatoire : ecart moyen/max entre la carte convertie
et la moyenne de surface recomputee depuis le TIFF source."""

import sys

import numpy as np
import tifffile
import imagecodecs
from PIL import Image

SRC = sys.argv[1]
OUT = sys.argv[2]
SRC_W, SRC_H = int(sys.argv[3]), int(sys.argv[4])
OUT_W, OUT_H = int(sys.argv[5]), int(sys.argv[6])
N = int(sys.argv[7]) if len(sys.argv) > 7 else 40
SX, SY = SRC_W / OUT_W, SRC_H / OUT_H

tf = tifffile.TiffFile(SRC)
page = tf.pages[0]
RPS = page.rowsperstrip
W = page.imagewidth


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
rng = np.random.default_rng(42)
diffs = []
worst = None
for _ in range(N):
    ox, oy = int(rng.integers(0, OUT_W)), int(rng.integers(0, OUT_H))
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
    d = float(np.abs(acc / wsum - out[oy, ox]).max())
    diffs.append(d)
    if worst is None or d > worst[0]:
        worst = (d, ox, oy)

print(f"{N} points : ecart max = {max(diffs):.1f} (en {worst[1]},{worst[2]}), "
      f"moyenne = {float(np.mean(diffs)):.2f}, >4 : {sum(1 for d in diffs if d > 4)}")
