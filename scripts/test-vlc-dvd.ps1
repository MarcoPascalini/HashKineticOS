param([switch]$ResourcesOnly)
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
@"
import io, shutil, zipfile
from pathlib import Path
p=Path('build/vlc-stage-esp')
p.mkdir(exist_ok=True)
shutil.copyfile('build/real-app-fixtures/busybox',p/'busybox')
with zipfile.ZipFile('dvd/WIN_APPS.ZIP') as z, zipfile.ZipFile(io.BytesIO(z.read('vlc-3.0.21-win64.zip'))) as v:
    paths=['vlc.exe','libvlc.dll','libvlccore.dll','plugins/text_renderer/libsapi_plugin.dll','locale/ro/LC_MESSAGES/vlc.mo','lua/sd/icecast.luac']
    for name in paths:v.extract('vlc-3.0.21/'+name,p)
    lines=['cd /mnt/disk0p1 || exit 1']+['./busybox cmp vlc-3.0.21/'+name+' /Applications/vlc.exe/'+name+' || exit 1' for name in paths]+['echo VLC_BYTES_MATCH']
    (p/'check.sh').write_bytes(('\n'.join(lines)+'\n').encode())
"@ | python -
if ($LASTEXITCODE) {throw 'Failed to stage VLC resource sample'}
$commands=@('hk portable /mnt/disk0p1/vlc-3.0.21/vlc.exe','/mnt/disk0p1/busybox sh /mnt/disk0p1/check.sh')
$markers=@('(?m)^VLC_BYTES_MATCH\s*$','(?m)^VLC_DONE\s*$')
if (!$ResourcesOnly) {
    $commands+=@('vlc --version','/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox grep -F 3.0.21 /home/user/vlc-help.txt && echo VLC_OUTPUT_MATCH"')
    $markers+='(?m)^VLC_OUTPUT_MATCH\s*$'
    $markers+='HKOS_PROCESS_EXIT .*name=vlc\.exe code=0\b'
}
$commands+='echo VLC_DONE'
Test-HkosBoot -MonitorSteps @(@{After="Press the RETURN key"; SerialInput="`r"}) -Name vlc-stage -Profile debug -CpuModel max -Cpus 2 -MemoryMB 2048 -TimeoutSeconds 600 -Commands $commands -Markers $markers -FailurePattern 'HKOS_WIN_MSGBOX [^\r\n]*Assertion|HKOS_USER_FAULT|HKOS_CALLBACK_FAIL|HKOS_WIN_UNIMPLEMENTED|HKOS_PROCESS_EXIT [^\r\n]*code=(?!0\b)'
