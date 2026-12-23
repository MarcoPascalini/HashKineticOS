param([switch]$NoBuild, [string]$Profile = 'release', [int]$TimeoutSeconds = 240)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
$lab = Join-Path $script:Root 'build/driver-lab'
if (!$NoBuild) {
    & $script:Python (Join-Path $PSScriptRoot 'driver-fixtures.py')
    if ($LASTEXITCODE) { throw 'fixture build failed' }
    $oldRepo = $env:HKOS_DRIVER_REPOSITORY
    $env:HKOS_DRIVER_REPOSITORY = '/mnt/disk1p1'
    $oldKey = $env:HKOS_DRIVER_PUBLIC_KEY
    try {
        $env:HKOS_DRIVER_PUBLIC_KEY = (Get-Content "$lab/public.txt" -Raw).Trim()
        Build-Hkos $Profile
    } finally { $env:HKOS_DRIVER_PUBLIC_KEY = $oldKey; $env:HKOS_DRIVER_REPOSITORY = $oldRepo }
}
$esp = New-HkosEsp 'device-center-esp' $Profile
Copy-Item "$lab/*.hkd" $esp
Copy-Item "$lab/index.hki" $esp
$port = Get-FreePort
$log = Join-Path $script:Root 'build/device-center.log'
$err = Join-Path $script:Root 'build/device-center-qemu-error.log'
$shot = Join-Path $script:Root 'build/device-center.ppm'
Remove-Item -LiteralPath $log, $err, $shot -ErrorAction SilentlyContinue
$a = (Get-QemuArgs $esp 1536 4 '' -ExtraArgs @(
    '-device', 'qemu-xhci,id=usb',
    '-device', 'usb-hub,bus=usb.0,port=1,id=hub',
    '-audiodev', 'none,id=silent',
    '-device', 'usb-audio,audiodev=silent,bus=usb.0,port=1.3',
    '-device', 'usb-kbd,bus=usb.0,port=1.1,id=keep',
    '-device', 'usb-mouse,bus=usb.0,port=1.2,id=unplugme'
)) + @('-display', 'none', '-serial', "file:`"$log`"", '-monitor', "tcp:127.0.0.1:$port,server=on,wait=off")
$p = Start-Process -FilePath $script:Qemu -ArgumentList $a -WindowStyle Hidden -PassThru -RedirectStandardError $err
try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    $raw = ''
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if ($p.HasExited) { throw "QEMU exited early; see $err" }
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_LOGIN_READY') { break }
    }
    if ($raw -notmatch 'HKOS_LOGIN_READY') { throw "Login screen not ready; see $log" }
    Invoke-HkosMonitor $port @('sendkey ret')
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_DESKTOP_READY') { break }
    }
    if ($raw -notmatch 'HKOS_DESKTOP_READY') { throw "Desktop not ready; see $log" }
    Start-Sleep -Seconds 3
    Invoke-HkosMonitor $port @('sendkey meta_l')
    Start-Sleep -Seconds 1
    foreach ($k in 'd','e','v','i','c','e','ret') { Invoke-HkosMonitor $port @("sendkey $k") }
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_DEVICES_OPEN' -and $raw -match 'HKOS_DEVICES_RESULT command=driver ui-status code=0') { break }
    }
    if ($raw -notmatch 'HKOS_DEVICES_OPEN' -or $raw -notmatch 'HKOS_DEVICES_RESULT command=driver ui-status code=0') {
        throw "Device Center did not open cleanly; see $log"
    }
    Invoke-HkosMonitor $port @('sendkey f5')
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_PNP_RESCAN') { break }
    }
    if ($raw -notmatch 'HKOS_PNP_RESCAN') { throw "Device Center rescan missing; see $log" }
    Invoke-HkosMonitor $port @('sendkey tab', 'sendkey a')
    Start-Sleep -Seconds 2
    $shotProgress = Join-Path $script:Root 'build/device-center-progress.ppm'
    Remove-Item -LiteralPath $shotProgress -ErrorAction SilentlyContinue
    Invoke-HkosMonitor $port @("screendump `"$($shotProgress.Replace('\','/'))`"")
    Start-Sleep -Seconds 4
    Invoke-HkosMonitor $port @("screendump `"$($shot.Replace('\','/'))`"")
    Start-Sleep -Seconds 2
    & $script:Python (Join-Path $script:Root 'scripts/check-screenshot.py') $shotProgress
    if ($LASTEXITCODE -ne 0) { throw "Progress screenshot check failed for $shotProgress" }
    & $script:Python (Join-Path $script:Root 'scripts/check-screenshot.py') $shot
    if ($LASTEXITCODE -ne 0) { throw "Screenshot check failed for $shot" }

    Invoke-HkosMonitor $port @('device_del unplugme')
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 1
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_PNP_REMOVED driver=usb-mouse' -and $raw -match 'HKOS_PNP_NOTIFY title=Device removed') { break }
    }
    if ($raw -notmatch 'HKOS_PNP_REMOVED driver=usb-mouse' -or $raw -notmatch 'HKOS_PNP_NOTIFY title=Device removed') {
        throw "Hotplug removal notification missing; see $log"
    }
    Invoke-HkosMonitor $port @('device_add usb-mouse,bus=usb.0,port=1.2,id=replugged')
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 1
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_PNP_READY driver=usb-mouse generation=3' -and $raw -match 'HKOS_PNP_NOTIFY title=Device ready') { break }
    }
    if ($raw -notmatch 'HKOS_PNP_READY driver=usb-mouse generation=3' -or $raw -notmatch 'HKOS_PNP_NOTIFY title=Device ready') {
        throw "Hotplug replug notification missing; see $log"
    }
    Write-Output "PASS: device-center ($log)"
} finally {
    if ($p -and !$p.HasExited) { Stop-Process -Id $p.Id -Force }
}
