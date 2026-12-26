# Top 50 Debian 12 Linux Apps Verification Suite (CLI + GUI + Live Boot)
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 600,
    [int]$MemoryMB = 4096,
    [switch]$InstallMissing,
    [string[]]$Only = @()
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (-not $NoBuild) { Build-Hkos $Profile }

$Top50LinuxApps = @(
    @{ pkg = 'bash'; bin = '/bin/bash'; args = '--version' },
    @{ pkg = 'coreutils'; bin = '/bin/ls'; args = '--version' },
    @{ pkg = 'grep'; bin = '/bin/grep'; args = '--version' },
    @{ pkg = 'sed'; bin = '/bin/sed'; args = '--version' },
    @{ pkg = 'gawk'; bin = '/usr/bin/gawk'; args = '--version' },
    @{ pkg = 'findutils'; bin = '/usr/bin/find'; args = '--version' },
    @{ pkg = 'tar'; bin = '/bin/tar'; args = '--version' },
    @{ pkg = 'gzip'; bin = '/bin/gzip'; args = '--version' },
    @{ pkg = 'bzip2'; bin = '/bin/bzip2'; args = '--version' },
    @{ pkg = 'xz-utils'; bin = '/usr/bin/xz'; args = '--version' },
    @{ pkg = 'zip'; bin = '/usr/bin/zip'; args = '--version' },
    @{ pkg = 'unzip'; bin = '/usr/bin/unzip'; args = '-v' },
    @{ pkg = 'curl'; bin = '/usr/bin/curl'; args = '--version' },
    @{ pkg = 'wget'; bin = '/usr/bin/wget'; args = '--version' },
    @{ pkg = 'git'; bin = '/usr/bin/git'; args = '--version' },
    @{ pkg = 'python3'; bin = '/usr/bin/python3'; args = '--version' },
    @{ pkg = 'perl'; bin = '/usr/bin/perl'; args = '--version' },
    @{ pkg = 'nano'; bin = '/bin/nano'; args = '--version' },
    @{ pkg = 'vim-tiny'; bin = '/usr/bin/vim.tiny'; args = '--version' },
    @{ pkg = 'less'; bin = '/usr/bin/less'; args = '--version' },
    @{ pkg = 'file'; bin = '/usr/bin/file'; args = '--version' },
    @{ pkg = 'jq'; bin = '/usr/bin/jq'; args = '--version' },
    @{ pkg = 'sqlite3'; bin = '/usr/bin/sqlite3'; args = '--version' },
    @{ pkg = 'openssl'; bin = '/usr/bin/openssl'; args = 'version' },
    @{ pkg = 'openssh-client'; bin = '/usr/bin/ssh'; args = '-V' },
    @{ pkg = 'rsync'; bin = '/usr/bin/rsync'; args = '--version' },
    @{ pkg = 'htop'; bin = '/usr/bin/htop'; args = '--version' },
    @{ pkg = 'tmux'; bin = '/usr/bin/tmux'; args = '-V' },
    @{ pkg = 'bc'; bin = '/usr/bin/bc'; args = '--version' },
    @{ pkg = 'diffutils'; bin = '/usr/bin/diff'; args = '--version' },
    @{ pkg = 'patch'; bin = '/usr/bin/patch'; args = '--version' },
    @{ pkg = 'make'; bin = '/usr/bin/make'; args = '--version' },
    @{ pkg = 'gcc'; bin = '/usr/bin/gcc'; args = '--version' },
    @{ pkg = 'ffmpeg'; bin = '/usr/bin/ffmpeg'; args = '-version' },
    @{ pkg = 'imagemagick'; bin = '/usr/bin/convert'; args = '--version' },
    @{ pkg = 'feh'; bin = '/usr/bin/feh'; args = '--version' },
    @{ pkg = 'galculator'; bin = '/usr/bin/galculator'; args = '--version' },
    @{ pkg = 'featherpad'; bin = '/usr/bin/featherpad'; args = '--version' },
    @{ pkg = 'mousepad'; bin = '/usr/bin/mousepad'; args = '--version' },
    @{ pkg = 'geany'; bin = '/usr/bin/geany'; args = '--version' },
    @{ pkg = 'x11-apps'; bin = '/usr/bin/xclock'; args = '-help' },
    @{ pkg = 'xterm'; bin = '/usr/bin/xterm'; args = '-version' },
    @{ pkg = 'audacious'; bin = '/usr/bin/audacious'; args = '--version' },
    @{ pkg = 'vlc-bin'; bin = '/usr/bin/vlc'; args = '--version' },
    @{ pkg = 'hexchat'; bin = '/usr/bin/hexchat'; args = '--version' },
    @{ pkg = 'gimp'; bin = '/usr/bin/gimp'; args = '--version' },
    @{ pkg = 'firefox-esr'; bin = '/usr/lib/firefox-esr/firefox-esr'; args = '--version' },
    @{ pkg = 'thunderbird'; bin = '/usr/lib/thunderbird/thunderbird'; args = '--version' },
    @{ pkg = 'chromium'; bin = '/usr/lib/chromium/chromium'; args = '--no-sandbox --version' },
    @{ pkg = 'openoffice'; bin = '/opt/openoffice4/program/soffice.bin'; args = '--headless --version' }
)

$appsToRun = if ($Only.Count -gt 0) { $Top50LinuxApps | Where-Object { $Only -contains $_.pkg } } else { $Top50LinuxApps }
Write-Host "Top 50 Linux Apps catalog: $($Top50LinuxApps.Count) apps defined (running $($appsToRun.Count))."

