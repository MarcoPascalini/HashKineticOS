<#
.SYNOPSIS
  Increment the patch subversion in VERSION (MAJOR.MINOR.PATCH) and print the new version.
#>
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$verFile = Join-Path $root "VERSION"
if (-not (Test-Path $verFile)) {
    Set-Content -LiteralPath $verFile -Value "0.1.0" -Encoding ascii
}
$cur = (Get-Content -LiteralPath $verFile -Raw).Trim()
if ($cur -notmatch '^(\d+)\.(\d+)\.(\d+)$') {
    throw "Invalid VERSION format '$cur'; expected MAJOR.MINOR.PATCH"
}
$next = "$($Matches[1]).$($Matches[2]).$([int]$Matches[3] + 1)"
Set-Content -LiteralPath $verFile -Value $next -Encoding ascii
Write-Output $next
