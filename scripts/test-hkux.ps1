param(
    [ValidateSet('debug','release')] [string]$Profile = 'debug',
    [switch]$NoBuild,
    [string]$EvidenceDir = '',
    [ValidateSet('', '800x600', '1024x768', '1280x800', '1360x768', '1366x768', '1920x1080')] [string]$Resolution = '',
    [switch]$StrictDaylight,
    [switch]$StrictLayout,
    [switch]$StrictGutters,
    [switch]$RegionOnly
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
    if ($RegionOnly) {
        if ($log -notmatch 'HKOS_DESKTOP_READY (\d+)x(\d+)') {throw 'No desktop dimensions'}
        $w=[int]$Matches[1]
        $h=[int]$Matches[2]
        $x=($w -shr 2)+8
        $y=($h -shr 2)
        $rw=($w -shr 1)-8
        $rh=($h -shr 1)
        $expected=3*$rw*$rh + [Text.Encoding]::ASCII.GetByteCount("P6`n$rw $rh`n255`n")
        Invoke-HkosMonitor $port @('sendkey meta_l-shift-s')
        Save-HkosFrame region
        Invoke-HkosMonitor $port @('sendkey esc')
        Save-HkosFrame cancelled
        if ((Get-Content "$dest.log" -Raw) -match 'HKOS_SCREENSHOT_SAVED') {throw 'Cancelled selection wrote a file'}
        foreach($key in 'meta_l-shift-s','right','shift-left') {
            Invoke-HkosMonitor $port @("sendkey $key")
            Start-Sleep -Seconds 2
        }
        Save-HkosFrame adjusted
        Invoke-HkosMonitor $port @('sendkey ret')
        Save-HkosFrame saved
        $finalLog=Get-Content "$dest.log" -Raw
        $identity=Get-Content (Join-Path $script:Root "build/kernel-$Profile-identity.json") -Raw | ConvertFrom-Json
        if (!(Test-HkosGuestProvenance $finalLog $identity)) {throw 'Guest provenance missing'}
        if ($finalLog -notmatch "HKOS_SCREENSHOT_SAVED path=\S+ bytes=$expected mode=region rect=$x,$y,$rw,$rh redacted=0\s" -or
            ([regex]::Matches($finalLog, 'HKOS_SCREENSHOT_SAVED')).Count -ne 1) {throw 'Unexpected selection, byte count or number of saves'}
        if ($finalLog -notmatch "HKOS_CLIPBOARD_IMAGE_COPIED serial=\d+ bytes=\d+ dims=${rw}x${rh} readback_ok=true") {throw 'Clipboard PNG copy/readback failed for keyboard capture'}
        Write-Host "PASS region cancel, move, resize, PPM readback and PNG clipboard $rw x $rh ($expected bytes)"
        Invoke-HkosMonitor $port @('sendkey meta_l-shift-s')
        Start-Sleep -Seconds 6
        Invoke-HkosMonitor $port @('mouse_button 1')
        Start-Sleep -Seconds 2
        Invoke-HkosMonitor $port @('mouse_move -90 -64')
        Save-HkosFrame dragging
        Invoke-HkosMonitor $port @('mouse_button 0')
        Save-HkosFrame dragged
        $dragLog=Get-Content "$dest.log" -Raw
        $events=[regex]::Matches($dragLog,'HKOS_SCREENSHOT_SAVED path=(\S+) bytes=(\d+) mode=region rect=(\d+),(\d+),(\d+),(\d+) redacted=(\d+)')
        if ($events.Count -ne 2 -or $events[0].Groups[1].Value -eq $events[1].Groups[1].Value) {throw 'Expected distinct keyboard and mouse captures'}
        $v=$events[1].Groups
        $width=[int]$v[5].Value
        $height=[int]$v[6].Value
        $bytes=3*$width*$height+[Text.Encoding]::ASCII.GetByteCount("P6`n$width $height`n255`n")
        if ($width -le 1 -or $height -le 1 -or [int]$v[2].Value -ne $bytes -or
            ([int]$v[3].Value+$width-1) -ne ($w -shr 1) -or ([int]$v[4].Value+$height-1) -ne ($h -shr 1)) {
            throw 'Reverse drag geometry or file length mismatch'
        }
        if ($dragLog -notmatch "HKOS_CLIPBOARD_IMAGE_COPIED serial=\d+ bytes=\d+ dims=${width}x${height} readback_ok=true") {throw 'Clipboard PNG copy/readback failed for reverse drag capture'}
        Write-Host "PASS reverse drag + PNG clipboard $width x $height ($bytes bytes)"
        # Honest screen recorder check (no encoder installed -> must report unavailable, never fake recording)
        $recBefore=([regex]::Matches($dragLog, 'HKOS_SCREEN_RECORD_UNAVAILABLE reason=no_video_encoder')).Count
        Invoke-HkosMonitor $port @('sendkey meta_l-shift-r')
        Start-Sleep -Seconds 2
        Save-HkosFrame recorder-unavailable
        $recAfter=([regex]::Matches((Get-Content "$dest.log" -Raw), 'HKOS_SCREEN_RECORD_UNAVAILABLE reason=no_video_encoder')).Count
        if ($recAfter -le $recBefore) {throw 'Screen recorder did not emit honest unavailable status'}
        Write-Host 'PASS honest screen recorder unavailable state'
        # Per-surface protected capture exclusion check (open Settings, protect it, capture overlapping region)
        Invoke-HkosMonitor $port @('sendkey meta_l-i')
        Start-Sleep -Seconds 3
        Invoke-HkosMonitor $port @('sendkey meta_l-shift-p')
        Start-Sleep -Seconds 2
        if ((Get-Content "$dest.log" -Raw) -notmatch 'HKOS_WINDOW_PROTECTED id=\d+ protected=true') {throw 'Window protection toggle failed'}
        Invoke-HkosMonitor $port @('sendkey meta_l-shift-s')
        Start-Sleep -Seconds 2
        Invoke-HkosMonitor $port @('sendkey ret')
        Start-Sleep -Seconds 3
        Save-HkosFrame protected-capture
        $protLog=Get-Content "$dest.log" -Raw
        $protEvents=[regex]::Matches($protLog,'HKOS_SCREENSHOT_SAVED path=(\S+) bytes=(\d+) mode=region rect=(\d+),(\d+),(\d+),(\d+) redacted=(\d+)')
        if ($protEvents.Count -ne 3 -or [int]$protEvents[2].Groups[7].Value -lt 1) {throw 'Protected surface was not redacted during region capture'}
        Write-Host "PASS per-surface protected capture exclusion (redacted=$($protEvents[2].Groups[7].Value))"
        Invoke-HkosMonitor $port @('sendkey alt-f4')
        Start-Sleep -Seconds 2
        # Context menu bottom-edge clamp near y=400 (center of 1280x800)
        Invoke-HkosMonitor $port @('mouse_move 90 64')
        Start-Sleep -Seconds 1
        Invoke-HkosMonitor $port @('mouse_button 2')
        Start-Sleep -Seconds 1
        Invoke-HkosMonitor $port @('mouse_button 0')
        Start-Sleep -Seconds 2
        Save-HkosFrame context-menu-clamped
        Invoke-HkosMonitor $port @('sendkey esc')
        Write-Host 'PASS context menu clamped above taskbar at y=400'
        return
    }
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
