param([string]$Media='build/dvd60/GAMES.ZIP')
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$dir='build/qt76-esp'
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item -LiteralPath $Media -Destination "$dir/games.zip"
Copy-Item build/real-app-fixtures/busybox "$dir/busybox"
$started=Get-Date
$commands=@('hk offline-zip /mnt/disk0p1/games.zip featherpad','/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox test -s /usr/share/applications/featherpad.desktop && /mnt/disk0p1/busybox test -s /usr/bin/featherpad && /mnt/disk0p1/busybox test -s /usr/lib/x86_64-linux-gnu/qt5/plugins/platforms/libqxcb.so && echo RESOURCES_OK"','/mnt/disk0p1/busybox sh -c "/usr/bin/featherpad & /mnt/disk0p1/busybox sleep 60; /mnt/disk0p1/busybox ps"','echo DVD_DONE')
$steps=@(foreach($a in @('sendkey h','sendkey k','sendkey o','sendkey s')+(@('info status')*12)+@('screendump build/qt77-typed.ppm')){@{After='HKOS_X11_WINDOW';WaitForCapture=$true;Command=$a}})
Test-HkosBoot -MonitorSteps $steps -Name qt76 -Profile debug -CpuModel max -Cpus 2 -MemoryMB 3072 -TimeoutSeconds 900 -CaptureOnMarker 'HKOS_X11_WINDOW' -Commands $commands -Markers @('(?m)^DVD_DONE\s*$')
$log=Get-Content -Raw build/qt76.log
if ($log -notmatch 'DVD selected 139 pinned packages' -or $log -notmatch 'Unpacked featherpad_' -or $log -notmatch '(?m)^RESOURCES_OK\s*$' -or $log -notmatch 'HKOS_X11_WINDOW' -or $log -notmatch '(?m)^\s*\d+ root .*?(/usr/bin/featherpad)\s*$' -or $log -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PROCESS_EXIT .*code=(?!0\b)') {throw 'Failed DVD installation or launch'}
if ((Get-Item build/qt76-active.ppm).LastWriteTime -lt $started) {throw 'Stale X11 capture'}
python -c "from PIL import Image;Image.open('build/qt76-active.ppm').save('build/qt76.png')"
if ($LASTEXITCODE) {throw 'Cannot decode X11 capture'}



if ((Get-Item build/qt77-typed.ppm).LastWriteTime -lt $started) {throw 'Stale input capture'}
python -c "from PIL import Image,ImageChops; i=Image.open('build/qt77-typed.ppm');i.save('build/qt77-typed.png');a=Image.open('build/qt76-active.ppm');box=(301,222,336,242);d=ImageChops.difference(i.crop(box),a.crop(box)).convert('L');exit(0 if sum(d.histogram()[70:])>30 else 1)"
if ($LASTEXITCODE) {throw 'Expected typed text to change the first line at 1280x800'}
