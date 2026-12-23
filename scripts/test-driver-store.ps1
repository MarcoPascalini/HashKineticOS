param([switch]$NoBuild,[switch]$RebootOnly)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
$lab=Join-Path $script:Root 'build/driver-lab'
if (!$NoBuild) {
    python (Join-Path $PSScriptRoot 'driver-fixtures.py')
    if ($LASTEXITCODE) {throw 'fixture build failed'}
    $oldRepo=$env:HKOS_DRIVER_REPOSITORY
    $env:HKOS_DRIVER_REPOSITORY='/mnt/disk1p1'
    $oldKey=$env:HKOS_DRIVER_PUBLIC_KEY
    try {
        $env:HKOS_DRIVER_PUBLIC_KEY=(Get-Content "$lab/public.txt" -Raw).Trim()
        Build-Hkos release
    } finally { $env:HKOS_DRIVER_PUBLIC_KEY=$oldKey; $env:HKOS_DRIVER_REPOSITORY=$oldRepo }
}
$disk=Join-Path $lab ('test-'+(Get-Content "$lab/public.txt" -Raw).Trim().Substring(0,16)+'.img')
if (!$RebootOnly) {
    $file=[IO.File]::Open($disk,'CreateNew','Write')
    try {$file.SetLength(128MB)} finally {$file.Dispose()}
    $esp=New-HkosEsp 'drivers-install-esp' release
    Copy-Item "$lab/*.hkd" $esp
    Copy-Item "$lab/index.hki" $esp
    Test-HkosBoot -Profile release -Name drivers-install -Disk $disk -DiskBus nvme -Cpus 4 -CpuModel max -MemoryMB 1024 -TimeoutSeconds 320 -ExtraArgs @('-device','virtio-gpu-pci','-audiodev','none,id=silent','-device','intel-hda','-device','hda-duplex,audiodev=silent') -Commands @(
    'hk driver inventory','hk driver list','hk driver install /mnt/disk1p1/a.hkd','hk driver pin sample.sys','hk driver install /mnt/disk1p1/b.hkd','hk driver unpin sample.sys','hk driver install /mnt/disk1p1/b.hkd','hk driver verify','hk driver quarantine sample.sys','hk driver install /mnt/disk1p1/b.hkd','hk driver unquarantine sample.sys','hk driver status sample.sys','hk driver install /mnt/disk1p1/c.hkd','hk driver install /mnt/disk1p1/ahcilin.hkd','hk driver install /mnt/disk1p1/r8169.hkd','hk driver install /mnt/disk1p1/nvwin.hkd','hk driver install /mnt/disk1p1/usbhid.hkd','hk driver install /mnt/disk1p1/smbwin.hkd','hk driver install /mnt/disk1p1/bound.hkd','hk driver install /mnt/disk1p1/bad.hkd','hk driver install /mnt/disk1p1/revoked.hkd','hk driver install /mnt/disk1p1/a.hkd','hk driver config online off','hk driver config network metered','hk driver config metered block','hk driver config show','sync','echo DRV_DONE') -Markers @('HKOS_DRIVER_AUTO pci:8086:2930:0c05 smbtest.ko staged active=no','HKOS_PNP_READY driver=intel-hda','HKOS_PNP_READY driver=virtio-gpu','stor:','acpi:','Pinned sample.sys at version 1','driver is pinned by administrator','Unpinned sample.sys','HKOS_DRIVER_VERIFY checked=','HKOS_DRIVER_QUARANTINED sample.sys version=2 rolled_back=true','driver version is quarantined','Unquarantined sample.sys','HKOS_DRIVER_STAGED sample.sys version=1','HKOS_DRIVER_STAGED sample.sys version=2','HKOS_DRIVER_STAGED sample.ko version=1','HKOS_DRIVER_STAGED ahcilin.ko version=1','HKOS_DRIVER_STAGED r8169.ko version=1','HKOS_DRIVER_STAGED nvwin.sys version=1','HKOS_DRIVER_STAGED usbhid.ko version=1','HKOS_DRIVER_STAGED smbwin.sys version=1','HKOS_DRIVER_STAGED bound.sys version=1','driver signature rejected','driver package is revoked','rollback=true','driver downgrade or replay','auto_online: false','metered_network: true','(?m)^DRV_DONE')
    if (Select-String -Quiet -Path "$script:Root/build/drivers-install.log" -Pattern 'HKOS_DRIVER_AUTO .*bound.sys') {throw 'already bound audio controller matched'}
}
Test-HkosBoot -Profile release -Name drivers-reboot -Disk $disk -DiskBus nvme -Cpus 4 -CpuModel max -MemoryMB 1024 -TimeoutSeconds 240 -Commands @('hk driver status smbtest.ko','hk driver status sample.sys','hk driver status sample.ko','hk driver list') -Markers @('HKOS_DRIVER_STAGED smbtest.ko version=1','HKOS_DRIVER_STAGED sample.sys version=1 bytes=\d+ rollback=true','HKOS_DRIVER_STAGED sample.ko version=1')
