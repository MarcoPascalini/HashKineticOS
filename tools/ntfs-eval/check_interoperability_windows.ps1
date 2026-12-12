# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Elevated Windows PowerShell. Only a new copy is attached; never /f, format or initialize.
param([Parameter(Mandatory=$true)][string]$Image,
      [Parameter(Mandatory=$true)][string]$Manifest,
      [Parameter(Mandatory=$true)][string]$WorkDirectory)
$ErrorActionPreference = 'Stop'
$source = (Resolve-Path -LiteralPath $Image).Path
if ([IO.Path]::GetExtension($source) -notin @('.vhdx', '.vhd')) { throw 'Use a VHDX/VHD container, not a physical disk.' }
if ((Get-Item -LiteralPath $source).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Symlink/reparse inputs are refused.' }
$m = Get-Content -Raw -LiteralPath $Manifest | ConvertFrom-Json
if ($m.creator -notin @('HKOS','Windows','Linux','other') -or $m.writer -notin @('HKOS-native','HKOS-host-experimental','foreign-baseline')) { throw 'Creator and actual writer are required.' }
if (!$m.files -or @($m.files.PSObject.Properties).Count -eq 0) { throw 'Expected file hashes are required.' }
$names = @($m.files.PSObject.Properties.Name) + @($m.absent)
foreach ($name in $names) {
    if (!$name.StartsWith('/') -or @($name.Split('/') | Where-Object { $_ -in @('.','..') }).Count -gt 0 -or $name.Contains(':') -or $name.Contains('\')) { throw 'Invalid canonical NTFS path.' }
}
foreach ($file in $m.files.PSObject.Properties) {
    if ($file.Value -cnotmatch '^[0-9a-f]{64}$' -or $file.Name -in @($m.absent)) { throw 'Invalid or contradictory expected hash.' }
}
if (Test-Path -LiteralPath $WorkDirectory) { throw 'WorkDirectory must be new.' }
$originalHash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
New-Item -ItemType Directory -Path $WorkDirectory | Out-Null
$work = (Resolve-Path -LiteralPath $WorkDirectory).Path
$copy = Join-Path $work ('copy' + [IO.Path]::GetExtension($source))
$inputFile = [IO.File]::OpenRead($source)
try {
    $outputFile = [IO.File]::Open($copy, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try { $inputFile.CopyTo($outputFile); $outputFile.Flush($true) } finally { $outputFile.Dispose() }
} finally { $inputFile.Dispose() }
$result = [ordered]@{ creator=$m.creator; writer=$m.writer; source_sha256=$originalHash.ToLower(); windows_chkdsk='failed'; linux='not-run'; native_certification=$false }
$mounted = $false
try {
    $mountedImage = Mount-DiskImage -ImagePath $copy -Access ReadOnly -PassThru
    $mounted = $true
    $disk = $mountedImage | Get-Disk
    $matches = @(Get-Partition -DiskNumber $disk.Number | Where-Object { ($_.Type -ne 'Reserved') -and (($_ | Get-Volume -ErrorAction SilentlyContinue).FileSystem -eq 'NTFS') })
    if ($matches.Count -ne 1) { throw 'Exactly one NTFS partition required; do not format this image.' }
    $part = $matches[0]
    $result.partition_offset = $part.Offset; $result.partition_bytes = $part.Size
    if (!$part.DriveLetter) {
        $part | Add-PartitionAccessPath -AssignDriveLetter
        $part = Get-Partition -DiskNumber $disk.Number -PartitionNumber $part.PartitionNumber
    }
    if (!$part.DriveLetter) { throw 'No drive letter available.' }
    $drive = "$($part.DriveLetter):"
    foreach ($file in $m.files.PSObject.Properties) {
        $path = Join-Path "$drive\" $file.Name.TrimStart('/').Replace('/', '\')
        if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLower() -cne $file.Value) { throw "Readback mismatch: $($file.Name)" }
    }
    foreach ($name in $m.absent) {
        $path = Join-Path "$drive\" $name.TrimStart('/').Replace('/', '\')
        if (Test-Path -LiteralPath $path) { throw "Deleted file still exists: $name" }
    }
    $chkdsk = Join-Path $env:SystemRoot 'System32\chkdsk.exe'
    & $chkdsk $drive 2>&1 | Out-File -LiteralPath (Join-Path $work 'chkdsk.log') -Encoding utf8
    $result.chkdsk_exit = $LASTEXITCODE
    if ($LASTEXITCODE -ne 0) { throw "chkdsk failed with exit $LASTEXITCODE; retain evidence." }
    $result.windows_chkdsk = 'passed'
} finally {
    if ($mounted) { Dismount-DiskImage -ImagePath $copy }
    $result.original_unchanged = ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -eq $originalHash)
    $result | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $work 'results.json') -Encoding utf8
    if (!$result.original_unchanged) { throw 'Original image changed.' }
}
Write-Output 'Windows readback, deleted-file checks and read-only chkdsk passed on a disposable copy.'