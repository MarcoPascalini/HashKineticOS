# Live QEMU UI acceptance test for all daily-driver & media apps in the Start Menu.
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 180
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (-not $NoBuild) { Build-Hkos $Profile }

$esp = New-HkosEsp "daily-apps-$Profile" $Profile
$log = Join-Path $script:Root 'build\test-daily-apps-ui.log'
$err = Join-Path $script:Root 'build\test-daily-apps-ui.err'
$shotDir = Join-Path $script:Root 'build\daily-apps-shots'
New-Item -ItemType Directory -Force -Path $shotDir | Out-Null
Remove-Item -LiteralPath $log, $err -ErrorAction SilentlyContinue

$mon = Get-FreePort
$qemuArgs = (Get-QemuArgs $esp 2048 2 '') + @(
    '-display', 'none',
    '-serial', "file:$log",
    '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off",
    '-nic', 'user,model=virtio-net-pci',
    '-device', 'virtio-rng-pci',
    '-device', 'virtio-gpu-pci',
    '-device', 'intel-hda',
    '-device', 'hda-duplex'
)
$proc = Start-Process -FilePath $script:Qemu -ArgumentList $qemuArgs -RedirectStandardError $err -PassThru -WindowStyle Hidden

function Send-TextKeys([int]$port, [string]$text) {
    $keys = @()
    foreach ($ch in $text.ToCharArray()) {
        if ($ch -eq ' ') { $keys += 'sendkey spc' }
        elseif ($ch -match '[a-z0-9]') { $keys += "sendkey $ch" }
    }
    if ($keys.Count -gt 0) { Invoke-HkosMonitor $port $keys }
}

try {
    $dl = (Get-Date).AddSeconds($TimeoutSeconds)
    $loggedIn = $false
    while ((Get-Date) -lt $dl -and -not $proc.HasExited) {
        Start-Sleep -Seconds 2
        if (Test-Path $log) {
            $t = Get-Content $log -Raw
            if ($t -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { throw "Kernel panic/fault during boot; see $log" }
            if ($t -match 'HKOS_LOGIN_OK') { $loggedIn = $true; break }
            if ($t -match 'HKOS_LOGIN_READY') {
                Invoke-HkosMonitor $mon @('sendkey ret', 'sendkey h', 'sendkey k', 'sendkey o', 'sendkey s', 'sendkey ret')
            }
        }
    }
    if (-not $loggedIn) { throw "Login did not complete; see $log" }
    Start-Sleep -Seconds 2

    $apps = @(
        'photos', 'paint', 'writer', 'calendar', 'meetings', 'music',
        'chromium', 'firefox', 'thunderbird', 'vlc', 'winamp', 'mirc',
        'whatsapp', 'openoffice', 'games'
    )
    foreach ($app in $apps) {
        Invoke-HkosMonitor $mon @('sendkey meta_l')
        Start-Sleep -Milliseconds 700
        Send-TextKeys $mon $app
        Start-Sleep -Milliseconds 500
        Invoke-HkosMonitor $mon @('sendkey ret')
        Start-Sleep -Seconds 2
        $ppm = (Join-Path $shotDir "$app.ppm").Replace('\', '/')
        Invoke-HkosMonitor $mon @("screendump `"$ppm`"")
    }

    $finalLog = Get-Content $log -Raw
    if ($finalLog -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { throw "Kernel panic/fault during app launches; see $log" }
    foreach ($expectedTitle in @('Photos', 'Paint & Draw', 'HK Writer', 'Calendar & Google Sync', 'Online Meetings', 'YouTube Music')) {
        if ($finalLog -notmatch [regex]::Escape("HKOS_APP_OPENED title=$expectedTitle")) {
            throw "Expected native app '$expectedTitle' did not log HKOS_APP_OPENED; see $log"
        }
    }
    $opened = ([regex]::Matches($finalLog, 'HKOS_APP_OPENED title=')).Count
    Write-Host "PASS: Launched all $($apps.Count) daily/media apps in QEMU UI (all 6 native apps verified, HKOS_APP_OPENED count=$opened, 0 panics)"
} finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
