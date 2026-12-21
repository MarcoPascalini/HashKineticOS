param([int]$Cycles=100)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
$steps=@()
for($i=0;$i -lt $Cycles;$i++){
    $generation=1+2*$i
    $after=if($i -eq 0){'HKOS_BOOT_COMPLETE'}else{"HKOS_PNP_READY driver=usb-mouse generation=$generation "}
    $steps+=@{After=$after;Command="device_del mouse$i"}
    $steps+=@{After="(?s)READY driver=usb-mouse generation=$generation id=(\S+PORT\d+\.2\\\S+).*?REMOVED driver=usb-mouse id=\1\s";Command="device_add usb-mouse,bus=usb.0,port=1.2,id=mouse$($i+1)"}
}
Test-HkosBoot -Name 'hub-cycles' -Profile release -Cpus 4 -CpuModel max -TimeoutSeconds 500 -MonitorSteps $steps -Markers @('HKOS_USB_HUB_OK',"HKOS_PNP_READY driver=usb-mouse generation=$(1+2*$Cycles) ") -ExtraArgs @(
    '-device','qemu-xhci,id=usb','-device','usb-hub,bus=usb.0,port=1,id=hub',
    '-device','usb-mouse,bus=usb.0,port=1.1,id=keep','-device','usb-mouse,bus=usb.0,port=1.2,id=mouse0')
$log=Get-Content (Join-Path $script:Root 'build/hub-cycles.log') -Raw
$removed=[regex]::Matches($log,'HKOS_PNP_REMOVED driver=usb-mouse id=(\S+)')
if ($removed.Count -ne $Cycles -or ($removed|Where-Object {$_.Groups[1].Value -notmatch 'PORT\d+\.2\\'}) -or $log -match 'WATCHDOG_ALERT|PNP_REMOVED driver=usb-hub'){throw 'Unstable hub or unexpected removal count'}
