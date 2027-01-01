param([string]$Media='build/dvd60/GAMES.ZIP')
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$dir='build/dvd-split-esp'
New-Item -ItemType Directory -Force $dir | Out-Null
@'
import sys,zipfile
from pathlib import Path
names=[row.split()[0] for row in Path('user/dvd-packages.txt').read_text().splitlines() if 'libxcb1' in row.split()[2:]]
assert len(names)==8
dest=Path(sys.argv[2])
with zipfile.ZipFile(sys.argv[1]) as src, zipfile.ZipFile(dest/'games.zip','w') as first, zipfile.ZipFile(dest/'MEDIAAPP.ZIP','w') as second:
    for name in names:
        (first if name.startswith('libxcb1_') else second).writestr(name,src.read(name))
    first.writestr('unrelated.deb',b'invalid')
'@ | python - $Media $dir
if ($LASTEXITCODE) {throw 'Failed to prepare split DVD fixture'}
Copy-Item build/real-app-fixtures/busybox "$dir/busybox"
$commands=@(
    'hk offline-zip /mnt/disk0p1/games.zip libxcb1',
    '/mnt/disk0p1/busybox sh -c "cd /usr/lib/x86_64-linux-gnu && /mnt/disk0p1/busybox test -s libxcb.so.1 && /mnt/disk0p1/busybox test -s libXau.so.6 && /mnt/disk0p1/busybox test -s libXdmcp.so.6 && /mnt/disk0p1/busybox test ! -e /usr/bin/featherpad && echo XCB_OK"',
    'echo DVD_DONE'
)
Test-HkosBoot -Name dvd-split -Profile debug -CpuModel max -Cpus 2 -MemoryMB 3072 -TimeoutSeconds 500 -Commands $commands -Markers @('DVD selected 8 pinned packages','DVD reading 7 packages from /mnt/disk0p1/MEDIAAPP.ZIP','Unpacked libxcb1_','(?m)^XCB_OK\s*$','(?m)^DVD_DONE\s*$') -FailurePattern 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PANIC'
