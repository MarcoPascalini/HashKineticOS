# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Verify the packaged preview's checksums, then boot exactly those files.
param([int]$TimeoutSeconds = 120)
. (Join-Path $PSScriptRoot 'hkos.ps1')
$root = $script:Root
$version = (Select-String -Path (Join-Path $root 'kernel\Cargo.toml') -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value
$package = Join-Path $root "dist\preview-$version"
. (Join-Path $PSScriptRoot 'preview-integrity.ps1')
Test-HkosPreviewIntegrity $package
$resultPath = Join-Path $root 'build\package-test-result.json'
Remove-Item -LiteralPath $resultPath -ErrorAction SilentlyContinue
$hashes = @{}
foreach ($file in 'esp/EFI/BOOT/BOOTX64.EFI','esp/HKOSKERNEL','esp/INITRAMFS','hkos-live-usb.img') { $hashes[$file] = (Get-FileHash -LiteralPath (Join-Path $package $file)).Hash.ToLowerInvariant() }
# Stage the packaged binaries into the release output paths and boot them.
Copy-Item (Join-Path $package 'esp\EFI\BOOT\BOOTX64.EFI') (Join-Path $root 'target\x86_64-unknown-uefi\release\hkos-boot.efi') -Force
Copy-Item (Join-Path $package 'esp\HKOSKERNEL') (Join-Path $root 'kernel\target\x86_64-unknown-none\release\hkos-kernel') -Force
Copy-Item (Join-Path $package 'esp\INITRAMFS') (Join-Path $root 'build\initramfs.tar') -Force
Test-HkosBoot -Name 'package' -Profile 'release' -TimeoutSeconds $TimeoutSeconds -Screenshot -Markers @('HKOS_BOOT_COMPLETE', 'HKOS_USER_MODE_OK', 'HKOS_DESKTOP_READY')
# Also boot a disposable copy of the packaged live USB image via xHCI usb-storage.
$usbCopy = Join-Path $root 'build\package-live-usb-test.img'
$usbLog = Join-Path $root 'build\package-live-usb.log'
$usbErr = Join-Path $root 'build\package-live-usb-error.log'
Copy-Item (Join-Path $package 'hkos-live-usb.img') $usbCopy -Force
Remove-Item -LiteralPath $usbLog, $usbErr -ErrorAction SilentlyContinue
$usbArgs = @('-machine', 'q35', '-m', '1024', '-smp', '4', '-drive', "if=pflash,format=raw,readonly=on,file=`"$script:Firmware`"", '-display', 'none', '-net', 'none', '-no-reboot',
    '-serial', "file:`"$usbLog`"", '-device', 'qemu-xhci,id=xhci', '-drive', "if=none,id=stick,format=raw,file=`"$usbCopy`"",
    '-device', 'usb-storage,bus=xhci.0,drive=stick,bootindex=1', '-device', 'usb-kbd,bus=xhci.0', '-device', 'usb-mouse,bus=xhci.0')
$usbProc = Start-Process -FilePath $script:Qemu -ArgumentList $usbArgs -PassThru -WindowStyle Hidden -RedirectStandardError $usbErr
try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline -and !$usbProc.HasExited -and !((Test-Path $usbLog) -and ((Get-Content $usbLog -Raw) -match 'HKOS_DESKTOP_READY'))) { Start-Sleep -Milliseconds 500 }
    $usbOut = if (Test-Path $usbLog) { Get-Content $usbLog -Raw } else { '' }
    foreach ($m in 'HKOS_BOOT_INFO_OK', 'HKOS_USB_DISK', 'hid=keyboard', 'hid=mouse', 'HKOS_BOOT_COMPLETE', 'HKOS_DESKTOP_READY') {
        if ($usbOut -notmatch $m) {
            $errMsg = if (Test-Path $usbErr) { ("$(Get-Content $usbErr -Raw)").Trim() } else { '' }
            throw "Packaged live USB missing $m; see $usbLog ($errMsg)"
        }
    }
    if ($usbOut -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { throw "Packaged live USB panicked; see $usbLog" }
} finally {
    if ($usbProc -and !$usbProc.HasExited) { Stop-Process -Id $usbProc.Id -Force }
}
Test-HkosPreviewIntegrity $package
foreach ($file in $hashes.Keys) { if ((Get-FileHash -LiteralPath (Join-Path $package $file)).Hash -ne $hashes[$file]) { throw 'Package changed during boot test' } }
Set-Content -LiteralPath (Join-Path $root 'build\package-test-result.json') -Value (@{ result = 'pass'; image_sha256 = $hashes['esp/EFI/BOOT/BOOTX64.EFI']; kernel_sha256 = $hashes['esp/HKOSKERNEL']; initramfs_sha256 = $hashes['esp/INITRAMFS']; live_usb_sha256 = $hashes['hkos-live-usb.img']; version = $version; date = (Get-Date).ToString('o') } | ConvertTo-Json) -Encoding ascii
Write-Output "Packaged preview $version verified. This is a development preview, not a certified release."
