# Strict local qualification entry point. Development packaging is not release approval.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
$root = $script:Root
$dir = Join-Path $root ('build\qualification\' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $dir -Force | Out-Null
$result = [ordered]@{status='running'; started=[DateTime]::UtcNow.ToString('o'); source='source.json'; log='suite.log'}
function Save-GateResult { $result | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $dir 'result.json') -Encoding utf8 }
Save-GateResult
try {
    if ($env:HKOS_LINUX_TEST_ROOT -or $env:HKOS_USER_PROFILE -or $env:CARGO_TARGET_DIR) { throw 'Remove build overrides before qualification' }
    & $script:Python (Join-Path $PSScriptRoot 'source-baseline.py') | Set-Content -LiteralPath (Join-Path $dir 'source.json') -Encoding utf8
    if ($LASTEXITCODE -ne 0) { throw 'Source inventory failed' }
    $env:HKOS_GATE_EVIDENCE = $dir
    $exe = (Get-Process -Id $PID).Path
    & $exe -NoProfile -File (Join-Path $PSScriptRoot 'test.ps1') *>&1 | Tee-Object -FilePath (Join-Path $dir 'suite.log') | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "Regression suite failed: $LASTEXITCODE" }
    & $script:Python (Join-Path $PSScriptRoot 'source-baseline.py') --verify (Join-Path $dir 'source.json')
    if ($LASTEXITCODE -ne 0) { throw 'Source changed during qualification' }
    $proof = Join-Path $root 'build\package-test-result.json'
    if (!(Test-Path -LiteralPath $proof)) { throw 'Missing package boot evidence' }
    $p = Get-Content -Raw -LiteralPath $proof | ConvertFrom-Json
    if ($p.result -ne 'pass') { throw 'Package boot not passed' }
    $package = Join-Path $root "dist\preview-$($p.version)"
    . (Join-Path $PSScriptRoot 'preview-integrity.ps1')
    Test-HkosPreviewIntegrity $package
    foreach ($pair in @(@('esp/EFI/BOOT/BOOTX64.EFI','image_sha256'),@('esp/HKOSKERNEL','kernel_sha256'),@('esp/INITRAMFS','initramfs_sha256'))) {
        if ((Get-FileHash -LiteralPath (Join-Path $package $pair[0])).Hash -ne $p.($pair[1])) { throw 'Package boot evidence hash mismatch' }
    }
    Copy-Item -LiteralPath $proof -Destination $dir
    Copy-Item -LiteralPath (Join-Path $package 'SHA256SUMS.txt') -Destination $dir
    $result.package = $package
    $result.manifest_sha256 = (Get-FileHash -LiteralPath (Join-Path $package 'SHA256SUMS.txt')).Hash
    $result.status = 'passed'
} catch { $result.status='failed'; $result.error=$_.Exception.Message; throw }
finally {
    Remove-Item Env:HKOS_GATE_EVIDENCE -ErrorAction SilentlyContinue
    $stepsPath = Join-Path $dir 'steps.json'
    if (Test-Path -LiteralPath $stepsPath) {
        $steps = @(Get-Content -Raw -LiteralPath $stepsPath | ConvertFrom-Json)
        $result.steps = 'steps.json'
        $result.steps_summary = [ordered]@{
            total = $steps.Count
            passed = @($steps | Where-Object { $_.status -eq 'passed' }).Count
            failed = @($steps | Where-Object { $_.status -eq 'failed' }).Count
            skipped = @($steps | Where-Object { $_.status -eq 'skipped' }).Count
            failed_steps = @($steps | Where-Object { $_.status -eq 'failed' } | ForEach-Object { $_.name })
            skipped_steps = @($steps | Where-Object { $_.status -eq 'skipped' } | ForEach-Object { $_.name })
        }
    }
    $evidenceFiles = @(Get-ChildItem -LiteralPath $dir -Recurse -File | Where-Object { $_.Name -notin @('result.json', 'EVIDENCE-SHA256SUMS.txt') } | Sort-Object FullName)
    $result.evidence_counts = [ordered]@{
        logs = @($evidenceFiles | Where-Object { $_.Extension -eq '.log' }).Count
        screenshots = @($evidenceFiles | Where-Object { $_.Extension -eq '.ppm' }).Count
    }
    $sums = foreach ($f in $evidenceFiles) {
        $rel = $f.FullName.Substring($dir.Length + 1).Replace('\', '/')
        '{0}  {1}' -f (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $rel
    }
    $sums | Set-Content -LiteralPath (Join-Path $dir 'EVIDENCE-SHA256SUMS.txt') -Encoding utf8
    $result.evidence_sums = 'EVIDENCE-SHA256SUMS.txt'
    $result.finished = [DateTime]::UtcNow.ToString('o')
    Save-GateResult
    Write-Host "Qualification evidence: $dir"
}
