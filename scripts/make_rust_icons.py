"""Build the Rust app's icons from the full-bleed icon.png at the repo root.

    uv run --no-project --with pillow python scripts/make_rust_icons.py

Writes:
  rust/crates/sarphat-app/assets/icon.png        512², full bleed (About sheet)
  rust/crates/sarphat-app/assets/icon-macos.png  512², Apple icon-grid padding (Dock, dev runs)
  rust/packaging/icon.png                        512², full bleed (Linux)
  rust/packaging/icon.ico                        16–256, full bleed (Windows)
  rust/packaging/icon.icns                       16–1024, Apple icon-grid padding (macOS bundle)

macOS icons sit on Apple's grid: an 824² tile centred on a 1024² canvas (100 px
margin) with a soft drop shadow, so the icon matches the size of system icons
in the Dock and Finder instead of looking oversized.
"""

import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "icon.png"
ASSETS = ROOT / "rust" / "crates" / "sarphat-app" / "assets"
PACK = ROOT / "rust" / "packaging"

CANVAS = 1024
TILE = 824  # Apple macOS icon grid
SHADOW_BLUR = 14
SHADOW_DY = 10
SHADOW_ALPHA = 0.32


def macos_padded(src: Image.Image) -> Image.Image:
    tile = src.resize((TILE, TILE), Image.LANCZOS)
    off = (CANVAS - TILE) // 2
    # Shadow from the tile's own alpha, so it follows the rounded corners.
    alpha = tile.getchannel("A").point(lambda a: int(a * SHADOW_ALPHA))
    shadow = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    black = Image.new("RGBA", tile.size, (0, 0, 0, 255))
    shadow.paste(black, (off, off + SHADOW_DY), alpha)
    shadow = shadow.filter(ImageFilter.GaussianBlur(SHADOW_BLUR))
    out = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    out.alpha_composite(shadow)
    out.alpha_composite(tile, (off, off))
    return out


def write_icns(img: Image.Image, dest: Path) -> None:
    with tempfile.TemporaryDirectory() as tmp:
        iconset = Path(tmp) / "icon.iconset"
        iconset.mkdir()
        for pt in (16, 32, 128, 256, 512):
            for scale in (1, 2):
                px = pt * scale
                name = f"icon_{pt}x{pt}{'@2x' if scale == 2 else ''}.png"
                img.resize((px, px), Image.LANCZOS).save(iconset / name)
        if shutil.which("iconutil"):
            subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(dest)], check=True)
        else:  # not on macOS: Pillow's writer is good enough
            img.save(dest, format="ICNS")


def main() -> int:
    src = Image.open(SRC).convert("RGBA")
    if src.size != (CANVAS, CANVAS):
        src = src.resize((CANVAS, CANVAS), Image.LANCZOS)
    mac = macos_padded(src)

    small = src.resize((512, 512), Image.LANCZOS)
    small.save(ASSETS / "icon.png", optimize=True)
    small.save(PACK / "icon.png", optimize=True)
    mac.resize((512, 512), Image.LANCZOS).save(ASSETS / "icon-macos.png", optimize=True)
    src.save(PACK / "icon.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
    write_icns(mac, PACK / "icon.icns")
    for p in ("icon.png", "icon-macos.png"):
        print(ASSETS / p)
    for p in ("icon.png", "icon.ico", "icon.icns"):
        print(PACK / p)
    return 0


if __name__ == "__main__":
    sys.exit(main())
