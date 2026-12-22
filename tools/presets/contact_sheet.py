#!/usr/bin/env python3
"""Build contact sheets of every animation preset from the thumbnails the preset tool renders.

    cargo run -p effectcraft-script --example regen_presets -- thumbs --big-dir /tmp/presets-big
    python3 tools/presets/contact_sheet.py /tmp/presets-big OUT_DIR

Writes OUT_DIR/contact-sheet-all.png (every preset, grouped by category) and one
contact-sheet-<category>.png per category. Each cell shows the preset's sample frame and name.
"""
import json
import os
import sys

from PIL import Image, ImageDraw, ImageFont

COLS = 8
THUMB = 210  # longest side of a sample inside its cell
CELL_W, CELL_H = 224, 262
HEAD = 44
BG = (14, 16, 24)
FG = (236, 238, 245)
DIM = (150, 156, 175)


def font(size, bold=False):
    names = ["DejaVuSans-Bold.ttf" if bold else "DejaVuSans.ttf", "LiberationSans-Bold.ttf" if bold else "LiberationSans-Regular.ttf"]
    for n in names:
        for d in ("/usr/share/fonts/truetype/dejavu", "/usr/share/fonts/truetype/liberation"):
            p = os.path.join(d, n)
            if os.path.exists(p):
                return ImageFont.truetype(p, size)
    return ImageFont.load_default()


def fit(text, f, draw, width):
    if draw.textlength(text, font=f) <= width:
        return text
    while text and draw.textlength(text + "...", font=f) > width:
        text = text[:-1]
    return text + "..."


def category_sheet(big_dir, items, title):
    rows = (len(items) + COLS - 1) // COLS
    img = Image.new("RGB", (COLS * CELL_W, HEAD + rows * CELL_H), BG)
    d = ImageDraw.Draw(img)
    d.text((14, 10), f"{title} ({len(items)})", font=font(22, True), fill=FG)
    small = font(13)
    for i, (n, it) in enumerate(items):
        cx, cy = (i % COLS) * CELL_W, HEAD + (i // COLS) * CELL_H
        path = os.path.join(big_dir, f"{n:03d}_{it['id']}.png")
        try:
            im = Image.open(path).convert("RGB")
            im.thumbnail((THUMB, THUMB), Image.LANCZOS)
            img.paste(im, (cx + (CELL_W - im.width) // 2, cy + 6 + (THUMB - im.height) // 2))
        except OSError:
            d.text((cx + 12, cy + 100), "no image", font=small, fill=DIM)
        d.text((cx + 8, cy + THUMB + 14), fit(it["name"], small, d, CELL_W - 16), font=small, fill=FG)
    return img


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    big_dir, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    index = json.load(open(os.path.join(big_dir, "index.json")))
    groups = {}
    for n, it in enumerate(index):
        groups.setdefault(it["category"], []).append((n, it))
    sheets = []
    for cat, items in groups.items():
        sheet = category_sheet(big_dir, items, cat)
        sheet.save(os.path.join(out, "contact-sheet-" + cat.lower().replace(" ", "-").replace("&", "and") + ".png"), optimize=True)
        sheets.append(sheet)
    total = Image.new("RGB", (COLS * CELL_W, sum(s.height for s in sheets)), BG)
    y = 0
    for s in sheets:
        total.paste(s, (0, y))
        y += s.height
    total.save(os.path.join(out, "contact-sheet-all.png"), optimize=True)
    print(f"{len(index)} presets in {len(groups)} categories -> {out}")


if __name__ == "__main__":
    main()
