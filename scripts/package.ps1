# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Release build packaged as a self-contained Windows QEMU preview with checksums.
. (Join-Path $PSScriptRoot 'hkos.ps1')
. (Join-Path $PSScriptRoot 'package-transaction.ps1')
$root = $script:Root
$verFile = Join-Path $root 'VERSION'
$version = if (Test-Path $verFile) { (Get-Content -LiteralPath $verFile -Raw).Trim() } else { (Select-String -Path (Join-Path $root 'kernel\Cargo.toml') -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value }
Build-Hkos 'release'
$destination = Join-Path $root "dist\preview-$version"
Publish-HkosPreview -Destination $destination -Prepare {
param($stage)
$boot = Join-Path $stage 'esp\EFI\BOOT'
New-Item -ItemType Directory -Force -Path $boot | Out-Null
Copy-Item (Join-Path $root 'target\x86_64-unknown-uefi\release\hkos-boot.efi') (Join-Path $boot 'BOOTX64.EFI') -Force
Copy-Item (Join-Path $root 'kernel\target\x86_64-unknown-none\release\hkos-kernel') (Join-Path $stage 'esp\HKOSKERNEL') -Force
Copy-Item (Join-Path $root 'build\initramfs.tar') (Join-Path $stage 'esp\INITRAMFS') -Force
$biosImg = New-HkosBiosImage 'hkos-bios-release' 'release'
Copy-Item $biosImg (Join-Path $stage 'hkos-bios.img') -Force
$usbImg = New-HkosLiveUsb 'hkos-live-usb-release' 'release'
Copy-Item $usbImg (Join-Path $stage 'hkos-live-usb.img') -Force
Copy-Item (Join-Path $root 'scripts\preview-run.ps1') (Join-Path $stage 'run.ps1') -Force
Copy-Item (Join-Path $root 'scripts\preview-readme.md') (Join-Path $stage 'README.md') -Force
Copy-Item (Join-Path $root 'scripts\preview-troubleshooting.md') (Join-Path $stage 'TROUBLESHOOTING.md') -Force
Copy-Item (Join-Path $root 'scripts\preview-start.cmd') (Join-Path $stage 'Start-HKOS.cmd') -Force
$rev = 'unavailable (archive or no commit)'
$dirty = 'unknown'
if (Get-Command git -ErrorAction SilentlyContinue) {
    try {
        $candidate = & git -C $root rev-parse --verify --quiet HEAD 2>$null
        if ($LASTEXITCODE -eq 0 -and "$candidate" -match '^[0-9a-f]{40,64}$') {
            $rev = "$candidate"
            $status = @(& git -C $root status --porcelain 2>$null)
            if ($LASTEXITCODE -eq 0) { $dirty = if ($status.Count) { 'dirty' } else { 'clean' } }
        }
    } catch { $dirty = 'unknown' }
}
$identity = Get-Content -Raw -LiteralPath (Join-Path $root 'build/kernel-release-identity.json') | ConvertFrom-Json
if ($identity.sourceSha256 -notmatch '^[0-9a-f]{64}$' -or (Get-HkosSourceFingerprint) -cne $identity.sourceSha256) { throw 'Package source fingerprint mismatch' }
if ((Get-FileHash -LiteralPath (Join-Path $stage 'esp/HKOSKERNEL') -Algorithm SHA256).Hash -ne $identity.kernelSha256) { throw 'Package kernel identity mismatch' }
$rustc = try { (& rustc --version) } catch { 'unknown' }
Set-Content -LiteralPath (Join-Path $stage 'BUILD-INFO.txt') -Encoding ascii -Value @("HashKineticOS $version development preview", "git revision: $rev", "git status: $dirty", "source sha256: $($identity.sourceSha256)", "kernel build id: $($identity.id)", "toolchain: $rustc (pinned in rust-toolchain.toml)", "built: $((Get-Date).ToUniversalTime().ToString('o'))")
Copy-Item (Join-Path $root 'scripts\preview-integrity.ps1') (Join-Path $stage 'preview-integrity.ps1') -Force
$sums = foreach ($f in 'esp/EFI/BOOT/BOOTX64.EFI', 'esp/HKOSKERNEL', 'esp/INITRAMFS', 'hkos-bios.img', 'hkos-live-usb.img', 'run.ps1', 'Start-HKOS.cmd', 'BUILD-INFO.txt', 'README.md', 'TROUBLESHOOTING.md', 'preview-integrity.ps1') { "$((Get-FileHash -LiteralPath (Join-Path $stage $f) -Algorithm SHA256).Hash.ToLowerInvariant())  $f" }
Set-Content -LiteralPath (Join-Path $stage 'SHA256SUMS.txt') -Value $sums -Encoding ascii
. (Join-Path $root 'scripts\preview-integrity.ps1')
Test-HkosPreviewIntegrity $stage
}
Write-Output "Preview prepared: $destination"
