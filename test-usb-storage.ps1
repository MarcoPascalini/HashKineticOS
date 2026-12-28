# Uses only a new sparse image. Never supply a host disk.
param([string]$ProjectRoot=$PSScriptRoot, [int]$TimeoutSeconds=180, [switch]$NoBuild)
$ErrorActionPreference='Stop'
. (Join-Path $ProjectRoot 'scripts/hkos.ps1')
if (!$NoBuild) { Build-Hkos debug usb-storage-test }
$receipt = Get-Content -Raw (Join-Path $script:Root 'build/kernel-debug-identity.json') | ConvertFrom-Json
if ($receipt.kernelFeatures -ne 'usb-storage-test') { throw 'Expected usb-storage-test kernel' }
foreach ($bus in 'uas','bot') {
    $disk=Join-Path $script:Root ('build/usb-'+[guid]::NewGuid().ToString('N')+'.img')
    $f=[IO.File]::Open($disk,'CreateNew')
    try {
        $f.SetLength(32MB)
        $label=[Text.Encoding]::ASCII.GetBytes('HKOS-QEMU-USB-SCRATCH-129')
        $f.Write($label,0,$label.Length)
    } finally { $f.Dispose() }
    $extra=@('-device','qemu-xhci,id=xhci','-drive',"if=none,id=target,format=raw,file=`"$disk`"")
    if ($bus -eq 'uas') {
        $extra+=@('-device','usb-uas,id=uas,bus=xhci.0','-device','scsi-hd,bus=uas.0,drive=target,scsi-id=0,lun=0')
    } else {
        $extra+=@('-device','usb-storage,bus=xhci.0,drive=target')
    }
    foreach ($mode in 'write','restore') {
        Test-HkosBoot -Name "usb-$bus-$mode" -Profile debug -MemoryMB 1024 -Cpus 2 -CpuModel max -TimeoutSeconds $TimeoutSeconds -ExtraArgs $extra -Commands @('devices','echo USB_END') -Markers @("HKOS_PNP_READY driver=usb-$bus ", 'HKOS_USB_DISK sectors=65536',"HKOS_USB_EXTENT_OK sectors=129 mode=$mode",'(?m)^USB_END\s*$')
        $bytes=[IO.File]::ReadAllBytes($disk)
        if ($bytes.Length -ne 32MB) { throw 'Image length changed' }
        $expected=[byte[]]::new(32MB)
        $label.CopyTo($expected,0)
        for ($i=0;$i -lt 129*512;$i++) { $expected[32MB-129*512+$i]=($i*17+($i -shr 9))%251 }
        if (![Linq.Enumerable]::SequenceEqual[byte]($bytes,$expected)) { throw "Unexpected image contents after $bus $mode" }
    }
    Remove-Item -LiteralPath $disk
}
