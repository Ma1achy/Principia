"""Packs the frames of `frames.mjs` into the loading mark's atlas: `python3 pack.py <light|dark> <frames dir> <out png>`.

The frames are composited on the theme's plate colour (the brand's near-black for dark, its paper for light), averaged
down to FRAME pixels a side, laid out COLUMNS wide in time order, and stored as a palette PNG. The atlas is drawn by
`crates/gui/src/loading.rs`, which reads FRAME and COLUMNS from its own constants: change them together.
"""
import sys
from pathlib import Path

from PIL import Image

FRAME = 96
COLUMNS = 20
PALETTE = 96
PLATE = {"dark": (13, 12, 11), "light": (239, 233, 220)}

variant, frames_dir, out = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
files = sorted(frames_dir.glob("*.png"))
rows = -(-len(files) // COLUMNS)
atlas = Image.new("RGB", (FRAME * COLUMNS, FRAME * rows), PLATE[variant])
for i, path in enumerate(files):
    frame = Image.open(path).convert("RGBA")
    plate = Image.new("RGBA", frame.size, PLATE[variant] + (255,))
    plate.alpha_composite(frame)
    small = plate.convert("RGB").resize((FRAME, FRAME), Image.LANCZOS)
    atlas.paste(small, ((i % COLUMNS) * FRAME, (i // COLUMNS) * FRAME))
atlas.quantize(PALETTE, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE).save(out, optimize=True)
print(f"{out}: {len(files)} frames, {atlas.size[0]} x {atlas.size[1]}, {out.stat().st_size} bytes")
