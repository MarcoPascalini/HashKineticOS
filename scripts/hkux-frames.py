"""Check the QEMU 1280x800 default layout with the Python standard library."""
from pathlib import Path
import sys


def frame(prefix, name):
    with Path(f'{prefix}-{name}.ppm').open('rb') as f:
        if [f.readline().strip() for _ in range(3)] != [b'P6', b'1280 800', b'255']:
            raise ValueError(f'{name}: unsupported fixture resolution or PPM header')
        pixels = f.read()
    if len(pixels) != 1280 * 800 * 3:
        raise ValueError(f'{name}: truncated screenshot')
    return pixels


def count(pixels, box, color):
    x, y, w, h = box
    rgb = bytes.fromhex(color)
    return sum(pixels[(1280*j+x)*3:(1280*j+x+w)*3].count(rgb)
               for j in range(y, y+h))


def verify(prefix):
    def check(name, box, color, minimum, maximum=None):
        value = count(frame(prefix, name), box, color)
        if value < minimum or (maximum is not None and value > maximum):
            raise ValueError(f'{name}: unexpected {color} count {value} in {box}')
        print(f'PASS {name} {box} {color} pixels={value}')

    files = (212, 410, 2, 40)
    documents = (212, 486, 2, 40)
    for name, active, inactive in [('menu', files, documents), ('focus', documents, files)]:
        check(name, active, 'f1f5f9', 60)
        check(name, inactive, 'f1f5f9', 0, 5)
    for name, color in [('daylight', 'ffffff'), ('contrast', '111827'), ('back', 'ffffff')]:
        check(name, (100, 450, 60, 12), color, 650)
    check('selected', (412, 410, 2, 40), '0f172a', 60)
    for name in ['settings', 'reopened', 'closed']:
        check(name, (450, 90, 200, 36), 'ffffff', 5500)
    # Each Daylight text-size button must have dark ink inside its border.
    settings = frame(prefix, 'settings')
    for center in (230, 368, 506, 644):
        ink = sum(max(settings[i:i+3]) < 100
                  for y in range(294, 310)
                  for x in range(center-32, center+32)
                  for i in [3*(y*1280+x)])
        if ink < 20:
            raise ValueError(f'No readable label at x={center}')
        print(f'PASS scale label x={center} dark pixels={ink}')
    # The gold Files tile reappears above Settings, then disappears on Escape.
    for name in ['settings', 'closed']:
        check(name, (244, 400, 36, 34), 'eabd5f', 0, 10)
    check('reopened', (244, 400, 36, 34), 'eabd5f', 200)


if __name__ == '__main__':
    verify(sys.argv[1])

