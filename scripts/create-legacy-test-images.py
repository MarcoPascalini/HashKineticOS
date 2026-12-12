# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""Disposable HKFS0001 fixtures on an existing test-only GPT image."""
from pathlib import Path
import shutil
import struct
import sys
import zlib

base = Path(sys.argv[1])
for valid, name in [(True, "legacy-valid.img"), (False, "legacy-invalid.img")]:
    target = base.parent / name
    shutil.copyfile(base, target)
    path, contents = b"/home/user/legacy.txt", b"legacy preserved"
    data = b"\x01" + struct.pack("<H", len(path)) + path + struct.pack("<I", len(contents)) + contents if valid else b"invalid"
    header = bytearray(512)
    header[:8] = b"HKFS0001"
    struct.pack_into("<QQI", header, 8, 1, len(data), zlib.crc32(data))
    struct.pack_into("<I", header, 28, zlib.crc32(header[:28]))
    with target.open("r+b") as f:
        f.seek(2048 * 512)
        f.write(bytes(4096))
        f.seek(2048 * 512)
        f.write(header)
        f.seek((2048 + 16) * 512)
        f.write(data)