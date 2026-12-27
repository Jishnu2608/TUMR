"""Draws every bitmap of the logo from the SVG masters in brand/: python scripts/brand-images.py

Needs Pillow and Chrome or Edge (they render the SVGs). Run it again only when a master changes, then
run scripts/installer-images.py and store-listing/make-images.py. brand/README.md lists the files.
"""
import shutil
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor
from io import BytesIO
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
BRAND = ROOT / "brand"
BROWSER = next(
    p
    for p in (
        Path("C:/Program Files/Google/Chrome/Application/chrome.exe"),
        Path("C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"),
    )
    if p.is_file()
)
PORCELAIN = "#f2f0ea"
# the small sizes have drawings of their own, on whole pixels
SMALL = {16: "app-icon-small.svg", 20: "app-icon-20.svg", 24: "app-icon-24.svg", 32: "app-icon-32.svg"}
# the symbol without a tile, for places that follow the dark and light theme
BARE = (16, 20, 24, 32, 40)
# Ink and Signal Blue on a dark ground: Porcelain and the light tint
ON_DARK = {"#20252B": "#F2F0EA", "#4263EB": "#6A86F2"}


def render(svg: str, width: int, height: int, colours: dict[str, str] | None = None) -> Image.Image:
    """The master at exactly this size, on a transparent background."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        page, shot = Path(tmp, "page.html"), Path(tmp, "shot.png")
        style = f"display:block;width:{width}px;height:{height}px"
        art = (BRAND / svg).read_text(encoding="utf-8").replace("<svg ", f'<svg style="{style}" ', 1)
        for old, new in (colours or {}).items():
            art = art.replace(old, new)
        page.write_text(f'<!doctype html><body style="margin:0">{art}', encoding="utf-8")
        # the window is never smaller than 600 px: Chrome refuses very small ones
        window = f"--window-size={max(width, 600)},{max(height, 600)}"
        subprocess.run(
            [str(BROWSER), "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
             "--default-background-color=00000000", f"--user-data-dir={Path(tmp, 'profile')}", window,
             f"--screenshot={shot}", page.as_uri()],
            check=True, capture_output=True, timeout=60,
        )
        return Image.open(BytesIO(shot.read_bytes())).convert("RGBA").crop((0, 0, width, height))


def icon(size: int) -> Image.Image:
    return render(SMALL.get(size, "app-icon.svg"), size, size)


def bare(size: int, dark: bool) -> Image.Image:
    """The symbol alone, for a dark or a light ground."""
    svg = f"symbol-{size}.svg" if size in BARE else "symbol.svg"
    return render(svg, size, size, ON_DARK if dark else None)


def ico(images: list[Image.Image], to: Path) -> None:
    images = sorted(images, key=lambda i: i.width, reverse=True)
    images[0].save(to, format="ICO", sizes=[i.size for i in images], append_images=images[1:])


def main() -> None:
    big = icon(1024)
    big.save(BRAND / "app-icon-1024.png", optimize=True)
    icon(512).save(BRAND / "app-icon-512.png", optimize=True)
    icon(128).save(BRAND / "app-icon-128.png", optimize=True)
    for agent in ("antigravity", "claude", "codex", "cursor"):
        shutil.copyfile(BRAND / "app-icon-1024.png", ROOT / f"plugins/{agent}/assets/icon.png")

    render("logo.svg", 1266, 352).save(BRAND / "logo.png", optimize=True)
    render("logo-dark.svg", 1266, 352).save(BRAND / "logo-dark.png", optimize=True)

    # places with one fixed icon: the Start menu, shortcuts, a pinned taskbar button, the installer
    ico([icon(s) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)], ROOT / "apps/desktop/icons/icon.ico")
    # places that follow the theme: open windows, and the Microsoft Store package
    with ThreadPoolExecutor(4) as pool:
        sizes = (16, 20, 24, 32, 40, 48, 64, 96, 256)
        dark = dict(zip(sizes, pool.map(lambda s: bare(s, True), sizes)))
        light = dict(zip(sizes, pool.map(lambda s: bare(s, False), sizes)))
    ico([i for s, i in dark.items() if s < 256], ROOT / "apps/desktop/icons/window-dark.ico")
    ico([i for s, i in light.items() if s < 256], ROOT / "apps/desktop/icons/window-light.ico")
    store = ROOT / "packaging/msix/icons"
    store.mkdir(exist_ok=True)
    for size in (16, 20, 24, 32, 40, 48, 64, 256):
        name = f"Square44x44Logo.targetsize-{size}"
        icon(size).save(store / f"{name}.png", optimize=True)
        dark[size].save(store / f"{name}_altform-unplated.png", optimize=True)
        light[size].save(store / f"{name}_altform-lightunplated.png", optimize=True)

    site = ROOT / "webapp/frontend/app"
    shutil.copyfile(BRAND / "favicon.svg", site / "icon.svg")
    ico([icon(s) for s in (16, 32, 48)], site / "favicon.ico")
    # iOS rounds the corners itself and shows transparent ones black
    apple = Image.new("RGBA", big.size, PORCELAIN)
    apple.alpha_composite(big)
    apple = apple.convert("RGB").resize((180, 180), Image.LANCZOS)
    apple.save(site / "apple-icon.png", optimize=True)
    print("done")


if __name__ == "__main__":
    main()
