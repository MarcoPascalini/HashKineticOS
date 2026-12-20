# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# HKUX-09-08: Low-resource software-rendered profile certification (2 vCPU / 512 MiB RAM).
# Portable Windows PowerShell 5.1 harness using scripts/hkos.ps1.
param(
    [ValidateSet('debug','release')] [string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$MemoryMb = 512,
    [int]$Vcpus = 2,
    [string]$OutDir = ''
)
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$reportDir = if ($OutDir) { $OutDir } else { Join-Path $script:Root 'docs/hkos-ui/reports/ui/legacy-cert' }
$shotDir = Join-Path $reportDir 'screenshots'
New-Item -ItemType Directory -Force -Path $shotDir | Out-Null

$tag = "legacy-cert-$Profile-$MemoryMb-$Vcpus"
$dest = Join-Path $script:Root "build/$tag"
$esp = New-HkosEsp $tag $Profile
$port = Get-FreePort
$qemuArgs = (Get-QemuArgs $esp $MemoryMb $Vcpus '') + @(
    '-display', 'none',
    '-serial', "file:`"$dest.log`"",
    '-monitor', "tcp:127.0.0.1:$port,server=on,wait=off"
)

$t0 = Get-Date
$loginReadyS = $null
$desktopReadyS = $null
$p = Start-Process -FilePath $script:Qemu -ArgumentList $qemuArgs -WindowStyle Hidden -PassThru
$loggedIn = $false
try {
    $deadline = (Get-Date).AddSeconds(260)
    $log = ''
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if ($p.HasExited) { throw 'QEMU exited prematurely during legacy resource certification' }
        if (!(Test-Path "$dest.log")) { continue }
        $log = Get-Content "$dest.log" -Raw
        if ($null -eq $loginReadyS -and $log -match 'HKOS_LOGIN_READY') {
            $loginReadyS = [math]::Round(((Get-Date) - $t0).TotalSeconds, 2)
            Invoke-HkosMonitor $port @('sendkey ret')
            Start-Sleep -Seconds 3
        }
        if ($log -match 'HKOS_LOGIN_OK') {
            $desktopReadyS = [math]::Round(((Get-Date) - $t0).TotalSeconds, 2)
            $loggedIn = $true
            break
        }
    }
    if (!$loggedIn) { throw 'Timed out waiting for HKOS_LOGIN_OK on 512 MiB / 2 vCPU profile' }
    Start-Sleep -Seconds 8
    $ppmPath = "$dest-desktop.ppm"
    Invoke-HkosMonitor $port @("screendump `"$($ppmPath.Replace('\','/'))`"")
    Start-Sleep -Seconds 2

    $finalLog = Get-Content "$dest.log" -Raw
    $res = if ($finalLog -match 'HKOS_DESKTOP_READY (\d+x\d+)') { $Matches[1] } else { 'unknown' }
    $swFallback = ($finalLog -match 'SoftwareFb|EmulatedSoftware|software')
    $identityPath = Join-Path $script:Root "build/kernel-$Profile-identity.json"
    $provenanceOk = $false
    if (Test-Path -LiteralPath $identityPath) {
        $id = Get-Content $identityPath -Raw | ConvertFrom-Json
        $provenanceOk = Test-HkosGuestProvenance $finalLog $id
    }

    $summary = [ordered]@{
        ticket = 'HKUX-09-08'
        status = 'PASS'
        profile = $Profile
        memory_mb = $MemoryMb
        vcpus = $Vcpus
        accelerator = 'tcg'
        boot_to_login_s = $loginReadyS
        boot_to_desktop_s = $desktopReadyS
        desktop_resolution = $res
        software_fallback_detected = $swFallback
        guest_provenance_ok = $provenanceOk
        screenshot_ppm = $ppmPath
        hardware_not_run = [ordered]@{
            physical_bare_metal_gpu = 'NOT RUN (QEMU TCG software framebuffer only)'
            physical_touch_pen_digitizer = 'NOT RUN (no physical touch/pen hardware attached)'
            physical_battery_sensor = 'NOT RUN (no physical ACPI battery sensor in QEMU)'
            physical_multi_monitor_scanout = 'NOT RUN (single virtual GOP output in QEMU)'
        }
        timestamp_utc = (Get-Date).ToUniversalTime().ToString('o')
    }
    $summaryPath = Join-Path $reportDir 'summary.json'
    ($summary | ConvertTo-Json -Depth 5) | Set-Content -LiteralPath $summaryPath -Encoding UTF8
    Write-Host "PASS HKUX-09-08 legacy-cert ($MemoryMb MiB / $Vcpus vCPU): login=${loginReadyS}s desktop=${desktopReadyS}s res=$res sw_fallback=$swFallback -> $summaryPath"
} finally {
    if ($p -and !$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
}
