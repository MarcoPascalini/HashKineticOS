# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-04: AHCI + GPT + HKFS2 journaled filesystem. Boot 1 formats a blank disk
# and saves files; boot 2 must restore them and save more; boot 3 checks the
# second change; boot 4 corrupts the superblock and the volume must be refused
# (left untouched) instead of being reformatted.
param([int]$TimeoutSeconds = 120, [switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
$disk = Join-Path $script:Root 'build\storage-test.img'
$f = [System.IO.File]::Create($disk); $f.SetLength(64MB); $f.Close()
Test-HkosBoot -Name 'storage-1' -Disk $disk -CpuModel max -TimeoutSeconds $TimeoutSeconds -Commands @('echo survives reboot > /home/user/Documents/persist.txt', 'sync') `
    -Markers @('HKOS_STORAGE_FORMATTED', 'HKOS_FS_FORMATTED', 'HKOS_PERSIST_MOUNTED disk=\d+ fs=HKFS2', 'HKOS_SWAP_DISK_OK slots=', 'HKOS_SWAP_DISK_ROUNDTRIP ok', 'saved to disk \(\d+ changes\)')
Test-HkosBoot -Name 'storage-2' -Disk $disk -CpuModel max -TimeoutSeconds $TimeoutSeconds -Commands @('stat /home/user/Documents/persist.txt', 'cat /home/user/Documents/persist.txt', 'chmod 600 /home/user/Documents/persist.txt', 'echo second > /home/user/b.txt', 'chmod 600 /home/user/b.txt', 'rm /home/user/Documents/persist.txt', 'sync') `
    -Markers @('HKOS_GPT_OK', 'HKOS_PERSIST_MOUNTED disk=\d+ fs=HKFS2 restored=[1-9]', 'backing=true loaded=false', '(?m)^survives reboot', 'saved to disk')
Test-HkosBoot -Name 'storage-3' -Disk $disk -CpuModel max -TimeoutSeconds $TimeoutSeconds -Commands @('stat /home/user/b.txt', 'cat /home/user/b.txt', 'cat /home/user/Documents/persist.txt') `
    -Markers @('mode=600', 'backing=true loaded=false', '(?m)^second', 'cat: .*no such file')
$before = [System.IO.File]::ReadAllBytes($disk)
$fs = [System.IO.File]::OpenWrite($disk); $fs.Seek((2048 * 512) + 20, 'Begin') | Out-Null; $fs.WriteByte(0x5A); $fs.Close()
$damagedHash = (Get-FileHash $disk -Algorithm SHA256).Hash
Test-HkosBoot -Name 'storage-4' -Disk $disk -TimeoutSeconds $TimeoutSeconds -Markers @('HKOS_FS_MOUNT_REFUSED Corrupt')
if ((Get-FileHash $disk -Algorithm SHA256).Hash -ne $damagedHash) { throw 'Damaged volume was modified' }
# Erasing only the superblock must never make existing data look blank.
$fs = [System.IO.File]::OpenWrite($disk); $fs.Seek(2048 * 512, 'Begin') | Out-Null; $fs.Write([byte[]]::new(4096), 0, 4096); $fs.Close()
$zeroHeaderHash = (Get-FileHash $disk -Algorithm SHA256).Hash
Test-HkosBoot -Name 'storage-zero-header' -Disk $disk -TimeoutSeconds $TimeoutSeconds -Markers @('HKOS_FS_MOUNT_REFUSED Corrupt')
if ((Get-FileHash $disk -Algorithm SHA256).Hash -ne $zeroHeaderHash) { throw 'Zero-header damaged volume was modified' }
# Unknown data can be anywhere, not just at a known filesystem signature.
$unknown = Join-Path $script:Root 'build\storage-unknown-tail.img'
$f = [System.IO.File]::Create($unknown); $f.SetLength(64MB); $f.Seek(64MB - 1, 'Begin') | Out-Null; $f.WriteByte(0xA5); $f.Close()
$unknownHash = (Get-FileHash $unknown -Algorithm SHA256).Hash
Test-HkosBoot -Name 'storage-unknown-tail' -Disk $unknown -TimeoutSeconds $TimeoutSeconds -Markers @('HKOS_STORAGE_FOREIGN_DISK', 'HKOS_PERSIST_NONE')
if ((Get-FileHash $unknown -Algorithm SHA256).Hash -ne $unknownHash) { throw 'Unknown volume data was modified' }
& $script:Python (Join-Path $script:Root 'scripts\create-legacy-test-images.py') $disk
if ($LASTEXITCODE -ne 0) { throw 'Legacy fixture generation failed' }
foreach ($kind in 'valid', 'invalid') {
    $legacy = Join-Path $script:Root "build\legacy-$kind.img"
    $hash = (Get-FileHash $legacy -Algorithm SHA256).Hash
    if ($kind -eq 'valid') {
        Test-HkosBoot -Name 'storage-legacy-valid' -Disk $legacy -TimeoutSeconds $TimeoutSeconds -Commands @('cat /home/user/legacy.txt') -Markers @('HKOS_FS_LEGACY_READONLY restored=1', '(?m)^legacy preserved')
    } else {
        Test-HkosBoot -Name 'storage-legacy-invalid' -Disk $legacy -TimeoutSeconds $TimeoutSeconds -Markers @('HKOS_FS_MOUNT_REFUSED legacy snapshot damaged')
    }
    if ((Get-FileHash $legacy -Algorithm SHA256).Hash -ne $hash) { throw "Legacy $kind volume was modified" }
}
