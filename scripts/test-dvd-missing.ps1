param([string]$Media='build/dvd60/GAMES.ZIP')
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$dir='build/dvd-missing-esp'
New-Item -ItemType Directory -Force $dir | Out-Null
@'
import sys,zipfile
from pathlib import Path
names=[row.split()[0] for row in Path('user/dvd-packages.txt').read_text().splitlines() if 'libxcb1' in row.split()[2:]]
assert len(names)==8
dest=Path(sys.argv[2])
with zipfile.ZipFile(sys.argv[1]) as src, zipfile.ZipFile(dest/'games.zip','w') as first, zipfile.ZipFile(dest/'not-mounted.zip','w') as second:
    for name in names:
        (first if name.startswith('libxcb1_') else second).writestr(name,src.read(name))
    first.writestr('unrelated.deb',b'invalid')
'@ | python - $Media $dir
if ($LASTEXITCODE) {throw 'Failed to prepare split DVD fixture'}
Copy-Item build/real-app-fixtures/busybox "$dir/busybox"
$commands=@(
    'hk offline-zip /mnt/disk0p1/games.zip libxcb1',
    '/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox test ! -e /tmp/dvd-media && echo CLEAN_OK"',
    'echo DVD_DONE'
)
Test-HkosBoot -Name dvd-missing -Profile debug -CpuModel max -Cpus 2 -MemoryMB 3072 -TimeoutSeconds 320 -Commands $commands -Markers @('missing pinned DVD dependency','(?m)^CLEAN_OK\s*$','(?m)^DVD_DONE\s*$') -FailurePattern 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PANIC|DVD reading|Unpacked '
