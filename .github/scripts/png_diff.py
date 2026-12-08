#!/usr/bin/env python3
"""Per-pixel difference of two PNGs the capture wrote (8-bit RGBA, not interlaced): prints the summary as JSON."""
import json
import struct
import sys
import zlib


def read(path):
    data = open(path, "rb").read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", f"{path}: not a PNG"
    at, idat, header = 8, b"", None
    while at < len(data):
        n, kind = struct.unpack(">I4s", data[at : at + 8])
        body = data[at + 8 : at + 8 + n]
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat += body
        at += 12 + n
    w, h, depth, color, _, _, interlace = header
    assert (depth, color, interlace) == (8, 6, 0), f"{path}: not 8-bit RGBA without interlace"
    raw, stride, bpp = zlib.decompress(idat), w * 4, 4
    rows, prev = [], bytearray(stride)
    for y in range(h):
        base = y * (stride + 1)
        kind, line = raw[base], bytearray(raw[base + 1 : base + 1 + stride])
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b, c = prev[i], (prev[i - bpp] if i >= bpp else 0)
            if kind == 1:
                line[i] = (line[i] + a) & 255
            elif kind == 2:
                line[i] = (line[i] + b) & 255
            elif kind == 3:
                line[i] = (line[i] + ((a + b) >> 1)) & 255
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(line)
        prev = line
    return w, h, rows


def main(a, b):
    (w, h, ra), (w2, h2, rb) = read(a), read(b)
    assert (w, h) == (w2, h2), "the two captures differ in size"
    differing, worst, total = 0, 0, 0
    for y in range(h):
        for x in range(w):
            d = max(abs(ra[y][4 * x + k] - rb[y][4 * x + k]) for k in range(4))
            if d:
                differing += 1
                total += d
                worst = max(worst, d)
    print(
        json.dumps(
            {
                "size": [w, h],
                "pixels": w * h,
                "pixels_differing": differing,
                "fraction_differing": differing / (w * h),
                "worst_channel_difference": worst,
                "mean_channel_difference_where_differing": total / differing if differing else 0.0,
            },
            indent=2,
        )
    )


main(sys.argv[1], sys.argv[2])
