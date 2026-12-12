$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot; $resultPath = Join-Path $root 'build\package-test-result.json'
$version = (Select-String -Path (Join-Path $root 'kernel\Cargo.toml') -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value
$package = Join-Path $root "dist\preview-$version"
. (Join-Path $PSScriptRoot 'preview-integrity.ps1')
Test-HkosPreviewIntegrity $package
$image = Join-Path $package 'esp\EFI\BOOT\BOOTX64.EFI'
if (!(Test-Path -LiteralPath $resultPath) -or !(Test-Path -LiteralPath $image)) { throw 'No verified packaged preview is available.' }
$result = Get-Content -LiteralPath $resultPath -Raw | ConvertFrom-Json
$hash = (Get-FileHash -LiteralPath $image -Algorithm SHA256).Hash.ToLowerInvariant()
if ($result.version -ne $version -or $result.result -ne 'pass' -or $result.image_sha256 -ne $hash) { throw 'The preview does not match the recorded passing test.' }
if ((Get-FileHash -LiteralPath (Join-Path $package 'esp\HKOSKERNEL') -Algorithm SHA256).Hash.ToLowerInvariant() -ne $result.kernel_sha256 -or (Get-FileHash -LiteralPath (Join-Path $package 'esp\INITRAMFS') -Algorithm SHA256).Hash.ToLowerInvariant() -ne $result.initramfs_sha256) { throw 'The kernel or initramfs does not match the recorded test.' }
Write-Output 'Preview checksum and recorded QEMU boot result match. This does not certify M1-01 or an interactive OS.'
