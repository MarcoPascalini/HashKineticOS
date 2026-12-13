<#
.SYNOPSIS
  Launch HKOS2 in a graphical window on top of Windows from a Live USB image or ISO.
#>
param(
    [string]$ImagePath = "",
    [int]$MemoryMb = 2048,
    [int]$Cpus = 4
)

$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = Split-Path -Parent $here

function Find-Qemu {
    $cmd = Get-Command qemu-system-x86_64 -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    foreach ($p in @(
        "C:\Program Files\qemu\qemu-system-x86_64.exe",
        "C:\Program Files (x86)\qemu\qemu-system-x86_64.exe"
    )) {
        if (Test-Path $p) { return $p }
    }
    throw "qemu-system-x86_64.exe not found in PATH or C:\Program Files\qemu."
}

function Find-Image {
    param([string]$Explicit)
    if ($Explicit -and (Test-Path $Explicit)) { return (Resolve-Path $Explicit).Path }
    $candidates = @(
        (Join-Path $here "hkos-live-usb.img"),
        (Join-Path $here "hkos.iso"),
        (Join-Path $repoRoot "dist\preview-0.1.0\hkos-live-usb.img"),
        (Join-Path $repoRoot "dist\preview-0.1.0\hkos.iso"),
        (Join-Path $repoRoot "build\hkos-live-usb.img"),
        (Join-Path $repoRoot "build\hkos.iso")
    )
    foreach ($c in $candidates) {
        if (Test-Path $c) { return (Resolve-Path $c).Path }
    }
    throw "No HKOS2 bootable image found (hkos-live-usb.img or hkos.iso). Run scripts\package.ps1 first."
}

function Find-OvmfCode {
    foreach ($p in @(
        (Join-Path $here "OVMF_CODE.fd"),
        (Join-Path $repoRoot "build\OVMF_CODE.fd"),
        "C:\Program Files\qemu\share\edk2-x86_64-code.fd",
        "C:\Program Files\qemu\share\OVMF_CODE.fd"
    )) {
        if (Test-Path $p) { return $p }
    }
    return $null
}

$qemu = Find-Qemu
$img = Find-Image -Explicit $ImagePath
$ovmf = Find-OvmfCode
$isIso = $img.ToLowerInvariant().EndsWith(".iso")

$argsList = @(
    "-name", "HashKineticOS (Windowed)",
    "-m", "$MemoryMb",
    "-smp", "$Cpus",
    "-device", "qemu-xhci",
    "-device", "usb-tablet",
    "-netdev", "user,id=net0",
    "-device", "e1000e,netdev=net0",
    "-vga", "std",
    "-display", "gtk,show-cursor=on"
)

if ($ovmf) {
    $argsList += @("-drive", "if=pflash,format=raw,readonly=on,file=$ovmf")
}

if ($isIso) {
    $argsList += @("-cdrom", $img, "-boot", "d")
} else {
    $argsList += @("-drive", "if=none,id=usb0,format=raw,snapshot=on,file=$img", "-device", "usb-storage,drive=usb0,removable=on")
}

Write-Host "Launching HKOS2 in a window from: $img"
& $qemu @argsList
