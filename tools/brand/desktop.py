# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""Render Kinetic Glass desktop assets (deterministic from inputs):
- kernel/assets/wallpaper.qoi : "Aurora Ring" wallpaper (original, generated for HKOS), 1600x900 QOI.
- kernel/assets/logo.bin      : HKOS "H" mark, b"HKLG" | u16 w | u16 h | BGRA bytes (straight alpha).
Usage: python3 desktop.py <wallpaper.png>
"""
import sys, struct, pathlib
from PIL import Image, ImageDraw, ImageFilter
root = pathlib.Path(__file__).resolve().parents[2]; assets = root / "kernel" / "assets"

def qoi(img):
    w, h = img.size; px = img.convert("RGB").tobytes()
    out = bytearray(b"qoif" + struct.pack(">II", w, h) + bytes([3, 0]))
    idx = [(0, 0, 0, 0)] * 64; prev = (0, 0, 0, 255); run = 0; n = w * h
    for i in range(n):
        p = (px[3*i], px[3*i+1], px[3*i+2], 255)
        if p == prev:
            run += 1
            if run == 62 or i == n - 1: out.append(0xC0 | (run - 1)); run = 0
            continue
        if run: out.append(0xC0 | (run - 1)); run = 0
        hsh = (p[0] * 3 + p[1] * 5 + p[2] * 7 + p[3] * 11) % 64
        if idx[hsh] == p: out.append(hsh)
        else:
            idx[hsh] = p
            dr, dg, db = (p[0] - prev[0] + 128) % 256 - 128, (p[1] - prev[1] + 128) % 256 - 128, (p[2] - prev[2] + 128) % 256 - 128
            if -2 <= dr <= 1 and -2 <= dg <= 1 and -2 <= db <= 1: out.append(0x40 | (dr + 2) << 4 | (dg + 2) << 2 | (db + 2))
            elif -32 <= dg <= 31 and -8 <= dr - dg <= 7 and -8 <= db - dg <= 7: out += bytes([0x80 | (dg + 32), (dr - dg + 8) << 4 | (db - dg + 8)])
            else: out += bytes([0xFE, p[0], p[1], p[2]])
        prev = p
    return bytes(out + b"\x00" * 7 + b"\x01")

wall = Image.open(sys.argv[1]).convert("RGB").resize((1600, 900), Image.LANCZOS)
(assets / "wallpaper.qoi").write_bytes(qoi(wall))

# H mark: two slanted pillars + offset crossbar, cyan -> blue -> violet gradient, top sheen.
S = 4; L = 256 * S
mask = Image.new("L", (L, L), 0); d = ImageDraw.Draw(mask)
u = L / 256
def poly(pts): d.polygon([(x * u, y * u) for x, y in pts], fill=255)
poly([(52, 40), (104, 24), (104, 232), (52, 216)])          # left pillar (raised, slanted top)
poly([(152, 24), (204, 40), (204, 216), (152, 232)])        # right pillar
poly([(104, 104), (152, 92), (152, 148), (104, 160)])       # crossbar with kinetic tilt
grad = Image.new("RGBA", (L, L))
gp = grad.load()
for y in range(L):
    for x in range(L):
        t = (x * 0.75 + y * 0.25) / L
        a = (34, 225, 240); b = (59, 130, 246); c = (168, 85, 247)
        if t < 0.5: k = t / 0.5; col = tuple(int(a[i] + (b[i] - a[i]) * k) for i in range(3))
        else: k = (t - 0.5) / 0.5; col = tuple(int(b[i] + (c[i] - b[i]) * k) for i in range(3))
        gp[x, y] = col + (255,)
sheen = Image.new("L", (L, L), 0); ImageDraw.Draw(sheen).rectangle([0, 0, L, int(L * 0.42)], fill=70)
white = Image.new("RGBA", (L, L), (255, 255, 255, 255))
grad = Image.composite(white, grad, sheen)
grad.putalpha(mask)
glow = Image.new("RGBA", (L, L), (34, 211, 238, 0)); glow.putalpha(mask.filter(ImageFilter.GaussianBlur(10 * S)).point(lambda v: v * 0.55))
logo = Image.alpha_composite(glow, grad).resize((256, 256), Image.LANCZOS)
b = bytearray(b"HKLG") + struct.pack("<HH", 256, 256)
for (r, g, bl, a) in logo.getdata(): b += bytes((bl, g, r, a))
(assets / "logo.bin").write_bytes(b); logo.save("/tmp/hk_logo.png")
print("ok", (assets / "wallpaper.qoi").stat().st_size, len(b))
