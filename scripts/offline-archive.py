"""Create the standalone offline tools ZIP using the exact ELF shipped in the boot archive."""
from pathlib import Path
import sys
import tarfile
import zipfile

root = Path(__file__).resolve().parents[1]
with zipfile.ZipFile(Path(sys.argv[1]) / 'TOOLS.ZIP', 'x', zipfile.ZIP_DEFLATED) as z:
    with tarfile.open(root / 'build/initramfs.tar') as tar:
        z.writestr('offline', tar.extractfile('bin/offline').read())
    for name in ['HELP.txt','LICENSES.txt','Cargo.lock','Cargo.toml','src/main.rs']:
        z.write(root / 'offline' / name, name)
    z.write(root / 'LICENSE','LICENSE')
