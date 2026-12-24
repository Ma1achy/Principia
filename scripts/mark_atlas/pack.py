"""Packs the frames of `frames.mjs` into an atlas: `python3 pack.py <light|dark> <frames dir> <out png> [favicon]`.

The frames are averaged down to FRAME pixels a side, laid out COLUMNS wide in time order, and stored as a palette PNG.
The app's loading mark is composited on the theme's plate colour (the brand's near-black for dark, its paper for light)
and drawn by `crates/gui/src/loading.rs`; the favicon keeps its transparent background, from frames drawn at stroke
weight 1.6, and is drawn by `brand/code/web/favicon-animated.js`. Each reads FRAME and COLUMNS from its own constants:
change them together.
"""
import sys
from pathlib import Path

from PIL import Image

COLUMNS = 20
PLATE = {"dark": (13, 12, 11), "light": (239, 233, 220)}

variant, frames_dir, out = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
favicon = sys.argv[4:] == ["favicon"]
FRAME = 64 if favicon else 96
PALETTE = 256 if favicon else 96
files = sorted(frames_dir.glob("*.png"))
rows = -(-len(files) // COLUMNS)
ground = (0, 0, 0, 0) if favicon else PLATE[variant] + (255,)
atlas = Image.new("RGBA", (FRAME * COLUMNS, FRAME * rows), ground)
for i, path in enumerate(files):
    frame = Image.open(path).convert("RGBA")
    plate = Image.new("RGBA", frame.size, ground)
    plate.alpha_composite(frame)
    small = (plate if favicon else plate.convert("RGB")).resize((FRAME, FRAME), Image.LANCZOS)
    atlas.paste(small, ((i % COLUMNS) * FRAME, (i // COLUMNS) * FRAME))
if favicon:
    atlas = atlas.quantize(PALETTE, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE)
else:
    atlas = atlas.convert("RGB").quantize(PALETTE, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
atlas.save(out, optimize=True)
print(f"{out}: {len(files)} frames, {atlas.size[0]} x {atlas.size[1]}, {out.stat().st_size} bytes")
