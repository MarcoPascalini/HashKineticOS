$ErrorActionPreference='Stop'
Set-Location (Join-Path $PSScriptRoot '..')
. ./scripts/hkos.ps1
@'
import sys, shutil
from pathlib import Path
sys.path.insert(0,'scripts')
from gui_deps import resolve
root=Path('build/real-app-fixtures')
dest=Path('build/xeyes-ui-esp')
dest.mkdir(exist_ok=True)
files={}
for name,(_,data) in resolve(root/'debian',['usr/bin/xeyes']).items():
    key=Path(name).name
    if key in files and files[key]!=data:
        raise ValueError('conflicting dependency '+key)
    files[key]=data
for old in dest.iterdir():
    if old.name not in files and old.name not in ('busybox','EFI','HKOSKERNEL','INITRAMFS','NvVars'):
        raise ValueError('unexpected fixture '+str(old))
shutil.copyfile(root/'busybox',dest/'busybox')
for name,data in files.items():
    (dest/name).write_bytes(data)
'@ | python -
if ($LASTEXITCODE) {throw 'Failed to stage Xeyes'}
Test-HkosBoot -Name xeyes-ui -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 160 -CaptureOnMarker 'HKOS_X11_WINDOW' -Commands @('/mnt/disk0p1/busybox sh -c "export LC_ALL=C DISPLAY=:0 LD_LIBRARY_PATH=/mnt/disk0p1; /mnt/disk0p1/ld-linux-x86-64.so.2 /mnt/disk0p1/xeyes & /mnt/disk0p1/busybox sleep 15; /mnt/disk0p1/busybox ps"','echo XPROBE_DONE') -Markers @('(?m)^XPROBE_DONE\s*$')


$log=Get-Content -Raw build/xeyes-ui.log
if ($log -notmatch 'HKOS_X11_WINDOW .*size=150x100' -or $log -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PROCESS_EXIT .*name=xeyes |error while loading shared libraries') {
    throw 'Xeyes failed to stay open in HKOS'
}
@'
from PIL import Image
im=Image.open('build/xeyes-ui-active.ppm')
x,y=im.width//2,im.height//2
for left in (x-75,x):
    colors=dict((color,n) for n,color in im.crop((left,y-120,left+75,y+40)).getcolors(12000))
    if min(colors.get((v,v,v),0) for v in (0,255))<1800:
        raise SystemExit('Missing Xeyes outline or fill')
'@ | python -
if ($LASTEXITCODE) {throw 'Xeyes pixel validation failed'}
