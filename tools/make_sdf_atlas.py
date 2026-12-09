#!/usr/bin/env python3
"""Build a signed-distance-field atlas of printable ASCII from a font.

  tools/make_sdf_atlas.py assets/courier-prime/CourierPrime-Regular.ttf \
      assets/courier-prime/ascii_sdf.png

Writes a 10 x 10 grid of 64 px cells, cell i holding character 32 + i (space
to tilde), in the layout and encoding of the rain atlases: the distance is
in all three channels (so the shader's median of three is the value), 0.5 on
the outline, a range of 4 cell pixels. Glyphs keep the font's metrics: the
monospace advance fills the cell's width, the line from descender to ascender
its height, so digits and letters line up as typed. Needs Pillow, NumPy and
SciPy; run by hand when the font or the character set changes, and commit
the PNG.
"""
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import distance_transform_edt

CELL = 64          # atlas pixels per cell
GRID = 10          # cells per row and column
RANGE = 4.0        # distance range in atlas pixels
SCALE = 8          # supersampling of the raster the distances come from


def main(font_path: str, out_path: str) -> None:
    big = CELL * SCALE
    # Size the font so the line (ascender + descender) fits the cell height
    # with a margin of the distance range at the top and bottom.
    probe = ImageFont.truetype(font_path, 1000)
    ascent, descent = probe.getmetrics()
    advance = probe.getlength("0")
    usable = big - 2 * RANGE * SCALE
    size = int(1000 * min(usable / (ascent + descent), usable / advance))
    font = ImageFont.truetype(font_path, size)
    ascent, descent = font.getmetrics()
    advance = font.getlength("0")
    atlas = np.zeros((GRID * CELL, GRID * CELL), np.uint8)
    for i in range(95):
        ch = chr(32 + i)
        img = Image.new("L", (big, big), 0)
        draw = ImageDraw.Draw(img)
        x = (big - advance) / 2
        y = (big - (ascent + descent)) / 2
        draw.text((x, y), ch, fill=255, font=font)
        inside = np.asarray(img) > 127
        # Signed distance in raster pixels: positive inside the glyph.
        d_out = distance_transform_edt(~inside)
        d_in = distance_transform_edt(inside)
        dist = (d_in - d_out) / SCALE
        # Down to the cell: average blocks, then map to 0..1.
        dist = dist.reshape(CELL, SCALE, CELL, SCALE).mean(axis=(1, 3))
        value = np.clip(0.5 + dist / (2 * RANGE), 0.0, 1.0)
        r, c = divmod(i, GRID)
        atlas[r * CELL:(r + 1) * CELL, c * CELL:(c + 1) * CELL] = np.round(value * 255)
    rgb = np.repeat(atlas[:, :, None], 3, axis=2)
    Image.fromarray(rgb, "RGB").save(out_path, optimize=True)
    print(f"{out_path}: {GRID * CELL}x{GRID * CELL}, font size {size}")


if __name__ == "__main__":
    main(*sys.argv[1:3])
