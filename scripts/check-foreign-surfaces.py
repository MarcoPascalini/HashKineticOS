"""Validate actual client pixels, placement and teardown in the QEMU fixture."""
from pathlib import Path


def load(name):
    with Path(f'build/compat-e2e-{name}.ppm').open('rb') as f:
        if f.readline().strip() != b'P6':
            raise ValueError('Expected QEMU P6')
        w, h = map(int, f.readline().split())
        if f.readline().strip() != b'255':
            raise ValueError('Expected 8 bit components')
        data = f.read()
    if len(data) != 3*w*h:
        raise ValueError('Incomplete frame')
    return w, h, data


def matches(frame, x, y, w, h, rgb):
    stride, height, data = frame
    if not (0 <= x <= stride-w and 0 <= y <= height-h):
        raise ValueError('Off-screen client area')
    color = bytes.fromhex(rgb)
    return sum(data[3*(j*stride+x):3*(j*stride+x+w)].count(color) for j in range(y,y+h))


win = load('before-escape')
linux = load('active')
for frame, expected in [(win, True), (linux, False)]:
    blue = matches(frame,162,216,420,200,'164f9f')
    if (expected and blue < 72000) or (not expected and blue > 100):
        raise ValueError(f'PE32 placement or cleanup failed, blue pixels={blue}')
    print(f'PE32 visible={expected}, blue pixels={blue}')
for y in (252,290):
    if matches(win,190,y,160,20,'ffffff') < 300:
        raise ValueError('Missing GDI text background')
w,h,_ = linux
for color in ('143053','29b9c9'):
    count=matches(linux,w//2-160,h//2-140,320,280,color)
    if count < 26000:
        raise ValueError(f'Wayland checkerboard color {color} count={count}')
    print(f'Wayland {color} pixels={count}')
print('PASS PE32 client placement, paint, dismissal and Wayland presentation')

