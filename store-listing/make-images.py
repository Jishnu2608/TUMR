"""STORE-008: builds the Microsoft Store images into store-listing/images/ (not in git).

    python store-listing/make-images.py

Box art 1:1 (2160 x 2160), poster art 2:3 (1440 x 2160), the 300 x 300 Store logo, and desktop
screenshots (1920 x 1080, PNG) made from the owner's screenshots of the real app in
store-listing/source-shots/. Colours are the website's tokens (webapp/frontend/design-system/tokens.css).
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "store-listing" / "images"
DARK = (0x20, 0x25, 0x2B)    # --band-bg
PAPER = (0xF2, 0xF0, 0xEA)   # --bg
LOGO = Image.open(ROOT / "brand" / "logo-1024.png").convert("RGBA")
FONT = Path("C:/Windows/Fonts/segoeuib.ttf")

# (file in store-listing/source-shots/, Partner Center caption), in the order the listing shows
# them. The owner takes them from the real app (see store-listing/README.md); missing ones are
# skipped.
SHOTS = [
    ("1-editor-and-preview.png", "Your app live beside your code"),
    ("2-problems.png", "Errors with file and line, for you and your agent"),
    ("3-plan.png", "Exactly the tools your project needs, before anything is downloaded"),
    ("4-agents.png", "Your coding agent gets the screen, the errors and the controls"),
    ("5-home.png", "Your projects, your running app and your agent's work"),
]
SOURCE = ROOT / "store-listing" / "source-shots"


def logo(size: int) -> Image.Image:
    return LOGO.resize((size, size), Image.LANCZOS)


def square(side: int, name: str) -> None:
    im = Image.new("RGB", (side, side), DARK)
    lg = logo(int(side * 0.62))
    im.paste(lg, ((side - lg.width) // 2, (side - lg.height) // 2), lg)
    im.save(OUT / name)


def poster() -> None:
    w, h = 1440, 2160
    im = Image.new("RGB", (w, h), DARK)
    lg = logo(760)
    im.paste(lg, ((w - lg.width) // 2, 430), lg)
    d = ImageDraw.Draw(im)
    lines = ["Toolchain Universal", "Mobile Runtime"]
    font = ImageFont.truetype(str(FONT), 104) if FONT.is_file() else ImageFont.load_default()
    y = 1340
    for line in lines:
        tw = d.textlength(line, font=font)
        d.text(((w - tw) / 2, y), line, font=font, fill=PAPER)
        y += 140
    im.save(OUT / "poster-art-1440x2160.png")


def tall_layout(shot: Image.Image, w: int, h: int) -> Image.Image:
    gap = 40
    left = shot.resize((int(shot.width * h / shot.height), h), Image.LANCZOS)
    part = shot.crop((0, int(shot.height * 0.66), shot.width, shot.height))
    rw = w - left.width - gap
    right = part.resize((rw, int(part.height * rw / part.width)), Image.LANCZOS)
    if right.height > h:
        right = right.crop((0, 0, right.width, h))
    out = Image.new("RGB", (w, h), PAPER)
    out.paste(left, (0, 0))
    out.paste(right, (left.width + gap, (h - right.height) // 2))
    return out


def screenshot(src: str, n: int) -> None:
    w, h, pad = 1920, 1080, 80
    canvas = Image.new("RGB", (w, h), PAPER)
    shot = Image.open(SOURCE / src).convert("RGB")
    if shot.height > shot.width:
        # a tall window (the docked preview): the whole window on the left, its lower part
        # (the Problems panel) enlarged on the right
        shot = tall_layout(shot, w - 2 * pad, h - 2 * pad)
    scale = min((w - 2 * pad) / shot.width, (h - 2 * pad) / shot.height)
    shot = shot.resize((int(shot.width * scale), int(shot.height * scale)), Image.LANCZOS)
    x, y = (w - shot.width) // 2, (h - shot.height) // 2
    shadow = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rectangle((x + 6, y + 10, x + shot.width + 6, y + shot.height + 10), fill=(0, 0, 0, 70))
    canvas.paste(shadow.filter(ImageFilter.GaussianBlur(18)), (0, 0), shadow.filter(ImageFilter.GaussianBlur(18)))
    canvas.paste(shot, (x, y))
    canvas.save(OUT / f"screenshot-{n}.png")


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    square(2160, "box-art-2160.png")
    square(300, "store-logo-300.png")
    poster()
    captions = []
    n = 0
    for src, caption in SHOTS:
        if not (SOURCE / src).is_file():
            print(f"skipped (not taken yet): source-shots/{src}")
            continue
        n += 1
        screenshot(src, n)
        captions.append(f"screenshot-{n}.png: {caption}")
    (OUT / "captions.txt").write_text("\n".join(captions) + "\n", encoding="utf-8")
    print("\n".join(sorted(p.name for p in OUT.iterdir())))


if __name__ == "__main__":
    main()
