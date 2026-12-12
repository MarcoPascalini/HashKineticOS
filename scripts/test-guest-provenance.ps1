. (Join-Path $PSScriptRoot 'hkos.ps1')
$id = @{ id = ('a' * 32); sourceSha256 = ('b' * 64) }
$good = "HKOS_BUILD_ID $($id.id)`nHKOS_SOURCE_SHA256 $($id.sourceSha256)`n"
$cases = @(
    @{ output = $good; expected = 'true' },
    @{ output = $good.Replace("`n", "`r`n"); expected = 'true' },
    @{ output = "HKOS_BUILD_ID $($id.id)`nHKOS_SOURCE_SHA256 b"; expected = 'false' },
    @{ output = "HKOS_BUILD_ID $($id.id)`nHKOS_DESKTOP_READY`n"; expected = 'error' },
    @{ output = $good.Replace($id.sourceSha256, ('c' * 64)); expected = 'error' },
    @{ output = $good.Replace($id.id, ('c' * 32)); expected = 'error' },
    @{ output = $good + "HKOS_SOURCE_SHA256 $('c' * 64)`n"; expected = 'error' },
    @{ output = ''; expected = 'false' }
)
foreach ($case in $cases) {
    try { $actual = (Test-HkosGuestProvenance $case.output $id).ToString().ToLowerInvariant() } catch { $actual = 'error' }
    if ($actual -ne $case.expected) { throw "Guest provenance regression: expected $($case.expected), got $actual" }
}
Write-Output "PASS: guest provenance ($($cases.Count) cases)"
