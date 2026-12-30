# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Shared HKOS build/run/test helpers for Windows PowerShell.
# Dot-source:  . (Join-Path $PSScriptRoot 'hkos.ps1')
$ErrorActionPreference = 'Stop'
$script:Root = Split-Path -Parent $PSScriptRoot
$script:Cargo = if ($env:USERPROFILE -and (Test-Path (Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'))) { Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' } else { 'cargo' }
$script:Qemu = if ($env:HKOS_QEMU) { $env:HKOS_QEMU } else { 'C:\Program Files\qemu\qemu-system-x86_64.exe' }
$script:Python = if (Get-Command python -ErrorAction SilentlyContinue) { 'python' } else { 'python3' }
$script:Firmware = if ($env:HKOS_FIRMWARE) { $env:HKOS_FIRMWARE } else { 'C:\Program Files\qemu\share\edk2-x86_64-code.fd' }

# A bare prompt can be followed by asynchronous persistence telemetry before polling.
# Only this known kernel record is allowed; never accept arbitrary command output.
function Get-HkosReadyPrompt([string]$Output, [int]$ConsumedOffset) {
    $pattern = '(?m)^/[^\r\n>\x1b]*[>$] (?=(?:(?:(?:HKOS_PERSIST_SYNC_FAILED read failed\r?\n)?HKOS_PERSIST_SYNC changes=[0-9]+|HKOS_DESKTOPS_SAVED ok=(?:true|false) windows=[0-9]+|\[hk:[0-9]+\] HKOS_DRIVER_(?:SCAN|AUTO) [^\r\n]*|HKOS_PNP_(?:READY|REMOVED|NOTIFY|RESCAN) [^\r\n]*|HKOS_(?:DISK_(?:ADDED|REMOVED)|DRIVE(?:_GONE|_LETTERS_(?:LOADED|SAVED))?|USB_HOTPLUG|MSC_DMA_RELEASED) [^\r\n]*)\r?\n)*\z)'
    $match = [regex]::Match($Output, $pattern)
    if ($match.Success -and $match.Index -ge $ConsumedOffset) { return $match }
    return $null
}

function Invoke-Cargo([string]$Dir, [string[]]$CargoArgs) {
    if ($CargoArgs[0] -in @('build', 'run', 'test', 'check') -and $CargoArgs -notcontains '--locked') {
        $CargoArgs = @($CargoArgs[0], '--locked') + @($CargoArgs | Select-Object -Skip 1)
    }
    Push-Location $Dir
    try { & $script:Cargo @CargoArgs; if ($LASTEXITCODE -ne 0) { throw "cargo $($CargoArgs -join ' ') failed in $Dir" } }
    finally { Pop-Location }
}

# Canonical source inventory is shared with build-evidence.ps1. Hash its UTF-8
# text with LF separators independently of the host PowerShell encoding.
function Get-HkosSourceFingerprint([string]$ManifestPath = '') {
    $lines = @(& $script:Python (Join-Path $script:Root 'scripts/source-baseline.py'))
    if ($LASTEXITCODE -ne 0 -or !$lines.Count) { throw 'Source inventory failed' }
    $json = $lines -join "`n"
    $manifest = $json | ConvertFrom-Json
    if ($manifest.schema -ne 1 -or !$manifest.files.Count) { throw 'Invalid source inventory' }
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($json)
    if ($ManifestPath) { [System.IO.File]::WriteAllBytes($ManifestPath, $bytes) }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-', '').ToLowerInvariant() }
    finally { $sha.Dispose() }
}

# Build order matters: user programs -> kernel -> loader (whose build.rs packs the initramfs).
function Build-Hkos([string]$Profile = 'debug', [string]$KernelFeatures = '', [string]$LoaderFeatures = '') {
    $rel = if ($Profile -eq 'release') { @('--release') } else { @() }
    $evidenceDir = Join-Path $script:Root ("build/source-check-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $evidenceDir | Out-Null
    $before = Join-Path $evidenceDir 'before.json'
    $after = Join-Path $evidenceDir 'after.json'
    $sourceHash = Get-HkosSourceFingerprint $before
    Invoke-Cargo (Join-Path $script:Root 'user') (@('build', '--release'))
    $k = @('build', '--target', 'x86_64-unknown-none') + $rel
    if ($KernelFeatures) { $k += @('--features', $KernelFeatures) }
    $receipt = Join-Path $script:Root "build\kernel-$Profile-identity.json"
    if (Test-Path -LiteralPath $receipt) { Remove-Item -LiteralPath $receipt }
    $idSha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $idBytes = [System.Text.Encoding]::UTF8.GetBytes("$sourceHash|$Profile|$KernelFeatures|$LoaderFeatures")
        $id = [BitConverter]::ToString($idSha.ComputeHash($idBytes)).Replace('-', '').ToLowerInvariant().Substring(0, 32)
    } finally { $idSha.Dispose() }
    $previousId = $env:HKOS_BUILD_ID
    $previousSource = $env:HKOS_SOURCE_SHA256
    try {
        $env:HKOS_BUILD_ID = $id
        $env:HKOS_SOURCE_SHA256 = $sourceHash
        Invoke-Cargo (Join-Path $script:Root 'kernel') $k
    } finally { $env:HKOS_BUILD_ID = $previousId; $env:HKOS_SOURCE_SHA256 = $previousSource }
    # Keep the built ELF within the UEFI loader's BOOT_FILE_MAX (src/main.rs).
    $kernelFile = Join-Path $script:Root "kernel\target\x86_64-unknown-none\$Profile\hkos-kernel"
    $kernelBytes = (Get-Item -LiteralPath $kernelFile).Length
    if ($kernelBytes -gt 64MB) { throw "Kernel is $kernelBytes bytes, exceeding the UEFI loader's 64 MiB limit." }
    $l = @('build', '--target', 'x86_64-unknown-uefi') + $rel
    if ($LoaderFeatures) { $l += @('--features', $LoaderFeatures) }
    Invoke-Cargo $script:Root $l
    $b = @('build', '--target', 'x86_64-unknown-none') + $rel
    Invoke-Cargo (Join-Path $script:Root 'bios') $b
    New-Item -ItemType Directory -Force (Split-Path -Parent $receipt) | Out-Null
    if ((Get-HkosSourceFingerprint $after) -cne $sourceHash) {
        $old = [System.Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
        $new = [System.Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
        foreach ($entry in (Get-Content -Raw -LiteralPath $before | ConvertFrom-Json).files) { $old.Add($entry.path, $entry.sha256) }
        foreach ($entry in (Get-Content -Raw -LiteralPath $after | ConvertFrom-Json).files) { $new.Add($entry.path, $entry.sha256) }
        $names = [System.Collections.Generic.SortedSet[string]]::new([StringComparer]::Ordinal)
        $names.UnionWith($old.Keys); $names.UnionWith($new.Keys)
        foreach ($name in $names) {
            if (!$old.ContainsKey($name)) { Write-Host "added: $name" }
            elseif (!$new.ContainsKey($name)) { Write-Host "removed: $name" }
            elseif ($old[$name] -cne $new[$name]) { Write-Host "changed: $name" }
        }
        throw "Source changed during build; rebuild required. Manifests: $evidenceDir"
    }
    Remove-Item -LiteralPath $evidenceDir -Recurse -Force
    @{ id = $id; sourceSha256 = $sourceHash; profile = $Profile; kernelSha256 = (Get-FileHash -LiteralPath $kernelFile -Algorithm SHA256).Hash; kernelFeatures = $KernelFeatures; loaderFeatures = $LoaderFeatures } | ConvertTo-Json | Set-Content -LiteralPath $receipt -Encoding ascii
}

# Legacy-BIOS raw disk image (MBR loader + kernel + initramfs).
function New-HkosBiosImage([string]$Name = 'hkos-bios', [string]$Profile = 'debug') {
    $img = Join-Path $script:Root "build\$Name.img"
    Invoke-Cargo (Join-Path $script:Root 'tools\mkbios') @('run', '--quiet', '--',
        (Join-Path $script:Root "bios\target\x86_64-unknown-none\$Profile\hkos-bios"),
        (Join-Path $script:Root "kernel\target\x86_64-unknown-none\$Profile\hkos-kernel"),
        (Join-Path $script:Root 'build\initramfs.tar'), $img) | Out-Host
    return $img
}

function New-HkosEsp([string]$Name = 'esp', [string]$Profile = 'debug') {
    $esp = Join-Path $script:Root "build\$Name"
    $boot = Join-Path $esp 'EFI\BOOT'
    New-Item -ItemType Directory -Force -Path $boot | Out-Null
    Copy-Item (Join-Path $script:Root "target\x86_64-unknown-uefi\$Profile\hkos-boot.efi") (Join-Path $boot 'BOOTX64.EFI') -Force
    Copy-Item (Join-Path $script:Root "kernel\target\x86_64-unknown-none\$Profile\hkos-kernel") (Join-Path $esp 'HKOSKERNEL') -Force
    Copy-Item (Join-Path $script:Root 'build\initramfs.tar') (Join-Path $esp 'INITRAMFS') -Force
    return $esp
}

function Get-QemuArgs([string]$Esp, [int]$MemoryMB = 512, [int]$Cpus = 4, [string]$Disk = '', [switch]$Net, [string]$CpuModel = '', [string[]]$ExtraArgs = @(), [string]$BiosImage = '', [string]$Machine = 'q35', [string]$DiskBus = 'ide') {
    $cm = if ($CpuModel) { @('-cpu', $CpuModel) } else { @() }
    $nicModel = if ($env:HKOS_NIC_MODEL) { $env:HKOS_NIC_MODEL } else { 'e1000' }
    $n = if ($Net) { @('-nic', "user,model=$nicModel") } else { @('-net', 'none') }
    $d = if (!$Disk) { @() } elseif ($DiskBus -eq 'nvme') { @('-drive', "file=`"$Disk`",format=raw,if=none,id=n0", '-device', 'nvme,serial=hkos-test,drive=n0') } else { @('-drive', "file=`"$Disk`",format=raw,if=none,id=d0", '-device', 'ide-hd,drive=d0,bus=ide.2') }
    if ($BiosImage) {
        return $cm + @('-drive', "format=raw,file=`"$BiosImage`"") + $d + $ExtraArgs + @('-machine', $Machine, '-m', "$MemoryMB", '-smp', "$Cpus", '-no-reboot') + $n
    }
    return $cm + $d + $ExtraArgs + @('-machine', $Machine, '-m', "$MemoryMB", '-smp', "$Cpus",
        '-drive', "if=pflash,format=raw,readonly=on,file=`"$script:Firmware`"",
        '-drive', "format=raw,file=fat:rw:`"$Esp`"", '-no-reboot') + $n
}

# Ask the OS for an unused TCP port (avoids clashes with a QEMU that is still shutting down).
function Get-FreePort {
    $l = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0); $l.Start()
    $p = $l.LocalEndpoint.Port; $l.Stop(); return $p
}

# HMP commands must be acknowledged before closing the socket.
function Read-HkosMonitorPrompt($Stream) {
    $Stream.ReadTimeout = 5000
    $reply = [System.Text.StringBuilder]::new()
    while ($reply.Length -lt 65536) {
        $b = $Stream.ReadByte()
        if ($b -lt 0) { throw 'QEMU monitor disconnected' }
        [void]$reply.Append([char]$b)
        if ($reply.Length -ge 7 -and $reply.ToString($reply.Length - 7, 7) -eq '(qemu) ') { return $reply.ToString() }
    }
    throw 'QEMU monitor response exceeded limit'
}
function Invoke-HkosMonitor([int]$Port, [string[]]$Commands) {
    $m = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $Port)
    try {
        $stream = $m.GetStream(); $stream.WriteTimeout = 5000
        [void](Read-HkosMonitorPrompt $stream)
        foreach ($command in $Commands) {
            $bytes = [System.Text.Encoding]::ASCII.GetBytes($command + "`n")
            $stream.Write($bytes, 0, $bytes.Length)
            $reply = Read-HkosMonitorPrompt $stream
            if ($reply -match '(?i)unknown command|invalid parameter|invalid key|error:|could not') { throw 'QEMU monitor rejected command' }
            Start-Sleep -Milliseconds 180
        }
    } finally { $m.Close() }
}

# Validate complete guest provenance lines; incomplete serial chunks are not evidence.
function Test-HkosGuestProvenance([string]$Output, $Identity) {
    foreach ($field in @(@{ marker = 'HKOS_BUILD_ID'; expected = $Identity.id }, @{ marker = 'HKOS_SOURCE_SHA256'; expected = $Identity.sourceSha256 })) {
        $matchesFound = [regex]::Matches($Output, ('(?m)^' + $field.marker + ' ([^\r\n]*)\r?\n'))
        foreach ($entry in $matchesFound) {
            if ($entry.Groups[1].Value -cne $field.expected) { throw "Guest provenance mismatch: $($field.marker)" }
        }
        if (!$matchesFound.Count -and $Output -match 'HKOS_DESKTOP_READY') { throw "Guest provenance missing: $($field.marker)" }
    }
    return ($Output -match '(?m)^HKOS_BUILD_ID [0-9a-f]{32}\r?\n' -and $Output -match '(?m)^HKOS_SOURCE_SHA256 [0-9a-f]{64}\r?\n')
}

# Boot headless; succeed when every marker regex appears, fail on any HKOS_*ERROR,
# HKOS_PANIC (unless expected) or timeout. Optionally type serial input lines.
function Test-HkosBoot {
    param([string]$Name, [string[]]$Markers, [int]$TimeoutSeconds = 90, [int]$MemoryMB = 512, [int]$Cpus = 4,
          [string]$Profile = 'debug', [switch]$AllowPanic, [string[]]$Commands = @(), [switch]$Screenshot, [string]$Disk = '', [ValidateSet('ide','nvme')][string]$DiskBus = 'ide', [switch]$Net, [string]$CpuModel = '', [string[]]$ExtraArgs = @(), [switch]$Bios, [string]$Machine = 'q35', [string]$EscapeOnWindow = '', [ref]$EscapedPid, [string]$OpticalIso='', [string]$CaptureOnMarker='', [array]$MonitorSteps=@(), [switch]$ExpectPowerOff, [string]$FailurePattern="")
    if (!(Test-Path -LiteralPath $script:Qemu)) { throw "QEMU not found: $script:Qemu (set HKOS_QEMU)" }
    if (!$Bios -and !(Test-Path -LiteralPath $script:Firmware)) { throw "UEFI firmware not found: $script:Firmware (set HKOS_FIRMWARE)" }
    $receipt = Join-Path $script:Root "build\kernel-$Profile-identity.json"
    if (!(Test-Path -LiteralPath $receipt)) { throw "Missing build identity receipt; rebuild without -NoBuild" }
    $identity = Get-Content -Raw -LiteralPath $receipt | ConvertFrom-Json
    $kernelFile = Join-Path $script:Root "kernel\target\x86_64-unknown-none\$Profile\hkos-kernel"
    if ($identity.id -notmatch '^[0-9a-f]{32}$' -or $identity.profile -ne $Profile -or (Get-FileHash -LiteralPath $kernelFile -Algorithm SHA256).Hash -ne $identity.kernelSha256) { throw 'Kernel build identity receipt mismatch; rebuild without -NoBuild' }
    if ($identity.sourceSha256 -notmatch '^[0-9a-f]{64}$' -or (Get-HkosSourceFingerprint) -cne $identity.sourceSha256) { throw 'Source fingerprint mismatch; rebuild without -NoBuild' }
    $esp = ''; $biosImg = '' 
    if ($OpticalIso) {
        $OpticalIso=(Resolve-Path -LiteralPath $OpticalIso).Path
    } elseif ($Bios) { $biosImg = New-HkosBiosImage "$Name-bios" $Profile } else { $esp = New-HkosEsp "$Name-esp" $Profile }
    $log = Join-Path $script:Root "build\$Name.log"; $err = Join-Path $script:Root "build\$Name-qemu-error.log"
    if (Test-Path $log) { Remove-Item $log }
    $oldShot = Join-Path $script:Root "build\$Name.ppm"
    if (Test-Path -LiteralPath $oldShot) { Remove-Item -LiteralPath $oldShot }
    $port = Get-FreePort; $mon = Get-FreePort
    if ($OpticalIso) {
        $a=@('-machine',$Machine,'-m',"$MemoryMB",'-smp',"$Cpus",'-net','none','-boot','d','-cdrom',"`"$OpticalIso`"",'-no-reboot') + $ExtraArgs
        if (!$Bios) { $a+=@('-drive',"if=pflash,format=raw,readonly=on,file=`"$script:Firmware`"") }
    } else {
        $a = Get-QemuArgs $esp $MemoryMB $Cpus $Disk -Net:$Net -CpuModel $CpuModel -ExtraArgs $ExtraArgs -BiosImage $biosImg -Machine $Machine -DiskBus $DiskBus
    }
    $a += @('-display', 'none', '-serial', "tcp:127.0.0.1:$port,server=on,wait=on", '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off")
    $sp = @{ FilePath = $script:Qemu; ArgumentList = $a; PassThru = $true; RedirectStandardError = $err }
    if (($PSVersionTable.PSEdition -eq 'Desktop') -or $IsWindows) { $sp.WindowStyle = 'Hidden' }
    $p = Start-Process @sp
    $client = $null
    try {
        $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
        while (-not $client -and (Get-Date) -lt $deadline) { try { $client = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $port) } catch { Start-Sleep -Milliseconds 200 } }
        if (-not $client) { throw "Could not connect to QEMU serial port; see $err" }
        $missing = $Markers
        $needsLogin = $Commands.Count -gt 0 -or $Screenshot -or (($Markers -join " ") -match "HKOS_LOGIN_OK|HKOS_USER_MODE_OK|HKOS_USER_INIT_STARTED")
        $stream = $client.GetStream(); $buf = New-Object byte[] 65536; $sb = [System.Text.StringBuilder]::new(); $sent = 0; $promptOffset = 0; $loginSent = $false; $confirmationSent = $false; $loginAttempts = 0; $nextLogin = [datetime]::MinValue
        $logged = 0
        $nextStep = 0
        $captured = $false
        $escapeSent = $false
        while ((Get-Date) -lt $deadline) {
            while ($stream.DataAvailable) { $n = $stream.Read($buf, 0, $buf.Length); [void]$sb.Append([System.Text.Encoding]::ASCII.GetString($buf, 0, $n)) }
            $out = $sb.ToString()
            if ($nextStep -lt $MonitorSteps.Count -and $out -match $MonitorSteps[$nextStep].After -and (!$MonitorSteps[$nextStep].WaitForCapture -or $captured)) {
                if ($MonitorSteps[$nextStep].SerialInput) {
                    $inputBytes = [Text.Encoding]::ASCII.GetBytes($MonitorSteps[$nextStep].SerialInput)
                    $stream.Write($inputBytes,0,$inputBytes.Length)
                } else {
                    Invoke-HkosMonitor $mon @($MonitorSteps[$nextStep].Command)
                }
                $nextStep++
            }
            if ($out.Length -gt $logged) {
                $chunk = [Text.Encoding]::ASCII.GetBytes($out.Substring($logged))
                for ($retry = 0; ; $retry++) {
                    try {
                        $writer = [IO.File]::Open($log,[IO.FileMode]::Append,[IO.FileAccess]::Write,[IO.FileShare]::ReadWrite)
                        break
                    } catch [IO.IOException] {
                        if ($retry -ge 20) { throw }
                        Start-Sleep -Milliseconds 25
                    }
                }
                try { $writer.Write($chunk,0,$chunk.Length) } finally { $writer.Dispose() }
                $logged = $out.Length
            }
            $guestVerified = Test-HkosGuestProvenance $out $identity
            if ($CaptureOnMarker -and !$captured -and $guestVerified -and $out -match $CaptureOnMarker) {
                Start-Sleep -Seconds 5
                $shot = Join-Path $script:Root "build/$Name-active.ppm"
                Invoke-HkosMonitor $mon @("screendump `"$($shot.Replace('\','/'))`"")
                $captured = $true
            }
            if ($EscapeOnWindow -eq '/tmp/apps/dialog.exe' -and $escapeSent -and $out -match "(?ms)^HKOS_MANAGED_EDITOR pid=$guestPid .*?^HKOS_WIN_PRESENT pid=$guestPid ") {
                # Software-rendered guests can take several seconds to focus a new window.
                Start-Sleep -Seconds 10
                foreach ($key in 'h','k','backspace','i','esc') {
                    Invoke-HkosMonitor $mon @("sendkey $key")
                    Start-Sleep -Milliseconds 650
                }
                $EscapeOnWindow=''
            }
            if ($EscapeOnWindow -and !$escapeSent -and $guestVerified) {
                $exe = [regex]::Escape($EscapeOnWindow)
                $started = [regex]::Match($out,"(?m)^HKOS_WIN_(?:EXEC|CLR_START) pid=(\d+) path=$exe ")
                if ($started.Success) {
                    $guestPid=$started.Groups[1].Value
                    if ($out -match "(?m)^HKOS_WIN_WINDOW pid=$guestPid " -and $out -match "(?m)^HKOS_WIN_PRESENT pid=$guestPid " -and $out -notmatch "(?m)^HKOS_PROCESS_EXIT pid=$guestPid ") {
                        Start-Sleep -Seconds 3
                        $shot=Join-Path $script:Root "build\$Name-before-escape.ppm"
                        Invoke-HkosMonitor $mon @("screendump `"$($shot.Replace('\', '/'))`"",'sendkey esc')
                        $escapeSent=$true
                        if ($null -ne $EscapedPid) { $EscapedPid.Value = $guestPid }
                    }
                }
            }
            if ($out -match 'HKOS_[A-Z_]*ERROR') { throw "Guest reported an error. See $log" }
            if ($FailurePattern -and $out -match $FailurePattern) {
                throw "Guest test $Name failed ($($Matches[0])). See $log"
            }
            if (!$AllowPanic -and $out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { throw "Guest panicked. See $log" }
            # Persistent test disks use the normal password UI, never an auth bypass.
            if ($needsLogin -and $out -match 'HKOS_LOGIN_READY' -and $out -notmatch 'HKOS_LOGIN_OK') {
                $persistent = $out -match 'HKOS_PERSIST_MOUNTED'
                if (!$loginSent -or (!$persistent -and $loginAttempts -lt 5 -and (Get-Date) -ge $nextLogin)) {
                    if ($persistent -and !$Disk) { throw "Refusing fixture password without explicit test disk" }
                    if ($persistent -and $out -notmatch 'HKOS_ENTROPY_OK|HKOS_ENTROPY_RECOVERED') { throw "Persistent test login requires trusted guest entropy. See $log" }
                    $keys = if ($persistent) { @('h','k','o','s','t','e','s','t','ret') } else { @('ret') }
                    Invoke-HkosMonitor $mon @($keys | ForEach-Object { "sendkey $_" })
                    $loginSent = $true; $loginAttempts++; $nextLogin = (Get-Date).AddSeconds(3)
                }
                if ($loginSent -and $out -match 'HKOS_LOGIN_CONFIRM_REQUIRED' -and !$confirmationSent) {
                    Invoke-HkosMonitor $mon @('h','k','o','s','t','e','s','t','ret' | ForEach-Object { "sendkey $_" })
                    $confirmationSent = $true
                }
            }
            # Accept a fresh prompt even if persistence telemetry follows it.
            $ready = Get-HkosReadyPrompt $out $promptOffset
            $completed = $null -ne $ready
            if ($sent -lt $Commands.Count -and $completed) {
                $promptOffset = $out.Length
                $bytes = [System.Text.Encoding]::ASCII.GetBytes($Commands[$sent] + "`r"); $stream.Write($bytes, 0, $bytes.Length); $sent++
                $completed = $false
            }
            $missing = @($Markers | Where-Object { $out -notmatch $_ })
            if ($missing.Count -eq 0 -and ($out -notmatch 'HKOS_KERNEL_ENTRY_OK' -or $guestVerified) -and (!$needsLogin -or $out -match 'HKOS_LOGIN_OK') -and $sent -ge $Commands.Count -and ($Commands.Count -eq 0 -or $completed)) {
                if ($Screenshot) {
                    $shot = Join-Path $script:Root "build\$Name.ppm"
                    $shotOk = $false
                    for ($attempt = 1; $attempt -le 3; $attempt++) {
                        Start-Sleep -Seconds 3
                        Invoke-HkosMonitor $mon @("screendump `"$($shot.Replace('\', '/'))`"")
                        & $script:Python (Join-Path $script:Root 'scripts\check-screenshot.py') $shot
                        if ($LASTEXITCODE -eq 0) { $shotOk = $true; break }
                    }
                    if (!$shotOk) { throw "Desktop screenshot check failed: $shot" }
                }
                if ($ExpectPowerOff) {
                    if ($out -notmatch 'HKOS_SHUTDOWN' -or !$p.WaitForExit(10000) -or $p.ExitCode -ne 0) {
                        throw "Guest did not power off cleanly: $log"
                    }
                    Write-Output "Guest powered off with QEMU exit code 0"
                }
                Write-Output "PASS: $Name ($log)"; return
            }
            if ($p.HasExited) {
                # The guest can power off during the monitor command. Drain final serial output.
                if ($ExpectPowerOff -and $stream.DataAvailable) { continue }
                break
            }
            Start-Sleep -Milliseconds 200
        }
        $phase = if ($out -notmatch 'HKOS_LOGIN_READY') { 'boot' } elseif ($needsLogin -and $out -notmatch 'HKOS_LOGIN_OK') { 'login' } else { 'commands/markers' }
        throw "Test ${Name} incomplete: phase=$phase loginAttempts=$loginAttempts commands=$sent/$($Commands.Count); markers missing: $($missing -join ', '). See $log"
    } catch {
        if (!$p.HasExited) {
            try {
                $shot = Join-Path $script:Root "build\$Name.ppm"
                Invoke-HkosMonitor $mon @("screendump `"$($shot.Replace('\', '/'))`"")
            } catch { Write-Warning "Failure screenshot unavailable: $_" }
        }
        throw
    } finally {
        if ($client) { $client.Close() }
        if (!$p.HasExited) { Stop-Process -Id $p.Id -Force; [void]$p.WaitForExit(15000) }
        if ($env:HKOS_GATE_EVIDENCE) {
            $capture = Join-Path $env:HKOS_GATE_EVIDENCE ([guid]::NewGuid().ToString('N'))
            New-Item -ItemType Directory -Path $capture | Out-Null
            foreach ($file in @($log, $err, (Join-Path $script:Root "build\$Name.ppm"))) {
                if (Test-Path -LiteralPath $file) { Copy-Item -LiteralPath $file -Destination $capture }
            }
        }
    }
}

# UEFI live-USB raw image (GPT + FAT32 ESP) from the built loader, kernel and initramfs.
function New-HkosLiveUsb([string]$Name = 'hkos-live-usb', [string]$Profile = 'debug', [int]$SizeMiB = 128) {
    $img = Join-Path $script:Root "build\$Name.img"
    Invoke-Cargo (Join-Path $script:Root 'tools\mkliveusb') @('run', '--quiet', '--release','--target-dir',(Join-Path $script:Root 'build/mkliveusb-target'), '--',
        (Join-Path $script:Root "target\x86_64-unknown-uefi\$Profile\hkos-boot.efi"),
        (Join-Path $script:Root "kernel\target\x86_64-unknown-none\$Profile\hkos-kernel"),
        (Join-Path $script:Root 'build\initramfs.tar'), $img, "$SizeMiB") | Out-Host
    return $img
}
