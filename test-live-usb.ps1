# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-A2: boot the live-USB image as a USB stick (xHCI usb-storage, USB keyboard + mouse) to the desktop,
# type a command through the USB keyboard and require its output. Uses a disposable copy of the image.
param([int]$TimeoutSeconds = 120, [string]$Profile = 'release', [switch]$NoBuild, [switch]$CheckFileHandles, [string]$ProjectRoot=$PSScriptRoot)
. (Join-Path $ProjectRoot 'scripts\hkos.ps1')
$root = $script:Root
if (!$NoBuild) {
    if ($CheckFileHandles) { Build-Hkos $Profile usb-storage-test } else { Build-Hkos $Profile }
}
$identity=Get-Content -Raw (Join-Path $root "build/kernel-$Profile-identity.json") | ConvertFrom-Json
if ($CheckFileHandles -and $identity.kernelFeatures -ne 'usb-storage-test') { throw 'Expected usb-storage-test kernel' }
$kernel=Join-Path $root "kernel/target/x86_64-unknown-none/$Profile/hkos-kernel"
if ((Get-FileHash $kernel).Hash -ne $identity.kernelSha256 -or (Get-HkosSourceFingerprint) -cne $identity.sourceSha256) {
    throw 'Rebuild required for live USB verification'
}
$img = New-HkosLiveUsb 'hkos-live-usb' $Profile
$copy = Join-Path $root 'build\live-usb-test.img'; Copy-Item $img $copy -Force
$log = Join-Path $root 'build\live-usb.log'; if (Test-Path $log) { Remove-Item $log }
$mon = Get-FreePort
$a = @('-machine', 'q35,i8042=off', '-m', '1024', '-smp', '4', '-drive', "if=pflash,format=raw,readonly=on,file=`"$script:Firmware`"", '-display', 'none', '-net', 'none', '-no-reboot',
  '-serial', "file:`"$log`"", '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off",
  '-device', 'qemu-xhci,id=xhci', '-drive', "if=none,id=stick,format=raw,file=`"$copy`"", '-device', 'usb-storage,bus=xhci.0,drive=stick,bootindex=1',
  '-device', 'usb-kbd,id=firstkbd,bus=xhci.0,port=2', '-device', 'usb-mouse,bus=xhci.0')
# Separate, disposable disks on the same connector. Leave the live boot disk attached.
. (Join-Path $PSScriptRoot 'scripts/usb-fixture.ps1')
$probeImages=@()
foreach ($size in 8,16) {
    $file=Join-Path $root ("build/usb-probe-"+[guid]::NewGuid().ToString('N')+'.img')
    $stream=[IO.File]::Open($file,[IO.FileMode]::CreateNew)
    try {
        $probeImages+=$file
        $stream.SetLength($size*1MB)
        Write-HkosProbeFat16 $stream $size
    } finally { $stream.Dispose() }
    $a+=@('-drive',"if=none,id=probe$size,format=raw,file=`"$file`"")
}
$p = Start-Process -FilePath $script:Qemu -ArgumentList $a -PassThru -WindowStyle Hidden
function Wait-HkosUsbMarker([string]$pattern, [int]$offset=0) {
    while ((Get-Date) -lt $deadline) {
        $text=if (Test-Path $log) { Get-Content -Raw $log } else { '' }
        if ($text -match 'HKOS_MSC_DMA_RETAINED|HKOS_HID_DMA_RETAINED|HKOS_FRAME_FREE_REJECTED|HKOS_PANIC|HKOS_KERNEL_FAULT|HKOS_USER_FAULT' -or $p.HasExited) { throw "Guest failure. See $log" }
        if ($text -and $text.Length -gt $offset -and $text.Substring($offset) -match $pattern) { return }
        Start-Sleep -Milliseconds 300
    }
    throw "Timeout waiting for $pattern in $log"
}
try {
    $deadline=(Get-Date).AddSeconds($TimeoutSeconds)
    Wait-HkosUsbMarker 'HKOS_LOGIN_READY'
    Invoke-HkosMonitor $mon @('sendkey ret')
    Wait-HkosUsbMarker 'HKOS_LOGIN_OK mode=live'
    Wait-HkosUsbMarker 'HKOS_USER_MODE_OK'
    Wait-HkosUsbMarker '/home/user>'
    # The serial shell is ready before the desktop has terminal focus.
    Invoke-HkosMonitor $mon @('sendkey ctrl-alt-t')
    Wait-HkosUsbMarker 'HKOS_APP_OPENED title=Kinetic Terminal'
    Invoke-HkosMonitor $mon @('sendkey p','sendkey s','sendkey ret','mouse_move 40 30')
    Wait-HkosUsbMarker '(?m)^PID +PPID'
    Wait-HkosUsbMarker '(?m)^\d+ +\d+ .* HKOS +init\r?$'
    Wait-HkosUsbMarker '(?m)^\d+ +\d+ .* HKOS +sh\r?$'
    # Remove the only keyboard, then verify the replacement through fresh shell output.
    $initial=Get-Content -Raw $log
    $port=[regex]::Match($initial,'HKOS_USB_DEVICE port=(\d+) [^\r\n]*hid=keyboard').Groups[1].Value
    if (!$port) { throw 'Missing original keyboard port' }
    $device='firstkbd'
    foreach ($cycle in 1..3) {
        $offset=(Get-Content -Raw $log).Length
        Invoke-HkosMonitor $mon @("device_del $device")
        Wait-HkosUsbMarker 'HKOS_HID_DMA_RELEASED slot=\d+ pages=6' $offset
        Wait-HkosUsbMarker "HKOS_USB_HOTPLUG removed port=$port disks=0" $offset
        $device="replacement$cycle"
        Invoke-HkosMonitor $mon @("device_add usb-kbd,id=$device,bus=xhci.0,port=2")
        Wait-HkosUsbMarker "HKOS_USB_DEVICE port=$port [^\r\n]*hid=keyboard" $offset
        Wait-HkosUsbMarker 'HKOS_PNP_READY driver=usb-keyboard ' $offset
        Invoke-HkosMonitor $mon @('sendkey e','sendkey c','sendkey h','sendkey o','sendkey spc','sendkey 7','sendkey 3',"sendkey $cycle",'sendkey ret')
        Wait-HkosUsbMarker ("(?m)^73"+$cycle+'\r?$') $offset
    }
    foreach ($size in 8,16) {
        $offset=(Get-Content -Raw $log).Length
        Invoke-HkosMonitor $mon @("device_add usb-storage,id=storage$size,bus=xhci.0,port=4,drive=probe$size")
        Wait-HkosUsbMarker "HKOS_USB_HOTPLUG added port=4 sectors=$($size*2048) " $offset
        Wait-HkosUsbMarker 'HKOS_DISK_ADDED disk=\d+' $offset
        if ($size -eq 16 -and $Profile -eq 'debug') {
            Wait-HkosUsbMarker 'HKOS_USB_STALE_REJECTED old=1 new=2' $offset
        }
        $captured=(Get-Content -Raw $log).Substring($offset)
        $disk=[regex]::Match($captured,'HKOS_DISK_ADDED disk=(\d+)').Groups[1].Value
        Wait-HkosUsbMarker "HKOS_FOREIGN_MOUNTED disk=$disk partition=0 fs=FAT16 " $offset
        if ($CheckFileHandles) {
            if ($size -eq 8) { Wait-HkosUsbMarker 'HKOS_USB_FD_OPEN first' $offset }
            else {
                Wait-HkosUsbMarker 'HKOS_USB_FD_REJECTED after-refresh' $offset
                Wait-HkosUsbMarker 'HKOS_USB_FD_OPEN second' $offset
            }
        }
        $offset=(Get-Content -Raw $log).Length
        Invoke-HkosMonitor $mon @("device_del storage$size")
        Wait-HkosUsbMarker 'HKOS_MSC_DMA_RELEASED slot=\d+ pages=23' $offset
        Wait-HkosUsbMarker "HKOS_DRIVE_GONE disk=$disk partition=0 fs=FAT16" $offset
        if ($CheckFileHandles) {
            Wait-HkosUsbMarker 'HKOS_USB_FD_REJECTED before-refresh' $offset
            Wait-HkosUsbMarker 'HKOS_USB_FD_REJECTED after-refresh' $offset
        }
        Wait-HkosUsbMarker "HKOS_DISK_REMOVED disk=$disk\b" $offset
    }
    Invoke-HkosMonitor $mon @('sendkey e','sendkey c','sendkey h','sendkey o','sendkey spc','sendkey 8','sendkey 1','sendkey 6','sendkey ret')
    Wait-HkosUsbMarker '(?m)^816\r?$' $offset
    $out = Get-Content $log -Raw
    if (!(Test-HkosGuestProvenance $out $identity)) { throw 'Missing live USB build identity' }
    foreach ($m in 'HKOS_BOOT_INFO_OK', 'HKOS_BOOT_BRAND', 'HKOS_USB_DISK', 'HKOS_PS2 keyboard=false mouse=false', 'step=Input USB keyboard present', 'step=Input state=Ready', 'hid=keyboard', 'hid=mouse', 'HKOS_BOOT_COMPLETE', 'HKOS_DESKTOP_READY') { if ($out -notmatch $m) { throw "Missing $m; see $log" } }
    if ($out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { throw "Guest panicked; see $log" }
    Write-Output 'Live USB (QEMU xHCI usb-storage) boot, USB keyboard command, keyboard reattachment USB mouse detection and disk replacement passed.'
} finally {
    if (!$p.HasExited) { Stop-Process -Id $p.Id -Force; $p.WaitForExit() }
    foreach ($probe in $probeImages) { Remove-Item -LiteralPath $probe }
}
