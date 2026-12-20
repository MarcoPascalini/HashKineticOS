"""HKUX-01-10 UI component QA & visual regression harness.

Validates QEMU P6 PPM captures (multi-resolution), exports PNGs, computes WCAG 2.1
contrast ratios, checks focus rings, label gutters, and layout overlap/overflow,
and writes a structured JSON diagnostics report even on failure.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import sys

try:
    from PIL import Image
except ImportError:  # pragma: no cover - optional fallback
    Image = None

TASKBAR_H = 72
SUPPORTED_RESOLUTIONS = (
    (800, 600),
    (1024, 768),
    (1280, 800),
    (1360, 768),
    (1366, 768),
    (1368, 768),
    (1920, 1080),
    (3840, 2160),
)
FRAME_NAMES = (
    'login', 'desktop', 'menu', 'focus', 'daylight', 'contrast',
    'back', 'selected', 'settings', 'reopened', 'closed',
)


class Frame:
    """Loaded RGB24 framebuffer image (P6 PPM or PNG)."""

    def __init__(self, name: str, width: int, height: int, pixels: bytes):
        if width < 640 or height < 480 or len(pixels) != width * height * 3:
            raise ValueError(f'{name}: invalid image geometry {width}x{height} ({len(pixels)} bytes)')
        self.name = name
        self.width = width
        self.height = height
        self.pixels = pixels

    @classmethod
    def load_ppm(cls, path: Path, name: str | None = None) -> 'Frame':
        label = name or path.stem
        with path.open('rb') as stream:
            tokens: list[bytes] = []
            while len(tokens) < 4:
                tok = bytearray()
                while True:
                    c = stream.read(1)
                    if not c:
                        raise ValueError(f'{label}: truncated PPM header')
                    if c == b'#' and not tok:
                        stream.readline()
                        continue
                    if c.isspace():
                        if tok:
                            tokens.append(bytes(tok))
                            break
                        continue
                    tok.extend(c)
            if tokens[0] != b'P6' or int(tokens[3]) != 255:
                raise ValueError(f'{label}: unsupported PPM header {tokens}')
            w, h = int(tokens[1]), int(tokens[2])
            pixels = stream.read()
        if len(pixels) != w * h * 3:
            raise ValueError(f'{label}: truncated screenshot ({len(pixels)} != {w * h * 3})')
        return cls(label, w, h, pixels)

    def rgb_at(self, x: int, y: int) -> tuple[int, int, int]:
        i = (y * self.width + x) * 3
        return (self.pixels[i], self.pixels[i + 1], self.pixels[i + 2])

    def count_hex(self, box: tuple[int, int, int, int], hex_color: str) -> int:
        x, y, w, h = self.clamp_box(box)
        rgb = bytes.fromhex(hex_color)
        total = 0
        for row in range(y, y + h):
            start = (row * self.width + x) * 3
            row_bytes = self.pixels[start:start + w * 3]
            for off in range(0, len(row_bytes), 3):
                if row_bytes[off:off + 3] == rgb:
                    total += 1
        return total

    def sample_box(self, box: tuple[int, int, int, int], step: int = 1) -> list[tuple[int, int, int]]:
        x, y, w, h = self.clamp_box(box)
        out: list[tuple[int, int, int]] = []
        for row in range(y, y + h, step):
            base = row * self.width
            for col in range(x, x + w, step):
                i = (base + col) * 3
                out.append((self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]))
        return out

    def clamp_box(self, box: tuple[int, int, int, int]) -> tuple[int, int, int, int]:
        x, y, w, h = box
        x0 = max(0, min(self.width, x))
        y0 = max(0, min(self.height, y))
        x1 = max(x0, min(self.width, x + w))
        y1 = max(y0, min(self.height, y + h))
        return (x0, y0, x1 - x0, y1 - y0)

    def save_png(self, out_path: Path) -> dict:
        if Image is None:
            raise RuntimeError('Pillow (PIL) is required for PNG export')
        out_path.parent.mkdir(parents=True, exist_ok=True)
        img = Image.frombytes('RGB', (self.width, self.height), self.pixels)
        img.save(out_path, format='PNG', optimize=True)
        raw = out_path.read_bytes()
        return {
            'file': str(out_path),
            'width': self.width,
            'height': self.height,
            'bytes': len(raw),
            'sha256': hashlib.sha256(raw).hexdigest(),
        }


def srgb_to_linear(channel: int) -> float:
    c = channel / 255.0
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def relative_luminance(rgb: tuple[int, int, int]) -> float:
    return (
        0.2126 * srgb_to_linear(rgb[0])
        + 0.7152 * srgb_to_linear(rgb[1])
        + 0.0722 * srgb_to_linear(rgb[2])
    )


def contrast_ratio(a: tuple[int, int, int], b: tuple[int, int, int]) -> float:
    la, lb = relative_luminance(a), relative_luminance(b)
    hi, lo = (la, lb) if la >= lb else (lb, la)
    return (hi + 0.05) / (lo + 0.05)


def measure_region_contrast(frame: Frame, box: tuple[int, int, int, int], step: int = 1) -> dict:
    """Estimate background surface and contrasting text ink luminance in a UI region."""
    samples = frame.sample_box(box, step=step)
    if not samples:
        raise ValueError(f'{frame.name}: empty sample box {box}')
    scored = sorted(((relative_luminance(rgb), rgb) for rgb in samples), key=lambda item: item[0])
    bg_lum, bg_rgb = scored[len(scored) // 2]
    # Pick foreground from whichever luminance extreme is furthest from the dominant surface.
    lo_idx = max(0, int(len(scored) * 0.01))
    hi_idx = min(len(scored) - 1, int(len(scored) * 0.99))
    lo_lum, lo_rgb = scored[lo_idx]
    hi_lum, hi_rgb = scored[hi_idx]
    ratio_lo = contrast_ratio(bg_rgb, lo_rgb)
    ratio_hi = contrast_ratio(bg_rgb, hi_rgb)
    fg_rgb, fg_lum, ratio = (lo_rgb, lo_lum, ratio_lo) if ratio_lo >= ratio_hi else (hi_rgb, hi_lum, ratio_hi)
    return {
        'box': list(box),
        'bg_rgb': list(bg_rgb),
        'fg_rgb': list(fg_rgb),
        'bg_luminance': round(bg_lum, 4),
        'fg_luminance': round(fg_lum, 4),
        'contrast_ratio': round(ratio, 2),
        'wcag_ui_3_0': ratio >= 3.0,
        'wcag_aa_4_5': ratio >= 4.5,
        'wcag_aaa_7_0': ratio >= 7.0,
    }


def start_menu_rect(width: int, height: int) -> tuple[int, int, int, int]:
    sw = min(520, width - 24)
    sh = min(500, height - TASKBAR_H - 24)
    return (12, height - TASKBAR_H - sh - 8, sw, sh)


def settings_window_rect(width: int, height: int) -> tuple[int, int, int, int]:
    ww = min(600, width - 40)
    wh = min(640, height - TASKBAR_H - 40)
    wx = min(140, width - ww)
    wy = min(40, height - TASKBAR_H - wh)
    return (max(0, wx), max(0, wy), ww, wh)


def widget_panel_rects(width: int, height: int, taskbar_h: int = TASKBAR_H) -> list[tuple[int, int, int, int]]:
    if width < 1000 or height < 600:
        return []
    pw = 320 if width >= 1600 else 300
    x = width - pw - 16
    y = 16
    rects: list[tuple[int, int, int, int]] = []
    for hh in (164, 164, 160, 176):
        if y + hh > height - taskbar_h - 8:
            break
        rects.append((x, y, pw, hh))
        y += hh + 12
    return rects


def check_layout_boxes(
    boxes: list[tuple[str, tuple[int, int, int, int]]],
    viewport_w: int,
    viewport_h: int,
) -> dict:
    """Detect invalid sizes, viewport clipping/overflow, and pairwise overlaps."""
    invalid: list[dict] = []
    overflows: list[dict] = []
    overlaps: list[dict] = []
    for name, (x, y, w, h) in boxes:
        if w <= 0 or h <= 0:
            invalid.append({'name': name, 'rect': [x, y, w, h]})
            continue
        if x < 0 or y < 0 or x + w > viewport_w or y + h > viewport_h:
            overflows.append({
                'name': name,
                'rect': [x, y, w, h],
                'viewport': [viewport_w, viewport_h],
            })
    for i in range(len(boxes)):
        na, (ax, ay, aw, ah) = boxes[i]
        if aw <= 0 or ah <= 0:
            continue
        for j in range(i + 1, len(boxes)):
            nb, (bx, by, bw, bh) = boxes[j]
            if bw <= 0 or bh <= 0:
                continue
            ix0, iy0 = max(ax, bx), max(ay, by)
            ix1, iy1 = min(ax + aw, bx + bw), min(ay + ah, by + bh)
            if ix1 > ix0 and iy1 > iy0:
                overlaps.append({
                    'a': na,
                    'b': nb,
                    'intersection': [ix0, iy0, ix1 - ix0, iy1 - iy0],
                    'area': (ix1 - ix0) * (iy1 - iy0),
                })
    return {
        'viewport': [viewport_w, viewport_h],
        'invalid': invalid,
        'overflows': overflows,
        'overlaps': overlaps,
        'ok': not (invalid or overflows or overlaps),
    }


def check_focus_ring(
    frame: Frame,
    ring_box: tuple[int, int, int, int],
    surface_box: tuple[int, int, int, int],
    min_ratio: float = 3.0,
    min_pixels: int = 20,
) -> dict:
    """Verify a visible high-contrast focus indicator strip against the menu surface."""
    surf_samples = frame.sample_box(surface_box, step=2)
    surf_sorted = sorted(surf_samples, key=relative_luminance)
    surf_rgb = surf_sorted[len(surf_sorted) // 2]
    ring_samples = frame.sample_box(ring_box, step=1)
    hits = [rgb for rgb in ring_samples if contrast_ratio(rgb, surf_rgb) >= min_ratio]
    best = max((contrast_ratio(rgb, surf_rgb) for rgb in ring_samples), default=1.0)
    return {
        'ring_box': list(ring_box),
        'surface_rgb': list(surf_rgb),
        'contrasting_pixels': len(hits),
        'max_contrast_ratio': round(best, 2),
        'min_ratio': min_ratio,
        'min_pixels': min_pixels,
        'ok': len(hits) >= min_pixels and best >= min_ratio,
    }


def check_start_label_gutters(
    frame: Frame,
    menu_rect: tuple[int, int, int, int],
    surface_box: tuple[int, int, int, int],
    min_ratio: float = 3.0,
    max_bleed_pixels: int = 4,
    skip_rows: tuple[int, ...] = (0,),
) -> dict:
    """Inspect vertical gutters between pinned-tile columns for text-label collisions."""
    sx, sy, sw, sh = menu_rect
    rx, rw = sx + 200, sw - 218
    cw = rw // 3
    surf_samples = frame.sample_box(surface_box, step=2)
    surf_rgb = sorted(surf_samples, key=relative_luminance)[len(surf_samples) // 2]
    collisions: list[dict] = []
    # Check unfocused pinned rows' label bands (skip rows whose focus ring touches column edge).
    for row in range(4):
        if row in skip_rows:
            continue
        ly = sy + 176 + row * 76 + 50
        if ly + 18 > sy + sh - 10:
            break
        for col_edge in (1, 2):
            gx = rx + col_edge * cw - 1
            strip = frame.sample_box((gx, ly, 2, 18), step=1)
            bleed = sum(1 for rgb in strip if contrast_ratio(rgb, surf_rgb) >= min_ratio)
            if bleed > max_bleed_pixels:
                collisions.append({
                    'row': row,
                    'between_cols': [col_edge - 1, col_edge],
                    'gutter_box': [gx, ly, 2, 18],
                    'bleed_pixels': bleed,
                })
    return {
        'collisions': collisions,
        'ok': not collisions,
    }


def build_shell_layout_boxes(
    width: int,
    height: int,
    recycle_rect: tuple[int, int, int, int] | None = None,
) -> list[tuple[str, tuple[int, int, int, int]]]:
    """Compute canonical top-level desktop shell regions for layout overlap checks."""
    boxes: list[tuple[str, tuple[int, int, int, int]]] = [
        ('taskbar', (0, height - TASKBAR_H, width, TASKBAR_H)),
        ('icon_computer', (18, 90, 72, 72)),
        ('icon_documents', (18, 174, 72, 72)),
        ('icon_network', (18, 258, 72, 72)),
    ]
    panels = widget_panel_rects(width, height, TASKBAR_H)
    for idx, rect in enumerate(panels):
        boxes.append((f'widget_panel_{idx}', rect))
    rec = recycle_rect if recycle_rect is not None else (width - 90, height - TASKBAR_H - 96, 72, 72)
    boxes.append(('icon_recycle', rec))
    return boxes


def parse_layout_rects_from_log(serial_log: Path) -> list[tuple[str, tuple[int, int, int, int]]]:
    """Parse optional `HKOS_LAYOUT_RECT name=<n> x=<x> y=<y> w=<w> h=<h>` markers."""
    import re
    rects: dict[str, tuple[int, int, int, int]] = {}
    text = serial_log.read_text('utf-8', errors='replace')
    pattern = re.compile(
        r'HKOS_LAYOUT_RECT\s+name=([^\s]+)\s+x=(-?\d+)\s+y=(-?\d+)\s+w=(-?\d+)\s+h=(-?\d+)'
    )
    for m in pattern.finditer(text):
        rects[m.group(1)] = (int(m.group(2)), int(m.group(3)), int(m.group(4)), int(m.group(5)))
    return list(rects.items())


def detect_recycle_widget_overlap(frame: Frame, min_pixels: int = 120) -> dict:
    """Inspect real `desktop` pixels in the bottom-right corner of widget_panel_3 for Recycle Bin overlap."""
    panels = widget_panel_rects(frame.width, frame.height, TASKBAR_H)
    if len(panels) < 4:
        return {'checked': False, 'overlap_detected': False, 'contrasting_pixels': 0}
    px, py, pw, ph = panels[3]
    bg_samples = sorted(
        frame.sample_box((px + 18, py + ph - 24, min(80, pw - 36), 16)),
        key=relative_luminance,
    )
    bg_rgb = bg_samples[len(bg_samples) // 2]
    zone = (frame.width - 90, frame.height - TASKBAR_H - 96, 72, 72)
    hits = sum(1 for c in frame.sample_box(zone) if contrast_ratio(c, bg_rgb) >= 3.0)
    return {
        'checked': True,
        'zone': list(zone),
        'panel_bg_rgb': list(bg_rgb),
        'contrasting_pixels': hits,
        'threshold': min_pixels,
        'overlap_detected': hits >= min_pixels,
    }


def export_existing_ppms(prefix: str | Path, png_dir: Path) -> list[dict]:
    """Export every existing `<prefix>-*.ppm` capture to PNG (safe failure-path helper)."""
    p = Path(prefix)
    png_dir.mkdir(parents=True, exist_ok=True)
    exported: list[dict] = []
    for ppm in sorted(p.parent.glob(f'{p.name}-*.ppm')):
        frame = Frame.load_ppm(ppm, name=ppm.stem)
        out = png_dir / f'{ppm.stem}.png'
        exported.append(frame.save_png(out))
    return exported


def verify(
    prefix: str | Path,
    *,
    png_dir: Path | None = None,
    report_path: Path | None = None,
    serial_log: Path | None = None,
    strict_daylight: bool = False,
    strict_layout: bool = False,
    strict_gutters: bool = False,
) -> dict:
    """Run full visual regression suite on `<prefix>-<name>.ppm` captures."""
    prefix_str = str(prefix)
    frames: dict[str, Frame] = {}
    exported_pngs: list[dict] = []
    for name in FRAME_NAMES:
        ppm_path = Path(f'{prefix_str}-{name}.ppm')
        if ppm_path.exists():
            frames[name] = Frame.load_ppm(ppm_path, name=name)
            if png_dir is not None and Image is not None:
                exported_pngs.append(frames[name].save_png(png_dir / f'{name}.png'))

    required = ('menu', 'focus', 'daylight', 'contrast', 'back', 'selected', 'settings', 'reopened', 'closed')
    missing = [n for n in required if n not in frames]
    if missing:
        raise ValueError(f'missing required captures: {missing}')

    w, h = frames['menu'].width, frames['menu'].height
    for name, f in frames.items():
        if (f.width, f.height) != (w, h):
            raise ValueError(f'{name}: resolution mismatch {f.width}x{f.height} != {w}x{h}')

    menu_r = start_menu_rect(w, h)
    sx, sy, sw, sh = menu_r
    rx, rw = sx + 200, sw - 218
    cw = rw // 3
    set_r = settings_window_rect(w, h)
    wx, wy, ww, wh = set_r

    checks: list[dict] = []
    failures: list[str] = []
    advisories: list[str] = []

    def record(label: str, ok: bool, detail: dict, *, advisory_only: bool = False) -> None:
        entry = {'check': label, 'ok': ok, 'advisory_only': advisory_only, **detail}
        checks.append(entry)
        if ok:
            print(f'PASS {label} {detail}')
        elif advisory_only:
            advisories.append(f'{label}: {detail}')
            print(f'ADVISORY {label} {detail}')
        else:
            failures.append(f'{label}: {detail}')
            print(f'FAIL {label} {detail}')

    def check_hex(name: str, box: tuple[int, int, int, int], color: str, minimum: int, maximum: int | None = None) -> None:
        val = frames[name].count_hex(box, color)
        ok = val >= minimum and (maximum is None or val <= maximum)
        record(f'pixel:{name}:{color}', ok, {'box': list(box), 'pixels': val, 'min': minimum, 'max': maximum})

    # 1. Core Start menu focus & theme transition pixel checks (resolution-adaptive, exact at 1280x800).
    files_edge = (rx, sy + 190, 2, 40)
    docs_edge = (rx, sy + 266, 2, 40)
    for name, active, inactive in (('menu', files_edge, docs_edge), ('focus', docs_edge, files_edge)):
        check_hex(name, active, 'f1f5f9', 60)
        check_hex(name, inactive, 'f1f5f9', 0, 5)
    menu_surface = (sx + 88, sy + 230, 60, 12)
    for name, color in (('daylight', 'ffffff'), ('contrast', '111827'), ('back', 'ffffff')):
        check_hex(name, menu_surface, color, 650)
    settings_tile_edge = (rx + 2 * cw, sy + 190, 2, 40)
    check_hex('selected', settings_tile_edge, '0f172a', 60)
    settings_header_surface = (wx + ww - 290, wy + 50, min(200, ww // 3), 36)
    for name in ('settings', 'reopened', 'closed'):
        check_hex(name, settings_header_surface, 'ffffff', 5500 if w >= 1280 else 2000)

    # 2. Daylight Settings text-size pill legibility (exact centers at 1280x800, scaled proportionally otherwise).
    set_frame = frames['settings']
    if (w, h) == (1280, 800):
        pill_centers = (230, 368, 506, 644)
        pill_y = 294
    else:
        pill_y = wy + 254
        pill_centers = tuple(wx + 24 + int((ww - 48) * (2 * i + 1) / 8) for i in range(4))
    for center in pill_centers:
        ink = sum(
            1 for r, g, b in set_frame.sample_box((center - 32, pill_y, 64, 16))
            if max(r, g, b) < 100
        )
        record(f'scale_label:x={center}', ink >= 20, {'dark_pixels': ink, 'min': 20})

    # 3. Start menu gold Files tile appears above Settings and closes on Escape.
    gold_tile = (sx + 232, sy + 180, 36, 34)
    for name in ('settings', 'closed'):
        check_hex(name, gold_tile, 'eabd5f', 0, 10)
    check_hex('reopened', gold_tile, 'eabd5f', 200)

    # 4. WCAG 2.1 contrast verification across Midnight, Daylight, High Contrast, and Settings.
    menu_text_box = (sx + 48, sy + 152, 110, 26)
    for name, min_ratio, tier in (
        ('menu', 4.5, 'AA'),
        ('daylight', 4.5, 'AA'),
        ('contrast', 7.0, 'AAA'),
    ):
        res = measure_region_contrast(frames[name], menu_text_box)
        record(f'wcag:{name}:{tier}', res['contrast_ratio'] >= min_ratio, {**res, 'required': min_ratio})

    settings_text_box = (wx + 20, wy + 44, min(280, ww - 40), 42)
    set_contrast = measure_region_contrast(set_frame, settings_text_box)
    record('wcag:settings:AA', set_contrast['contrast_ratio'] >= 4.5, {**set_contrast, 'required': 4.5})

    # 5. Focus-ring visibility contrast check (>= 3.0:1 against active menu surface).
    for name, edge in (('menu', files_edge), ('focus', docs_edge), ('selected', settings_tile_edge)):
        fr = check_focus_ring(frames[name], edge, menu_surface, min_ratio=3.0, min_pixels=20)
        record(f'focus_ring:{name}', fr['ok'], fr)

    # 6. Daylight theme propagation check (Settings titlebar, taskbar, widgets).
    daylight_targets = [
        ('settings_titlebar', set_frame, (wx + 120, wy + 8, 180, 18)),
        ('taskbar_surface', frames['daylight'], (w // 2 - 120, h - TASKBAR_H + 10, 80, 16)),
    ]
    panels = widget_panel_rects(w, h, TASKBAR_H)
    if panels:
        px, py, pw, _ = panels[0]
        daylight_targets.append(('widgets_surface', frames['daylight'], (px + 140, py + 12, 80, 24)))
    for label, frm, box in daylight_targets:
        samples = frm.sample_box(box, step=2)
        med = sorted(samples, key=relative_luminance)[len(samples) // 2]
        lum = round(relative_luminance(med), 4)
        record(
            f'daylight_propagation:{label}',
            lum >= 0.45,
            {'box': list(box), 'median_rgb': list(med), 'luminance': lum, 'min_luminance': 0.45},
            advisory_only=not strict_daylight,
        )

    # 7. Start menu pinned-label horizontal gutter collision check.
    gutter_res = check_start_label_gutters(frames['menu'], menu_r, menu_surface)
    record('layout:start_label_gutters', gutter_res['ok'], gutter_res, advisory_only=not strict_gutters)

    # 8. Desktop shell layout overlap/overflow diagnostics (guest log rects or real pixel detection).
    logged_boxes = parse_layout_rects_from_log(serial_log) if (serial_log and serial_log.exists()) else []
    if logged_boxes:
        shell_layout = check_layout_boxes(logged_boxes, w, h)
        shell_layout['source'] = 'serial_log'
    elif 'desktop' in frames:
        pix_overlap = detect_recycle_widget_overlap(frames['desktop'])
        if pix_overlap['overlap_detected']:
            rec_rect = (w - 90, h - TASKBAR_H - 96, 72, 72)
        elif len(panels) >= 4:
            rec_rect = (panels[3][0] - 88, h - TASKBAR_H - 96, 72, 72)
        else:
            rec_rect = (w - 90, h - TASKBAR_H - 96, 72, 72)
        shell_layout = check_layout_boxes(build_shell_layout_boxes(w, h, recycle_rect=rec_rect), w, h)
        shell_layout['source'] = 'desktop_pixels'
        shell_layout['recycle_pixel_probe'] = pix_overlap
    else:
        clean_rec = (panels[3][0] - 88, h - TASKBAR_H - 96, 72, 72) if len(panels) >= 4 else None
        shell_layout = check_layout_boxes(build_shell_layout_boxes(w, h, recycle_rect=clean_rec), w, h)
        shell_layout['source'] = 'geometry_no_desktop_frame'
    record('layout:desktop_shell', shell_layout['ok'], shell_layout, advisory_only=not strict_layout)

    report = {
        'schema_version': 1,
        'prefix': prefix_str,
        'resolution': [w, h],
        'supported_resolution': (w, h) in SUPPORTED_RESOLUTIONS,
        'strict_daylight': strict_daylight,
        'strict_layout': strict_layout,
        'strict_gutters': strict_gutters,
        'passed': not failures,
        'checks_total': len(checks),
        'checks_failed': len(failures),
        'advisories_count': len(advisories),
        'failures': failures,
        'advisories': advisories,
        'exported_pngs': exported_pngs,
        'checks': checks,
    }
    if report_path is not None:
        report_path.parent.mkdir(parents=True, exist_ok=True)
        report_path.write_text(json.dumps(report, indent=2), encoding='utf-8')
    if failures:
        raise ValueError(f'{len(failures)} visual regression check(s) failed: ' + '; '.join(failures[:3]))
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description='HKUX-01-10 visual regression frame verifier')
    parser.add_argument('prefix', help='Capture prefix (reads <prefix>-<name>.ppm)')
    parser.add_argument('--png-dir', type=Path, default=None, help='Export all captures as PNG into this directory')
    parser.add_argument('--report', type=Path, default=None, help='Write JSON diagnostics report to this path')
    parser.add_argument('--serial-log', type=Path, default=None, help='Optional guest serial log for HKOS_LAYOUT_RECT markers')
    parser.add_argument('--export-only', action='store_true', help='Only export existing <prefix>-*.ppm captures to --png-dir')
    parser.add_argument('--strict-daylight', action='store_true', help='Fail if Daylight does not theme titlebar/taskbar/widgets')
    parser.add_argument('--strict-layout', action='store_true', help='Fail on desktop shell bounding-box overlap/overflow')
    parser.add_argument('--strict-gutters', action='store_true', help='Fail on Start menu pinned-label horizontal gutter bleed')
    args = parser.parse_args(argv)
    try:
        if args.export_only:
            if args.png_dir is None:
                raise ValueError('--export-only requires --png-dir')
            exported = export_existing_ppms(args.prefix, args.png_dir)
            print(json.dumps({'exported_count': len(exported), 'exported_pngs': exported}))
            return 0
        verify(
            args.prefix,
            png_dir=args.png_dir,
            report_path=args.report,
            serial_log=args.serial_log,
            strict_daylight=args.strict_daylight,
            strict_layout=args.strict_layout,
            strict_gutters=args.strict_gutters,
        )
    except Exception as exc:
        print(f'ERROR: {exc}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
