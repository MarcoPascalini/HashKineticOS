param([switch]$NoBuild, [string]$Profile = 'release', [int]$TimeoutSeconds = 300)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')

$lab = Join-Path $script:Root 'build/linux-win-lab'
$brainDir = 'C:\Users\marco\.gemini\antigravity\brain\fef94ea5-a7fa-4064-91ba-ec71f1ee6741'
New-Item -ItemType Directory -Force -Path $brainDir | Out-Null

if (!$NoBuild) {
    & $script:Python (Join-Path $PSScriptRoot 'linux-win-driver-fixtures.py')
    if ($LASTEXITCODE -ne 0) { throw 'linux-win-driver-fixtures.py failed' }
    $oldRepo = $env:HKOS_DRIVER_REPOSITORY
    $env:HKOS_DRIVER_REPOSITORY = '/mnt/disk1p1'
    $oldKey = $env:HKOS_DRIVER_PUBLIC_KEY
    try {
        $env:HKOS_DRIVER_PUBLIC_KEY = (Get-Content "$lab/public.txt" -Raw).Trim()
        Build-Hkos $Profile
    } finally {
        $env:HKOS_DRIVER_PUBLIC_KEY = $oldKey
        $env:HKOS_DRIVER_REPOSITORY = $oldRepo
    }
}

$disk = Join-Path $lab ('lw-' + (Get-Content "$lab/public.txt" -Raw).Trim().Substring(0, 12) + '.img')
Remove-Item -LiteralPath $disk -ErrorAction SilentlyContinue
$file = [IO.File]::Open($disk, 'CreateNew', 'Write')
try { $file.SetLength(128MB) } finally { $file.Dispose() }

$esp = New-HkosEsp 'linux-win-esp' $Profile
Copy-Item "$lab/*.hkd" $esp
Copy-Item "$lab/index.hki" $esp

$extraDevs = @(
    '-device', 'virtio-rng-pci',
    '-device', 'vmxnet3',
    '-audiodev', 'none,id=silent',
    '-device', 'ES1370,audiodev=silent',
    '-device', 'lsi53c895a',
    '-device', 'qemu-xhci,id=usb',
    '-device', 'usb-hub,bus=usb.0,port=1,id=hub',
    '-device', 'usb-tablet,bus=usb.0,port=1.1,id=tablet0',
    '-device', 'usb-audio,audiodev=silent,bus=usb.0,port=1.2',
    '-device', 'usb-mouse,bus=usb.0,port=1.3,id=unplugme'
)

# Phase 1: Boot to desktop, sign in, open Device Center, trigger Auto-install,
# capture mid-install progress box PNG, after auto-close PNG, and Device Center PNG,
# plus verify Linux-first + Windows .sys activation across all 6 hardware categories + hotplug.
$port = Get-FreePort
$log = Join-Path $script:Root 'build/linux-win-drivers.log'
$err = Join-Path $script:Root 'build/linux-win-drivers-qemu-error.log'
Remove-Item -LiteralPath $log, $err -ErrorAction SilentlyContinue

$ppmMid = Join-Path $script:Root 'build/lw-progress-mid.ppm'
$ppmAfter = Join-Path $script:Root 'build/lw-progress-autoclose.ppm'
$ppmDc = Join-Path $script:Root 'build/lw-device-center.ppm'
Remove-Item -LiteralPath $ppmMid, $ppmAfter, $ppmDc -ErrorAction SilentlyContinue

