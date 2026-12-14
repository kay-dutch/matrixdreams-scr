#!/usr/bin/env python3
"""Build the title's distance-field image from Orbitron.

  tools/make_title_atlas.py assets/orbitron/title_sdf.png

"Matrix Dreams" in Orbitron at weight 800 (assets/orbitron/, SIL Open Font
License) and under it the subtitle, smaller and lighter, as one signed
distance field: 0.5 on the outline, inside bright,
a range of RANGE pixels either way, so the letters stay sharp at any size
as they fly toward the camera. The title fills the image's width but for
PAD; rain.wgsl maps it by the image's aspect, cutting the title (down to
the printed row where its letters end) into bands and leaving the subtitle
below whole; that row goes into render.rs (TITLE_ROWS). Needs Pillow, NumPy and
SciPy; run by hand when the title changes, and commit the PNG.
"""
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import distance_transform_edt

FONT = "assets/orbitron/Orbitron.ttf"
TITLE = "Matrix Dreams"
WEIGHT = 800
SUBTITLE = "A native screensaver for Mac and Windows"
SUB_WEIGHT = 500
# The subtitle's width as a share of the title's, and the gap above it as a
# share of its own height.
SUB_WIDTH = 0.8
SUB_GAP = 0.9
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
    # The subtitle, sized to SUB_WIDTH of the title's width.
    sub = ImageFont.truetype(FONT, 100 * SCALE)
    sub.set_variation_by_axes([SUB_WEIGHT])
    sl, st, sr, sb = probe.textbbox((0, 0), SUBTITLE, font=sub)
    sub_size = 100 * SCALE * SUB_WIDTH * (right - left) / (sr - sl)
    sub = ImageFont.truetype(FONT, int(sub_size))
    sub.set_variation_by_axes([SUB_WEIGHT])
    sl, st, sr, sb = probe.textbbox((0, 0), SUBTITLE, font=sub)
    gap = int(SUB_GAP * (sb - st))
    w = WIDTH * SCALE
    title_bottom = PAD * SCALE + (bottom - top)
    h = title_bottom + gap + (sb - st) + PAD * SCALE
    h += -h % SCALE
    img = Image.new("L", (w, h), 0)
    draw = ImageDraw.Draw(img)
    draw.text((PAD * SCALE - left, PAD * SCALE - top), TITLE, font=font, fill=255)
    draw.text(((w - (sr - sl)) // 2 - sl, title_bottom + gap - st), SUBTITLE, font=sub, fill=255)
    title_rows = title_bottom / SCALE
    inside = np.asarray(img) > 127
    dist = (distance_transform_edt(inside) - distance_transform_edt(~inside)) / SCALE
    dist = dist.reshape(h // SCALE, SCALE, w // SCALE, SCALE).mean(axis=(1, 3))
    value = np.clip(0.5 + dist / (2 * RANGE), 0.0, 1.0)
    Image.fromarray(np.round(value * 255).astype(np.uint8), "L").save(out, optimize=True)
    print(f"{out}: {w // SCALE}x{h // SCALE}, title rows end at {title_rows:.1f}")


if __name__ == "__main__":
    main(sys.argv[1])
