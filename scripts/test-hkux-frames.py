"""Unit and fault-injection self-tests for HKUX-01-10 (`scripts/hkux-frames.py`).

Verifies that:
1. Synthetic multi-resolution frame sets (800x600, 1280x800, 1366x768, 1920x1080)
   pass full pixel, WCAG 2.1 contrast, focus-ring, gutter, and Daylight checks,
   export PNGs, and write structured JSON diagnostics.
2. Every injected fault (low contrast AA/AAA, missing focus ring, overlapping boxes,
   viewport overflow/clipping, Start menu label gutter bleed, dark Daylight widgets)
   fails with non-zero exit code and retains the diagnostic JSON report.
3. Real baseline captures (when present in `build/hkux-debug-*.ppm`) pass default
   checks and are caught by `--strict-daylight` and `--strict-layout`.
"""
from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location('hkux_frames', ROOT / 'scripts' / 'hkux-frames.py')
MOD = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(MOD)


def make_canvas(w: int, h: int, bg: tuple[int, int, int] = (15, 23, 42)) -> bytearray:
    return bytearray(bytes(bg) * (w * h))


def fill_rect(buf: bytearray, w: int, h: int, box: tuple[int, int, int, int], rgb: tuple[int, int, int]) -> None:
    x, y, bw, bh = box
    color = bytes(rgb)
    for row in range(max(0, y), min(h, y + bh)):
        start = (row * w + max(0, x)) * 3
        count = max(0, min(w, x + bw) - max(0, x))
        buf[start:start + count * 3] = color * count


def write_ppm(path: Path, w: int, h: int, buf: bytearray) -> None:
    with path.open('wb') as f:
        f.write(f'P6\n{w} {h}\n255\n'.encode('ascii'))
        f.write(buf)


