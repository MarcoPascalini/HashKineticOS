# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Drive the shell over the serial port and run the user-mode acceptance programs.
param([int]$TimeoutSeconds = 240, [int]$Cpus = 4, [string]$Profile = 'debug', [switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }
Test-HkosBoot -Name 'userspace' -Profile $Profile -Cpus $Cpus -TimeoutSeconds $TimeoutSeconds `
    -Commands @('hello', 'threads 8', 'm102', 'ipc', 'forktest', 'memtest', 'm103', 'm104', 'gctest', 'fuzz 20000', 'crash', 'echo persisted > /tmp/t.txt', 'cat /tmp/t.txt', 'ps') `
    -Markers @('HKOS_USER_THREADS_OK', 'HKOS_M102_OK .*queued=true pi=true', 'HKOS_USER_IPC_OK', 'HKOS_USER_FORK_COW_OK', 'HKOS_USER_MEMORY_OK', 'HKOS_M103_OK', 'HKOS_M104_OK permissions=true quota=true index=true', 'HKOS_USER_GC_OK', 'HKOS_USER_FUZZ_OK',
               'HKOS_USER_FAULT pid=\d+ name=crash', 'crash exited with code -11', '(?m)^persisted', 'PID  PPID')
