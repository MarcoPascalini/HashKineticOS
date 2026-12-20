# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Diagnostic only: stage Microsoft's Windows .NET host and hostfxr in a disposable guest initramfs.
# This does not install .NET in HKOS or change the Windows installation.
param([int]$TimeoutSeconds = 150, [ValidateSet('debug', 'release')][string]$Profile = 'debug')
. (Join-Path $PSScriptRoot 'hkos.ps1')
$rel = if ($Profile -eq 'release') { @('--release') } else { @() }
$dotnet = (Get-Command dotnet.exe -ErrorAction Stop).Source
$dotnetRoot = Split-Path -Parent $dotnet
$versions = Get-ChildItem -LiteralPath (Join-Path $dotnetRoot 'host\fxr') -Directory | Where-Object { $_.Name -match '^\d+\.\d+\.\d+$' } | Sort-Object { [version]$_.Name } -Descending
if (!$versions) { throw 'No installed .NET hostfxr found on the Windows host.' }
$fxr = $versions[0]
$tree = Join-Path $script:Root 'target\dotnet-probe\root'
$guestDir = Join-Path $tree 'opt\dotnet'
$guestFxr = Join-Path $guestDir "host\fxr\$($fxr.Name)"
New-Item -ItemType Directory -Force -Path $guestFxr | Out-Null
Copy-Item -LiteralPath $dotnet -Destination (Join-Path $guestDir 'dotnet.exe') -Force
Copy-Item -LiteralPath (Join-Path $fxr.FullName 'hostfxr.dll') -Destination (Join-Path $guestFxr 'hostfxr.dll') -Force
$previous = $env:HKOS_LINUX_TEST_ROOT
try {
    $env:HKOS_LINUX_TEST_ROOT = $tree
    Invoke-Cargo $script:Root (@('build', '--locked', '--target', 'x86_64-unknown-uefi') + $rel)
    Test-HkosBoot -Name 'dotnet-host-probe' -Profile $Profile -CpuModel 'max' -Cpus 2 -MemoryMB 1024 -TimeoutSeconds $TimeoutSeconds `
        -Commands @('/opt/dotnet/dotnet.exe --info') `
        -Markers @('HKOS_USER_INIT_STARTED', 'HKOS_WIN_UNIMPLEMENTED|HKOS_WIN_EXEC_REFUSED|HKOS_WIN_STOPPED|name=dotnet.exe code=')
    $log = Get-Content -Raw -LiteralPath (Join-Path $script:Root 'build\dotnet-host-probe.log')
    $evidence = [regex]::Matches($log, '(?m)^.*(?:HKOS_WIN_UNIMPLEMENTED|HKOS_WIN_EXEC_REFUSED|HKOS_WIN_STOPPED|name=dotnet.exe code=).*$')
    foreach ($line in $evidence) { Write-Output $line.Value.Trim() }
    Write-Output "Diagnostic only: staged dotnet.exe and hostfxr $($fxr.Name); managed runtime files are not included."
} finally {
    $env:HKOS_LINUX_TEST_ROOT = $previous
    Invoke-Cargo $script:Root (@('build', '--locked', '--target', 'x86_64-unknown-uefi') + $rel)
}
