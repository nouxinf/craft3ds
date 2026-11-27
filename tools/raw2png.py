"""Convert a framebuffer dump written by craft3ds (`capture.txt`) into a PNG.

The dump is `u16 width, u16 height, u8 format, pixels` in the LCD's native
24-bit BGR order, stored rotated the way the GPU writes it. Turning it 90
degrees counter-clockwise reproduces exactly what the panel shows; this mapping
was pinned by capturing the emulator window (tools/winshot.ps1) and comparing
the two, after a plain transpose had looked plausible while the screen was
mirrored.

usage: raw2png.py <in.raw> <out.png> [transpose|rotation-degrees]
"""

import struct
import sys

from PIL import Image


def main():
    if len(sys.argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    src, dst = sys.argv[1], sys.argv[2]
    rot = sys.argv[3] if len(sys.argv) > 3 else "transpose"
    data = open(src, "rb").read()
    if len(data) < 5:
        print(f"{src}: truncated", file=sys.stderr)
        return 1
    w, h, fmt = struct.unpack("<HHB", data[:5])
    if fmt != 1:
        print(f"{src}: unexpected LCD format {fmt} (want BGR8)", file=sys.stderr)
        return 1
    pixels = data[5 : 5 + w * h * 3]
    if len(pixels) != w * h * 3:
        print(f"{src}: {len(pixels)} pixel bytes, want {w * h * 3}", file=sys.stderr)
        return 1
    img = Image.frombytes("RGB", (w, h), pixels, "raw", "BGR")
    if rot in ("t", "transpose"):
        img = img.transpose(Image.Transpose.ROTATE_90)
    elif int(rot) % 360:
        img = img.rotate(int(rot), expand=True)
    img.save(dst)
    print(f"{src}: {w}x{h} -> {img.size} {dst}")
    return 0


sys.exit(main())
