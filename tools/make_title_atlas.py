#!/usr/bin/env python3
"""Build the title's distance-field image from Orbitron.

  tools/make_title_atlas.py assets/orbitron/title_sdf.png

"Matrix Dreams" in Orbitron at weight 800 (assets/orbitron/, SIL Open Font
License), as one signed distance field: 0.5 on the outline, inside bright,
a range of RANGE pixels either way, so the letters stay sharp at any size
as they fly toward the camera. The text fills the image's width but for
PAD; rain.wgsl maps it by the image's aspect. Needs Pillow, NumPy and
SciPy; run by hand when the title changes, and commit the PNG.
"""
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import distance_transform_edt

FONT = "assets/orbitron/Orbitron.ttf"
TITLE = "Matrix Dreams"
WEIGHT = 800
WIDTH = 2048
PAD = 32
RANGE = 16.0
SCALE = 4


def main(out: str) -> None:
    font = ImageFont.truetype(FONT, 100 * SCALE)
    font.set_variation_by_axes([WEIGHT])
    probe = ImageDraw.Draw(Image.new("L", (1, 1)))
    left, top, right, bottom = probe.textbbox((0, 0), TITLE, font=font)
    # Scale so the text spans WIDTH less the padding.
    size = 100 * SCALE * (WIDTH - 2 * PAD) * SCALE / (right - left)
    font = ImageFont.truetype(FONT, int(size))
    font.set_variation_by_axes([WEIGHT])
    left, top, right, bottom = probe.textbbox((0, 0), TITLE, font=font)
    w = WIDTH * SCALE
    h = (bottom - top) + 2 * PAD * SCALE
    h += -h % SCALE
    img = Image.new("L", (w, h), 0)
    ImageDraw.Draw(img).text((PAD * SCALE - left, PAD * SCALE - top), TITLE, font=font, fill=255)
    inside = np.asarray(img) > 127
    dist = (distance_transform_edt(inside) - distance_transform_edt(~inside)) / SCALE
    dist = dist.reshape(h // SCALE, SCALE, w // SCALE, SCALE).mean(axis=(1, 3))
    value = np.clip(0.5 + dist / (2 * RANGE), 0.0, 1.0)
    Image.fromarray(np.round(value * 255).astype(np.uint8), "L").save(out, optimize=True)
    print(f"{out}: {w // SCALE}x{h // SCALE}")


if __name__ == "__main__":
    main(sys.argv[1])
