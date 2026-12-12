# Build both firmware targets with locked dependencies and retain source/output hashes.
param([ValidateSet('debug','release')][string]$Profile = 'release')
. (Join-Path $PSScriptRoot 'hkos.ps1')
$evidence = Join-Path $script:Root "build\evidence-$Profile"
New-Item -ItemType Directory -Force $evidence | Out-Null
$manifest = Join-Path $evidence 'source.json'
Remove-Item (Join-Path $evidence 'artifacts.json') -ErrorAction SilentlyContinue
Set-Content (Join-Path $evidence 'result.txt') 'running'
try {
    if ($env:HKOS_LINUX_TEST_ROOT -or $env:HKOS_USER_PROFILE -or $env:CARGO_TARGET_DIR) { throw 'Unset test-root, user-profile and target-directory overrides for baseline builds.' }
    & $script:Python (Join-Path $PSScriptRoot 'source-baseline.py') | Set-Content -Encoding utf8 $manifest
    if ($LASTEXITCODE -ne 0) { throw 'Source inventory failed' }
    Push-Location $script:Root
    try {
        & rustc -Vv | Set-Content (Join-Path $evidence 'rustc.txt')
        if ($LASTEXITCODE -ne 0) { throw 'rustc version failed' }
        & $script:Cargo -V | Set-Content (Join-Path $evidence 'cargo.txt')
        if ($LASTEXITCODE -ne 0) { throw 'cargo version failed' }
    } finally { Pop-Location }
    Build-Hkos $Profile
    $files = @("target/x86_64-unknown-uefi/$Profile/hkos-boot.efi", "kernel/target/x86_64-unknown-none/$Profile/hkos-kernel", "bios/target/x86_64-unknown-none/$Profile/hkos-bios", 'build/initramfs.tar')
    $hashes = @(foreach ($file in $files) {
        $path = Join-Path $script:Root $file
        @{path=$file; bytes=(Get-Item -LiteralPath $path).Length; sha256=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()}
    })
    & $script:Python (Join-Path $PSScriptRoot 'source-baseline.py') --verify $manifest
    if ($LASTEXITCODE -ne 0) { throw 'Source changed during build' }
    ConvertTo-Json -InputObject $hashes | Set-Content -Encoding utf8 (Join-Path $evidence 'artifacts.json')
    Set-Content (Join-Path $evidence 'result.txt') 'build passed; runtime not tested'
} catch {
    Set-Content (Join-Path $evidence 'result.txt') "failed: $_"
    throw
}
