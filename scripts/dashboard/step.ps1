# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Runs one dashboard step, streaming every output line to $Log as it happens, then writes the exit code to "$Log.exit".
param([Parameter(Mandatory)][string]$CommandB64, [Parameter(Mandatory)][string]$Log, [string]$WorkDir = '.')
$ErrorActionPreference = 'Stop'
$global:LASTEXITCODE = 0
$code = 0
try {
    Set-Location -LiteralPath $WorkDir
    $Command = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($CommandB64))
    & ([scriptblock]::Create($Command)) *>&1 | ForEach-Object {
        Add-Content -LiteralPath $Log -Encoding utf8 -Value ([string]$_)
    }
    $ok = $?
    if ($LASTEXITCODE) { $code = $LASTEXITCODE } elseif (!$ok) { $code = 1 }
} catch {
    Add-Content -LiteralPath $Log -Encoding utf8 -Value ("ERROR: " + $_.Exception.Message)
    $code = 1
}
exit $code
