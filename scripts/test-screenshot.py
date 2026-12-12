# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
import os
import tempfile
import unittest
import importlib.util
spec = importlib.util.spec_from_file_location("check_screenshot", os.path.join(os.path.dirname(__file__), "check-screenshot.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
check = module.check

class ScreenshotChecks(unittest.TestCase):
    def fixture(self, mode, branding=True):
        w, h = 800, 600
        pixels = bytearray(bytes((0, 47, 104)) * (w * h))
        def ring(cx, cy, radius):
            for y in range(cy-radius, cy+radius+1):
                for x in range(cx-radius, cx+radius+1):
                    if (radius-2)**2 <= (x-cx)**2+(y-cy)**2 <= radius**2:
                        i = (y*w+x)*3
                        pixels[i:i+3] = bytes((6,182,212))
        if branding: ring(44,42,30)
        if mode == "dock": ring(70,h-32,20)
        if mode == "full": ring(44,h-38,28)
        with tempfile.NamedTemporaryFile(delete=False) as f:
            f.write(b"P6\n800 600\n255\n" + pixels)
            self.addCleanup(os.unlink, f.name)
            return f.name

    def test_dock(self):
        check(self.fixture("dock"))

    def test_full_bar(self):
        check(self.fixture("full"))

    def test_wallpaper_only_rejected(self):
        with self.assertRaises(ValueError):
            check(self.fixture("none"))

    def test_missing_branding_rejected(self):
        with self.assertRaises(ValueError):
            check(self.fixture("dock", False))

    def test_bad_image_rejected(self):
        with tempfile.NamedTemporaryFile(delete=False) as f:
            path = f.name
            f.write(b"P6\n640 480\n255\nshort")
        try:
            with self.assertRaises(ValueError):
                check(path)
        finally:
            os.unlink(path)

if __name__ == "__main__":
    unittest.main()
