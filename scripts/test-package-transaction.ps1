# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'package-transaction.ps1')
$testRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("hkos-package-test-" + [guid]::NewGuid().ToString('N'))
$destination = Join-Path $testRoot 'preview-test'
function Assert-OldPreview {
    if ((Get-Content -LiteralPath (Join-Path $destination 'old.txt') -Raw) -ne 'last-known-good') { throw 'Previous preview was lost or changed' }
}
try {
    New-Item -ItemType Directory -Path $destination -Force | Out-Null
    [System.IO.File]::WriteAllText((Join-Path $destination 'old.txt'), 'last-known-good')
    foreach ($prepare in @(
        { param($stage) throw 'injected build failure' },
        { param($stage) Copy-Item -LiteralPath (Join-Path $stage 'missing-input') -Destination (Join-Path $stage 'new.txt') -ErrorAction Stop },
        { param($stage) [System.IO.File]::WriteAllText((Join-Path $stage 'new.txt'), 'partial'); throw 'injected checksum failure' },
        { param($stage) Remove-Item -LiteralPath $stage -Recurse -Force } # final rename fails after the old preview is backed up
    )) {
        $failed = $false
        try { Publish-HkosPreview -Destination $destination -Prepare $prepare } catch { $failed = $true }
        if (!$failed) { throw 'Expected publication failure' }
        Assert-OldPreview
    }
    Publish-HkosPreview -Destination $destination -Prepare { param($stage) [System.IO.File]::WriteAllText((Join-Path $stage 'new.txt'), 'complete') }
    if ((Get-Content -LiteralPath (Join-Path $destination 'new.txt') -Raw) -ne 'complete') { throw 'New preview not published' }
    $backups = @(Get-ChildItem -LiteralPath $testRoot -Directory -Force | Where-Object Name -Like '.preview-last-good-*')
    if ($backups.Count -ne 1 -or (Get-Content -LiteralPath (Join-Path $backups[0].FullName 'old.txt') -Raw) -ne 'last-known-good') { throw 'Last-known-good backup not retained' }
    if (@(Get-ChildItem -LiteralPath $testRoot -Directory -Force | Where-Object Name -Like '.preview-stage-*').Count -ne 0) { throw 'Staging directory leaked' }
    Write-Output 'PASS: preview preserves old package on four failures and retains rollback copy after success'
} finally {
    if (Test-Path -LiteralPath $testRoot) { Remove-Item -LiteralPath $testRoot -Recurse -Force }
}
