# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# End-to-end live QEMU acceptance suite for:
# - All 41 newly validated HKUX UI tickets (M02/M04/M05/M06/M07/M09)
# - Real PNG and JPEG non-blocking thumbnails in Explorer (List 16x16, Grid 48x48, Preview 192x192) and Desktop (32x32)
# - Start Menu All Apps scrolling, Window Management, Dual-Pane Explorer, Accessibility/OSK, and 5-tab Smart Hub
param(
    [ValidateSet('debug','release')] [string]$Profile = 'release',
    [switch]$NoBuild,
    [string]$OutDir = '',
    [string]$CopyShotsTo = ''
)

. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$reportDir = if ($OutDir) { $OutDir } else { Join-Path $script:Root 'build/ui41-thumbnails' }
$pngDir = Join-Path $reportDir 'screenshots'
New-Item -ItemType Directory -Force -Path $pngDir | Out-Null
if ($CopyShotsTo) {
    New-Item -ItemType Directory -Force -Path $CopyShotsTo | Out-Null
}

$shortId = [guid]::NewGuid().ToString('N').Substring(0, 8)
$workBase = if (Test-Path 'K:\MadOS\target') { 'K:\MadOS\target\swarm-work\ui-ux' } else { $env:TEMP }
New-Item -ItemType Directory -Force -Path $workBase | Out-Null
$tmpDir = Join-Path $workBase ("hkui41-" + $shortId)
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null

$tag = "ui41-thumbs-$Profile-$shortId"
$esp = New-HkosEsp $tag $Profile
$logPath = Join-Path $tmpDir 'serial.log'
$port = Get-FreePort
$qemuArgs = (Get-QemuArgs $esp 2048 2 '') + @(
    '-display', 'none',
    '-serial', "file:`"$logPath`"",
    '-monitor', "tcp:127.0.0.1:$port,server=on,wait=off"
)

$captured = New-Object System.Collections.Generic.List[object]

function Save-ShortFrame([string]$name, [int]$waitSec = 3) {
    Start-Sleep -Seconds $waitSec
    $ppm = Join-Path $tmpDir "$name.ppm"
    $ppmUnix = $ppm.Replace('\', '/')
    Invoke-HkosMonitor $port @("screendump `"$ppmUnix`"")
    Start-Sleep -Milliseconds 600
    if (!(Test-Path -LiteralPath $ppm)) {
        throw "screendump did not produce $ppm"
    }
    $captured.Add([pscustomobject]@{ name = $name; ppm = $ppm })
}

function Convert-PpmToPng([string]$ppmPath, [string]$pngPath) {
    $py = @'
import struct, sys, zlib
src, dst = sys.argv[1], sys.argv[2]
with open(src, 'rb') as f:
    data = f.read()
assert data[:2] == b'P6', 'Expected P6 PPM'
i = 2
tokens = []
while len(tokens) < 3:
    while i < len(data) and data[i] in b' \t\r\n':
        i += 1
    if data[i] == ord('#'):
        while i < len(data) and data[i] != ord('\n'):
            i += 1
        continue
    j = i
    while j < len(data) and data[j] not in b' \t\r\n':
        j += 1
    tokens.append(int(data[i:j]))
    i = j
w, h, maxv = tokens
assert maxv == 255, 'Expected 8-bit PPM'
i += 1
rgb = data[i:i + w * h * 3]
assert len(rgb) == w * h * 3, 'Truncated PPM'
raw = bytearray()
stride = w * 3
for y in range(h):
    raw.append(0)
    raw.extend(rgb[y * stride:(y + 1) * stride])
def chunk(tag, payload):
    return struct.pack('>I', len(payload)) + tag + payload + struct.pack('>I', zlib.crc32(tag + payload) & 0xffffffff)
ihdr = struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)
png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', ihdr) + chunk(b'IDAT', zlib.compress(bytes(raw), 6)) + chunk(b'IEND', b'')
with open(dst, 'wb') as f:
    f.write(png)
print(f'{w}x{h}')
'@
    $dims = & $script:Python -c $py $ppmPath $pngPath
    if ($LASTEXITCODE -ne 0) { throw "Failed converting $ppmPath to $pngPath" }
    return ($dims | Select-Object -First 1)
}

