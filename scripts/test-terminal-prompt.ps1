# Host-only regression for the actual shared prompt detector.
. (Join-Path $PSScriptRoot 'hkos.ps1')
$esc = [char]27
$cases = @(
    @{ text = "/home/user> "; offset = 0; expected = $true },
    @{ text = "/home/user> HKOS_PERSIST_SYNC changes=4`nHKOS_PERSIST_SYNC changes=4`n"; offset = 0; expected = $true },
    @{ text = "/home/user> HKOS_PERSIST_SYNC changes=4`r`n"; offset = 0; expected = $true },
    @{ text = "/home/user> HKOS_PERSIST_SYNC changes="; offset = 0; expected = $false },
    @{ text = "/home/user> "; offset = 12; expected = $false },
    @{ text = "${esc}[2K/home/user> sync"; offset = 0; expected = $false },
    @{ text = "${esc}[2K/home/user> "; offset = 0; expected = $false },
    @{ text = "/home/user> arbitrary output`n"; offset = 0; expected = $false },
    @{ text = "/home/user> `ncommand output`n"; offset = 0; expected = $false },
    @{ text = "/home/user> `ncommand output`n/home/user> "; offset = 12; expected = $true },
    @{ text = '/home/user$ '; offset = 0; expected = $true }
)
foreach ($case in $cases) {
    $actual = $null -ne (Get-HkosReadyPrompt $case.text $case.offset)
    if ($actual -ne $case.expected) { throw "Prompt regression failed: $($case.text) offset=$($case.offset)" }
}
Write-Output "PASS: terminal prompt ($($cases.Count) cases)"
