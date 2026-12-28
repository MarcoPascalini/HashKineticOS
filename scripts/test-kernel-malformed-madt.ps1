# Supply an additional checksum-valid MADT with an illegal ISA polarity.
# The kernel must stop before local controller initialization.
param([ValidateSet('debug','release')][string]$Profile='debug',
      [int]$TimeoutSeconds=120,[switch]$NoBuild,
      [string]$ProjectRoot=(Split-Path -Parent $PSScriptRoot))
$ErrorActionPreference='Stop'
. (Join-Path $ProjectRoot 'scripts/hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }
$fixture=Join-Path $script:Root ("build/madt-"+[guid]::NewGuid().ToString('N')+'.bin')
Push-Location -LiteralPath $script:Root
try {
    # QEMU adds the standard ACPI header and computes its checksum.
    [IO.File]::WriteAllBytes($fixture,[byte[]]@(0,0,224,254,1,0,0,0,2,10,0,9,9,0,0,0,2,0))
    # QEMU interprets colons in data= as file separators, including Windows drive letters.
    $path='build/'+[IO.Path]::GetFileName($fixture)
    Test-HkosBoot -Name 'stage1-invalid-madt' -Profile $Profile -MemoryMB 768 -Cpus 2 -Bios -TimeoutSeconds $TimeoutSeconds -ExtraArgs @('-acpitable',"sig=APIC,data=`"$path`"") -Markers @('HKOS_KERNEL_WX_OK','(?m)^invalid MADT\s*$')
    $log=Get-Content -Raw (Join-Path $script:Root 'build/stage1-invalid-madt.log')
    if ($log -match 'HKOS_(LAPIC_OK|IOAPIC_OK|BOOT_COMPLETE|ACPI_TABLE_CHECKSUM_ERROR)') {
        throw 'Unexpected controller initialization or invalid test fixture'
    }
} finally {
    Pop-Location
    if (Test-Path -LiteralPath $fixture) { Remove-Item -LiteralPath $fixture }
}