$a = (Get-QemuArgs $esp 1536 4 $disk -CpuModel max -DiskBus nvme -ExtraArgs $extraDevs) + @(
    '-display', 'none',
    '-serial', "file:`"$log`"",
    '-monitor', "tcp:127.0.0.1:$port,server=on,wait=off"
)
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

    # First boot with new NVMe disk creates HKFS2 account password
    $keys = @('h','k','o','s','t','e','s','t','ret')
    Invoke-HkosMonitor $port ($keys | ForEach-Object { "sendkey $_" })
    $confirmSent = $false
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if (!$confirmSent -and $raw -match 'HKOS_LOGIN_CONFIRM_REQUIRED') {
            Invoke-HkosMonitor $port ($keys | ForEach-Object { "sendkey $_" })
            $confirmSent = $true
        }
        if ($raw -match 'HKOS_LOGIN_OK') { break }
    }
    if ($raw -notmatch 'HKOS_LOGIN_OK') { throw "Login did not succeed; see $log" }

    # Wait for desktop frame + first driver activation mid-install, then capture live progress box
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 500
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_LAYOUT_RECT name=taskbar' -and $raw -match 'HKOS_EXTDRV_ACTIVE driver=bochsvga\.ko') { break }
    }
    Start-Sleep -Milliseconds 400
    Invoke-HkosMonitor $port @("screendump `"$($ppmMid.Replace('\','/'))`"")

    # Wait for all 6 categories to finish installing + progress box auto-close (2.5s+)
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_EXTDRV_ACTIVE driver=vmxnet3\.ko' -and
            $raw -match 'HKOS_EXTDRV_ACTIVE driver=es1370\.sys' -and
            $raw -match 'HKOS_EXTDRV_ACTIVE driver=lsiscsi\.ko' -and
            $raw -match 'HKOS_EXTDRV_ACTIVE driver=bochsvga\.ko' -and
            $raw -match 'HKOS_EXTDRV_ACTIVE driver=smbdrv\.ko' -and
            $raw -match 'HKOS_EXTDRV_ACTIVE driver=usbtablet\.ko') { break }
    }
    Start-Sleep -Seconds 5
    Invoke-HkosMonitor $port @('mouse_move 1 0', "screendump `"$($ppmAfter.Replace('\','/'))`"")

    # Open Device Center via Start -> "device" and switch to Staged packages tab
    Invoke-HkosMonitor $port @('sendkey meta_l')
    Start-Sleep -Seconds 1
    foreach ($k in 'd','e','v','i','c','e','ret') { Invoke-HkosMonitor $port @("sendkey $k") }
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_DEVICES_OPEN' -and $raw -match 'HKOS_DEVICES_RESULT command=driver ui-status code=0') { break }
    }
    Invoke-HkosMonitor $port @('sendkey tab', 'sendkey tab')
    Start-Sleep -Seconds 2
    Invoke-HkosMonitor $port @("screendump `"$($ppmDc.Replace('\','/'))`"")

    # Convert PPMs to PNGs in brain dir and validate desktop screenshots
    foreach ($pair in @(
        @($ppmMid, (Join-Path $brainDir 'driver-progress-mid-install.png')),
        @($ppmAfter, (Join-Path $brainDir 'driver-progress-autoclose.png')),
        @($ppmDc, (Join-Path $brainDir 'device-center-active-drivers.png'))
    )) {
        & $script:Python (Join-Path $script:Root 'scripts/check-screenshot.py') $pair[0]
        if ($LASTEXITCODE -ne 0) { throw "Screenshot check failed for $($pair[0])" }
        & $script:Python -c "import sys; from PIL import Image; Image.open(sys.argv[1]).save(sys.argv[2])" $pair[0] $pair[1]
        if ($LASTEXITCODE -ne 0) { throw "PNG conversion failed for $($pair[1])" }
    }

    # Verify USB hotplug remove & replug
    Invoke-HkosMonitor $port @('device_del unplugme')
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 1
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_PNP_REMOVED driver=usb-mouse') { break }
    }
    Invoke-HkosMonitor $port @('device_add usb-mouse,bus=usb.0,port=1.3,id=replugged')
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 1
        if (Test-Path $log) { $raw = Get-Content $log -Raw }
        if ($raw -match 'HKOS_PNP_READY driver=usb-mouse generation=3') { break }
    }

    # Check all required markers
    $required = @(
        'HKOS_KPI_LOG vmxnet3\.ko: Network driver initialized',
        'HKOS_EXTDRV_ACTIVE driver=vmxnet3\.ko family=linux-ko .* category=Network',
        'HKOS_WDM_LOG es1370\.sys: WDM Audio driver initialized',
        'HKOS_EXTDRV_ACTIVE driver=es1370\.sys family=windows-sys .* category=Audio',
        'HKOS_KPI_LOG lsiscsi\.ko: Storage SCSI driver initialized',
        'HKOS_EXTDRV_ACTIVE driver=lsiscsi\.ko family=linux-ko .* category=Storage',
        'HKOS_KPI_LOG usbtablet\.ko: USB HID tablet initialized',
        'HKOS_EXTDRV_ACTIVE driver=usbtablet\.ko family=linux-ko .* category=USB/HID',
        'HKOS_KPI_LOG bochsvga\.ko: Display/GPU shim initialized',
        'HKOS_EXTDRV_ACTIVE driver=bochsvga\.ko family=linux-ko .* category=Display/GPU',
        'HKOS_KPI_LOG smbdrv\.ko: System SMBus driver initialized',
        'HKOS_EXTDRV_ACTIVE driver=smbdrv\.ko family=linux-ko .* category=System/RNG/SMBus',
        'HKOS_PNP_REMOVED driver=usb-mouse',
        'HKOS_PNP_READY driver=usb-mouse generation=3'
    )
    foreach ($m in $required) {
        if ($raw -notmatch $m) { throw "Missing marker '$m' in $log" }
    }
    if ($raw -match 'HKOS_EXTDRV_ACTIVE driver=vmxnet3\.sys') {
        throw "Linux-first policy violated: vmxnet3.sys activated instead of vmxnet3.ko"
    }
    Write-Output "PASS: linux-win-drivers phase1 ($log)"
} finally {
    if ($p -and !$p.HasExited) { Stop-Process -Id $p.Id -Force }
}

# Phase 2: Fault containment + quarantine + reboot persistence check via serial CLI
$rebootEsp = Join-Path $script:Root 'build/linux-win-reboot-esp'
New-Item -ItemType Directory -Force -Path $rebootEsp | Out-Null
Copy-Item "$lab/faulty.hkd" $rebootEsp -Force
Test-HkosBoot -Profile $Profile -Name linux-win-reboot -Disk $disk -DiskBus nvme -Cpus 4 -CpuModel max -MemoryMB 1536 -TimeoutSeconds 240 -ExtraArgs $extraDevs -Commands @(
    'hk driver list',
    'hk driver install /mnt/disk1p1/faulty.hkd',
    'hk driver activate faulty.ko',
    'hk driver status faulty.ko',
    'sync',
    'echo LW_DONE'
) -Markers @(
    'HKOS_DRIVER_STAGED vmxnet3\.ko version=1 .* active=yes',
    'HKOS_DRIVER_STAGED es1370\.sys version=1 .* active=yes',
    'HKOS_DRIVER_STAGED lsiscsi\.ko version=1 .* active=yes',
    'HKOS_DRIVER_STAGED bochsvga\.ko version=1 .* active=yes',
    'HKOS_DRIVER_STAGED smbdrv\.ko version=1 .* active=yes',
    'HKOS_EXTDRV_FAULT driver=faulty\.ko',
    'HKOS_DRIVER_QUARANTINED faulty\.ko version=1',
    '(?m)^LW_DONE'
)
