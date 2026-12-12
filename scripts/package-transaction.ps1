# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Stage on the destination filesystem; retain the previous package through every
# build/copy/checksum failure and restore it if the final directory rename fails.
function Publish-HkosPreview {
    param([string]$Destination, [scriptblock]$Prepare)
    $ErrorActionPreference = 'Stop'
    $parent = Split-Path -Parent $Destination
    New-Item -ItemType Directory -Force -Path $parent | Out-Null
    $token = [guid]::NewGuid().ToString('N')
    $stage = Join-Path $parent ".preview-stage-$token"
    $backup = Join-Path $parent ".preview-last-good-$token"
    $moved = $false
    try {
        New-Item -ItemType Directory -Path $stage -ErrorAction Stop | Out-Null
        & $Prepare $stage
        if (Test-Path -LiteralPath $Destination) {
            [System.IO.Directory]::Move($Destination, $backup)
            $moved = $true
        }
        try { [System.IO.Directory]::Move($stage, $Destination) }
        catch {
            if ($moved) { [System.IO.Directory]::Move($backup, $Destination); $moved = $false }
            throw
        }
        # Retain the backup: it is the last-known-good preview, not disposable staging.
        if ($moved) { Write-Output "Previous preview retained: $backup" }
    } finally {
        if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue }
    }
}