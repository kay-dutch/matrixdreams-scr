#!/usr/bin/env python3
"""Build the corridor figure's distance-field atlas from its frames.

  tools/make_figure_atlas.py assets/figure/woman.json assets/figure/woman_sdf.png

The frames (see assets/figure/README.md: polygons in units of her height,
y up, feet at 0) go into an 8 × 4 grid of 96 × 128 px cells, in the order
of the sets below, which `matrix-dreams-core::figure` indexes. Each cell spans
x in [-0.375, 0.375] and y in [0, 1] of her height, so every frame has the
same scale and baseline. Red holds the body's signed distance, green the
dress's (its fill less its cut: an arm or hair in front of it), blue the
body's again; 0.5 on the outline, a range of 6 cell pixels, inside bright,
like the glyph atlases. Needs Pillow, NumPy and SciPy; run by hand when the frames change,
and commit the PNG.
"""
import json
import sys

import numpy as np
from PIL import Image, ImageDraw
from scipy.ndimage import distance_transform_edt

SETS = ["walk_front", "walk_back", "turn", "hip_in", "idle_hip"]
COUNTS = [8, 8, 7, 4, 4]
CELL_W, CELL_H = 96, 128
GRID_W, GRID_H = 8, 4
X_HALF = 0.375
RANGE = 6.0
SCALE = 6


def field(fill, cut=()):
    """One cell's distance field, 0..255, of `fill` less `cut`."""
    bw, bh = CELL_W * SCALE, CELL_H * SCALE
    img = Image.new("L", (bw, bh), 0)
    draw = ImageDraw.Draw(img)
    for polys, value in ((fill, 255), (cut, 0)):
        for poly in polys:
            pts = [((x + X_HALF) / (2 * X_HALF) * bw, (1.0 - y) * bh) for x, y in poly]
            draw.polygon(pts, fill=value)
    inside = np.asarray(img) > 127
    dist = (distance_transform_edt(inside) - distance_transform_edt(~inside)) / SCALE
    dist = dist.reshape(CELL_H, SCALE, CELL_W, SCALE).mean(axis=(1, 3))
    return np.round(np.clip(0.5 + dist / (2 * RANGE), 0.0, 1.0) * 255)


def main(src: str, out: str) -> None:
    data = json.load(open(src))
    frames, dresses = [], []
    for name, count in zip(SETS, COUNTS):
        got, dress = data["sets"][name], data["dress"][name]
        if len(got) != count or len(dress) != count:
            sys.exit(f"{name}: {len(got)} frames, {len(dress)} dresses, expected {count}")
        frames.extend(got)
        dresses.extend(dress)
    atlas = np.zeros((GRID_H * CELL_H, GRID_W * CELL_W, 3), np.uint8)
    for i, (frame, dress) in enumerate(zip(frames, dresses)):
        body = field(frame)
        r, c = divmod(i, GRID_W)
        cell = atlas[r * CELL_H:(r + 1) * CELL_H, c * CELL_W:(c + 1) * CELL_W]
        cell[:, :, 0] = body
        cell[:, :, 1] = field(dress["fill"], dress["cut"])
        cell[:, :, 2] = body
    Image.fromarray(atlas, "RGB").save(out, optimize=True)
    print(f"{out}: {len(frames)} frames, {GRID_W * CELL_W}x{GRID_H * CELL_H}")


if __name__ == "__main__":
    main(*sys.argv[1:3])
