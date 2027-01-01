param([switch]$StartMenu,[string]$Media='build/dvd60/GAMES.ZIP')
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$dir='build/dvd73-esp'
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item -LiteralPath $Media -Destination "$dir/games.zip"
Copy-Item build/real-app-fixtures/busybox "$dir/busybox"
$started=Get-Date
$commands=@('hk offline-zip /mnt/disk0p1/games.zip x11-apps','/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox test -s /usr/lib/X11/xedit/lisp/lisp.lsp && /mnt/disk0p1/busybox test -s /usr/bin/xedit && echo RESOURCES_OK"','/mnt/disk0p1/busybox sh -c "export DISPLAY=:0 LC_ALL=C; /usr/bin/xedit & /mnt/disk0p1/busybox sleep 15; /mnt/disk0p1/busybox ps"','echo DVD_DONE')
$steps=@()
if ($StartMenu) {
    $commands[2]='/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox test -s /usr/share/applications/hkos-xedit.desktop && echo MENU_READY; /mnt/disk0p1/busybox sleep 30; /mnt/disk0p1/busybox ps"'
    $actions=@('sendkey meta_l')+(@('info status')*4)+@('sendkey x','sendkey e','sendkey d','sendkey i','sendkey t')+(@('info status')*4)+@('screendump build/dvd73-menu.ppm','sendkey ret')
    $steps=@(foreach($a in $actions){@{After='(?m)^MENU_READY\s*$';Command=$a}})
}
Test-HkosBoot -MonitorSteps $steps -Name dvd73 -Profile debug -CpuModel max -Cpus 2 -MemoryMB 3072 -TimeoutSeconds 900 -CaptureOnMarker 'HKOS_X11_WINDOW' -Commands $commands -Markers @('(?m)^DVD_DONE\s*$')
$log=Get-Content -Raw build/dvd73.log
if ($StartMenu -and ($log -notmatch '(?m)^MENU_READY\s*$' -or $log -notmatch 'HKOS_START_LINUX_APPS count=[1-9]')) {throw 'Start menu registration failed'}
if ($log -notmatch 'DVD selected 52 pinned packages' -or $log -notmatch 'Unpacked x11-apps_' -or $log -notmatch '(?m)^RESOURCES_OK\s*$' -or $log -notmatch 'HKOS_X11_WINDOW' -or $log -notmatch '(?m)^\s*\d+ root .*?(/usr/bin/xedit)\s*$' -or $log -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PROCESS_EXIT .*code=(?!0\b)') {throw 'Failed DVD installation or launch'}
if ((Get-Item build/dvd73-active.ppm).LastWriteTime -lt $started) {throw 'Stale X11 capture'}
python -c "from PIL import Image;Image.open('build/dvd73-active.ppm').save('build/dvd73.png')"
if ($LASTEXITCODE) {throw 'Cannot decode X11 capture'}
