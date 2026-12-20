# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Windows-hosted QEMU smoke tests using a hash-pinned real Alpine static executable and shipped Win32 probes.
param([int]$TimeoutSeconds = 300, [switch]$TebProbe, [switch]$WideFormatProbe, [switch]$SendfileProbe, [switch]$UmaskProbe, [switch]$RtlProbe)
. (Join-Path $PSScriptRoot 'hkos.ps1')
$work = Join-Path $script:Root 'target\compatibility-tests'
$tree = Join-Path $work 'root'
New-Item -ItemType Directory -Force -Path (Join-Path $tree 'bin'), (Join-Path $tree 'opt\win'), (Join-Path $tree 'lib'), (Join-Path $tree 'usr\bin'), (Join-Path $tree 'home\user') | Out-Null
$packages = @(
    @{ file='busybox-static.apk'; remote='busybox-static-1.36.1-r31.apk'; hash='1ca8a2894b073edea2a04231f335ad48795f92617c5eacae59458c51202068ed'; entry='bin/busybox.static' },
    @{ file='busybox-dynamic.apk'; remote='busybox-1.36.1-r31.apk'; hash='a7c2c34d0e1c60684d3f0a27e1c939c9e25a60514fe2294dfbe7a6534fe531c4'; entry='bin/busybox' },
    @{ file='musl.apk'; remote='musl-1.2.5-r4.apk'; hash='b255cdcf4f64eb301f4dbd40d1fbdc0fcb021613b3f0d124a41eeff62e2bc7d8'; entry='lib/ld-musl-x86_64.so.1' }
)
foreach ($package in $packages) {
    $archive = Join-Path $work $package.file
    if (!(Test-Path -LiteralPath $archive)) { Invoke-WebRequest -Uri "https://dl-cdn.alpinelinux.org/alpine/v3.20/main/x86_64/$($package.remote)" -OutFile $archive }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne $package.hash) { throw "Alpine package hash mismatch: $($package.file)" }
    & tar -xf $archive -C $tree $package.entry
    if ($LASTEXITCODE -ne 0) { throw "Could not extract $($package.entry)" }
}
foreach ($name in @('hkwin.exe', 'hkcrt.exe', 'hkmsg.exe')) {
    Copy-Item -LiteralPath (Join-Path $script:Root "kernel\tests-fixtures\windows\$name") -Destination (Join-Path $tree "opt\win\$name") -Force
}
Copy-Item -LiteralPath (Join-Path $tree 'bin\busybox') -Destination (Join-Path $tree 'usr\bin\env') -Force
Copy-Item -LiteralPath (Join-Path $tree 'opt\win\hkwin.exe') -Destination (Join-Path $tree 'usr\bin\CaseWin.exe') -Force
Copy-Item -LiteralPath (Join-Path $tree 'opt\win\hkwin.exe') -Destination (Join-Path $tree 'home\user\relative.exe') -Force
$extraCommands = @(); $extraMarkers = @()
if ($TebProbe) {
    $probe = Join-Path $work 'hkteb.exe'
    if (!(Test-Path -LiteralPath $probe)) { throw 'Build the TEB probe first with scripts/build-win-teb-test.ps1.' }
    Copy-Item -LiteralPath $probe -Destination (Join-Path $tree 'opt\win\hkteb.exe') -Force
    $extraCommands = @('/opt/win/hkteb.exe &', '/opt/win/hkteb.exe &', '/opt/win/hkteb.exe')
    $extraMarkers = @('(?m)^TEB SWITCH OK\r?$', 'name=hkteb.exe code=0')
}
if ($WideFormatProbe) {
    $probe = Join-Path $work 'hkwfmt.exe'
    if (!(Test-Path -LiteralPath $probe)) { throw 'Build the probe first with scripts/build-win-wfmt-test.ps1.' }
    Copy-Item -LiteralPath $probe -Destination (Join-Path $tree 'opt\win\hkwfmt.exe') -Force
    $extraCommands += '/opt/win/hkwfmt.exe'
    $extraMarkers += @('(?m)^WFMT OK\r?$', 'name=hkwfmt.exe code=0')
}
if ($RtlProbe) {
    $probe = Join-Path $work 'hkrtl.exe'
    if (!(Test-Path -LiteralPath $probe)) { throw 'Build the probe first with scripts/build-win-rtl-test.ps1.' }
    Copy-Item -LiteralPath $probe -Destination (Join-Path $tree 'opt\win\hkrtl.exe') -Force
    $extraCommands += '/opt/win/hkrtl.exe'
    $extraMarkers += @('(?m)^RTL MEMORY OK\r?$', 'name=hkrtl.exe code=0')
}
if ($SendfileProbe) {
    $probe = Join-Path $work 'sendfile-test'
    if (!(Test-Path -LiteralPath $probe)) { throw 'Build the probe first with scripts/build-linux-sendfile-test.ps1.' }
    $linuxDir = Join-Path $tree 'opt\linux'
    New-Item -ItemType Directory -Force -Path $linuxDir | Out-Null
    Copy-Item -LiteralPath $probe -Destination (Join-Path $linuxDir 'sendfile-test') -Force
    [System.IO.File]::WriteAllBytes((Join-Path $linuxDir 'sendfile-data'), [System.Text.Encoding]::ASCII.GetBytes('ABCDEFG'))
    $extraCommands += '/opt/linux/sendfile-test'
    $extraMarkers += @('(?m)^SEND_FILE_OFFSET_OK\r?$', 'name=sendfile-test code=0')
}
if ($UmaskProbe) {
    $probe = Join-Path $work 'umask-test'
    if (!(Test-Path -LiteralPath $probe)) { throw 'Build the probe first with scripts/build-linux-umask-test.ps1.' }
    $linuxDir = Join-Path $tree 'opt\linux'
    New-Item -ItemType Directory -Force -Path $linuxDir | Out-Null
    Copy-Item -LiteralPath $probe -Destination (Join-Path $linuxDir 'umask-test') -Force
    $extraCommands += '/opt/linux/umask-test'
    $extraMarkers += @('(?m)^LINUX_UMASK_OK\r?$', 'name=umask-test code=0')
}
$previous = $env:HKOS_LINUX_TEST_ROOT
try {
    $env:HKOS_LINUX_TEST_ROOT = $tree
    Invoke-Cargo $script:Root @('build', '--locked', '--target', 'x86_64-unknown-uefi')
    Test-HkosBoot -Name 'compatibility-windows-host' -CpuModel 'max' -Cpus 2 -MemoryMB 1024 -TimeoutSeconds $TimeoutSeconds `
        -Commands ($extraCommands + @('Get-Location', '/bin/busybox.static echo HKOS_ALPINE_STATIC_EXEC_OK', '/bin/busybox echo HKOS_ALPINE_MUSL_EXEC_OK', 'env /bin/busybox echo HKOS_PATH_LINUX_OK', 'where CaseWin', 'CaseWin arg1 "two words"', './relative.exe arg1 "two words"', '/bin/busybox.static sh -c "echo linux-rename-ok > /home/user/src; /bin/busybox.static mv /home/user/src /home/user/dst; /bin/busybox.static cat /home/user/dst"', 'Get-Content /home/user/dst', 'echo HKOS_SAME_FILE_OK > /home/user/self', 'cp /home/user/self /home/user/./self', 'mv /home/user/self /home/user/self', 'cat /home/user/self', '/opt/win/hkwin.exe arg1 "two words"', '/opt/win/hkcrt.exe first "two words"', '/opt/win/hkmsg.exe')) `
        -Markers ($extraMarkers + @('HKOS_DESKTOP_READY', 'HKOS_USER_INIT_STARTED', '(?m)^/home/user\r?$', '(?m)^HKOS_ALPINE_STATIC_EXEC_OK\r?$', '(?m)^HKOS_ALPINE_MUSL_EXEC_OK\r?$', '(?m)^HKOS_PATH_LINUX_OK\r?$', '(?m)^/usr/bin/CaseWin\.exe\r?$', 'name=CaseWin.exe code=7', 'name=relative.exe code=7', '(?m)^linux-rename-ok\r?$', '(?m)^HKOS_SAME_FILE_OK\r?$', 'WIN DONE', 'name=hkwin.exe code=7', 'CRT DONE', 'name=hkcrt.exe code=9', '(?m)^WINMSG before\r?$', 'name=hkmsg.exe code=0'))
    $log = Get-Content -Raw -LiteralPath (Join-Path $script:Root 'build\compatibility-windows-host.log')
    if ($log -match 'HKOS_WIN_UNIMPLEMENTED.*user32\.dll!TrackPopupMenu') { throw 'TrackPopupMenu regressed to unimplemented' }
    if ($TebProbe -and ([regex]::Matches($log, '(?m)^TEB SWITCH OK\r?$').Count -lt 3)) { throw 'Concurrent TEB probes did not all report success' }
    if ($log -match '(?m)^(WIN|CRT) .* BAD\s*$') { throw 'A Windows probe reported a failed check' }
    if ($log -match 'HKOS_LINUX_UNSUPPORTED[^\r\n]*syscall=40\b') { throw 'Linux sendfile unexpectedly fell back as unsupported' }
    if ([regex]::Matches($log, '(?m)^linux-rename-ok\r?$').Count -lt 2) { throw 'Get-Content did not display the renamed file' }
    if ([regex]::Matches($log, 'source and destination are the same file').Count -lt 2) { throw 'Same-path copy/move was not refused' }
    $winChecks = [regex]::Matches($log, '(?m)^WIN .* OK\s*$').Count
    $crtChecks = [regex]::Matches($log, '(?m)^CRT .* OK\s*$').Count
    if ($winChecks -lt 8 -or $crtChecks -lt 22) { throw "Incomplete Windows probe output: WIN=$winChecks CRT=$crtChecks" }
    Write-Output "Windows-host compatibility smoke tests passed: Alpine static and musl BusyBox, file rename, $winChecks Win32 and $crtChecks CRT checks."
} finally {
    $env:HKOS_LINUX_TEST_ROOT = $previous
    Invoke-Cargo $script:Root @('build', '--locked', '--target', 'x86_64-unknown-uefi')
}
