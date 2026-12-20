# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Live QEMU UI acceptance harness for M05 (Explorer Properties, Transfers, Disk Manager),
# M06 (F8 Accessibility & Diagnostics, High Contrast, Per-App Override, OSK routing, Emergency Reset),
# and M07 (F9 5-tab Smart Explorer & Desktop Time Machine).
# Portable Windows PowerShell 5.1 script using scripts/hkos.ps1 and short $env:TEMP screendump paths.
param(
    [ValidateSet('debug','release')] [string]$Profile = 'release',
    [switch]$NoBuild,
    [string]$OutDir = '',
    [string]$CopyShotsTo = ''
)

. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$reportDir = if ($OutDir) { $OutDir } else { Join-Path $script:Root 'docs/hkos-ui/reports/ui/m05-m07' }
$pngDir = Join-Path $reportDir 'screenshots'
New-Item -ItemType Directory -Force -Path $pngDir | Out-Null
if ($CopyShotsTo) {
    New-Item -ItemType Directory -Force -Path $CopyShotsTo | Out-Null
}

# Short $env:TEMP path keeps QEMU HMP `screendump` lines well below HMP readline limits.
$shortId = [guid]::NewGuid().ToString('N').Substring(0, 8)
$tmpDir = Join-Path $env:TEMP ("hk57-" + $shortId)
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null

