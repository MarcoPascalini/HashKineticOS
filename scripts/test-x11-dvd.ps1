param([switch]$VerifySave, [ValidateSet('xcalc','xclock','xlogo','xcutsel','xedit')]
      [string[]]$Applications = @('xcalc','xclock','xlogo','xcutsel','xedit'))
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
@'
import sys,zipfile,runpy,shutil
from pathlib import Path
sys.path.insert(0,'scripts')
import gui_deps
d=runpy.run_path('scripts/audit-dvd.py')
src=Path('build/real-app-fixtures')
dest=Path('build/x11-batch-esp')
dest.mkdir(exist_ok=True)
shutil.copyfile(src/'busybox',dest/'busybox')
with zipfile.ZipFile('dvd/GAMES.ZIP') as z:
    name=next(n for n in z.namelist() if n.startswith('x11-apps_'))
    if z.read(name)!=(src/'debian'/name).read_bytes():raise ValueError('DVD differs')
    with z.open(name) as f,d['deb_payload'](f) as tar:
        apps=[m.name.removeprefix('./') for m in tar if m.isfile() and m.name.startswith('./usr/bin/') and gui_deps.elf(tar.extractfile(m).read())]
    with z.open(name) as f,d['deb_payload'](f) as tar:
        for m in tar:
            if m.isfile() and m.name.startswith('./usr/lib/X11/xedit/'):
                target=dest/'xedit-data'/m.name.removeprefix('./usr/lib/X11/xedit/')
                if not target.resolve().is_relative_to((dest/'xedit-data').resolve()):
                    raise ValueError(m.name)
                target.parent.mkdir(exist_ok=True,parents=True)
                target.write_bytes(tar.extractfile(m).read())
            if m.isfile() and m.name.startswith('./etc/X11/app-defaults/') and len(Path(m.name).parts)==4:
                (dest/"defaults").mkdir(exist_ok=True)
                (dest/"defaults"/Path(m.name).name).write_bytes(tar.extractfile(m).read())

seen={}
for path,(_,data) in gui_deps.resolve(src/'debian',apps).items():
    key=Path(path).name
    if key in seen and seen[key]!=data:raise ValueError('conflicting dependency '+key)
    seen[key]=data
    (dest/key).write_bytes(data)
'@ | python -
if ($LASTEXITCODE) {throw 'Failed to stage X11 apps'}
foreach ($app in $Applications) {
    $started=Get-Date
    $prepare=@()
    if ($app -eq 'xedit') {
        $prepare=@('/mnt/disk0p1/busybox mkdir -p /usr/lib/X11/xedit',
            '/mnt/disk0p1/busybox cp -R /mnt/disk0p1/xedit-data/lisp /usr/lib/X11/xedit/',
            '/mnt/disk0p1/busybox test -s /usr/lib/X11/xedit/lisp/lisp.lsp')
    }
    if ($VerifySave -and $app -eq 'xedit') {
        $prepare+='/mnt/disk0p1/busybox touch /tmp/test.txt'
        $actions=@('mouse_move -200 -75','mouse_button 1','mouse_button 0','sendkey h','sendkey k','sendkey o','sendkey s','sendkey ret')+(@('info status')*5)+@('screendump build/edit72-typed.ppm','mouse_move -36 -158','mouse_button 1','mouse_button 0')+(@('info status')*7)+@('screendump build/edit72-saved.ppm')
        $steps=@(foreach($a in $actions){@{After='HKOS_X11_WINDOW';WaitForCapture=$true;Command=$a}})
        Test-HkosBoot -MonitorSteps $steps -Name x11-batch -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 200 -CaptureOnMarker 'HKOS_X11_WINDOW' -Commands ($prepare + @(('/mnt/disk0p1/busybox sh -c "cd /mnt/disk0p1; export XFILESEARCHPATH=/mnt/disk0p1/defaults/%N DISPLAY=:0 LC_ALL=C LD_LIBRARY_PATH=/mnt/disk0p1; ./ld-linux-x86-64.so.2 ./{0} /tmp/test.txt & ./busybox sleep 30; ./busybox ps; ./busybox cat /tmp/test.txt"' -f $app),'echo CHECK_DONE')) -Markers @('(?m)^CHECK_DONE\s*$')
    } else {
        Test-HkosBoot -Name x11-batch -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 200 -CaptureOnMarker 'HKOS_X11_WINDOW' -Commands ($prepare + @(('/mnt/disk0p1/busybox sh -c "cd /mnt/disk0p1; export XFILESEARCHPATH=/mnt/disk0p1/defaults/%N DISPLAY=:0 LC_ALL=C LD_LIBRARY_PATH=/mnt/disk0p1; ./ld-linux-x86-64.so.2 ./{0} & ./busybox sleep 15; ./busybox ps"' -f $app),'echo CHECK_DONE')) -Markers @('(?m)^CHECK_DONE\s*$')
    }
    $log=Get-Content -Raw build/x11-batch.log
    Copy-Item build/x11-batch.log "build/$app-dvd.log"
    $argsPattern=''
    if ($VerifySave -and $app -eq 'xedit') {
        $argsPattern=' /tmp/test\.txt'
        if ($log -notmatch '(?m)^hkos\s*$') {throw 'xedit save did not persist typed text'}
    }
    if ($log -match 'HKOS_X11_UNHANDLED op=(69|101)\b') {
        throw "$app issued an unhandled X11 polygon or keyboard mapping request"
    }
    if ($log -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PROCESS_EXIT .*code=(?!0\b)' -or
        $log -notmatch ('(?m)^\s*\d+ root .*ld-linux-x86-64.so.2 \./'+$app+$argsPattern+'\s*$') -or
        $log -notmatch 'HKOS_X11_WINDOW' -or (Get-Item build/x11-batch-active.ppm).LastWriteTime -lt $started) {
        throw "$app did not stay open and present a fresh frame"
    }
    # The debug desktop centers clients at 1280x800. Inspect inside the
    # client, away from the title bar and borders.
    @'
import sys
from PIL import Image
app=sys.argv[1]
with Image.open('build/x11-batch-active.ppm') as im:
    if im.size!=(1280,800):raise SystemExit('Unexpected test resolution')
    im.save('build/'+app+'-dvd.png')
    if app=='xlogo':
        boxes=[(594,334,684,377),(594,378,684,421)]
    elif app=='xcutsel':
        boxes=[(566,y,711,y+20) for y in (340,366,392)]
    elif app=='xedit':
        boxes=[(347,159,466,178),(475,181,810,199),(348,202,800,220),(530,253,658,269)]
    else:
        boxes=([(570,310,710,365),(570,399,710,449)] if app=='xclock' else
           [(540,245,740,369),(540,425,740,550)])
    for box in boxes:
        colors=im.crop(box).convert('L').histogram()
        if sum(colors[:40])<35 or sum(colors[220:])<(900 if app in ("xcutsel","xlogo","xedit") else 2000):
            raise SystemExit('Missing X11 client drawing: '+app)
'@ | python - $app
    if ($LASTEXITCODE) {throw "$app pixel check failed"}
}
