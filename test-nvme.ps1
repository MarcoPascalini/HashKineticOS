# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-05: NVMe controller + namespace, used for HKFS2 persistence across a reboot.
param([int]$TimeoutSeconds = 120, [switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
$img = Join-Path $script:Root 'build\nvme-test.img'
$f = [System.IO.File]::Create($img); $f.SetLength(64MB); $f.Close()
Test-HkosBoot -Name 'nvme-1' -Disk $img -DiskBus nvme -CpuModel 'max' -TimeoutSeconds $TimeoutSeconds -Commands @('devices', 'echo stored on nvme > /home/user/n.txt', 'sync') `
    -Markers @('HKOS_NVME_DISK sectors=131072', 'disk0  NVMe  64 MiB', 'HKOS_FS_FORMATTED', 'saved to disk')
Test-HkosBoot -Name 'nvme-2' -Disk $img -DiskBus nvme -CpuModel 'max' -TimeoutSeconds $TimeoutSeconds -Commands @('cat /home/user/n.txt') `
    -Markers @('HKOS_PERSIST_MOUNTED disk=0 fs=HKFS2 restored=[1-9]', '(?m)^stored on nvme')
