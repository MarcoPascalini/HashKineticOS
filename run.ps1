# Author: Marco PASCALINI
# Donate: Paypal marco@pascalini.com

param(
    [int]$MemoryMB = 2048,
    [int]$Cpus = 4,

    [ValidateSet('debug', 'release')]
    [string]$Profile = 'release',

    [ValidateSet('auto', 'whpx', 'tcg')]
    [string]$Accel = 'auto',

    [switch]$NoBuild,
    [switch]$Bios,
    [switch]$Gpu = $true,
    [switch]$Volatile,
    [switch]$Offline,
    [switch]$SerialConsole,
    [string]$DataDisk = "hkos-data.raw",
    [ValidateRange(256,16384)]
    [int]$DataDiskMiB = 4096,
    [ValidateSet("auto", "800x600", "1024x768", "1280x720", "1366x768", "1600x900", "1920x1080", "2560x1440", "3840x2160")]
    [string]$Resolution = "auto",
    [ValidateSet('modern', 'legacy', 'off')]
    [string]$Entropy = 'modern'
)

. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')

if ($Bios -and $Resolution -ne "auto") { throw "Resolution selection requires UEFI boot." }

if (!$NoBuild) {
    Build-Hkos $Profile
}

$accelerator = switch ($Accel) {
    'auto' { 'whpx:tcg' }
    'whpx' { 'whpx' }
    'tcg'  { 'tcg' }
}

$extra = @(
    '-accel', $Accel
)

if ($Accel -eq 'auto') {
    $extra = @('-machine', "q35,accel=$accelerator")
    # Use explicit accelerator fallback instead of
    # adding a second machine configuration.
    $extra = @('-accel', 'whpx', '-accel', 'tcg')
}

if ($Entropy -eq 'modern') { $extra += @('-device', 'virtio-rng-pci,disable-legacy=on') }
if ($Entropy -eq 'legacy') { $extra += @('-device', 'virtio-rng-pci,disable-modern=on') }

if ($Gpu) { $extra += @('-vga', 'none', '-device', 'virtio-vga') }

# Dedicated project-local disk; never truncate an existing image.
$disk = ''
if (!$Volatile) {
    $disk = if ([System.IO.Path]::IsPathRooted($DataDisk)) { $DataDisk } else { Join-Path $PSScriptRoot $DataDisk }
    if (!(Test-Path -LiteralPath $disk)) {
        $rustc = Get-Command rustc -ErrorAction Stop
        $provisioner = Join-Path ([System.IO.Path]::GetTempPath()) ("hkdata-" + [guid]::NewGuid().ToString() + ".exe")
        try {
            & $rustc.Source --edition=2021 -O -Awarnings (Join-Path $PSScriptRoot 'tools\hkdata\main.rs') -o $provisioner
            if ($LASTEXITCODE -ne 0) { throw "Data provisioner compilation failed" }
            & $provisioner $disk $DataDiskMiB
            if ($LASTEXITCODE -ne 0) { throw "Data provisioning failed; existing images were not overwritten" }
        } finally { Remove-Item -LiteralPath $provisioner -ErrorAction SilentlyContinue }
    }
    # Read-only preflight: refuse a non-GPT image rather than booting silently in RAM.
    $stream = [System.IO.File]::Open($disk, 'Open', 'Read', 'ReadWrite')
    try {
        $header = New-Object byte[] 512
        [void]$stream.Seek(512, 'Begin')
        $count = $stream.Read($header, 0, 512)
        $signature = [System.Text.Encoding]::ASCII.GetString($header, 0, 8)
        if ($count -ne 512 -or $signature -ne 'EFI PART') {
            throw "Data disk has no primary GPT signature: $disk. Existing image preserved. Use a new -DataDisk filename or -Volatile for a RAM-only session."
        }
    } finally { $stream.Dispose() }
}
if ($disk) {
    $disk = (Get-Item -LiteralPath $disk -ErrorAction Stop).FullName
    $actualMiB = (Get-Item -LiteralPath $disk).Length / 1MB
    Write-Host "Persistent disk: $disk ($actualMiB MiB)"
    if ($actualMiB -ne $DataDiskMiB) { Write-Warning "Existing disk size differs from requested size; use a new -DataDisk filename to provision the requested capacity." }
} else { Write-Warning "Live RAM boot: package changes and files are temporary." }
Write-Host "Starting HashKineticOS" -ForegroundColor Cyan
Write-Host "Memory: $MemoryMB MB"
Write-Host "CPUs: $Cpus"
Write-Host "Profile: $Profile"
Write-Host "Acceleration: $Accel"

$serialTarget = 'stdio'
if (!$SerialConsole) {
    $serialLog = Join-Path $PSScriptRoot 'hkos-serial.log'
    $serialTarget = "file:$serialLog"
    Write-Host "Serial diagnostics: $serialLog (use graphical terminal; -SerialConsole restores interactive serial)"
}

if ($Bios) {
    $img = New-HkosBiosImage 'hkos-bios' $Profile

    & $script:Qemu @(
        Get-QemuArgs '' $MemoryMB $Cpus `
            -BiosImage $img `
            -Disk $disk -Net:(!$Offline) -ExtraArgs $extra
    ) -serial $serialTarget

} else {
    $esp = New-HkosEsp 'esp' $Profile
    Set-Content -LiteralPath (Join-Path $esp 'DISPLAY.CFG') -Value $Resolution -Encoding ascii

    & $script:Qemu @(
        Get-QemuArgs $esp $MemoryMB $Cpus `
            -Disk $disk -Net:(!$Offline) -ExtraArgs $extra
    ) -serial $serialTarget
}