# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Full disk formats verification suite: HKFS2, FAT32, exFAT, NTFS, ext2/3/4, Btrfs, XFS, ISO9660/UDF/HFS+/APFS, GPT/MBR.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

$suites = @(
    @{ Name = 'HKFS2 (RW/Journal/COW/Snapshots/Pools/Quota)'; Args = @('test', '--manifest-path', (Join-Path $root 'kernel\Cargo.toml'), '--locked', '--lib', '--', 'hkfs2') },
    @{ Name = 'FAT32W (Clean RW + Quarantine)'; Args = @('test', '--manifest-path', (Join-Path $root 'kernel\Cargo.toml'), '--locked', '--lib', '--', 'fat32w') },
    @{ Name = 'exFAT (Read + Usage + Bounds)'; Args = @('test', '--manifest-path', (Join-Path $root 'kernel\Cargo.toml'), '--locked', '--lib', '--', 'exfat') },
    @{ Name = 'ForeignFS (FAT12/16/32 + exFAT + NTFS)'; Args = @('test', '--manifest-path', (Join-Path $root 'kernel\Cargo.toml'), '--locked', '--lib', '--', 'foreignfs') },
    @{ Name = 'LinuxFS + ext4w (ext2/3/4 + Btrfs + XFS)'; Args = @('test', '--manifest-path', (Join-Path $root 'kernel\Cargo.toml'), '--locked', '--lib', '--', 'linuxfs') },
    @{ Name = 'ext4w (Gated Journal)'; Args = @('test', '--manifest-path', (Join-Path $root 'kernel\Cargo.toml'), '--locked', '--lib', '--', 'ext4w') },
    @{ Name = 'NTFS (MFT/Resident/$Bitmap/Journal)'; Args = @('test', '--manifest-path', (Join-Path $root 'kernel\Cargo.toml'), '--locked', '--lib', '--', 'ntfs') },
    @{ Name = 'Apple & Optical (ISO9660/UDF/HFS+/APFS)'; Args = @('test', '--manifest-path', (Join-Path $root 'kernel\Cargo.toml'), '--locked', '--lib', '--', 'apple_optical') },
    @{ Name = 'Installer (GPT/MBR Atomic Partitioning)'; Args = @('test', '--manifest-path', (Join-Path $root 'kernel\Cargo.toml'), '--locked', '--lib', '--', 'installer') },
    @{ Name = 'Kernel Regressions (VFS/Quota/FAT32 Quarantine)'; Args = @('test', '--manifest-path', (Join-Path $root 'tools\kernel-regressions\Cargo.toml'), '--locked', '--lib', '--target-dir', (Join-Path $root 'target\kernel-regressions'), '--', '--test-threads=1') }
)

foreach ($s in $suites) {
    Write-Host "=== $($s.Name) ==="
    & cargo @($s.Args)
    if ($LASTEXITCODE -ne 0) { throw "Disk format suite failed: $($s.Name)" }
}

Write-Host 'PASS: test-all-disk-formats.ps1 (all disk formats verified)'
