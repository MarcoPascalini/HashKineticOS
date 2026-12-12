# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""Validate a QEMU P6 screenshot of the HKOS desktop: Kinetic Glass dock or full-width taskbar with its cyan Start orb.
The terminal is optional outside developer mode."""
import sys

def token(stream):
    value = bytearray()
    while True:
        c = stream.read(1)
        if not c:
            raise ValueError("truncated PPM header")
        if c == b'#' and not value:
            stream.readline(); continue
        if c.isspace():
            if value: return bytes(value)
            continue
        value.extend(c)

def check(path):
    with open(path, "rb") as s:
        if token(s) != b"P6": raise ValueError("expected binary PPM")
        w, h, m = int(token(s)), int(token(s)), int(token(s))
        data = s.read()
    if w < 640 or h < 480 or m != 255 or len(data) != w * h * 3:
        raise ValueError("unexpected screenshot format")
    px = lambda x, y: tuple(data[(y * w + x) * 3:(y * w + x) * 3 + 3])
    # The current renderer draws an inset glass bar and a cyan Start orb.
    # Match the ring in four independent sectors, not the wallpaper at h-4.
    def cyan(x, y):
        r, g, b = px(x, y)
        return r < 65 and g > 125 and b > 155 and g > r + 75 and b > r + 90

    def ring(cx, cy, radius):
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            hits = 0
            for tangent in range(-4, 5):
                if any(cyan(cx + dx * d - dy * tangent,
                            cy + dy * d + dx * tangent)
                       for d in range(radius - 3, radius + 1)):
                    hits += 1
            if hits < 4:
                return False
        return True

    # Full bar: Start rectangle (16, h-66, 56, 56).
    # Dock: first item width 44, height 40, centered at h-32.
    # Its horizontal position varies with open windows and available width.
    full = ring(44, h - 38, 28)
    dock = any(ring(x, h - 32, 20) for x in range(32, w // 2))
    if not (full or dock):
        raise ValueError("Kinetic Glass Start orb not found in taskbar region")
    # Require the separate top-left desktop branding ring as well, so a
    # lone cyan control on a login/boot screen cannot satisfy the check.
    if not ring(44, 42, 30):
        raise ValueError("desktop branding ring not found")
    print(f"PASS: desktop screenshot {w}x{h}")

if __name__ == "__main__":
    check(sys.argv[1])
