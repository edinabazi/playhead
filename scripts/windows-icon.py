#!/usr/bin/env python3
"""Builds resources/playhead.ico from resources/playhead-icon.png (needs Pillow).

The PNG has the margin macOS icons keep around their shape. Windows icons fill their square, so
with that margin Playhead looked smaller than its neighbours on the taskbar and desktop (#122).
"""

from pathlib import Path

from PIL import Image

RESOURCES = Path(__file__).resolve().parent.parent / "resources"
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]

icon = Image.open(RESOURCES / "playhead-icon.png").convert("RGBA")
icon = icon.crop(icon.getchannel("A").getbbox())
frames = [icon.resize((size, size), Image.LANCZOS) for size in SIZES]
frames[-1].save(
    RESOURCES / "playhead.ico",
    sizes=[(size, size) for size in SIZES],
    append_images=frames[:-1],
)
