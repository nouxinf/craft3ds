"""Report size, brightness and a pixel hash for every framebuffer dump."""

import glob
import hashlib
import os
import struct

SD = os.path.join(os.environ["APPDATA"], "Azahar", "sdmc", "3ds", "craft3ds")
for path in sorted(glob.glob(os.path.join(SD, "*.raw"))):
    data = open(path, "rb").read()
    w, h = struct.unpack("<HH", data[:4])
    px = data[5:]
    sample = px[::97]
    nonblack = sum(1 for b in sample if b)
    bright = sum(sample) / max(1, len(sample))
    print(
        f"{os.path.basename(path):14s} {w}x{h} lit={nonblack:5d}/{len(sample)} "
        f"mean={bright:5.1f} {hashlib.md5(px).hexdigest()[:8]}"
    )
