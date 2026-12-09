#!/usr/bin/env python3
"""Make the README banner: a frame of the rain with the title laid on.

  target/release/matrix-dreams-scr --dump rain.png --film 2 --seed 7 \\
      --seconds 25 --size 1800x600
  tools/make_banner.py rain.png docs/banner.png

The lettering is in Orbitron (assets/orbitron/, SIL Open Font License),
the font of the screensaver's own title. Needs Pillow.
"""
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

FONT = "assets/orbitron/Orbitron.ttf"
TITLE = "Matrix Dreams"
TAGLINE = "Follow the code. Watch reality unfold."
HEAD = (190, 253, 202)  # 2's heads, mint-white
TRAIL = (60, 194, 68)  # 2's bright trail
GLOW = (40, 200, 90)


def shade_middle(img: Image.Image, strength: float) -> None:
    """Darken a band across the middle, most at its centre, for the title."""
    w, h = img.size
    band = Image.new("L", (w, h))
    for y in range(h):
        x = abs(y - h / 2) / (h / 2)
        band.paste(int(255 * strength * max(0.0, 1.0 - x * x * 1.6)), (0, y, w, y + 1))
    img.paste(Image.composite(Image.new("RGB", (w, h)), img, band), (0, 0))


def shade(img: Image.Image, top: int, bottom: int, strength: float, falling: bool) -> None:
    """Darken rows top..bottom, most at one end, for the lettering to read."""
    w, _ = img.size
    band = Image.new("L", (w, bottom - top))
    for y in range(bottom - top):
        x = y / max(bottom - top - 1, 1)
        band.paste(int(255 * strength * ((1 - x) if falling else x)), (0, y, w, y + 1))
    dark = Image.new("RGB", (w, bottom - top), (0, 0, 0))
    region = img.crop((0, top, w, bottom))
    img.paste(Image.composite(dark, region, band), (0, top))


def lettering(
    img: Image.Image, text: str, size: int, weight: int, y: int, fill, glow: float
) -> None:
    font = ImageFont.truetype(FONT, size)
    font.set_variation_by_axes([weight])
    d = ImageDraw.Draw(img)
    l, t, r, b = d.textbbox((0, 0), text, font=font)
    x = (img.width - (r - l)) // 2 - l
    if glow > 0:
        halo = Image.new("RGB", img.size, (0, 0, 0))
        ImageDraw.Draw(halo).text((x, y), text, font=font, fill=GLOW)
        halo = halo.filter(ImageFilter.GaussianBlur(size / 10))
        img.paste(Image.blend(img, Image.eval(halo, lambda v: v), glow), (0, 0), halo.convert("L"))
    d.text((x, y), text, font=font, fill=fill)


def main(src: str, out: str) -> None:
    img = Image.open(src).convert("RGB")
    h = img.height
    # The title large in the middle, the tagline just under it.
    shade_middle(img, 0.9)
    lettering(img, TITLE, int(h * 0.27), 800, int(h * 0.29), HEAD, glow=0.8)
    lettering(img, TAGLINE, int(h * 0.065), 500, int(h * 0.66), TRAIL, glow=0.0)
    img.save(out, optimize=True)
    print(f"{out}: {img.width}x{img.height}")


if __name__ == "__main__":
    main(*sys.argv[1:3])
