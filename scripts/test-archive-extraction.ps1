$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
@'
import zipfile,pathlib,shutil
p=pathlib.Path('build/zip-extract-esp')
p.mkdir(exist_ok=True)
with zipfile.ZipFile('dvd/GAMES.ZIP') as z:
    for name in ('7z.exe','7z.dll'):z.extract(name,p)
shutil.copyfile('build/real-app-fixtures/busybox',p/'busybox')
with zipfile.ZipFile(p/'sample.zip','w',zipfile.ZIP_DEFLATED) as z:
    for name,src in [('check.txt','check.txt'),('Documents/report.bin','report.bin')]:
        data=b'Hello HKOS' if src.endswith('txt') else bytes(range(256))*127
        z.writestr(name,data)
        (p/src).write_bytes(data)
'@ | python -
if ($LASTEXITCODE) {throw 'Failed to prepare archive'}
Test-HkosBoot -Name zip-extract -Profile debug -CpuModel max -Cpus 2 -MemoryMB 2048 -TimeoutSeconds 200 -Commands @('hk portable /mnt/disk0p1/7z.exe','7z x /mnt/disk0p1/sample.zip -o/tmp/check -y','/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox cmp /mnt/disk0p1/check.txt /tmp/check/check.txt && /mnt/disk0p1/busybox cmp /mnt/disk0p1/report.bin /tmp/check/Documents/report.bin && echo BYTES_MATCH"','echo EXTRACT_DONE') -Markers @('(?m)^EXTRACT_DONE\s*$')
$log=Get-Content -Raw build/zip-extract.log
if ($log -notmatch '(?m)^BYTES_MATCH\s*$' -or $log -notmatch 'HKOS_PROCESS_EXIT .*name=7z\.exe code=0\b' -or $log -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_CALLBACK_FAIL|HKOS_PROCESS_EXIT .*code=(?!0\b)') {
    throw 'Archive extraction or guest byte comparison failed'
}