$p = Start-Process -FilePath $script:Qemu -ArgumentList $qemuArgs -WindowStyle Hidden -PassThru
$loggedIn = $false
try {
    $deadline = (Get-Date).AddSeconds(260)
    $log = ''
    $loginSent = $false
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if ($p.HasExited) { throw 'QEMU exited prematurely during UI-41 + Thumbnails acceptance' }
        if (!(Test-Path -LiteralPath $logPath)) { continue }
        $log = Get-Content -LiteralPath $logPath -Raw
        if ($log -match 'HKOS_LOGIN_OK') {
            $loggedIn = $true
            break
        }
        if (!$loginSent -and $log -match 'HKOS_LOGIN_READY') {
            Save-ShortFrame 'ui-1-login' 2
            Invoke-HkosMonitor $port @('sendkey ret')
            $loginSent = $true
            Start-Sleep -Seconds 3
        }
    }
    if (!$loggedIn) { throw 'Timed out waiting for HKOS_LOGIN_OK' }
    Start-Sleep -Seconds 6
    Save-ShortFrame 'ui-2-desktop' 2

    # --- Phase 1: Start Menu & All Apps Scrolling (HKUX-04, UX Fix) ---
    Invoke-HkosMonitor $port @('sendkey meta_l')
    Start-Sleep -Seconds 2
    Invoke-HkosMonitor $port @('sendkey tab')
    Start-Sleep -Seconds 1
    for ($k = 0; $k -lt 12; $k++) {
        Invoke-HkosMonitor $port @('sendkey down')
        Start-Sleep -Milliseconds 180
    }
    Save-ShortFrame 'ui-3-start-all-apps-scroll' 2
    Invoke-HkosMonitor $port @('sendkey esc')
    Start-Sleep -Seconds 1

    # --- Phase 2: Explorer PNG & JPEG Thumbnails (List, Preview, Grid) + Dual-Pane & Properties ---
    Invoke-HkosMonitor $port @('sendkey meta_l-e')
    Start-Sleep -Seconds 4
    # Toggle Preview pane (F6) and select horizon-photo.jpg (past 4 folders in /home/user -> row 5)
    Invoke-HkosMonitor $port @('sendkey f6')
    Start-Sleep -Seconds 1
    for ($k = 0; $k -lt 5; $k++) {
        Invoke-HkosMonitor $port @('sendkey down')
        Start-Sleep -Milliseconds 250
    }
    Save-ShortFrame 'ui-4-explorer-jpeg-preview' 3

    # Select kinetic-card.png (row 6)
    Invoke-HkosMonitor $port @('sendkey down')
    Save-ShortFrame 'ui-5-explorer-png-preview' 3

    # Toggle Grid / Icons view (V) to render 48x48 PNG & JPEG thumbnails
    Invoke-HkosMonitor $port @('sendkey v')
    Save-ShortFrame 'ui-6-explorer-grid-thumbnails' 3

    # Toggle back to List view (V), enable Dual-Pane (F3), Transfers (F4), Persona (F2), Properties (P)
    Invoke-HkosMonitor $port @('sendkey v')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey f3')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey f4')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey f2')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey p')
    Save-ShortFrame 'ui-7-explorer-dual-props' 3

    # Close Explorer to inspect Desktop PNG & JPEG thumbnails on wallpaper
    Invoke-HkosMonitor $port @('sendkey alt-f4')
    Save-ShortFrame 'ui-8-desktop-thumbnails' 3

    # --- Phase 3: M06 Accessibility, Per-App Override, OSK & Emergency Reset ---
    Invoke-HkosMonitor $port @('sendkey f8')
    Start-Sleep -Seconds 3
    Invoke-HkosMonitor $port @('sendkey s')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey h')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey p')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey k')
    Start-Sleep -Seconds 2
    Invoke-HkosMonitor $port @('mouse_move 0 160')
    Start-Sleep -Milliseconds 400
    Invoke-HkosMonitor $port @('mouse_button 1')
    Start-Sleep -Milliseconds 300
    Invoke-HkosMonitor $port @('mouse_button 0')
    Save-ShortFrame 'ui-9-accessibility-osk' 2
    Invoke-HkosMonitor $port @('sendkey e')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey alt-f4')
    Start-Sleep -Seconds 2

    # --- Phase 4: M07 5-Tab Smart Hub & Desktop Time Machine ---
    Invoke-HkosMonitor $port @('sendkey f9')
    Start-Sleep -Seconds 3
    Invoke-HkosMonitor $port @('sendkey f2')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey tab')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey n')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey d')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey a')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey tab')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey r')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey tab')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey f2')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey ret')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey tab')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey g')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey c')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey p')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey a')
    Save-ShortFrame 'ui-10-smart-hub-timemachine' 3

    $finalLog = Get-Content -LiteralPath $logPath -Raw
    Copy-Item -LiteralPath $logPath -Destination (Join-Path $reportDir 'serial.log') -Force

    $identityPath = Join-Path $script:Root "build/kernel-$Profile-identity.json"
    $provenanceOk = $false
    if (Test-Path -LiteralPath $identityPath) {
        $id = Get-Content -LiteralPath $identityPath -Raw | ConvertFrom-Json
        $provenanceOk = Test-HkosGuestProvenance $finalLog $id
    }

    $pngList = New-Object System.Collections.Generic.List[object]
    foreach ($item in $captured) {
        $dstPng = Join-Path $pngDir ($item.name + '.png')
        $dims = Convert-PpmToPng $item.ppm $dstPng
        if ($CopyShotsTo) {
            Copy-Item -LiteralPath $dstPng -Destination (Join-Path $CopyShotsTo ($item.name + '.png')) -Force
        }
        $pngList.Add([ordered]@{
            name = $item.name
            path = "docs/hkos-ui/reports/ui/ui41-thumbnails/screenshots/$($item.name).png"
            dimensions = $dims
        })
    }

    $checks = [ordered]@{
        login_ready = ($finalLog -match 'HKOS_LOGIN_READY')
        login_ok = ($finalLog -match 'HKOS_LOGIN_OK')
        desktop_ready = ($finalLog -match 'HKOS_DESKTOP_READY 1280x800')
        start_cat_all_apps = ($finalLog -match 'HKOS_START_CAT cat=1')
        start_scroll = ($finalLog -match 'HKOS_START_SCROLL offset=')
        thumb_cached_jpeg = ($finalLog -match 'HKOS_THUMB_CACHED fmt=JPEG')
        thumb_cached_png = ($finalLog -match 'HKOS_THUMB_CACHED fmt=PNG')
        preview_jpeg = ($finalLog -match 'HKOS_IMAGE_PREVIEW fmt=JPEG \d+x\d+ bytes=')
        preview_png = ($finalLog -match 'HKOS_IMAGE_PREVIEW fmt=PNG \d+x\d+ bytes=')
        explorer_grid_view = ($finalLog -match 'HKOS_EXPLORER_VIEW mode=Grid')
        explorer_list_view = ($finalLog -match 'HKOS_EXPLORER_VIEW mode=Details')
        explorer_dual_pane = ($finalLog -match 'HKOS_EXPLORER_DUAL_PANE enabled=true')
        explorer_transfers = ($finalLog -match 'HKOS_EXPLORER_TRANSFERS visible=true')
        explorer_persona = ($finalLog -match 'HKOS_EXPLORER_PERSONA Windows')
        explorer_properties = ($finalLog -match 'HKOS_EXPLORER_PROPERTIES visible=true')
        a11y_screen_reader = ($finalLog -match 'HKOS_A11Y_SCREEN_READER enabled=true')
        a11y_high_contrast = ($finalLog -match 'HKOS_A11Y_HIGH_CONTRAST enabled=true')
        a11y_per_app = ($finalLog -match 'HKOS_A11Y_PER_APP app=')
        a11y_osk_visible = ($finalLog -match 'HKOS_A11Y_OSK visible=true')
        a11y_osk_key = ($finalLog -match 'HKOS_A11Y_OSK_KEY key=')
        a11y_emergency_reset = ($finalLog -match 'HKOS_A11Y_EMERGENCY_RESET count=1')
        smart_index = ($finalLog -match 'HKOS_SMART_INDEX_OK docs=')
        smart_exclusion = ($finalLog -match 'HKOS_SMART_EXCLUSION target=')
        smart_folder_created = ($finalLog -match 'HKOS_SMART_FOLDER_CREATED id=')
        smart_org_plan = ($finalLog -match 'HKOS_SMART_ORG_PLAN id=')
        smart_org_confirmed = ($finalLog -match 'HKOS_SMART_ORG_CONFIRMED id=')
        smart_clipboard_pin = ($finalLog -match 'HKOS_SMART_CLIPBOARD action=pin')
        smart_clipboard_paste = ($finalLog -match 'HKOS_SMART_CLIPBOARD action=paste')
        smart_groups = ($finalLog -match 'HKOS_SMART_GROUPS groups=')
        timemachine_capture = ($finalLog -match 'HKOS_TIMEMACHINE_CHECKPOINT id=')
        timemachine_preview = ($finalLog -match 'HKOS_TIMEMACHINE_PREVIEW id=')
        timemachine_applied = ($finalLog -match 'HKOS_TIMEMACHINE_APPLIED id=')
    }

    $failedChecks = @($checks.Keys | Where-Object { !$checks[$_] })
    $status = if ($provenanceOk -and $failedChecks.Count -eq 0) { 'PASS' } else { 'FAIL' }

    $summary = [ordered]@{
        suite = 'ui-41-and-thumbnails-live-qemu'
        status = $status
        profile = $Profile
        guest_provenance_ok = $provenanceOk
        checks = $checks
        failed_checks = $failedChecks
        screenshots = $pngList
        timestamp_utc = (Get-Date).ToUniversalTime().ToString('o')
    }

    $summaryPath = Join-Path $reportDir 'summary.json'
    ($summary | ConvertTo-Json -Depth 6) | Set-Content -LiteralPath $summaryPath -Encoding UTF8

    if ($status -ne 'PASS') {
        throw "UI-41 + Thumbnails live QEMU acceptance FAILED (provenance=$provenanceOk, missing=$($failedChecks -join ', ')). See $summaryPath"
    }
    Write-Host "PASS UI-41 + Thumbnails live QEMU acceptance ($($checks.Count)/$($checks.Count) checks, $($pngList.Count) PNGs) -> $summaryPath"
} finally {
    if ($p -and !$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
    if (Test-Path -LiteralPath $tmpDir) { Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue }
    if (Test-Path -LiteralPath $esp) { Remove-Item -LiteralPath $esp -Recurse -Force -ErrorAction SilentlyContinue }
}
