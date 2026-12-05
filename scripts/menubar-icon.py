"""Draws the macOS menu bar icon: the app icon's waveform and marker, reduced to fit 18 pt.

The app icon (resources/playhead.icon) has ten bars either side of the marker. At menu bar size
that is too fine to read, so each side keeps five bars with the same rise, peak and fall. The
image is a template: one colour on transparent, which macOS tints for light and dark menu bars.

Writes native/app/assets/images/menubar-icon.tiff with a 1x and a 2x representation.
Run: python3 scripts/menubar-icon.py (needs Pillow and macOS's tiffutil).
"""

import pathlib
import subprocess
import tempfile

from PIL import Image, ImageDraw

# Bar heights from the marker outwards, as a share of the tallest; the app icon's shape.
BARS = [0.22, 0.60, 1.0, 0.56, 0.20]
WIDTH_PT, HEIGHT_PT = 24, 18
SUPERSAMPLE = 8

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "native/app/assets/images/menubar-icon.tiff"


def draw(scale: int) -> Image.Image:
    unit = scale * SUPERSAMPLE  # pixels per point while drawing
    width, height = WIDTH_PT * unit, HEIGHT_PT * unit
    image = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    pen = ImageDraw.Draw(image)
    ink = (0, 0, 0, 255)
    middle_x, middle_y = width / 2, height / 2

    bar, gap = 1.0 * unit, 1.0 * unit
    tallest = 11.0 * unit
    first = 1.0 * unit + 1.5 * unit  # half the marker's width plus the space beside it
    for side in (-1, 1):
        for index, share in enumerate(BARS):
            offset = first + index * (bar + gap)
            left = middle_x + offset if side > 0 else middle_x - offset - bar
            half = max(tallest * share, bar) / 2
            pen.rounded_rectangle(
                (left, middle_y - half, left + bar, middle_y + half), radius=bar / 2, fill=ink
            )

    # The marker: a line the height of the icon with a dot at each end.
    line = 1.0 * unit
    dot = 3.2 * unit
    top, bottom = 0.6 * unit + dot / 2, height - 0.6 * unit - dot / 2
    pen.rectangle((middle_x - line / 2, top, middle_x + line / 2, bottom), fill=ink)
    for y in (top, bottom):
        pen.ellipse((middle_x - dot / 2, y - dot / 2, middle_x + dot / 2, y + dot / 2), fill=ink)

    return image.resize((WIDTH_PT * scale, HEIGHT_PT * scale), Image.LANCZOS)


def main() -> None:
    with tempfile.TemporaryDirectory() as folder:
        one = pathlib.Path(folder, "menubar-icon.png")
        two = pathlib.Path(folder, "menubar-icon@2x.png")
        draw(1).save(one)
        draw(2).save(two)
        subprocess.run(
            ["tiffutil", "-cathidpicheck", str(one), str(two), "-out", str(OUT)], check=True
        )
    print(f"wrote {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
