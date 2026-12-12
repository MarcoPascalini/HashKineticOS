# BOOT-01: qualify existing boot paths on disposable QEMU media only.
param([switch]$NoBuild, [ValidateSet('debug','release')][string]$Profile = 'debug', [ValidateRange(30,600)][int]$TimeoutSeconds = 180)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }
$id = [guid]::NewGuid().ToString('N')
$report = Join-Path $script:Root "build\boot-matrix-$id.json"
$rows = @()
try {
    foreach ($mode in @('uefi','bios-q35','bios-pc')) {
        foreach ($config in @(@{cpu=1;ram=256}, @{cpu=2;ram=512}, @{cpu=4;ram=512}, @{cpu=8;ram=2048})) {
            $name = "matrix-$id-$mode-$($config.cpu)-$($config.ram)"
            $bios = $mode -ne 'uefi'
            $machine = if ($mode -eq 'bios-pc') { 'pc' } else { 'q35' }
            $markers = @('HKOS_KERNEL_LOADED','HKOS_KERNEL_ENTRY_OK','HKOS_KERNEL_CPU_FEATURES_OK','HKOS_KERNEL_IDT_OK','HKOS_PAGING_OK','HKOS_KERNEL_WX_OK','HKOS_FRAME_STRESS_OK','HKOS_ZERO_ON_REUSE_OK','HKOS_VFS_OK initramfs_files=[1-9][0-9]*','HKOS_ACPI_OK','HKOS_LAPIC_OK','HKOS_KERNEL_TIMER_OK', "(?m)^HKOS_SMP_OK started=$($config.cpu - 1) online=$($config.cpu)\s*$", 'HKOS_BOOT_COMPLETE','HKOS_USER_MODE_OK','HKOS_DESKTOP_READY','HKOS_LOGIN_OK mode=live')
            if ($bios) { $markers += @('HKOS_BIOS_STAGE2','HKOS_BIOS_LONG_MODE','HKOS_FRAMEBUFFER_OK','HKOS_ACPI_RSDP_OK','HKOS_KERNEL_HANDOFF') } else { $markers += @('HKOS_BOOT_OK','HKOS_CPU_DISCOVERY_OK','HKOS_INITRAMFS_OK','HKOS_FRAMEBUFFER_DRAW_OK') }
            $row = [ordered]@{mode=$mode; machine=$machine; cpus=$config.cpu; memoryMB=$config.ram; profile=$Profile; status='failed'; serial="build/$name.log"; qemuError="build/$name-qemu-error.log"; screenshot="build/$name.ppm"; error=$null}
            try {
                Test-HkosBoot -Name $name -Profile $Profile -Bios:$bios -Machine $machine -Cpus $config.cpu -MemoryMB $config.ram -TimeoutSeconds $TimeoutSeconds -Screenshot -Markers $markers
                $row.status = 'passed'
            } catch { $row.error = $_.Exception.Message; throw } finally { $rows += [pscustomobject]$row }
        }
    }
} finally {
    [ordered]@{runId=$id; expected=12; completed=$rows.Count; passed=@($rows | Where-Object status -eq 'passed').Count; physicalUsb='not-tested'; cases=$rows} | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $report -Encoding utf8
    Write-Output "Boot matrix evidence: $report"
    if ($env:HKOS_GATE_EVIDENCE) { Copy-Item -LiteralPath $report -Destination $env:HKOS_GATE_EVIDENCE }
}
