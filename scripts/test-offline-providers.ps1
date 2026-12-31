$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
New-Item -ItemType Directory -Force build/virtual66-esp | Out-Null
Copy-Item build/real-app-fixtures/busybox build/virtual66-esp/busybox
@"
import runpy,zipfile,hashlib
from pathlib import Path
d=runpy.run_path('scripts/stage-dvd-dependencies.py')
names=d['resolve'](['libsidplay2'])
assert 'libgcc-s1' in names
for archive,skip in [('broken','libstdc++6'),('full',None)]:
 with zipfile.ZipFile('build/virtual66-esp/'+archive+'.zip','w') as z:
  for name in names:
   if name==skip:continue
   row=d['index'][name]
   src=d['cache']/Path(row['Filename']).name
   assert hashlib.sha256(src.read_bytes()).hexdigest()==row['SHA256']
   z.write(src,src.name)
"@ | python -
if ($LASTEXITCODE) {throw 'fixture error'}
Test-HkosBoot -Name virtual66 -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 500 -Commands @('hk offline-zip /mnt/disk0p1/broken.zip libsidplay2','/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox test ! -e /usr/lib/libsidplay2.so.1.0.1 && echo ABSENT_OK"','hk offline-zip /mnt/disk0p1/full.zip libsidplay2','/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox test -s /usr/lib/libsidplay2.so.1.0.1 && echo LIBRARY_OK"','echo VIRTUAL_DONE') -Markers @('offline package plan: Unsatisfiable','(?m)^ABSENT_OK\s*$','(?m)^Unpacked libgcc-s1_', '(?m)^Unpacked libsidplay2_', '(?m)^LIBRARY_OK\s*$','(?m)^VIRTUAL_DONE\s*$') -FailurePattern 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|unresolved dependencies'
if (((Get-Content build/virtual66.log -Raw) -split '(?m)^ABSENT_OK',2)[0] -match 'Unpacked ') {throw 'Partial installation'}
