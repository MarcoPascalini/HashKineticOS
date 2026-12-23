# Comprehensive filesystem and partition reliability test suite for HashKineticOS.
# Covers:
# 1. Power-cut / crash-consistency replay & fsck verification (HKFS2 + FAT32)
# 2. Snapshot create / restore / prune / rollback
# 3. Quota accounting under writes, truncates, and deletes (HKFS2 + VFS)
# 4. GPT backup-first / primary-last atomic partition table safety
# 5. Blank-disk full-zero-scan refusal on foreign / damaged volumes
# 6. Cross-FS readback integrity (HKFS2, FAT32, exFAT, ext4, NTFS, Btrfs/XFS)
# 7. QEMU end-to-end storage persistence & refusal checks
param(
    [int]$TimeoutSeconds = 120,
    [switch]$NoBuild,
    [switch]$SkipQemu
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    function Invoke-Step {
        param([string]$Name, [scriptblock]$Action)
        Write-Host "=== [$Name] ==="
        & $Action
        if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) {
            throw "Step '$Name' failed with exit code $LASTEXITCODE"
        }
        Write-Host "PASS: $Name"
    }

    Invoke-Step 'host-hkfs2-crash-fsck-snap-quota' {
        cargo test --manifest-path kernel\Cargo.toml --lib hkfs2
    }

    Invoke-Step 'host-installer-gpt-atomic-and-zero-scan' {
        cargo test --manifest-path kernel\Cargo.toml --lib installer
    }

    Invoke-Step 'host-cross-fs-fat32-exfat-ext4-ntfs-foreign' {
        cargo test --manifest-path kernel\Cargo.toml --lib fat32w
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        cargo test --manifest-path kernel\Cargo.toml --lib exfat
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        cargo test --manifest-path kernel\Cargo.toml --lib ext4w
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        cargo test --manifest-path kernel\Cargo.toml --lib ntfs
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        cargo test --manifest-path kernel\Cargo.toml --lib foreignfs
    }

    Invoke-Step 'host-kernel-regressions-vfs-quota' {
        cargo test --manifest-path tools\kernel-regressions\Cargo.toml --lib --target-dir target\kernel-regressions -- --test-threads=1
    }

    if (-not $SkipQemu) {
        Invoke-Step 'qemu-storage-persistence-and-refusal' {
            & (Join-Path $root 'test-storage.ps1') -TimeoutSeconds $TimeoutSeconds -NoBuild:$NoBuild
        }
    }

    Write-Host "ALL_FS_RELIABILITY_CHECKS_PASSED"
} finally {
    Pop-Location
}
