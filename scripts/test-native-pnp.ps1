param([switch]$NoBuild,[string]$Profile='debug',[int]$TimeoutSeconds=360)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }
$oldNic=$env:HKOS_NIC_MODEL
$env:HKOS_NIC_MODEL='e1000'
try {
    $stick=Join-Path $script:Root ('build/pnp-'+[guid]::NewGuid().ToString('N')+'.img')
    $handle=[IO.File]::Open($stick,'CreateNew','Write')
    try {$handle.SetLength(16MB)} finally {$handle.Dispose()}
    $steps=@(
        @{After='HKOS_BOOT_COMPLETE'; Command='device_del unplugme'},
        @{After='HKOS_PNP_REMOVED driver=usb-mouse'; Command='device_add usb-mouse,bus=usb.0,port=2,id=replugged'}
    )
    $markers=@('HKOS_PNP_DISCOVER pci=[1-9]','HKOS_PNP_READY driver=e1000 ','HKOS_PNP_READY driver=xhci ',
        'HKOS_PNP_READY driver=usb-keyboard generation=1','HKOS_PNP_READY driver=usb-mouse generation=1',
        'HKOS_PNP_REMOVED driver=usb-mouse','HKOS_PNP_READY driver=usb-mouse generation=3',
        'HKOS_PNP_READY driver=usb-bot','HKOS_USB_DISK sectors=32768','HKOS_DHCP_OK','3 packets transmitted, 3 received','HKOS_BOOT_COMPLETE')
    Test-HkosBoot -Name 'native-pnp' -Profile $Profile -Net -TimeoutSeconds $TimeoutSeconds -MonitorSteps $steps -Markers $markers -Commands @('ping 10.0.2.2 3') -ExtraArgs @(
        '-device','qemu-xhci,id=usb','-drive',"file=`"$stick`",format=raw,if=none,id=stick",'-device','usb-storage,drive=stick,bus=usb.0,port=3','-device','usb-kbd,bus=usb.0,port=1','-device','usb-mouse,bus=usb.0,port=2,id=unplugme')
    $log=Get-Content (Join-Path $script:Root 'build/native-pnp.log') -Raw
    if ($log -notmatch '(?s)READY driver=usb-mouse generation=1 id=(\S+).*REMOVED driver=usb-mouse id=\1\s.*READY driver=usb-mouse generation=3 id=\1\s') {
        throw 'Mouse did not retain the same device identity across replug'
    }
} finally { $env:HKOS_NIC_MODEL=$oldNic; if ($stick -and (Test-Path -LiteralPath $stick)) { Remove-Item -LiteralPath $stick } }

