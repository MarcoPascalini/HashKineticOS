# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Simultaneous Mixed-Desktop QEMU Acceptance Harness:
# Launches Native HKOS shell + Windows PE32 (tools/gui32_probe.c) + Linux Wayland (tools/wayland_probe.rs)
# simultaneously on the SAME compositor, verifying pixel coexistence, focus handoff, and clean surface
# reclamation on dismissal. Writes docs/hkos-ui/reports/ui/mixed-desktop/summary.json + PNG screenshots.
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 220,
    [int]$Cpus = 4,
    [string]$ReportDir = ''
)

. (Join-Path $PSScriptRoot 'hkos.ps1')

if (!$NoBuild) {
    Build-Hkos $Profile
}

$receipt = Join-Path $script:Root "build\kernel-$Profile-identity.json"
if (!(Test-Path -LiteralPath $receipt)) { throw 'Missing build identity receipt; rebuild without -NoBuild' }
$identity = Get-Content -Raw -LiteralPath $receipt | ConvertFrom-Json
$kernelFile = Join-Path $script:Root "kernel\target\x86_64-unknown-none\$Profile\hkos-kernel"
if ($identity.id -notmatch '^[0-9a-f]{32}$' -or $identity.profile -ne $Profile -or (Get-FileHash -LiteralPath $kernelFile -Algorithm SHA256).Hash -ne $identity.kernelSha256) {
    throw 'Kernel build identity receipt mismatch; rebuild without -NoBuild'
}
if ($identity.sourceSha256 -notmatch '^[0-9a-f]{64}$' -or (Get-HkosSourceFingerprint) -cne $identity.sourceSha256) {
    throw 'Source fingerprint mismatch; rebuild without -NoBuild'
}

$outDir = if ($ReportDir) { $ReportDir } else { Join-Path $script:Root 'docs\hkos-ui\reports\ui\mixed-desktop' }
New-Item -ItemType Directory -Force -Path $outDir, (Join-Path $script:Root 'build') | Out-Null

