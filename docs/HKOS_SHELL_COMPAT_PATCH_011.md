# Patch 011: PowerShell-style scalar scripts
Run `psscript FILE.ps1 [ARGS]` in Kinetic Terminal. `pipestatus` reports the exit code or 2 for interpreter errors. Arguments use HKOS-specific `$arg0` through `$arg31`, not PowerShell's array syntax.

Manual smoke test (save as test.ps1):
```powershell
$Name = "HKOS"
Write-Output "Hello $name"
if ($Name -eq 'hkos') {
    Write-Output $arg0
} else {
    exit 1
}
Get-Location
Test-Path 'test.ps1'
exit 0
```
Run `psscript test.ps1 Hello`; expect Hello HKOS, Hello, current directory, True if file is in current directory, and exit 0. Test invalid statements, missing braces, nested conditions and nonzero exit separately.

Limits: 64 KiB UTF-8 script, 4096 lines, 128 scalar variables, 16 nested conditions, 8192-byte expanded values. One statement per line; exact lowercase `if (` and `} else {` syntax. Comparison uses numeric ordering when both values parse as i64, otherwise ASCII case-insensitive strings. No full tokenizer, arrays, loops, functions, CLR, object pipeline, external execution, parameter binding or graphical file association. UI integration is through existing graphical terminal and tab caption. Not compiled or VM tested.