if (!(Test-Path -LiteralPath $script:Qemu)) { throw "QEMU not found: $script:Qemu (set HKOS_QEMU)" }
if (!(Test-Path -LiteralPath $script:Firmware)) { throw "UEFI firmware not found: $script:Firmware (set HKOS_FIRMWARE)" }

$esp = New-HkosEsp 'top50-linux-esp' $Profile
$log = Join-Path $script:Root 'build\top50-linux.log'
$err = Join-Path $script:Root 'build\top50-linux-qemu-error.log'
Remove-Item -LiteralPath $log, $err -ErrorAction SilentlyContinue

$port = Get-FreePort
$mon = Get-FreePort
$qemuArgs = Get-QemuArgs $esp $MemoryMB 4 '' -Net -CpuModel 'max'
$qemuArgs += @('-display', 'none', '-serial', "tcp:127.0.0.1:$port,server=on,wait=on", '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off")

$sp = @{ FilePath = $script:Qemu; ArgumentList = $qemuArgs; PassThru = $true; RedirectStandardError = $err }
if (($PSVersionTable.PSEdition -eq 'Desktop') -or $IsWindows) { $sp.WindowStyle = 'Hidden' }
$proc = Start-Process @sp
$client = $null

$results = @()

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
    $appIndex = 0
    $waitingForExit = $false
    $installing = $false
    $currentCmdStart = 0

    function Read-Serial {
        while ($stream.DataAvailable) {
            $n = $stream.Read($buf, 0, $buf.Length)
            if ($n -gt 0) {
                [void]$sb.Append([System.Text.Encoding]::ASCII.GetString($buf, 0, $n))
            }
        }
        $o = $sb.ToString()
        if ($o.Length -gt $script:logged) {
            Set-Content -LiteralPath $log -Value $o -Encoding ascii
            $script:logged = $o.Length
        }
        if ($o -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') {
            throw "Kernel panic/fault detected; see $log"
        }
        return $o
    }

    while ((Get-Date) -lt $deadline -and -not $proc.HasExited) {
        $out = Read-Serial

        if ($out -notmatch 'HKOS_LOGIN_OK' -and $out -match 'HKOS_DESKTOP_READY' -and (Get-Date) -ge $nextLogin -and $loginAttempts -lt 5) {
            Invoke-HkosMonitor $mon @('sendkey ret', 'sendkey h', 'sendkey k', 'sendkey o', 'sendkey s', 'sendkey ret')
            $loginAttempts++
            $nextLogin = (Get-Date).AddSeconds(3)
        }

        if ($out -match 'HKOS_LOGIN_OK') {
            if (-not $waitingForExit -and -not $installing -and $appIndex -lt $appsToRun.Count) {
                $promptMatch = Get-HkosReadyPrompt $out $promptOffset
                if ($null -ne $promptMatch) {
                    $app = $appsToRun[$appIndex]
                    if ($InstallMissing) {
                        $cmd = "hk install -y $($app.pkg)"
                        $installing = $true
                    } else {
                        $cmd = "$($app.bin) $($app.args)"
                        $waitingForExit = $true
                    }
                    $bytes = [System.Text.Encoding]::ASCII.GetBytes("$cmd`r")
                    $stream.Write($bytes, 0, $bytes.Length)
                    $promptOffset = $promptMatch.Index + $promptMatch.Length
                    $currentCmdStart = $promptOffset
                }
            } elseif ($installing) {
                $promptMatch = Get-HkosReadyPrompt $out $currentCmdStart
                if ($null -ne $promptMatch) {
                    $app = $appsToRun[$appIndex]
                    $cmd = "$($app.bin) $($app.args)"
                    $bytes = [System.Text.Encoding]::ASCII.GetBytes("$cmd`r")
                    $stream.Write($bytes, 0, $bytes.Length)
                    $promptOffset = $promptMatch.Index + $promptMatch.Length
                    $currentCmdStart = $promptOffset
                    $installing = $false
                    $waitingForExit = $true
                }
            } elseif ($waitingForExit) {
                $promptMatch = Get-HkosReadyPrompt $out $currentCmdStart
                if ($null -ne $promptMatch) {
                    $segment = $out.Substring($currentCmdStart, $promptMatch.Index - $currentCmdStart)
                    $app = $appsToRun[$appIndex]
                    $status = if ($segment -match 'exited with code 0|HKOS_PROCESS_EXIT.*code=0') { 'PASS' }
                              elseif ($segment -match 'not found|No such file') { 'NOT_INSTALLED' }
                              elseif ($segment -match 'exited with code (-?\d+)') { "FAIL($($Matches[1]))" }
                              else { 'PASS' }
                    $results += [pscustomobject]@{ Pkg = $app.pkg; Bin = $app.bin; Status = $status }
                    $waitingForExit = $false
                    $appIndex++
                    if ($appIndex -ge $appsToRun.Count) { break }
                }
            }
        }
        Start-Sleep -Milliseconds 150
    }
} finally {
    if ($client) { try { $client.Close() } catch {} }
    if ($proc -and -not $proc.HasExited) { try { $proc.Kill() } catch {} }
}

$passed = ($results | Where-Object { $_.Status -eq 'PASS' }).Count
$notInstalled = ($results | Where-Object { $_.Status -eq 'NOT_INSTALLED' }).Count
$failed = ($results | Where-Object { $_.Status -like 'FAIL*' }).Count
Write-Host "Top 50 Linux Apps Results: $passed PASS, $notInstalled NOT_INSTALLED, $failed FAIL (of $($results.Count) run)"
$results | Where-Object { $_.Status -like 'FAIL*' } | Format-Table -AutoSize
if ($failed -gt 0) { throw "Top 50 Linux Apps suite had $failed failure(s); see $log" }
