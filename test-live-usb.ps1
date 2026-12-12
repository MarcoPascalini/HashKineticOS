# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-A2: boot the live-USB image as a USB stick (xHCI usb-storage, USB keyboard + mouse) to the desktop,
# type a command through the USB keyboard and require its output. Uses a disposable copy of the image.
param([int]$TimeoutSeconds = 120, [string]$Profile = 'release')
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
$root = $script:Root
Build-Hkos $Profile
$img = New-HkosLiveUsb 'hkos-live-usb' $Profile
$copy = Join-Path $root 'build\live-usb-test.img'; Copy-Item $img $copy -Force
$log = Join-Path $root 'build\live-usb.log'; if (Test-Path $log) { Remove-Item $log }
$mon = Get-FreePort
$a = @('-machine', 'q35', '-m', '1024', '-smp', '4', '-drive', "if=pflash,format=raw,readonly=on,file=`"$script:Firmware`"", '-display', 'none', '-net', 'none', '-no-reboot',
  '-serial', "file:`"$log`"", '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off",
  '-device', 'qemu-xhci,id=xhci', '-drive', "if=none,id=stick,format=raw,file=`"$copy`"", '-device', 'usb-storage,bus=xhci.0,drive=stick,bootindex=1',
  '-device', 'usb-kbd,bus=xhci.0', '-device', 'usb-mouse,bus=xhci.0')
$p = Start-Process -FilePath $script:Qemu -ArgumentList $a -PassThru -WindowStyle Hidden
function Send-Monitor([string]$cmd) { $c = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $mon); $w = [System.IO.StreamWriter]::new($c.GetStream()); $w.WriteLine($cmd); $w.Flush(); Start-Sleep -Milliseconds 300; $c.Close() }
try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline -and !$p.HasExited -and !((Test-Path $log) -and ((Get-Content $log -Raw) -match 'HKOS_DESKTOP_READY'))) { Start-Sleep -Milliseconds 500 }
    $out = if (Test-Path $log) { Get-Content $log -Raw } else { '' }
    if ($out -notmatch 'HKOS_DESKTOP_READY') { throw "Desktop not reached from USB within $TimeoutSeconds s; see $log" }
    foreach ($k in 'p', 's', 'ret') { Send-Monitor "sendkey $k" }
    Send-Monitor 'mouse_move 40 30'
    Start-Sleep -Seconds 3
    $out = Get-Content $log -Raw
    foreach ($m in 'HKOS_BOOT_INFO_OK', 'HKOS_BOOT_BRAND', 'HKOS_USB_DISK', 'hid=keyboard', 'hid=mouse', 'HKOS_BOOT_COMPLETE', 'HKOS_DESKTOP_READY') { if ($out -notmatch $m) { throw "Missing $m; see $log" } }
    if ($out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { throw "Guest panicked; see $log" }
    Write-Output 'Live USB (QEMU xHCI usb-storage) boot, USB keyboard command and USB mouse detection passed.'
} finally { if (!$p.HasExited) { Stop-Process -Id $p.Id -Force } }
