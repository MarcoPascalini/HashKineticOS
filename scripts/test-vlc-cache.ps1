$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
@"
import io, shutil, zipfile
from pathlib import Path
p=Path('build/vlc-cache-esp')
p.mkdir(exist_ok=True)
shutil.copyfile('build/real-app-fixtures/busybox',p/'busybox')
with zipfile.ZipFile('dvd/WIN_APPS.ZIP') as z, zipfile.ZipFile(io.BytesIO(z.read('vlc-3.0.21-win64.zip'))) as v:
    for name in ['vlc-cache-gen.exe','libvlc.dll','libvlccore.dll','plugins/text_renderer/libsapi_plugin.dll']:
        v.extract('vlc-3.0.21/'+name,p)
"@ | python -
if ($LASTEXITCODE) {throw 'Failed staging VLC cache generator'}
# The installed app belongs to the administrator. Build a cache in a writable copy.
Test-HkosBoot -Name vlc-cache -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 320 -Commands @('hk portable /mnt/disk0p1/vlc-3.0.21/vlc-cache-gen.exe','/mnt/disk0p1/busybox cp -R /Applications/vlc-cache-gen.exe/plugins /tmp/plugins','vlc-cache-gen C:/tmp/plugins','/mnt/disk0p1/busybox ls -la /tmp/plugins','/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox test -s /tmp/plugins/plugins.dat && echo CACHE_READY"','echo CACHE_DONE') -Markers @('(?m)^CACHE_READY\s*$','(?m)^CACHE_DONE\s*$','HKOS_PROCESS_EXIT .*name=vlc-cache-gen.exe code=0\b') -FailurePattern 'HKOS_USER_FAULT|HKOS_WIN_UNIMPLEMENTED|HKOS_PROCESS_EXIT [^\r\n]*code=(?!0\b)'
