# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""Safety regression tests for offline-image staging; no external tools required."""
import pathlib
import struct
import tempfile
import unittest
import zlib
import run

class OfflineSafety(unittest.TestCase):
    def test_symlink_input_is_refused_without_changing_target(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = pathlib.Path(tmp); source = p / "original.raw"; source.write_bytes(b"preserve")
            link = p / "alias.raw"; link.symlink_to(source)
            with self.assertRaises(ValueError): run.regular(link)
            self.assertEqual(source.read_bytes(), b"preserve")

    def test_invalid_gpt_crc_is_refused_without_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = pathlib.Path(tmp); source = p / "disk.raw"; out = p / "copy.raw"
            b = bytearray(4096); b[512:520] = b"EFI PART"; struct.pack_into("<I", b, 524, 92)
            source.write_bytes(b)
            with self.assertRaisesRegex(ValueError, "GPT header CRC"): run.partition(source, out)
            self.assertEqual(source.read_bytes(), b); self.assertFalse(out.exists())

    def test_partition_outside_disk_is_refused_without_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = pathlib.Path(tmp); source = p / "disk.raw"; out = p / "copy.raw"
            b = bytearray(4096); h = bytearray(512); h[:8] = b"EFI PART"; struct.pack_into("<I", h, 12, 92)
            table = bytearray(128); table[:16] = bytes([1])*16; struct.pack_into("<QQ", table, 32, 7, 100)
            struct.pack_into("<QIII", h, 72, 2, 1, 128, zlib.crc32(table))
            struct.pack_into("<I", h, 16, zlib.crc32(h[:92])); b[512:1024]=h; b[1024:1152]=table
            source.write_bytes(b)
            with self.assertRaisesRegex(ValueError, "partition exceeds disk"): run.partition(source, out)
            self.assertEqual(source.read_bytes(), b); self.assertFalse(out.exists())

if __name__ == "__main__": unittest.main()