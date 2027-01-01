param([string]$Media='build/dvd60/GAMES.ZIP')
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$dir='build/dvd-xcb-esp'
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item -LiteralPath $Media -Destination "$dir/games.zip"
Copy-Item build/real-app-fixtures/busybox "$dir/busybox"
$commands=@(
    'hk offline-zip /mnt/disk0p1/games.zip libxcb1',
    '/mnt/disk0p1/busybox sh -c "cd /usr/lib/x86_64-linux-gnu && /mnt/disk0p1/busybox test -s libxcb.so.1 && /mnt/disk0p1/busybox test -s libXau.so.6 && /mnt/disk0p1/busybox test -s libXdmcp.so.6 && /mnt/disk0p1/busybox test ! -e /usr/bin/featherpad && echo XCB_OK"',
    'echo DVD_DONE'
)
Test-HkosBoot -Name dvd-xcb -Profile debug -CpuModel max -Cpus 2 -MemoryMB 3072 -TimeoutSeconds 500 -Commands $commands -Markers @('DVD selected 8 pinned packages','Unpacked libxcb1_','(?m)^XCB_OK\s*$','(?m)^DVD_DONE\s*$') -FailurePattern 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PANIC'
