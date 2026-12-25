# Interactive QEMU test for `hk install chromium` -> `Continue? [Y/n]` -> `Y`.
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [int]$MemoryMB = 4096,
    [int]$DiskSizeMB = 2048,
    [int]$TimeoutSeconds = 300,
    [switch]$NoDisk
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')

if (!(Test-Path -LiteralPath $script:Qemu)) { throw "QEMU not found: $script:Qemu (set HKOS_QEMU)" }
if (!(Test-Path -LiteralPath $script:Firmware)) { throw "UEFI firmware not found: $script:Firmware (set HKOS_FIRMWARE)" }

$esp = New-HkosEsp 'hk-chromium-esp' $Profile
$diskPath = ''
if (-not $NoDisk) {
    $diskPath = Join-Path $script:Root 'build\hk-chromium-disk.img'
    if (Test-Path -LiteralPath $diskPath) { Remove-Item -LiteralPath $diskPath -Force }
    $fs = [System.IO.File]::Create($diskPath)
    try {
        $fs.SetLength([int64]$DiskSizeMB * 1024 * 1024)
    } finally {
        $fs.Dispose()
    }
}

$log = Join-Path $script:Root 'build\hk-chromium.log'
$err = Join-Path $script:Root 'build\hk-chromium-qemu-error.log'
Remove-Item -LiteralPath $log, $err -ErrorAction SilentlyContinue

$port = Get-FreePort
$mon = Get-FreePort
$qemuArgs = Get-QemuArgs $esp $MemoryMB 4 $diskPath -Net -CpuModel 'max'
$qemuArgs += @('-display', 'none', '-serial', "tcp:127.0.0.1:$port,server=on,wait=on", '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off")

$sp = @{ FilePath = $script:Qemu; ArgumentList = $qemuArgs; PassThru = $true; RedirectStandardError = $err }
if (($PSVersionTable.PSEdition -eq 'Desktop') -or $IsWindows) { $sp.WindowStyle = 'Hidden' }
$proc = Start-Process @sp
$client = $null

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
    $loginAttempts = 0
    $nextLogin = [datetime]::MinValue
    $promptOffset = 0
    $cmdIndex = 0
    $cmds = @('hk install chromium')
    $confirmSent = $false
    $runSent = $false
    $done = $false

    while ((Get-Date) -lt $deadline -and -not $proc.HasExited) {
        while ($stream.DataAvailable) {
            $n = $stream.Read($buf, 0, $buf.Length)
            if ($n -gt 0) {
                [void]$sb.Append([System.Text.Encoding]::ASCII.GetString($buf, 0, $n))
            }
        }
        $out = $sb.ToString()
        if ($out.Length -gt $logged) {
            Set-Content -LiteralPath $log -Value $out -Encoding ascii
            $logged = $out.Length
        }

        if ($out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') {
            throw "Kernel panic/fault detected; see $log"
        }

        # Handle login prompt via QEMU monitor keys (same as Test-HkosBoot)
        if ($out -notmatch 'HKOS_LOGIN_OK' -and $out -match 'HKOS_DESKTOP_READY' -and (Get-Date) -ge $nextLogin -and $loginAttempts -lt 5) {
            Invoke-HkosMonitor $mon @('sendkey ret', 'sendkey h', 'sendkey k', 'sendkey o', 'sendkey s', 'sendkey ret')
            $loginAttempts++
            $nextLogin = (Get-Date).AddSeconds(3)
        }

        # Once logged in, send commands on ready prompt
        if ($out -match 'HKOS_LOGIN_OK') {
            if ($cmdIndex -lt $cmds.Count) {
                $promptMatch = Get-HkosReadyPrompt $out $promptOffset
                if ($null -ne $promptMatch) {
                    $cmd = $cmds[$cmdIndex]
                    $bytes = [System.Text.Encoding]::ASCII.GetBytes("$cmd`r")
                    $stream.Write($bytes, 0, $bytes.Length)
                    $promptOffset = $promptMatch.Index + $promptMatch.Length
                    $cmdIndex++
                }
            } elseif (-not $confirmSent -and $out.Substring($promptOffset) -match 'Continue\?\s*\[Y/n\]') {
                $bytes = [System.Text.Encoding]::ASCII.GetBytes("Y`r")
                $stream.Write($bytes, 0, $bytes.Length)
                $confirmSent = $true
            } elseif ($confirmSent -and -not $runSent) {
                $afterCmd = $out.Substring($promptOffset)
                $promptMatch = Get-HkosReadyPrompt $out $promptOffset
                if ($null -ne $promptMatch -or $afterCmd -match 'Done\.\s+\d+\s+package\(s\)\s+installed\.') {
                    $bytes = [System.Text.Encoding]::ASCII.GetBytes("/usr/lib/chromium/chromium --no-sandbox --disable-gpu --version`r")
                    $stream.Write($bytes, 0, $bytes.Length)
                    $promptOffset = if ($null -ne $promptMatch) { $promptMatch.Index + $promptMatch.Length } else { $out.Length }
                    $runSent = $true
                }
            } elseif ($runSent) {
                $promptMatch = Get-HkosReadyPrompt $out $promptOffset
                if ($null -ne $promptMatch) {
                    $done = $true
                    break
                }
            }
            if ($cmdIndex -gt 0 -and $out.Substring($promptOffset) -match 'hk exited with code ([1-9]\d*)') {
                throw "hk failed with exit code $($Matches[1]); see $log"
            }
        }

        Start-Sleep -Milliseconds 100
    }

    $finalOut = $sb.ToString()
    Set-Content -LiteralPath $log -Value $finalOut -Encoding ascii

    if (-not $done) {
        throw "Timed out waiting for hk install chromium completion; see $log"
    }
    if ($finalOut -notmatch 'Done\.\s+\d+\s+package\(s\)\s+installed\.') {
        throw "hk install chromium did not report Done. ... package(s) installed.; see $log"
    }
    Write-Output "PASS: hk install chromium completed cleanly (see $log)"
} finally {
    if ($client) { $client.Dispose() }
    if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
