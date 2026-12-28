# Live QEMU test for preinstalled third-party apps in esp/apps/ (/mnt/disk0p1/apps/).
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 150
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (-not $NoBuild) { Build-Hkos $Profile }

$esp = New-HkosEsp "preinstalled-$Profile" $Profile
& (Join-Path $PSScriptRoot 'stage-preinstalled-apps.ps1') -EspDir $esp

$log = Join-Path $script:Root 'build\test-preinstalled-apps-live.log'
$err = Join-Path $script:Root 'build\test-preinstalled-apps-live.err'
Remove-Item -LiteralPath $log, $err -ErrorAction SilentlyContinue

. (Join-Path $PSScriptRoot 'assert-app-run.ps1')
$complete = $false
$port = Get-FreePort
$mon = Get-FreePort
$qemuArgs = (Get-QemuArgs $esp 2048 2 '') + @(
    '-display', 'none',
    '-serial', "tcp:127.0.0.1:$port,server=on,wait=on",
    '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off",
    '-nic', 'user,model=virtio-net-pci',
    '-device', 'virtio-rng-pci',
    '-device', 'virtio-gpu-pci',
    '-device', 'intel-hda',
    '-device', 'hda-duplex'
)
$proc = Start-Process -FilePath $script:Qemu -ArgumentList $qemuArgs -RedirectStandardError $err -PassThru -WindowStyle Hidden
$client = $null
try {
    $dl = (Get-Date).AddSeconds($TimeoutSeconds)
    while (-not $client -and (Get-Date) -lt $dl) {
        try { $client = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $port) } catch { Start-Sleep -Milliseconds 200 }
    }
    if (-not $client) { throw "Could not connect to QEMU serial port; see $err" }
    $stream = $client.GetStream()
    $buf = New-Object byte[] 65536
    $sb = [System.Text.StringBuilder]::new()
    $loginAttempts = 0; $nextLogin = [datetime]::MinValue
    $po = 0; $ci = 0
    $cmds = @(
        '/mnt/disk0p1/apps/vlc/vlc.exe --version',
        '/mnt/disk0p1/apps/winamp/winamp.exe',
        '/mnt/disk0p1/apps/games/hk-arcade.elf --help',
        '/mnt/disk0p1/apps/games/suika3-win64.exe'
    )
    while ((Get-Date) -lt $dl -and -not $proc.HasExited) {
        while ($stream.DataAvailable) {
            $n = $stream.Read($buf, 0, $buf.Length)
            if ($n -gt 0) { [void]$sb.Append([System.Text.Encoding]::ASCII.GetString($buf, 0, $n)) }
        }
        $out = $sb.ToString()
        if ($out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { break }
        if ($out -notmatch 'HKOS_LOGIN_OK' -and $out -match 'HKOS_DESKTOP_READY' -and (Get-Date) -ge $nextLogin -and $loginAttempts -lt 5) {
            Invoke-HkosMonitor $mon @('sendkey ret', 'sendkey h', 'sendkey k', 'sendkey o', 'sendkey s', 'sendkey ret')
            $loginAttempts++; $nextLogin = (Get-Date).AddSeconds(3)
        }
        if ($out -match 'HKOS_LOGIN_OK' -and $ci -lt $cmds.Count) {
            $pm = Get-HkosReadyPrompt $out $po
            if ($null -ne $pm) {
                $b = [System.Text.Encoding]::ASCII.GetBytes("$($cmds[$ci])`r")
                $stream.Write($b, 0, $b.Length)
                $po = $pm.Index + $pm.Length
                $ci++
            }
        } elseif ($ci -eq $cmds.Count) {
            $pm = Get-HkosReadyPrompt $out $po
            if ($null -ne $pm) { $complete = $true; break }
        }
        Start-Sleep -Milliseconds 200
    }
    Set-Content -LiteralPath $log -Value $sb.ToString() -Encoding ascii
    $finalOut = $sb.ToString()
    if ($finalOut -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { throw "Kernel panic/fault; see $log" }
    Assert-HkosAppRun $finalOut $cmds $complete
    Write-Host "Completed preinstalled app probes; see $log"
    ($finalOut -split "`n" | Where-Object { $_ -match 'HKOS_PROCESS_EXIT|HKOS_WIN32_IMPORT_REFUSED|missing|error|VLC|Winamp|suika|arcade' }) -join "`n"
} finally {
    if ($client) { $client.Close() }
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
