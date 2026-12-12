# Read-only publication preflight; does not upload or publish anything.
param([Parameter(Mandatory)][string]$Evidence)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
. (Join-Path $PSScriptRoot 'preview-integrity.ps1')
$r = Get-Content -Raw -LiteralPath (Join-Path $Evidence 'result.json') | ConvertFrom-Json
if ($r.status -ne 'passed' -or !$r.package -or !$r.manifest_sha256) { throw 'No passing current-format qualification evidence' }
if ($r.steps_summary -and ($r.steps_summary.failed -gt 0 -or $r.steps_summary.skipped -gt 0)) { throw 'Qualification evidence contains failed or skipped steps' }
& $script:Python (Join-Path $PSScriptRoot 'source-baseline.py') --verify (Join-Path $Evidence 'source.json')
if ($LASTEXITCODE -ne 0) { throw 'Source baseline mismatch' }
Test-HkosPreviewIntegrity $r.package
if ((Get-FileHash -LiteralPath (Join-Path $r.package 'SHA256SUMS.txt')).Hash -ne $r.manifest_sha256) { throw 'Package changed after qualification' }
Write-Output 'Local source and package match recorded passing qualification. Not a signed release attestation.'
