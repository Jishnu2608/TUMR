"""Draws the installer's pictures from the brand logo (DIST-004): python scripts/installer-images.py

Writes apps/desktop/windows/sidebar.bmp (welcome and finish pages) and header.bmp (the other pages).
They are twice NSIS's 164x314 and 150x57, so they stay sharp on scaled screens. Needs Pillow. Run it
again only when the logo changes, after scripts/brand-images.py.
"""
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "apps/desktop/windows"


def paste(img, name, width, at):
    art = Image.open(ROOT / "brand" / name).convert("RGBA")
    small = art.resize((width, round(art.height * width / art.width)), Image.LANCZOS)
    img.paste(small, at, small)


# sidebar: the long logo on graphite
w, h = 328, 628
top, bottom = (0x2C, 0x33, 0x3B), (0x1B, 0x1F, 0x24)
side = Image.new("RGB", (w, h))
draw = ImageDraw.Draw(side)
for y in range(h):
    t = y / (h - 1)
    draw.line([(0, y), (w, y)], fill=tuple(round(a + (b - a) * t) for a, b in zip(top, bottom)))
paste(side, "logo-dark.png", 256, (36, 52))
side.save(OUT / "sidebar.bmp")

# header: the long logo on the page's white
head = Image.new("RGB", (300, 114), "white")
paste(head, "logo.png", 230, (35, 25))
head.save(OUT / "header.bmp")