def build_valid_suite(
    tmp: Path,
    w: int = 1280,
    h: int = 800,
    *,
    daylight_propagated: bool = True,
    low_contrast_menu: bool = False,
    low_contrast_hc: bool = False,
    drop_focus_ring: bool = False,
    inject_gutter_bleed: bool = False,
    inject_recycle_overlap: bool = False,
) -> Path:
    prefix = tmp / f'synth-{w}x{h}'
    sx, sy, sw, sh = MOD.start_menu_rect(w, h)
    rx, rw = sx + 200, sw - 218
    cw = rw // 3
    wx, wy, ww, wh = MOD.settings_window_rect(w, h)
    files_edge = (rx, sy + 190, 2, 40)
    docs_edge = (rx, sy + 266, 2, 40)
    settings_edge = (rx + 2 * cw, sy + 190, 2, 40)
    menu_surface = (sx + 88, sy + 230, 60, 12)
    menu_text = (sx + 48, sy + 152, 110, 26)
    set_header = (wx + ww - 290, wy + 50, min(200, ww // 3), 36)
    set_text = (wx + 20, wy + 44, min(280, ww - 40), 42)
    gold_tile = (sx + 232, sy + 180, 36, 34)

    def make_menu_frame(surf: tuple[int, int, int], ink: tuple[int, int, int], ring_box=None, ring_rgb=None, light_chrome: bool = False) -> bytearray:
        bg = (235, 242, 248) if light_chrome else (12, 20, 40)
        buf = make_canvas(w, h, bg)
        fill_rect(buf, w, h, (sx, sy, sw, sh), surf)
        fill_rect(buf, w, h, menu_surface, surf)
        fill_rect(buf, w, h, (menu_text[0] + 6, menu_text[1] + 6, 32, 8), ink)
        if ring_box and ring_rgb:
            fill_rect(buf, w, h, ring_box, ring_rgb)
        return buf

    menu_ink = (45, 58, 78) if low_contrast_menu else (241, 245, 249)
    menu_buf = make_menu_frame(
        (19, 38, 71),
        menu_ink,
        ring_box=None if drop_focus_ring else files_edge,
        ring_rgb=(241, 245, 249),
    )
    if inject_gutter_bleed:
        # Inject contrasting text ink across the inter-column gutter on unfocused row 2.
        fill_rect(menu_buf, w, h, (rx + cw - 1, sy + 176 + 2 * 76 + 52, 2, 12), (241, 245, 249))
    write_ppm(Path(f'{prefix}-menu.ppm'), w, h, menu_buf)

    focus_buf = make_menu_frame((19, 38, 71), (241, 245, 249), ring_box=docs_edge, ring_rgb=(241, 245, 249))
    write_ppm(Path(f'{prefix}-focus.ppm'), w, h, focus_buf)

    day_buf = make_menu_frame((255, 255, 255), (15, 23, 42), light_chrome=daylight_propagated)
    write_ppm(Path(f'{prefix}-daylight.ppm'), w, h, day_buf)

    hc_ink = (110, 120, 135) if low_contrast_hc else (255, 255, 255)
    hc_buf = make_menu_frame((17, 24, 39), hc_ink)
    write_ppm(Path(f'{prefix}-contrast.ppm'), w, h, hc_buf)

    back_buf = make_menu_frame((255, 255, 255), (15, 23, 42), light_chrome=daylight_propagated)
    write_ppm(Path(f'{prefix}-back.ppm'), w, h, back_buf)

    sel_buf = make_menu_frame((255, 255, 255), (15, 23, 42), ring_box=settings_edge, ring_rgb=(15, 23, 42), light_chrome=daylight_propagated)
    write_ppm(Path(f'{prefix}-selected.ppm'), w, h, sel_buf)

    def make_settings_frame(with_gold: bool) -> bytearray:
        buf = make_canvas(w, h, (235, 242, 248) if daylight_propagated else (19, 39, 62))
        fill_rect(buf, w, h, (wx, wy, ww, wh), (255, 255, 255))
        title_bg = (240, 245, 250) if daylight_propagated else (19, 39, 62)
        fill_rect(buf, w, h, (wx, wy, ww, 32), title_bg)
        fill_rect(buf, w, h, set_header, (255, 255, 255))
        fill_rect(buf, w, h, (set_text[0] + 6, set_text[1] + 6, 48, 12), (15, 23, 42))
        if (w, h) == (1280, 800):
            centers, py = (230, 368, 506, 644), 294
        else:
            py = wy + 254
            centers = tuple(wx + 24 + int((ww - 48) * (2 * i + 1) / 8) for i in range(4))
        for cx in centers:
            fill_rect(buf, w, h, (cx - 10, py + 4, 20, 6), (15, 23, 42))
        if with_gold:
            fill_rect(buf, w, h, gold_tile, (234, 189, 95))
        return buf

    write_ppm(Path(f'{prefix}-settings.ppm'), w, h, make_settings_frame(False))
    write_ppm(Path(f'{prefix}-reopened.ppm'), w, h, make_settings_frame(True))
    write_ppm(Path(f'{prefix}-closed.ppm'), w, h, make_settings_frame(False))

    desk_buf = make_canvas(w, h, (12, 20, 40))
    panels = MOD.widget_panel_rects(w, h)
    for rect in panels:
        fill_rect(desk_buf, w, h, rect, (28, 36, 68))
    if inject_recycle_overlap:
        fill_rect(desk_buf, w, h, (w - 80, h - MOD.TASKBAR_H - 86, 40, 40), (241, 245, 249))
    write_ppm(Path(f'{prefix}-desktop.ppm'), w, h, desk_buf)
    return prefix


class HkuxFramesSelfTests(unittest.TestCase):
    def test_wcag_math_reference_values(self) -> None:
        self.assertAlmostEqual(MOD.contrast_ratio((255, 255, 255), (0, 0, 0)), 21.0, places=2)
        self.assertAlmostEqual(MOD.contrast_ratio((128, 128, 128), (128, 128, 128)), 1.0, places=2)
        self.assertGreaterEqual(MOD.contrast_ratio((255, 255, 255), (15, 23, 42)), 15.0)

    def test_multi_resolution_matrix_passes_and_exports_pngs(self) -> None:
        for w, h in ((800, 600), (1280, 800), (1366, 768), (1920, 1080)):
            with tempfile.TemporaryDirectory() as td:
                tmp = Path(td)
                prefix = build_valid_suite(tmp, w, h, daylight_propagated=True)
                png_dir = tmp / 'png'
                report_path = tmp / 'report.json'
                rc = MOD.main([
                    str(prefix),
                    '--png-dir', str(png_dir),
                    '--report', str(report_path),
                    '--strict-daylight',
                    '--strict-layout',
                    '--strict-gutters',
                ])
                self.assertEqual(rc, 0, f'failed for {w}x{h}')
                report = json.loads(report_path.read_text('utf-8'))
                self.assertTrue(report['passed'])
                self.assertEqual(report['resolution'], [w, h])
                self.assertEqual(len(report['exported_pngs']), 10)
                for item in report['exported_pngs']:
                    self.assertTrue(Path(item['file']).exists())

    def test_fault_injection_low_contrast_aa_and_aaa(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            p_aa = build_valid_suite(tmp, 1280, 800, low_contrast_menu=True)
            rep_aa = tmp / 'rep_aa.json'
            self.assertEqual(MOD.main([str(p_aa), '--report', str(rep_aa)]), 1)
            data = json.loads(rep_aa.read_text('utf-8'))
            self.assertFalse(data['passed'])
            self.assertTrue(any('wcag:menu:AA' in f for f in data['failures']))

            p_hc = build_valid_suite(tmp, 1280, 800, low_contrast_hc=True)
            rep_hc = tmp / 'rep_hc.json'
            self.assertEqual(MOD.main([str(p_hc), '--report', str(rep_hc)]), 1)
            data_hc = json.loads(rep_hc.read_text('utf-8'))
            self.assertTrue(any('wcag:contrast:AAA' in f for f in data_hc['failures']))

    def test_fault_injection_missing_focus_ring(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            prefix = build_valid_suite(tmp, 1280, 800, drop_focus_ring=True)
            rep = tmp / 'rep_focus.json'
            self.assertEqual(MOD.main([str(prefix), '--report', str(rep)]), 1)
            data = json.loads(rep.read_text('utf-8'))
            self.assertTrue(any('focus_ring:menu' in f for f in data['failures']))

    def test_fault_injection_gutter_bleed_and_strict_daylight(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            p_gut = build_valid_suite(tmp, 1280, 800, inject_gutter_bleed=True)
            rep_gut = tmp / 'rep_gut.json'
            self.assertEqual(MOD.main([str(p_gut), '--strict-gutters', '--report', str(rep_gut)]), 1)
            self.assertTrue(any('start_label_gutters' in f for f in json.loads(rep_gut.read_text('utf-8'))['failures']))

            p_day = build_valid_suite(tmp, 1280, 800, daylight_propagated=False)
            rep_day = tmp / 'rep_day.json'
            self.assertEqual(MOD.main([str(p_day), '--strict-daylight', '--report', str(rep_day)]), 1)
            failures = json.loads(rep_day.read_text('utf-8'))['failures']
            self.assertTrue(any('daylight_propagation:settings_titlebar' in f for f in failures))
            self.assertTrue(any('daylight_propagation:taskbar_surface' in f for f in failures))

    def test_fault_injection_layout_overlap_and_viewport_overflow(self) -> None:
        # Pixel-driven detection: clean desktop passes --strict-layout; injected Recycle overlap fails!
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            p_clean = build_valid_suite(tmp, 1280, 800, inject_recycle_overlap=False)
            self.assertEqual(MOD.main([str(p_clean), '--strict-layout']), 0)
            ov_dir = tmp / 'ov'
            ov_dir.mkdir()
            p_ov = build_valid_suite(ov_dir, 1280, 800, inject_recycle_overlap=True)
            rep_ov = tmp / 'rep_ov.json'
            self.assertEqual(MOD.main([str(p_ov), '--strict-layout', '--report', str(rep_ov)]), 1)
            self.assertTrue(any('layout:desktop_shell' in f for f in json.loads(rep_ov.read_text('utf-8'))['failures']))

            # Serial-log HKOS_LAYOUT_RECT detection also catches overlap and passes when shifted clear.
            log_bad = tmp / 'bad.log'
            log_bad.write_text('HKOS_LAYOUT_RECT name=widget_panel_3 x=964 y=540 w=300 h=176\nHKOS_LAYOUT_RECT name=icon_recycle x=1190 y=632 w=72 h=72\n', encoding='utf-8')
            self.assertEqual(MOD.main([str(p_clean), '--strict-layout', '--serial-log', str(log_bad)]), 1)
            log_ok = tmp / 'ok.log'
            log_ok.write_text('HKOS_LAYOUT_RECT name=widget_panel_3 x=964 y=540 w=300 h=176\nHKOS_LAYOUT_RECT name=icon_recycle x=880 y=632 w=72 h=72\n', encoding='utf-8')
            self.assertEqual(MOD.main([str(p_clean), '--strict-layout', '--serial-log', str(log_ok)]), 0)

        # Viewport overflow & zero-dimension clipping are both caught.
        bad = MOD.check_layout_boxes([('clipped', (750, 560, 100, 60)), ('empty', (10, 10, 0, 20))], 800, 600)
        self.assertFalse(bad['ok'])
        self.assertEqual(len(bad['overflows']), 1)
        self.assertEqual(len(bad['invalid']), 1)

    def test_export_only_failure_path_helper(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            prefix = build_valid_suite(tmp, 800, 600)
            png_dir = tmp / 'failure-pngs'
            self.assertEqual(MOD.main([str(prefix), '--export-only', '--png-dir', str(png_dir)]), 0)
            exported = list(png_dir.glob('*.png'))
            self.assertEqual(len(exported), 10)

    def test_real_baseline_captures_if_present(self) -> None:
        prefix = ROOT / 'build' / 'hkux-debug'
        if not Path(f'{prefix}-menu.ppm').exists():
            self.skipTest('No real build/hkux-debug-*.ppm captures present')
        with tempfile.TemporaryDirectory() as td:
            rep_default = Path(td) / 'default.json'
            self.assertEqual(MOD.main([str(prefix), '--report', str(rep_default)]), 0)
            rep_strict = Path(td) / 'strict.json'
            self.assertEqual(MOD.main([str(prefix), '--strict-daylight', '--strict-layout', '--report', str(rep_strict)]), 1)
            data = json.loads(rep_strict.read_text('utf-8'))
            self.assertTrue(any('daylight_propagation' in f for f in data['failures']))
            self.assertTrue(any('layout:desktop_shell' in f for f in data['failures']))


if __name__ == '__main__':
    unittest.main(verbosity=2)
