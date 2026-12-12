# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""Create a NEW disposable native-ext4 fixture and verified backup, never a drive."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

if len(sys.argv) != 2:
    raise SystemExit("usage: create-native-ext4-test-image.py NEW_IMAGE")
destination = Path(sys.argv[1]).absolute()
backup = destination.with_name(destination.name + ".backup")
if destination.exists() or backup.exists() or destination.is_symlink() or backup.is_symlink():
    raise SystemExit("refused: fixture and backup must not already exist")
tools = [Path(os.environ[key]) for key in ("HKOS_MKE2FS", "HKOS_DEBUGFS", "HKOS_E2FSCK")]
if not all(p.is_absolute() and p.is_file() for p in tools):
    raise SystemExit("refused: absolute installed e2fsprogs tool paths required")
with tempfile.TemporaryDirectory(prefix=".hkos-native-", dir=destination.parent) as work:
    work = Path(work)
    image = work / "fixture.img"
    with image.open("xb") as f:
        f.truncate(32 * 1024 * 1024)
    subprocess.run([str(tools[0]), "-q", "-t", "ext4", "-b", "4096", "-F", "-O", "^orphan_file",
                    "-U", "484b4f53-2d45-5854-342d-575249544521", str(image), str((32 * 1024 * 1024 - 65536) // 4096)], check=True)
    (work / "payload").write_bytes(b"Do not modify this file.\n")
    subprocess.run([str(tools[1]), "-w", "-R", "write payload /untouched", str(image)], cwd=work, check=True)
    subprocess.run([str(tools[2]), "-f", "-n", str(image)], check=True)
    sha = hashlib.sha256(image.read_bytes()).hexdigest()
    saved = work / "backup.img"
    shutil.copyfile(image, saved)
    if hashlib.sha256(saved.read_bytes()).hexdigest() != sha:
        raise SystemExit("refused: fixture backup readback mismatch")
    for p in (image, saved):
        os.chmod(p, 0o600)
        with p.open("rb") as f:
            os.fsync(f.fileno())
    os.link(saved, backup)
    os.link(image, destination)
    if os.name == "posix":
        fd = os.open(destination.parent, os.O_RDONLY)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)
    print("Disposable native-ext4 fixture created; backup SHA-256:", sha)