param([switch]$NoBuild,[string]$Profile='release',[int]$TimeoutSeconds=180)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }
$steps=@(
    @{After='HKOS_BOOT_COMPLETE'; Command='device_del unplugme'},
    @{After='HKOS_PNP_REMOVED driver=usb-mouse'; Command='device_add usb-mouse,bus=usb.0,port=1.2,id=replugged'}
)
$markers=@('usb:[0-9a-f]{4}:[0-9a-f]{4}:0101 ','HKOS_USB_HUB_OK','HKOS_BOOT_COMPLETE','HKOS_PNP_READY driver=usb-keyboard generation=1',
    'HKOS_PNP_REMOVED driver=usb-mouse','HKOS_PNP_READY driver=usb-mouse generation=3')
Test-HkosBoot -Name 'hub-pnp' -Profile $Profile -Cpus 4 -CpuModel max -TimeoutSeconds $TimeoutSeconds -Commands @('hk driver missing') -MonitorSteps $steps -Markers $markers -ExtraArgs @(
    '-device','qemu-xhci,id=usb','-device','usb-hub,bus=usb.0,port=1,id=hub',
    '-audiodev','none,id=silent','-device','usb-audio,audiodev=silent,bus=usb.0,port=1.3',
    '-device','usb-kbd,bus=usb.0,port=1.1,id=keep','-device','usb-mouse,bus=usb.0,port=1.2,id=unplugme')
$log=Get-Content (Join-Path $script:Root 'build/hub-pnp.log') -Raw
if ($log -notmatch '(?s)READY driver=usb-mouse generation=1 id=(\S+).*REMOVED driver=usb-mouse id=\1\s.*READY driver=usb-mouse generation=3 id=\1\s' -or
    $log -match 'PNP_REMOVED driver=usb-(keyboard|hub)') {
    throw 'Hub replug changed identity or removed a sibling'
}
