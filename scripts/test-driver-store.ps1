param([switch]$NoBuild,[switch]$RebootOnly)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
$lab=Join-Path $script:Root 'build/driver-lab'
if (!$NoBuild) {
    python (Join-Path $PSScriptRoot 'driver-fixtures.py')
    if ($LASTEXITCODE) {throw 'fixture build failed'}
    $oldKey=$env:HKOS_DRIVER_PUBLIC_KEY
    try {
        $env:HKOS_DRIVER_PUBLIC_KEY=(Get-Content "$lab/public.txt" -Raw).Trim()
        Build-Hkos release
    } finally { $env:HKOS_DRIVER_PUBLIC_KEY=$oldKey }
}
$disk=Join-Path $lab ('test-'+(Get-Content "$lab/public.txt" -Raw).Trim().Substring(0,16)+'.img')
if (!$RebootOnly) {
    $file=[IO.File]::Open($disk,'CreateNew','Write')
    try {$file.SetLength(128MB)} finally {$file.Dispose()}
    $esp=New-HkosEsp 'drivers-install-esp' release
    Copy-Item "$lab/*.hkd" $esp
    Test-HkosBoot -Profile release -Name drivers-install -Disk $disk -DiskBus nvme -CpuModel max -MemoryMB 1024 -TimeoutSeconds 320 -ExtraArgs @('-device','virtio-gpu-pci','-audiodev','none,id=silent','-device','intel-hda','-device','hda-duplex,audiodev=silent') -Commands @(
    'hk driver install /mnt/disk1p1/a.hkd','hk driver install /mnt/disk1p1/b.hkd','hk driver install /mnt/disk1p1/c.hkd','hk driver install /mnt/disk1p1/bad.hkd','hk driver rollback sample.sys','hk driver install /mnt/disk1p1/a.hkd','sync','echo DRV_DONE') -Markers @('HKOS_PNP_READY driver=intel-hda','HKOS_PNP_READY driver=virtio-gpu','HKOS_DRIVER_STAGED sample.sys version=1','HKOS_DRIVER_STAGED sample.sys version=2','HKOS_DRIVER_STAGED sample.ko version=1','driver signature rejected','rollback=true','driver downgrade or replay','(?m)^DRV_DONE')
}
Test-HkosBoot -Profile release -Name drivers-reboot -Disk $disk -DiskBus nvme -CpuModel max -MemoryMB 1024 -TimeoutSeconds 240 -Commands @('hk driver status sample.sys','hk driver status sample.ko') -Markers @('HKOS_DRIVER_STAGED sample.sys version=1 bytes=\d+ rollback=true','HKOS_DRIVER_STAGED sample.ko version=1')

