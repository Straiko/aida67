#!/usr/bin/env python3
"""Slice assets/icon-master.png into Linux, Web, and Android launcher icons."""

from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
MASTER = ROOT / "assets" / "icon-master.png"

LINUX_TARGETS = [
    (ROOT / "assets" / "aida67-256.png", 256),
    (ROOT / "assets" / "aida67-512.png", 512),
]

WEB_TARGETS = [
    (ROOT / "docs" / "assets" / "icon-192.png", 192),
    (ROOT / "docs" / "assets" / "icon-512.png", 512),
    (ROOT / "docs" / "favicon.png", 64),
]

ANDROID_MIPMAPS = [
    ("mipmap-mdpi", 48),
    ("mipmap-hdpi", 72),
    ("mipmap-xhdpi", 96),
    ("mipmap-xxhdpi", 144),
    ("mipmap-xxxhdpi", 192),
]


def save_resized(img: Image.Image, dest: Path, size: int) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    resized = img.resize((size, size), Image.Resampling.LANCZOS)
    resized.save(dest, format="PNG", optimize=True)


def make_round(img: Image.Image, size: int) -> Image.Image:
    # Draw mask at 4x resolution for clean anti-aliased edges on Android launchers.
    scale = 4
    hi = size * scale
    mask = Image.new("L", (hi, hi), 0)
    draw = ImageDraw.Draw(mask)
    draw.ellipse((0, 0, hi - 1, hi - 1), fill=255)
    mask = mask.resize((size, size), Image.Resampling.LANCZOS)

    base = img.resize((size, size), Image.Resampling.LANCZOS).convert("RGBA")
    out = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    out.paste(base, (0, 0), mask)
    return out


def main() -> None:
    if not MASTER.exists():
        raise FileNotFoundError(f"Master icon not found: {MASTER}")

    src = Image.open(MASTER).convert("RGBA")
    w, h = src.size
    side = min(w, h)
    left = (w - side) // 2
    top = (h - side) // 2
    square = src.crop((left, top, left + side, top + side))

    for dest, size in LINUX_TARGETS + WEB_TARGETS:
        save_resized(square, dest, size)

    res_root = ROOT / "android" / "app" / "src" / "main" / "res"
    for folder, size in ANDROID_MIPMAPS:
        save_resized(square, res_root / folder / "ic_launcher.png", size)
        round_path = res_root / folder / "ic_launcher_round.png"
        round_path.parent.mkdir(parents=True, exist_ok=True)
        make_round(square, size).save(round_path, format="PNG", optimize=True)

    print("Generated all AIDA67 icon assets successfully.")


if __name__ == "__main__":
    main()
