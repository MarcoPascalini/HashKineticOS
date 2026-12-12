# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""Render HKOS boot branding to kernel/assets/brand.bin (deterministic).
Logo: original geometric artwork (hexagon + HK monogram + kinetic arc), drawn here.
Byline: "by Marco Pascalini" in Dancing Script (SIL OFL 1.1, see OFL-DancingScript.txt).
Format: b"HKBR" | u16 logo_w | u16 logo_h | logo RGBA-premul? no: 4 bytes/px ARGB | u16 by_w | u16 by_h | by alpha bytes.
"""
import math, struct, pathlib
from PIL import Image, ImageDraw, ImageFont
here = pathlib.Path(__file__).parent; out = here.parent.parent / "kernel" / "assets" / "brand.bin"
S = 4; L = 192
img = Image.new("RGBA", (L * S, L * S), (0, 0, 0, 0)); d = ImageDraw.Draw(img)
c = L * S / 2; R = L * S * 0.46
def hexagon(rad): return [(c + rad * math.cos(math.radians(60 * i - 90)), c + rad * math.sin(math.radians(60 * i - 90))) for i in range(6)]
d.polygon(hexagon(R), fill=(94, 216, 230, 255))          # outer ring
d.polygon(hexagon(R - 11 * S), fill=(20, 40, 52, 255))   # inner field
u = L * S / 192
def r(x0, y0, x1, y1, col): d.rectangle([x0 * u, y0 * u, x1 * u, y1 * u], fill=col)
def poly(pts, col): d.polygon([(x * u, y * u) for x, y in pts], fill=col)
W = (240, 243, 244, 255); A = (115, 224, 166, 255)
r(40, 60, 57, 132, W); r(57, 88, 83, 103, W); r(83, 60, 100, 132, W)            # H
r(110, 60, 127, 132, A)                                                          # K stem
poly([(127, 100), (152, 60), (172, 60), (127, 116)], A)                          # K upper arm
poly([(133, 92), (172, 132), (152, 132), (127, 106)], A)                         # K lower arm
d.arc([44 * u, 112 * u, 148 * u, 160 * u], 25, 155, fill=(94, 216, 230, 255), width=int(5 * u))  # kinetic arc
logo = img.resize((L, L), Image.LANCZOS)
font = ImageFont.truetype(str(here / "DancingScript-wght.ttf"), 56 * S)
try: font.set_variation_by_axes([600])
except Exception: pass
text = "by Marco Pascalini"
bb = font.getbbox(text); tw, th = bb[2] - bb[0] + 8 * S, bb[3] - bb[1] + 8 * S
t = Image.new("L", (tw, th), 0); ImageDraw.Draw(t).text((4 * S - bb[0], 4 * S - bb[1]), text, font=font, fill=255)
by = t.resize((tw // S, th // S), Image.LANCZOS)
b = bytearray(b"HKBR") + struct.pack("<HH", L, L)
for (R_, G, B, A_) in logo.get_flattened_data(): b += bytes((B, G, R_, A_))
b += struct.pack("<HH", *by.size) + bytes(by.get_flattened_data())
out.write_bytes(b); logo.save("/tmp/logo.png"); by.save("/tmp/byline.png")
print(out, len(b), by.size)