# 1. Compile Windows PE32 GDI fixture (tools/gui32_probe.c) & Linux Wayland fixture (tools/wayland_probe.rs)
$oldPath = $env:PATH
$gui32Exe = Join-Path $script:Root 'build\mixed-gui32.exe'
$wayElf = Join-Path $script:Root 'build\mixed-wayprobe.elf'
$disk = Join-Path $script:Root 'build\mixed-desktop-disk.img'
try {
    $vc = (Get-ChildItem 'C:\Program Files*\Microsoft Visual Studio\*\*\VC\Tools\MSVC\*\bin\Hostx64\x86\cl.exe' | Sort-Object FullName | Select-Object -Last 1).Directory.FullName
    $sdk = (Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\Lib\*\um\x86\User32.lib' | Sort-Object FullName | Select-Object -Last 1).Directory.Parent.Parent.Name
    $kit = 'C:\Program Files (x86)\Windows Kits\10'
    $env:PATH = "$vc;$env:PATH"
    & "$vc\cl.exe" /nologo /O1 /GS- /Zl "/I$vc\..\..\..\include" "/I$kit\Include\$sdk\um" "/I$kit\Include\$sdk\shared" "/I$kit\Include\$sdk\ucrt" "/Fo$(Join-Path $script:Root 'build\mixed-gui32.obj')" "/Fe$gui32Exe" (Join-Path $script:Root 'tools\gui32_probe.c') /link /nodefaultlib /entry:entry /subsystem:windows /fixed /dynamicbase:no "/libpath:$kit\Lib\$sdk\um\x86" kernel32.lib user32.lib gdi32.lib
    if ($LASTEXITCODE -ne 0) { throw 'PE32 gui32_probe compilation failed' }
    & rustc --edition 2021 --target x86_64-unknown-none -C opt-level=s -C panic=abort -C relocation-model=static (Join-Path $script:Root 'tools\wayland_probe.rs') -o $wayElf
    if ($LASTEXITCODE -ne 0) { throw 'Linux wayland_probe compilation failed' }
} finally {
    $env:PATH = $oldPath
}

# 2. Build minimal FAT32 disk image carrying GUI32.EXE and WAYPROBE.ELF
$fatGenPy = @'
import struct, sys

def make_fat32(out_path, files):
    part_start = 2048
    total_sectors = 64 * 1024 * 2
    part_sectors = total_sectors - part_start
    reserved = 32
    num_fats = 2
    fat_sectors = 1024
    data_start = reserved + num_fats * fat_sectors
    img = bytearray(total_sectors * 512)
    struct.pack_into('<BBBBBBBBII', img, 446, 0x00, 0x20, 0x21, 0x00, 0x0C, 0xFE, 0xFF, 0xFF, part_start, part_sectors)
    img[510:512] = b'\x55\xAA'
    vbr = part_start * 512
    img[vbr:vbr+11] = b'\xEB\x58\x90MSDOS5.0'
    struct.pack_into('<HBHBHHBHHHII', img, vbr + 11, 512, 1, reserved, num_fats, 0, 0, 0xF8, 0, 63, 255, part_start, part_sectors)
    struct.pack_into('<IHHIHH', img, vbr + 36, fat_sectors, 0, 0, 2, 1, 6)
    img[vbr + 64] = 0x80
    img[vbr + 66] = 0x29
    struct.pack_into('<I11s8s', img, vbr + 67, 0x20261220, b'HKOSMIXED  ', b'FAT32   ')
    img[vbr + 510:vbr + 512] = b'\x55\xAA'
    fsi = vbr + 512
    struct.pack_into('<I', img, fsi, 0x41615252)
    struct.pack_into('<III', img, fsi + 484, 0x61417272, 0xFFFFFFFF, 0xFFFFFFFF)
    img[fsi + 510:fsi + 512] = b'\x55\xAA'
    f0 = (part_start + reserved) * 512
    f1 = (part_start + reserved + fat_sectors) * 512
    def set_fat(c, v):
        struct.pack_into('<I', img, f0 + c * 4, v)
        struct.pack_into('<I', img, f1 + c * 4, v)
    set_fat(0, 0x0FFFFFF8)
    set_fat(1, 0x0FFFFFFF)
    set_fat(2, 0x0FFFFFFF)
    root = (part_start + data_start) * 512
    nxt = 3
    for idx, (dos, data) in enumerate(files):
        n = max(1, (len(data) + 511) // 512)
        first = nxt
        for c in range(n):
            cur = first + c
            set_fat(cur, 0x0FFFFFFF if c + 1 == n else cur + 1)
            off = (part_start + data_start + (cur - 2)) * 512
            chunk = data[c * 512:(c + 1) * 512]
            img[off:off + len(chunk)] = chunk
        nxt += n
        d = root + idx * 32
        img[d:d + 11] = dos
        img[d + 11] = 0x20
        struct.pack_into('<HH', img, d + 20, (first >> 16) & 0xFFFF, 0)
        struct.pack_into('<HH', img, d + 26, first & 0xFFFF, 0)
        struct.pack_into('<I', img, d + 28, len(data))
    with open(out_path, 'wb') as f:
        f.write(img)

with open(sys.argv[2], 'rb') as f: pe = f.read()
with open(sys.argv[3], 'rb') as f: elf = f.read()
make_fat32(sys.argv[1], [(b'GUI32   EXE', pe), (b'WAYPROBEELF', elf)])
'@
$fatPyFile = Join-Path $script:Root 'build\mixed-desktop-fat.py'
[System.IO.File]::WriteAllText($fatPyFile, $fatGenPy, [System.Text.UTF8Encoding]::new($false))
try {
    & $script:Python $fatPyFile $disk $gui32Exe $wayElf
    if ($LASTEXITCODE -ne 0) { throw 'Failed to create mixed-desktop FAT32 disk' }
} finally {
    Remove-Item -LiteralPath $fatPyFile -Force -ErrorAction SilentlyContinue
}

# 3. Boot HKOS in QEMU and drive simultaneous Native + PE32 + Wayland desktop lifecycle
$esp = New-HkosEsp 'mixed-desktop-esp' $Profile
$log = Join-Path $script:Root 'build\mixed-desktop.log'
$err = Join-Path $script:Root 'build\mixed-desktop-qemu-error.log'
if (Test-Path -LiteralPath $log) { Remove-Item -LiteralPath $log -Force }

# Short $env:TEMP screendump paths prevent QEMU HMP readline overflow on long worktree paths.
$tmpTag = [guid]::NewGuid().ToString('N').Substring(0, 8)
$ppmCoexist = Join-Path $env:TEMP "hkmd-$tmpTag-1.ppm"
$ppmAfterWl = Join-Path $env:TEMP "hkmd-$tmpTag-2.ppm"
$ppmAfterPe = Join-Path $env:TEMP "hkmd-$tmpTag-3.ppm"

$port = Get-FreePort
$mon = Get-FreePort
$qemuArgs = Get-QemuArgs $esp 512 $Cpus $disk
$qemuArgs += @('-display', 'none', '-serial', "tcp:127.0.0.1:$port,server=on,wait=on", '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off")
$sp = @{ FilePath = $script:Qemu; ArgumentList = $qemuArgs; PassThru = $true; RedirectStandardError = $err }
if (($PSVersionTable.PSEdition -eq 'Desktop') -or $IsWindows) { $sp.WindowStyle = 'Hidden' }
$proc = Start-Process @sp
$client = $null

$phase = 'boot'
$pePid = ''
$wlPid = ''
$guestVerified = $false

try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while (-not $client -and (Get-Date) -lt $deadline) {
        try { $client = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $port) } catch { Start-Sleep -Milliseconds 200 }
    }
    if (-not $client) { throw "Could not connect to QEMU serial port; see $err" }

    $stream = $client.GetStream()
    $buf = New-Object byte[] 65536
    $sb = [System.Text.StringBuilder]::new()
    $logged = 0
    $loginSent = $false
    $confirmationSent = $false
    $nextLogin = [datetime]::MinValue
    $promptOffset = 0

    $prepCmds = @(
        'cp /mnt/disk1p1/GUI32.EXE /tmp/gui32.exe',
        'chmod 755 /tmp/gui32.exe',
        'cp /mnt/disk1p1/WAYPROBE.ELF /tmp/wayprobe.elf',
        'chmod 755 /tmp/wayprobe.elf',
        '/tmp/gui32.exe &'
    )
    $sent = 0
    $wlLaunched = $false
    $coexistShot = $false
    $afterWlShot = $false
    $escSent = $false
    $afterPeShot = $false

    function Send-SerialLine([string]$Line) {
        $bytes = [System.Text.Encoding]::ASCII.GetBytes($Line + "`r")
        $stream.Write($bytes, 0, $bytes.Length)
    }

    while ((Get-Date) -lt $deadline) {
        while ($stream.DataAvailable) {
            $n = $stream.Read($buf, 0, $buf.Length)
            [void]$sb.Append([System.Text.Encoding]::ASCII.GetString($buf, 0, $n))
        }
        $out = $sb.ToString()
        if ($out.Length -gt $logged) {
            [System.IO.File]::AppendAllText($log, $out.Substring($logged), [System.Text.Encoding]::ASCII)
            $logged = $out.Length
        }
        if ($out -match 'HKOS_PANIC|HKOS_[A-Z_]*ERROR') {
            throw "Guest emitted error/panic during mixed-desktop test; see $log"
        }
        $guestVerified = Test-HkosGuestProvenance $out $identity

        # Handle graphical login screen via QEMU monitor (matches scripts/hkos.ps1)
        if ($out -match 'HKOS_LOGIN_READY' -and $out -notmatch 'HKOS_LOGIN_OK' -and (Get-Date) -ge $nextLogin) {
            Invoke-HkosMonitor $mon @('sendkey ret')
            $loginSent = $true
            $nextLogin = (Get-Date).AddSeconds(3)
        }

        # Step 1: Stage fixtures and launch PE32 GUI window in background
        if ($sent -lt $prepCmds.Count -and $out -match 'HKOS_FOREIGN_MOUNTED disk=1 partition=1 fs=FAT32 path=/mnt/disk1p1') {
            $pm = Get-HkosReadyPrompt $out $promptOffset
            if ($pm) {
                $promptOffset = $pm.Index + $pm.Length
                Send-SerialLine $prepCmds[$sent]
                $sent++
            }
        }

        # Step 2: Once PE32 window is presented (shell already returned to prompt after '&'), launch Linux Wayland client concurrently!
        if ($sent -eq $prepCmds.Count -and !$wlLaunched -and $guestVerified) {
            $mPe = [regex]::Match($out, '(?m)^HKOS_WIN_EXEC pid=(\d+) path=/tmp/gui32\.exe ')
            if ($mPe.Success) {
                $pePid = $mPe.Groups[1].Value
                if ($out -match "(?m)^HKOS_WIN_PRESENT pid=$pePid " -and $out -notmatch "(?m)^HKOS_PROCESS_EXIT pid=$pePid ") {
                    $promptOffset = $out.Length
                    Send-SerialLine '/tmp/wayprobe.elf'
                    $wlLaunched = $true
                    $phase = 'coexist'
                }
            }
        }

        # Step 3: Capture Frame 1 when BOTH PE32 and Wayland are simultaneously live on the Native desktop!
        if ($wlLaunched -and !$coexistShot -and $out -match '(?m)^HKUX_WL_FRAME_OK') {
            $mWl = [regex]::Match($out, '(?m)^HKOS_LINUX_EXEC pid=(\d+) path=/tmp/wayprobe\.elf ')
            if ($mWl.Success) { $wlPid = $mWl.Groups[1].Value }
            if ($out -match "(?m)^HKOS_PROCESS_EXIT pid=$pePid ") {
                throw 'PE32 exited prematurely before Wayland coexistence capture'
            }
            Start-Sleep -Seconds 3
            Invoke-HkosMonitor $mon @("screendump `"$($ppmCoexist.Replace('\', '/'))`"")
            $coexistShot = $true
            $phase = 'wait-wl-exit'
        }

        # Step 4: After Wayland exits cleanly, capture Frame 2 (PE32 still intact, Wayland reclaimed) and dismiss PE32
        if ($coexistShot -and !$afterWlShot -and $out -match '(?m)^HKUX_WL_RELEASE_OK' -and $out -match '(?m)^HKOS_PROCESS_EXIT pid=\d+ name=wayprobe\.elf code=0') {
            Start-Sleep -Seconds 2
            Invoke-HkosMonitor $mon @("screendump `"$($ppmAfterWl.Replace('\', '/'))`"")
            $afterWlShot = $true
            # Dismiss PE32 via Escape key (send twice with brief delay in case focus settled)
            Invoke-HkosMonitor $mon @('sendkey esc')
            $escSent = $true
            $phase = 'wait-pe-exit'
        }

        # Step 5: Once PE32 exits cleanly, capture Frame 3 (all foreign surfaces reclaimed, Native desktop clean)
        if ($escSent -and !$afterPeShot -and $out -match "(?m)^HKOS_PROCESS_EXIT pid=$pePid name=gui32\.exe code=0") {
            Start-Sleep -Seconds 2
            Invoke-HkosMonitor $mon @("screendump `"$($ppmAfterPe.Replace('\', '/'))`"")
            $afterPeShot = $true
            $phase = 'done'
            break
        }

        if ($proc.HasExited) { throw "QEMU exited unexpectedly in phase $phase; see $log" }
        Start-Sleep -Milliseconds 150
    }

    if ($phase -ne 'done') {
        throw "Mixed-desktop test timed out in phase '$phase'; see $log"
    }
} finally {
    if ($client) { try { $client.Close() } catch {} }
    if ($proc -and !$proc.HasExited) { try { $proc.Kill() } catch {} }
}

# 4. Verify pixels across all 3 frames, convert PPM -> PNG, and write summary.json
$verifyPy = @'
import json, struct, sys, zlib
from datetime import datetime, timezone
from pathlib import Path

ppm1, ppm2, ppm3, out_dir, profile, git_head, pe_pid, wl_pid = sys.argv[1:9]
out_path = Path(out_dir)

def load_ppm(p):
    with open(p, 'rb') as f:
        if f.readline().strip() != b'P6':
            raise ValueError(f'Not P6 PPM: {p}')
        w, h = map(int, f.readline().split())
        if f.readline().strip() != b'255':
            raise ValueError(f'Expected maxval 255: {p}')
        data = f.read()
    if len(data) != 3 * w * h:
        raise ValueError(f'Truncated PPM: {p}')
    return w, h, data

def write_png(path, w, h, rgb):
    raw = bytearray()
    stride = w * 3
    for y in range(h):
        raw.append(0)
        raw.extend(rgb[y * stride:(y + 1) * stride])
    def chunk(tag, payload):
        crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
        return struct.pack('>I', len(payload)) + tag + payload + struct.pack('>I', crc)
    ihdr = struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)
    png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', ihdr) + chunk(b'IDAT', zlib.compress(bytes(raw), 6)) + chunk(b'IEND', b'')
    Path(path).write_bytes(png)

def count_rgb(frame, x, y, w, h, hex_rgb):
    fw, fh, data = frame
    color = bytes.fromhex(hex_rgb)
    total = 0
    for j in range(y, y + h):
        row = data[3 * (j * fw + x):3 * (j * fw + x + w)]
        for i in range(0, len(row), 3):
            if row[i:i + 3] == color:
                total += 1
    return total

def count_pred(frame, x, y, w, h, pred):
    fw, fh, data = frame
    total = 0
    for j in range(y, y + h):
        row = data[3 * (j * fw + x):3 * (j * fw + x + w)]
        for i in range(0, len(row), 3):
            if pred(row[i], row[i + 1], row[i + 2]):
                total += 1
    return total

def non_black_ratio(frame, x, y, w, h):
    fw, fh, data = frame
    nb = 0
    tot = w * h
    for j in range(y, y + h):
        row = data[3 * (j * fw + x):3 * (j * fw + x + w)]
        for i in range(0, len(row), 3):
            if row[i] or row[i + 1] or row[i + 2]:
                nb += 1
    return round(nb / max(1, tot), 4)

f1 = load_ppm(ppm1)
f2 = load_ppm(ppm2)
f3 = load_ppm(ppm3)
w, h, _ = f1

png1 = out_path / 'mixed-1-coexistence.png'
png2 = out_path / 'mixed-2-after-wayland-exit.png'
png3 = out_path / 'mixed-3-after-pe32-dismiss.png'
write_png(png1, *f1)
write_png(png2, *f2)
write_png(png3, *f3)

# Frame 1: Simultaneous Native + PE32 (left non-overlapped x=162..472; inactive-dimmed blue #113d7c while Wayland holds focus) + Wayland (center x=480..800)
f1_pe_blue = count_pred(f1, 162, 216, 310, 200, lambda r, g, b: (10 <= r <= 30) and (50 <= g <= 90) and (110 <= b <= 170))
f1_pe_text = count_pred(f1, 190, 252, 160, 20, lambda r, g, b: r >= 160 and g >= 160 and b >= 160) + count_pred(f1, 190, 290, 160, 20, lambda r, g, b: r >= 160 and g >= 160 and b >= 160)
f1_wl_dark = count_rgb(f1, w // 2 - 160, h // 2 - 140, 320, 280, '143053')
f1_wl_cyan = count_rgb(f1, w // 2 - 160, h // 2 - 140, 320, 280, '29b9c9')
f1_native_taskbar = non_black_ratio(f1, 0, h - 48, w, 48)

# Frame 2: Wayland exited & reclaimed; PE32 full client area restored & intact
f2_pe_blue = count_rgb(f2, 162, 216, 420, 200, '164f9f')
f2_wl_cyan = count_rgb(f2, w // 2 - 160, h // 2 - 140, 320, 280, '29b9c9')

# Frame 3: PE32 dismissed via Escape & reclaimed; Native desktop clean
f3_pe_blue = count_rgb(f3, 162, 216, 420, 200, '164f9f')
f3_wl_cyan = count_rgb(f3, w // 2 - 160, h // 2 - 140, 320, 280, '29b9c9')
f3_native_taskbar = non_black_ratio(f3, 0, h - 48, w, 48)

checks = [
    {'id': 'coexist_native_shell_intact', 'pass': f1_native_taskbar > 0.5, 'observed': f1_native_taskbar, 'expected': '> 0.5'},
    {'id': 'coexist_pe32_blue_visible', 'pass': f1_pe_blue >= 45000, 'observed': f1_pe_blue, 'expected': '>= 45000'},
    {'id': 'coexist_pe32_gdi_text_visible', 'pass': f1_pe_text >= 600, 'observed': f1_pe_text, 'expected': '>= 600'},
    {'id': 'coexist_wayland_dark_visible', 'pass': f1_wl_dark >= 26000, 'observed': f1_wl_dark, 'expected': '>= 26000'},
    {'id': 'coexist_wayland_cyan_visible', 'pass': f1_wl_cyan >= 26000, 'observed': f1_wl_cyan, 'expected': '>= 26000'},
    {'id': 'after_wl_wayland_reclaimed', 'pass': f2_wl_cyan <= 100, 'observed': f2_wl_cyan, 'expected': '<= 100'},
    {'id': 'after_wl_pe32_survives_intact', 'pass': f2_pe_blue >= 72000, 'observed': f2_pe_blue, 'expected': '>= 72000'},
    {'id': 'after_pe_pe32_reclaimed', 'pass': f3_pe_blue <= 100, 'observed': f3_pe_blue, 'expected': '<= 100'},
    {'id': 'after_pe_wayland_still_clean', 'pass': f3_wl_cyan <= 100, 'observed': f3_wl_cyan, 'expected': '<= 100'},
    {'id': 'after_pe_native_shell_intact', 'pass': f3_native_taskbar > 0.5, 'observed': f3_native_taskbar, 'expected': '> 0.5'},
]

passed = sum(1 for c in checks if c['pass'])
failed = len(checks) - passed
summary = {
    'schema_version': 1,
    'generated_utc': datetime.now(timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ'),
    'profile': profile,
    'git_head': git_head,
    'resolution': f'{w}x{h}',
    'abis_verified': ['Native', 'Pe32', 'Elf64-Wayland'],
    'pids': {'pe32': int(pe_pid) if pe_pid.isdigit() else pe_pid, 'wayland': int(wl_pid) if wl_pid.isdigit() else wl_pid},
    'counts': {'total': len(checks), 'passed': passed, 'failed': failed},
    'screenshots': [str(png1.name), str(png2.name), str(png3.name)],
    'checks': checks,
}
(out_path / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n', encoding='utf-8')
print(f'MIXED_DESKTOP_CHECKS passed={passed}/{len(checks)} failed={failed}')
for c in checks:
    print(f"  [{'PASS' if c['pass'] else 'FAIL'}] {c['id']}: observed={c['observed']} expected={c['expected']}")
if failed > 0:
    sys.exit(1)
'@

$verifyPyFile = Join-Path $script:Root 'build\mixed-desktop-verify.py'
[System.IO.File]::WriteAllText($verifyPyFile, $verifyPy, [System.Text.UTF8Encoding]::new($false))
try {
    $gitHead = (& git -C $script:Root rev-parse --short HEAD 2>$null)
    & $script:Python $verifyPyFile $ppmCoexist $ppmAfterWl $ppmAfterPe $outDir $Profile $gitHead $pePid $wlPid
    if ($LASTEXITCODE -ne 0) { throw 'Mixed-desktop pixel verification failed' }
    Write-Host "PASS: Simultaneous Mixed-Desktop (Native + PE32 + Wayland) -> $outDir\summary.json"
} finally {
    Remove-Item -LiteralPath $verifyPyFile, $ppmCoexist, $ppmAfterWl, $ppmAfterPe -Force -ErrorAction SilentlyContinue
}
