# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Verify only a NEW COPY of the supplied experimental VHDX. Never initialize or format it.
# Run in an elevated Windows PowerShell session; no /f is used on the first chkdsk pass.
param([Parameter(Mandatory=$true)][string]$Image,
      [Parameter(Mandatory=$true)][string]$WorkingCopy)
$ErrorActionPreference = 'Stop'
$source = (Resolve-Path -LiteralPath $Image).Path
if (Test-Path -LiteralPath $WorkingCopy) { throw 'WorkingCopy must be a new file.' }
$originalHash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
$inputFile = [IO.File]::OpenRead($source)
try {
    $outputFile = [IO.File]::Open($WorkingCopy, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try { $inputFile.CopyTo($outputFile); $outputFile.Flush($true) } finally { $outputFile.Dispose() }
} finally { $inputFile.Dispose() }
$working = (Resolve-Path -LiteralPath $WorkingCopy).Path
$mounted = $false
try {
    $imageObject = Mount-DiskImage -ImagePath $working -PassThru
    $mounted = $true
    $disk = $imageObject | Get-Disk
    $parts = @(Get-Partition -DiskNumber $disk.Number | Where-Object { $_.Offset -eq 1048576 -and $_.Size -eq 33554432 })
    if ($parts.Count -ne 1) { throw 'Expected single 32 MiB NTFS test partition not found; do not initialize or format this disk.' }
    $part = $parts[0]
    if (!$part.DriveLetter) {
        $part | Add-PartitionAccessPath -AssignDriveLetter
        $part = Get-Partition -DiskNumber $disk.Number -PartitionNumber $part.PartitionNumber
    }
    $volume = $part | Get-Volume
    if ($volume.FileSystem -ne 'NTFS') { throw 'Test volume was not recognized as NTFS; do not format it.' }
    $drive = "$($part.DriveLetter):"
    if ((Get-Content -Raw -LiteralPath "$drive\HKOS-NATIVE.txt") -cne "native NTFS after  write`n") { throw 'HKOS-written contents do not match.' }
    if ((Get-Content -Raw -LiteralPath "$drive\untouched.txt") -cne "Do not modify this file.`n") { throw 'Untouched file changed.' }
    & "$env:SystemRoot\System32\chkdsk.exe" $drive
    if ($LASTEXITCODE -ne 0) { throw "chkdsk reported exit $LASTEXITCODE; retain its output and this copy for diagnosis." }
    Write-Output 'Windows readback and read-only chkdsk passed on the disposable copy.'
} finally {
    if ($mounted) { Dismount-DiskImage -ImagePath $working }
    if ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $originalHash) { throw 'Original verification VHDX changed.' }
}