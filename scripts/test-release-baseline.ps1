# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# HK-22-01: Reproducible Release Baseline & Multi-Trial Cold-Boot Harness.
# Pins source commit, rustc/QEMU versions, kernel/ISO SHA-256 hashes, isolates scratch disks,
# runs N cold-boot trials, and writes docs/hkos-ui/reports/baseline/repro-baseline.json.
param(
    [ValidateSet('debug','release')] [string]$Profile = 'release',
    [int]$Runs = 5,
    [int]$MemoryMb = 1024,
    [int]$Vcpus = 2,
    [switch]$NoBuild,
    [string]$OutPath = ''
)
. (Join-Path $PSScriptRoot 'hkos.ps1')
if ($Runs -lt 1 -or $Runs -gt 20) { throw "Runs must be between 1 and 20 (got $Runs)" }
if (!$NoBuild) { Build-Hkos $Profile }

$reportFile = if ($OutPath) { $OutPath } else { Join-Path $script:Root 'docs/hkos-ui/reports/baseline/repro-baseline.json' }
$reportDir = Split-Path -Parent $reportFile
$shotDir = Join-Path $reportDir 'repro-screenshots'
New-Item -ItemType Directory -Force -Path $shotDir | Out-Null

function Get-FileSha256([string]$Path) {
    if (!(Test-Path -LiteralPath $Path)) { return $null }
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

$gitCommit = (& git -C $script:Root rev-parse HEAD 2>$null)
$rustcVer = (& rustc --version 2>$null)
$qemuVer = (& $script:Qemu --version 2>$null | Select-Object -First 1)
$kernelElf = Join-Path $script:Root "kernel/target/x86_64-unknown-none/$Profile/hkos-kernel"
$versionText = if (Test-Path (Join-Path $script:Root 'VERSION')) { (Get-Content (Join-Path $script:Root 'VERSION') -Raw).Trim() } else { 'unknown' }
$isoCandidate = Join-Path $script:Root "dist/preview-$versionText/HashKineticOS-$versionText-live.iso"

$trials = @()
$passed = 0
for ($i = 1; $i -le $Runs; $i++) {
    $tag = "repro-baseline-$Profile-run$i"
    $dest = Join-Path $script:Root "build/$tag"
    $esp = New-HkosEsp $tag $Profile
    $port = Get-FreePort
    $logPath = "$dest.log"
    if (Test-Path -LiteralPath $logPath) { Remove-Item -LiteralPath $logPath -Force }
    $qemuArgs = (Get-QemuArgs $esp $MemoryMb $Vcpus '') + @(
        '-display', 'none',
        '-serial', "file:`"$logPath`"",
        '-monitor', "tcp:127.0.0.1:$port,server=on,wait=off"
    )
    $t0 = Get-Date
    $loginS = $null
    $desktopS = $null
    $ok = $false
    $res = 'unknown'
    $ppmOut = Join-Path $shotDir "run-$i-desktop.ppm"
    $tmpPpm = Join-Path $env:TEMP "hkos-repro-$Profile-$i.ppm"
    if (Test-Path -LiteralPath $tmpPpm) { Remove-Item -LiteralPath $tmpPpm -Force }
    $p = Start-Process -FilePath $script:Qemu -ArgumentList $qemuArgs -WindowStyle Hidden -PassThru
    try {
        $deadline = (Get-Date).AddSeconds(220)
        while ((Get-Date) -lt $deadline) {
            Start-Sleep -Seconds 2
            if ($p.HasExited) { break }
            if (!(Test-Path -LiteralPath $logPath)) { continue }
            $log = Get-Content -LiteralPath $logPath -Raw
            if ($null -eq $loginS -and $log -match 'HKOS_LOGIN_READY') {
                $loginS = [math]::Round(((Get-Date) - $t0).TotalSeconds, 2)
                Invoke-HkosMonitor $port @('sendkey ret')
                Start-Sleep -Seconds 3
            }
            if ($log -match 'HKOS_LOGIN_OK') {
                $desktopS = [math]::Round(((Get-Date) - $t0).TotalSeconds, 2)
                if ($log -match 'HKOS_DESKTOP_READY (\d+x\d+)') { $res = $Matches[1] }
                Start-Sleep -Seconds 4
                Invoke-HkosMonitor $port @("screendump `"$($tmpPpm.Replace('\','/'))`"")
                Start-Sleep -Seconds 2
                if (Test-Path -LiteralPath $tmpPpm) {
                    Move-Item -LiteralPath $tmpPpm -Destination $ppmOut -Force
                }
                $ok = $true
                break
            }
        }
    } finally {
        if ($p -and !$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
    }
    if ($ok) { $passed++ }
    $trials += [ordered]@{
        run = $i
        passed = $ok
        boot_to_login_s = $loginS
        boot_to_desktop_s = $desktopS
        resolution = $res
        serial_log = $logPath
        screenshot_ppm = if ($ok) { $ppmOut } else { $null }
    }
    Write-Host "Trial $i/$Runs : passed=$ok login=${loginS}s desktop=${desktopS}s res=$res"
}

$report = [ordered]@{
    ticket = 'HK-22-01'
    status = if ($passed -eq $Runs) { 'PASS' } else { 'FAIL' }
    version = $versionText
    git_commit = $gitCommit
    profile = $Profile
    memory_mb = $MemoryMb
    vcpus = $Vcpus
    rustc_version = $rustcVer
    qemu_version = $qemuVer
    kernel_elf_sha256 = Get-FileSha256 $kernelElf
    iso_path = if (Test-Path -LiteralPath $isoCandidate) { $isoCandidate } else { $null }
    iso_sha256 = Get-FileSha256 $isoCandidate
    runs_requested = $Runs
    runs_passed = $passed
    trials = $trials
    timestamp_utc = (Get-Date).ToUniversalTime().ToString('o')
}
($report | ConvertTo-Json -Depth 6) | Set-Content -LiteralPath $reportFile -Encoding UTF8
Write-Host "HK-22-01 repro baseline: $passed/$Runs passed -> $reportFile"
if ($passed -ne $Runs) { exit 1 }
