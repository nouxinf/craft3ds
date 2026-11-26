"""Capture the Azahar window and split it into the two 3DS screens.

The emulator's window layout changes with its size, so instead of assuming a
geometry this finds each screen by the bounding box of its dominant colour: the
top screen is mostly sky and the bottom screen is mostly its own flat backdrop.
Prints the detected rectangles so a bad capture is obvious.
"""
import ctypes
import ctypes.wintypes as wt
import sys

from PIL import Image, ImageGrab

user32 = ctypes.windll.user32


def azahar_window():
    found = []

    @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def visit(hwnd, _):
        if not user32.IsWindowVisible(hwnd):
            return True
        n = user32.GetWindowTextLengthW(hwnd)
        if n <= 0:
            return True
        buf = ctypes.create_unicode_buffer(n + 1)
        user32.GetWindowTextW(hwnd, buf, n + 1)
        if buf.value.startswith("Azahar"):
            found.append((hwnd, buf.value))
        return True

    user32.EnumWindows(visit, 0)
    return found[0] if found else (None, None)


def screen_rect(img, rgb, tol=2):
    w, h = img.size
    px = img.load()
    x0, y0, x1, y1 = w, h, -1, -1
    for y in range(h):
        for x in range(w):
            r, g, b = px[x, y][:3]
            if abs(r - rgb[0]) <= tol and abs(g - rgb[1]) <= tol and abs(b - rgb[2]) <= tol:
                if x < x0:
                    x0 = x
                if x > x1:
                    x1 = x
                if y < y0:
                    y0 = y
                if y > y1:
                    y1 = y
    if x1 < 0:
        return None
    return (x0, y0, x1 + 1, y1 + 1)


def main():
    hwnd, title = azahar_window()
    if hwnd is None:
        print("azahar window not found", file=sys.stderr)
        return 1
    rect = wt.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    box = (rect.left, rect.top, rect.right, rect.bottom)
    img = ImageGrab.grab(bbox=box, all_screens=True)
    img.save("cap.png")
    print(f"{title!r} {img.size}")

    # Dominant colour overall, then the dominant colour in the lower half.
    top_rgb = img.getpixel((img.width // 2, img.height // 4))[:3]
    lower = img.crop((0, img.height // 2, img.width, img.height))
    counts = {}
    for y in range(0, lower.height, 3):
        for x in range(0, lower.width, 3):
            c = lower.getpixel((x, y))[:3]
            counts[c] = counts.get(c, 0) + 1
    bottom_rgb = max(counts.items(), key=lambda kv: kv[1])[0]

    for name, rgb in (("top", top_rgb), ("bottom", bottom_rgb)):
        r = screen_rect(img, rgb)
        print(f"{name}: colour={rgb} rect={r}")
        if r is None or r[2] - r[0] < 100 or r[3] - r[1] < 60:
            continue
        crop = img.crop(r)
        # Normalise to the real screen size so the result can be compared
        # against layout coordinates directly.
        size = (400, 240) if name == "top" else (320, 240)
        crop.resize(size, Image.NEAREST).save(f"{name}.png")
    return 0


sys.exit(main())
