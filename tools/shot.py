"""Wait for the emulator's framebuffer dumps and convert them for viewing.

The game writes top60.raw / bot60.raw into its save directory once per run.
The LCD framebuffer is stored rotated with row 0 at the panel's bottom edge,
so transposing it is exactly the picture the player sees.
"""

import os
import subprocess
import sys
import time

D = os.path.join(os.environ["APPDATA"], "Azahar", "sdmc", "3ds", "craft3ds")
NAMES = ("top", "bot")


def wait(timeout=120.0):
    deadline = time.time() + timeout
    while time.time() < deadline:
        have = [n for n in NAMES if os.path.exists(os.path.join(D, n + "60.raw"))]
        if len(have) == len(NAMES):
            sizes = [os.path.getsize(os.path.join(D, n + "60.raw")) for n in NAMES]
            time.sleep(1.0)
            again = [os.path.getsize(os.path.join(D, n + "60.raw")) for n in NAMES]
            if sizes == again and all(s > 1000 for s in again):
                return True
        time.sleep(0.5)
    return False


def main():
    if not wait():
        print("no dumps appeared")
        return 1
    for n in NAMES:
        src = os.path.join(D, n + "60.raw")
        dst = f"shot_{n}.png"
        r = subprocess.run(
            [sys.executable, "tools/raw2png.py", src, dst, "transpose"],
            capture_output=True,
            text=True,
        )
        print(r.stdout.strip() or r.stderr.strip())
    return 0


if __name__ == "__main__":
    sys.exit(main())