$tag = "m05-m07-$Profile"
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
        if ($p.HasExited) { throw 'QEMU exited prematurely during M05-M07 acceptance' }
        if (!(Test-Path -LiteralPath $logPath)) { continue }
        $log = Get-Content -LiteralPath $logPath -Raw
        if ($log -match 'HKOS_LOGIN_OK') {
            $loggedIn = $true
            break
        }
        if (!$loginSent -and $log -match 'HKOS_LOGIN_READY') {
            Invoke-HkosMonitor $port @('sendkey ret')
            $loginSent = $true
            Start-Sleep -Seconds 3
        }
    }
    if (!$loggedIn) { throw 'Timed out waiting for HKOS_LOGIN_OK' }
    Start-Sleep -Seconds 8

    # --- Phase 1: M05 Explorer (Properties, Transfers, Persona, Mkdir, Disk Manager) ---
    Invoke-HkosMonitor $port @('sendkey meta_l-e')
    Start-Sleep -Seconds 4
    Invoke-HkosMonitor $port @('sendkey ctrl-n')
    Start-Sleep -Seconds 2
    Invoke-HkosMonitor $port @('sendkey f2')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey f4')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey down')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey p')
    Save-ShortFrame 'm05-explorer-properties' 3

    Invoke-HkosMonitor $port @('sendkey f1')
    Save-ShortFrame 'm05-disk-manager' 3

    Invoke-HkosMonitor $port @('sendkey alt-f4')
    Start-Sleep -Seconds 2

    # --- Phase 2: M06 Accessibility & Diagnostics (HC, Per-App Override, OSK routing, Emergency Reset) ---
    Invoke-HkosMonitor $port @('sendkey f8')
    Start-Sleep -Seconds 3
    Invoke-HkosMonitor $port @('sendkey s')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey h')
    Start-Sleep -Seconds 2
    Invoke-HkosMonitor $port @('sendkey t')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey p')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey k')
    Start-Sleep -Seconds 2
    # Move cursor from desktop center (640,400) down onto OSK Row 0 ('Y' key at y=560) and click.
    Invoke-HkosMonitor $port @('mouse_move 0 160')
    Start-Sleep -Milliseconds 500
    Invoke-HkosMonitor $port @('mouse_button 1')
    Start-Sleep -Milliseconds 400
    Invoke-HkosMonitor $port @('mouse_button 0')
    Save-ShortFrame 'm06-a11y-perapp-osk' 3

    Invoke-HkosMonitor $port @('sendkey e')
    Save-ShortFrame 'm06-a11y-emergency-reset' 3

    Invoke-HkosMonitor $port @('sendkey alt-f4')
    Start-Sleep -Seconds 2

    # --- Phase 3: M07 Smart Explorer (5 tabs) ---
    Invoke-HkosMonitor $port @('sendkey f9')
    Start-Sleep -Seconds 4
    Invoke-HkosMonitor $port @('sendkey f2')
    Save-ShortFrame 'm07-smart-tab0-search' 3

    Invoke-HkosMonitor $port @('sendkey tab')
    Start-Sleep -Seconds 2
    Invoke-HkosMonitor $port @('sendkey n')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey d')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey a')
    Save-ShortFrame 'm07-smart-tab1-folders-org' 3

    Invoke-HkosMonitor $port @('sendkey tab')
    Start-Sleep -Seconds 2
    Invoke-HkosMonitor $port @('sendkey r')
    Save-ShortFrame 'm07-smart-tab2-graph-versions' 3

    Invoke-HkosMonitor $port @('sendkey tab')
    Start-Sleep -Seconds 2
    Invoke-HkosMonitor $port @('sendkey f2')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey ret')
    Save-ShortFrame 'm07-smart-tab3-clipboard' 3

    Invoke-HkosMonitor $port @('sendkey tab')
    Start-Sleep -Seconds 2
    Invoke-HkosMonitor $port @('sendkey g')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey c')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey p')
    Start-Sleep -Seconds 1
    Invoke-HkosMonitor $port @('sendkey a')
    Save-ShortFrame 'm07-smart-tab4-timemachine' 3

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
            path = "docs/hkos-ui/reports/ui/m05-m07/screenshots/$($item.name).png"
            dimensions = $dims
        })
    }

    $checks = [ordered]@{
        m05_mkdir = ($finalLog -match 'HKOS_EXPLORER_MKDIR path=')
        m05_persona = ($finalLog -match 'HKOS_EXPLORER_PERSONA Windows')
        m05_transfers = ($finalLog -match 'HKOS_EXPLORER_TRANSFERS visible=true')
        m05_properties = ($finalLog -match 'HKOS_EXPLORER_PROPERTIES visible=true')
        m05_disks = ($finalLog -match 'HKOS_EXPLORER_DISKS visible=true')
        m06_screen_reader = ($finalLog -match 'HKOS_A11Y_SCREEN_READER enabled=true')
        m06_high_contrast = ($finalLog -match 'HKOS_A11Y_HIGH_CONTRAST enabled=true')
        m06_per_app = ($finalLog -match 'HKOS_A11Y_PER_APP app=explorer')
        m06_osk_visible = ($finalLog -match 'HKOS_A11Y_OSK visible=true')
        m06_osk_key_routed = ($finalLog -match 'HKOS_A11Y_OSK_KEY key=')
        m06_emergency_reset = ($finalLog -match 'HKOS_A11Y_EMERGENCY_RESET count=1')
        m07_index = ($finalLog -match 'HKOS_SMART_INDEX_OK docs=')
        m07_exclusion = ($finalLog -match 'HKOS_SMART_EXCLUSION target=')
        m07_tab1 = ($finalLog -match 'HKOS_SMART_TAB tab=1')
        m07_folder_created = ($finalLog -match 'HKOS_SMART_FOLDER_CREATED id=')
        m07_org_plan = ($finalLog -match 'HKOS_SMART_ORG_PLAN id=')
        m07_org_confirmed = ($finalLog -match 'HKOS_SMART_ORG_CONFIRMED id=')
        m07_tab2 = ($finalLog -match 'HKOS_SMART_TAB tab=2')
        m07_tab3 = ($finalLog -match 'HKOS_SMART_TAB tab=3')
        m07_clipboard_pin = ($finalLog -match 'HKOS_SMART_CLIPBOARD action=pin')
        m07_clipboard_paste = ($finalLog -match 'HKOS_SMART_CLIPBOARD action=paste')
        m07_tab4 = ($finalLog -match 'HKOS_SMART_TAB tab=4')
        m07_groups = ($finalLog -match 'HKOS_SMART_GROUPS groups=')
        m07_timemachine_capture = ($finalLog -match 'HKOS_TIMEMACHINE_CHECKPOINT id=')
        m07_timemachine_preview = ($finalLog -match 'HKOS_TIMEMACHINE_PREVIEW id=')
        m07_timemachine_applied = ($finalLog -match 'HKOS_TIMEMACHINE_APPLIED id=')
    }

    $failedChecks = @($checks.Keys | Where-Object { !$checks[$_] })
    $status = if ($provenanceOk -and $failedChecks.Count -eq 0) { 'PASS' } else { 'FAIL' }
    $res = if ($finalLog -match 'HKOS_DESKTOP_READY (\d+x\d+)') { $Matches[1] } else { 'unknown' }

    $summary = [ordered]@{
        suite = 'm05-m07-live-ui'
        status = $status
        profile = $Profile
        desktop_resolution = $res
        guest_provenance_ok = $provenanceOk
        tickets_exercised = @(
            'HKUX-05-05', 'HKUX-05-06', 'HKUX-05-07', 'HKUX-05-10', 'HKUX-05-12', 'HKUX-05-15',
            'HKUX-06-10', 'HKUX-06-12', 'HKUX-06-14', 'HKUX-06-16',
            'HKUX-07-01', 'HKUX-07-02', 'HKUX-07-03', 'HKUX-07-04', 'HKUX-07-05',
            'HKUX-07-06', 'HKUX-07-07', 'HKUX-07-08', 'HKUX-07-09', 'HKUX-07-10'
        )
        checks = $checks
        failed_checks = $failedChecks
        screenshots = $pngList
        timestamp_utc = (Get-Date).ToUniversalTime().ToString('o')
    }

    $summaryPath = Join-Path $reportDir 'summary.json'
    ($summary | ConvertTo-Json -Depth 6) | Set-Content -LiteralPath $summaryPath -Encoding UTF8

    if ($status -ne 'PASS') {
        throw "M05-M07 live QEMU acceptance FAILED (provenance=$provenanceOk, missing=$($failedChecks -join ', ')). See $summaryPath"
    }
    Write-Host "PASS M05-M07 live QEMU UI acceptance ($($checks.Count)/$($checks.Count) checks, $($pngList.Count) PNGs) -> $summaryPath"
} finally {
    if ($p -and !$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
    if (Test-Path -LiteralPath $tmpDir) { Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue }
}
