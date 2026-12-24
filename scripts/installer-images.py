"""Draws the installer's pictures from the brand logo (DIST-004): python scripts/installer-images.py

Writes apps/desktop/windows/sidebar.bmp (welcome and finish pages) and header.bmp (the other pages).
They are twice NSIS's 164x314 and 150x57, so they stay sharp on scaled screens. Needs Pillow and the
website's packages (Geist font). Run it again only when the logo or the name changes.
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "apps/desktop/windows"
FONTS = ROOT / "webapp/frontend/node_modules/geist/dist/fonts/geist-sans"
logo = Image.open(ROOT / "brand/logo-1024.png").convert("RGBA")


def font(name, size):
    return ImageFont.truetype(str(FONTS / f"Geist-{name}.ttf"), size)


def paste_logo(img, size, at):
    small = logo.resize((size, size), Image.LANCZOS)
    img.paste(small, at, small)


# sidebar: graphite, the logo, the name
w, h = 328, 628
top, bottom = (0x2C, 0x33, 0x3B), (0x1B, 0x1F, 0x24)
side = Image.new("RGB", (w, h))
draw = ImageDraw.Draw(side)
for y in range(h):
    t = y / (h - 1)
    draw.line([(0, y), (w, y)], fill=tuple(round(a + (b - a) * t) for a, b in zip(top, bottom)))
paste_logo(side, 104, (36, 44))
for i, line in enumerate(["Toolchain", "Universal", "Mobile", "Runtime"]):
    draw.text((36, 396 + i * 46), line, font=font("SemiBold", 40), fill="#f2f0ea")
draw.rectangle([36, 372, 92, 377], fill="#6a86f2")
side.save(OUT / "sidebar.bmp")

# header: the logo on the page's white
head = Image.new("RGB", (300, 114), "white")
paste_logo(head, 78, (22, 18))
ImageDraw.Draw(head).text((116, 32), "TUMR", font=font("SemiBold", 42), fill="#1b1f24")
head.save(OUT / "header.bmp")
