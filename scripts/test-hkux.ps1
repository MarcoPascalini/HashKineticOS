param(
    [ValidateSet('debug','release')] [string]$Profile = 'debug',
    [switch]$NoBuild,
    [string]$EvidenceDir = '',
    [ValidateSet('', '800x600', '1024x768', '1280x800', '1360x768', '1366x768', '1920x1080')] [string]$Resolution = '',
    [switch]$StrictDaylight,
    [switch]$StrictLayout,
    [switch]$StrictGutters
)
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$tag = if ($Resolution) { "hkux-$Profile-$Resolution" } else { "hkux-$Profile" }
$dest = Join-Path $script:Root "build/$tag"
$evidence = if ($EvidenceDir) { $EvidenceDir } else { Join-Path $script:Root "build/$tag-evidence" }
$pngDir = Join-Path $evidence 'screenshots'
$reportPath = Join-Path $evidence 'diagnostics.json'
New-Item -ItemType Directory -Force -Path $pngDir | Out-Null

$esp = New-HkosEsp $tag $Profile
$displayCfg = Join-Path $esp 'DISPLAY.CFG'
if ($Resolution) {
    [System.IO.File]::WriteAllText($displayCfg, $Resolution, [System.Text.Encoding]::ASCII)
} elseif (Test-Path -LiteralPath $displayCfg) {
    Remove-Item -LiteralPath $displayCfg -Force
}

$shot = $false
$port = Get-FreePort
$a = (Get-QemuArgs $esp 2048 2 '') + @('-display', 'none', '-serial', "file:`"$dest.log`"", '-monitor', "tcp:127.0.0.1:$port,server=on,wait=off")
$p = Start-Process -FilePath $script:Qemu -ArgumentList $a -WindowStyle Hidden -PassThru

function Save-HkosFrame([string]$name) {
    Start-Sleep -Seconds 12
    Invoke-HkosMonitor $port @("screendump `"$($dest.Replace('\','/'))-$name.ppm`"")
}

$failed = $false
try {
    $deadline = (Get-Date).AddSeconds(220)
    $log = ''
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if ($p.HasExited) { throw 'QEMU stopped' }
        if (!(Test-Path "$dest.log")) { continue }
        $log = Get-Content "$dest.log" -Raw
        if ($log -match 'HKOS_LOGIN_OK') { break }
        if (!$shot -and $log -match 'HKOS_LOGIN_READY') {
            Save-HkosFrame login
            $shot = $true
            Invoke-HkosMonitor $port @('sendkey ret')
            Start-Sleep -Seconds 3
        }
    }
    if ($log -notmatch 'HKOS_LOGIN_OK') { throw 'No login' }
    if ($Resolution -and $log -match 'HKOS_DISPLAY_MODE_UNAVAILABLE') {
        Write-Warning "Requested GOP resolution $Resolution was reported unavailable by firmware; continuing with active mode."
    }
    Save-HkosFrame desktop
    Invoke-HkosMonitor $port @('sendkey ctrl-esc')
    Save-HkosFrame menu
    Invoke-HkosMonitor $port @('sendkey down')
    Save-HkosFrame focus
    Invoke-HkosMonitor $port @('sendkey f6')
    Save-HkosFrame daylight
    Invoke-HkosMonitor $port @('sendkey f6')
    Save-HkosFrame contrast
    Invoke-HkosMonitor $port @('sendkey shift-f6')
    Save-HkosFrame back
    Invoke-HkosMonitor $port @('sendkey home')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey right')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey right')
    Save-HkosFrame selected
    Invoke-HkosMonitor $port @('sendkey ret')
    Save-HkosFrame settings
    Invoke-HkosMonitor $port @('sendkey ctrl-esc')
    Save-HkosFrame reopened
    Invoke-HkosMonitor $port @('sendkey esc')
    Save-HkosFrame closed

    $finalLog = Get-Content "$dest.log" -Raw
    $identity = Get-Content (Join-Path $script:Root "build/kernel-$Profile-identity.json") -Raw | ConvertFrom-Json
    if (!(Test-HkosGuestProvenance $finalLog $identity)) { throw 'Guest provenance missing' }

    $pyArgs = @((Join-Path $PSScriptRoot 'hkux-frames.py'), $dest, '--png-dir', $pngDir, '--report', $reportPath, '--serial-log', "$dest.log")
    if ($StrictDaylight) { $pyArgs += '--strict-daylight' }
    if ($StrictLayout) { $pyArgs += '--strict-layout' }
    if ($StrictGutters) { $pyArgs += '--strict-gutters' }
    & $script:Python @pyArgs
    if ($LASTEXITCODE -ne 0) { throw "Guest frame checks failed; diagnostics and PNGs preserved in $evidence" }
    Write-Host "PASS: HKUX visual regression suite. Evidence preserved in $evidence"
} catch {
    $failed = $true
    throw
} finally {
    if (!$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
    if (Test-Path -LiteralPath "$dest.log") {
        Copy-Item -LiteralPath "$dest.log" -Destination (Join-Path $evidence 'serial.log') -Force
    }
    if ($failed) {
        # Ensure any captured PPMs are exported to PNG via hkux-frames.py --export-only (PS 5.1 safe).
        & $script:Python (Join-Path $PSScriptRoot 'hkux-frames.py') $dest --export-only --png-dir $pngDir | Out-Null
        Write-Warning "Failure artifacts (serial.log, diagnostics.json, PNGs) preserved in $evidence"
    }
}
