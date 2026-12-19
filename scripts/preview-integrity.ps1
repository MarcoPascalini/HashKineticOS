# Shared package integrity contract. Checksums detect corruption, not authenticity.
function Test-HkosPreviewIntegrity([string]$Directory) {
    $required = @('esp/EFI/BOOT/BOOTX64.EFI','esp/HKOSKERNEL','esp/INITRAMFS','hkos-bios.img','hkos-live-usb.img','run.ps1','Start-HKOS.cmd','BUILD-INFO.txt','README.md','TROUBLESHOOTING.md','preview-integrity.ps1')
    $first = Get-Content -LiteralPath (Join-Path $Directory 'BUILD-INFO.txt') -TotalCount 1 -ErrorAction Stop
    if ($first -notmatch '^HashKineticOS ([0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?) development preview$') {throw 'Invalid preview identity'}
    $isoName="HashKineticOS-$($Matches[1])-live.iso"
    $required+=@($isoName,"$isoName.sha256")
    $seen = @{}
    foreach ($line in Get-Content -LiteralPath (Join-Path $Directory 'SHA256SUMS.txt') -ErrorAction Stop) {
        if ($line -notmatch '^([a-fA-F0-9]{64})  (.+)$') { throw 'Malformed preview checksum entry' }
        $hash = $Matches[1]; $file = $Matches[2]
        if ($required -cnotcontains $file -or $seen.ContainsKey($file)) { throw "Unexpected or duplicate checksum path: $file" }
        $seen[$file] = $hash
        $path = Join-Path $Directory $file
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing preview file: $file" }
        if ((Get-FileHash -LiteralPath $path -Algorithm SHA256 -ErrorAction Stop).Hash -ne $hash) { throw "Checksum mismatch: $file" }
    }
    $sidecar=(Get-Content -LiteralPath (Join-Path $Directory "$isoName.sha256") -Raw).Trim()
    if ($sidecar -ne "$($seen[$isoName])  $isoName") {throw 'ISO sidecar mismatch'}
    foreach ($file in $required) { if (!$seen.ContainsKey($file)) { throw "Missing checksum entry: $file" } }
}
