# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Build a diagnostic-only kernel and exercise continuous pointer motion in headless QEMU.
param([ValidateSet('tcg','whpx')][string]$Accelerator = 'tcg')
. (Join-Path $PSScriptRoot 'hkos.ps1')
try {
    Build-Hkos 'debug' 'gfx-perf-test'
    $esp = New-HkosEsp 'pointer-performance-esp'
    & $script:Python (Join-Path $script:Root 'tools\qemu-acceptance\pointer_perf_windows.py') `
        --qemu $script:Qemu --firmware $script:Firmware --esp $esp --accel $Accelerator --log (Join-Path $script:Root 'build\pointer-performance.log')
    if ($LASTEXITCODE -ne 0) { throw 'Pointer performance acceptance failed; see build/pointer-performance.log.' }
} finally {
    Build-Hkos 'debug'
}
