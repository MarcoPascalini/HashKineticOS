param([string]$Media='build/dvd60/GAMES.ZIP')
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$dir='build/calc75-esp'
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item -LiteralPath $Media -Destination "$dir/games.zip"
Copy-Item build/real-app-fixtures/busybox "$dir/busybox"
$started=Get-Date
$commands=@('hk offline-zip /mnt/disk0p1/games.zip galculator','/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox test -s /usr/share/applications/galculator.desktop && /mnt/disk0p1/busybox test -s /usr/bin/galculator && /mnt/disk0p1/busybox test -s /usr/share/icons/hicolor/48x48/apps/galculator.png && echo RESOURCES_OK"','/mnt/disk0p1/busybox sh -c "/usr/bin/galculator & /mnt/disk0p1/busybox sleep 60; /mnt/disk0p1/busybox ps"','echo DVD_DONE')
# Click 5, AC, 2, +, 3, = on the 1280x800 debug desktop.
$actions=@()
$x=640
$y=400
foreach ($point in @(@(574,446,'five'),@(717,320,'clear'),@(574,486,'two'),@(704,526,''),@(639,486,'three'),@(770,506,'result'))) {
    $actions+=@("mouse_move $($point[0]-$x) $($point[1]-$y)",'info status','mouse_button 1','mouse_button 0')
    $x=$point[0]
    $y=$point[1]
    $actions+=@('info status')*6
    if ($point[2]) { $actions+="screendump build/calc75-$($point[2]).ppm" }
}
$steps=@(foreach($a in $actions){@{After='HKOS_X11_WINDOW';WaitForCapture=$true;Command=$a}})
Test-HkosBoot -MonitorSteps $steps -Name calc75 -Profile debug -CpuModel max -Cpus 2 -MemoryMB 3072 -TimeoutSeconds 900 -CaptureOnMarker 'HKOS_X11_WINDOW' -Commands $commands -Markers @('(?m)^DVD_DONE\s*$')
$log=Get-Content -Raw build/calc75.log
if ($log -notmatch 'DVD selected 140 pinned packages' -or $log -notmatch 'Unpacked galculator_' -or $log -notmatch '(?m)^RESOURCES_OK\s*$' -or $log -notmatch 'HKOS_X11_WINDOW' -or $log -notmatch '(?m)^\s*\d+ root .*?(/usr/bin/galculator)\s*$' -or $log -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PROCESS_EXIT .*code=(?!0\b)') {throw 'Failed DVD installation or launch'}
if ((Get-Item build/calc75-active.ppm).LastWriteTime -lt $started) {throw 'Stale X11 capture'}
python -c "from PIL import Image;Image.open('build/calc75-active.ppm').save('build/calc75.png')"
if ($LASTEXITCODE) {throw 'Cannot decode X11 capture'}

foreach ($capture in 'five','clear','two','three','result') {
    if ((Get-Item "build/calc75-$capture.ppm").LastWriteTime -lt $started) {throw "Stale $capture frame"}
}
@'
from PIL import Image
def display(name):
    with Image.open('build/calc75-'+name+'.ppm') as im:
        im.save('build/calc75-'+name+'.png')
        return im.crop((485,242,794,286)).convert('L').point(lambda p: 255 if p>128 else 0).tobytes()
five,clear,two,three,result=map(display,['five','clear','two','three','result'])
if len({clear,two,three,five}) != 4 or result != five:
    raise SystemExit('2 + 3 failed the display comparison')
print('PASS: 2 + 3 matched direct 5')
'@ | python -
if ($LASTEXITCODE) {throw 'Calculator interaction failed'}
