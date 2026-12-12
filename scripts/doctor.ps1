# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Report host tools needed to build and test HKOS.
param([switch]$Json)
. (Join-Path $PSScriptRoot 'hkos.ps1')
$targets = try { & rustup target list --installed } catch { @() }
$result = [ordered]@{
    windows = (Get-CimInstance Win32_OperatingSystem).Caption
    pinned_toolchain = ((Get-Content (Join-Path $script:Root 'rust-toolchain.toml') | Select-String 'channel') -replace '.*"(.*)".*','$1')
    rustc = $(try { (& rustc --version) } catch { $null })
    cargo = $(try { (& $script:Cargo --version) } catch { $null })
    target_none = ($targets -contains 'x86_64-unknown-none')
    target_uefi = ($targets -contains 'x86_64-unknown-uefi')
    qemu = if (Test-Path $script:Qemu) { (& $script:Qemu --version | Select-Object -First 1) } else { $null }
    firmware = (Test-Path $script:Firmware)
    python = $(try { (& python --version) } catch { $null })
    virtualization = (Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty VirtualizationFirmwareEnabled)
}
if ($Json) { $result | ConvertTo-Json } else { $result.GetEnumerator() | Format-Table -AutoSize }
if (!$result.cargo -or !$result.target_none -or !$result.target_uefi -or !$result.qemu -or !$result.firmware) {
    Write-Output 'Missing tools. Install with: rustup target add x86_64-unknown-none x86_64-unknown-uefi ; and QEMU for Windows.'
    exit 1
}
