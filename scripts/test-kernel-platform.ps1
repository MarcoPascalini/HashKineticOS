# Stage 1 firmware and interrupt regression matrix. Reuse the normal build and provenance checks.
param([ValidateSet('debug','release')][string]$Profile='debug',
      [int]$TimeoutSeconds=240,[switch]$NoBuild,[string]$ProjectRoot=(Split-Path -Parent $PSScriptRoot))
$ErrorActionPreference='Stop'
. (Join-Path $ProjectRoot 'scripts/hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }
$cases = @(
    @{Name='stage1-low';MemoryMB=512;Cpus=1},
    @{Name='stage1-smp';MemoryMB=2048;Cpus=4;CpuModel='max'},
    @{Name='stage1-legacy';MemoryMB=768;Cpus=2;Bios=$true}
)
foreach ($case in $cases) {
    $count = $case.Cpus
    $markers = @('HKOS_PAGING_OK','HKOS_FRAME_STRESS_OK','HKOS_ZERO_ON_REUSE_OK',
        "HKOS_ACPI_OK rev=\d+ tables=[1-9]\d* cpus=$count ioapics=[1-9]\d*",
        'HKOS_LAPIC_OK','HKOS_IOAPIC_OK count=[1-9]\d*',
        "HKOS_SMP_OK started=$($count-1) online=$count\b",
        'HKOS_SCHED_STRESS_OK','HKOS_USER_MODE_OK','HKOS_BOOT_COMPLETE','HKOS_DESKTOP_READY')
    if ($Profile -eq 'debug') { $markers += @('HKOS_MMIO_ROLLBACK_OK workers=16 failures=512 cpus=[1-9]','HKOS_TABLE_OOM_OK cases=7 leaked=0 huge_conflict=preserved','HKOS_MMIO_GUARD_OK cases=3','HKOS_MADT_REJECTION_OK cases=3') }
    Test-HkosBoot @case -Profile $Profile -TimeoutSeconds $TimeoutSeconds -Markers $markers
    $log = Get-Content -Raw -LiteralPath (Join-Path $script:Root "build/$($case.Name).log")
    if ($log -match 'HKOS_(SMP_AP_TIMEOUT|AML_MEMORY_DENIED|ACPI_TABLE_CHECKSUM_ERROR|USER_FAULT|KERNEL_PANIC)') {
        throw "$($case.Name) failed with $($Matches[0])"
    }
    $ids = @([regex]::Matches($log,'HKOS_SMP_AP_ONLINE index=\d+ apic=(\d+)') |
        ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
    if ($ids.Count -ne ($count-1)) { throw "$($case.Name) unexpected unique AP count $($ids.Count)" }
    Write-Output "Verified $($case.Name) with $count CPU(s)"
}
