# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Verify the packaged launcher chooses supported accelerators without opening a VM window.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot; $dir = Join-Path $root 'target\preview-acceleration-test'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$src = Join-Path $dir 'fake_qemu.rs'; $exe = Join-Path $dir 'fake_qemu.exe'; $fw = Join-Path $dir 'firmware.fd'
@'
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["-accel", "help"] {
        println!("Accelerators supported:\ntcg");
        if std::env::var("HKOS_TEST_WHPX").as_deref() == Ok("yes") { println!("whpx"); }
    } else { for arg in args { println!("ARG={}", arg); } }
}
'@ | Set-Content -LiteralPath $src -Encoding utf8
& rustc $src -o $exe
if ($LASTEXITCODE -ne 0) { throw 'Could not compile QEMU test double.' }
[System.IO.File]::WriteAllBytes($fw, [byte[]]@(0))
$launcher = Join-Path $root 'scripts\preview-run.ps1'
$previous = $env:HKOS_TEST_WHPX
try {
    $env:HKOS_TEST_WHPX = 'yes'
    $auto = (& pwsh -NoProfile -File $launcher -Qemu $exe -Firmware $fw -SkipVerify -Acceleration auto | Out-String)
    if ($LASTEXITCODE -ne 0 -or $auto -notmatch '(?s)ARG=-accel\s+ARG=whpx\s+ARG=-accel\s+ARG=tcg') { throw 'Auto mode did not select WHPX with TCG fallback.' }
    $software = (& pwsh -NoProfile -File $launcher -Qemu $exe -Firmware $fw -SkipVerify -Acceleration software | Out-String)
    if ($LASTEXITCODE -ne 0 -or $software -notmatch 'ARG=tcg' -or $software -match 'ARG=whpx') { throw 'Software mode did not select TCG alone.' }
    $hardware = (& pwsh -NoProfile -File $launcher -Qemu $exe -Firmware $fw -SkipVerify -Acceleration hardware | Out-String)
    if ($LASTEXITCODE -ne 0 -or $hardware -notmatch 'ARG=whpx' -or $hardware -match 'ARG=tcg') { throw 'Hardware mode did not select WHPX alone.' }
    $env:HKOS_TEST_WHPX = 'no'
    $fallback = (& pwsh -NoProfile -File $launcher -Qemu $exe -Firmware $fw -SkipVerify -Acceleration auto | Out-String)
    if ($LASTEXITCODE -ne 0 -or $fallback -notmatch 'ARG=tcg' -or $fallback -match 'ARG=whpx') { throw 'Auto mode did not handle a QEMU build without WHPX.' }
    Write-Output 'PASS: preview acceleration selection and fallback'
} finally { $env:HKOS_TEST_WHPX = $previous }
