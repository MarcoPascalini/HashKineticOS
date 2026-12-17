# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Scans HKOS2 kernel sources and generates all 19 compatibility inventory JSON files
    conforming to compatibility/schemas/api-record.schema.json.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$InventoryDir = Join-Path $PSScriptRoot 'inventory'
if (-not (Test-Path -LiteralPath $InventoryDir)) {
    New-Item -ItemType Directory -Path $InventoryDir -Force | Out-Null
}

$SourceManifestsDir = Join-Path $PSScriptRoot 'source-manifests'
function Read-SourceManifest {
    param([string]$FileName)
    $full = Join-Path $SourceManifestsDir $FileName
    if (-not (Test-Path -LiteralPath $full)) {
        throw "Required source manifest missing: $FileName ($full)"
    }
    return (Get-Content -LiteralPath $full -Raw | ConvertFrom-Json)
}

$x64SyscallManifest = Read-SourceManifest 'linux-x86_64-syscalls.json'
$i386SyscallManifest = Read-SourceManifest 'linux-i386-syscalls.json'
$x32SyscallManifest = Read-SourceManifest 'linux-x32-syscalls.json'

$x64ManifestByNum = @{}
$x64ManifestByName = @{}
foreach ($entry in $x64SyscallManifest) {
    $k = [string]$entry.number
    $x64ManifestByNum[$k] = [string]$entry.name
    $x64ManifestByName[[string]$entry.name] = $k
}
$i386ManifestByNum = @{}
foreach ($entry in $i386SyscallManifest) {
    $i386ManifestByNum[[string]$entry.number] = [string]$entry.name
}
$x32ManifestByName = @{}
foreach ($entry in $x32SyscallManifest) {
    $x32ManifestByName[[string]$entry.name] = $true
}

function Read-SourceLines {
    param([string]$RelPath)
    $full = Join-Path $RepoRoot $RelPath
    if (-not (Test-Path -LiteralPath $full)) {
        throw "Required source file missing: $RelPath ($full)"
    }
    return [System.IO.File]::ReadAllLines($full)
}

function Read-SourceText {
    param([string]$RelPath)
    $full = Join-Path $RepoRoot $RelPath
    if (-not (Test-Path -LiteralPath $full)) {
        throw "Required source file missing: $RelPath ($full)"
    }
    return [System.IO.File]::ReadAllText($full)
}

function New-ApiRecord {
    param(
        [Parameter(Mandatory)][string]$Id,
        [Parameter(Mandatory)][ValidateSet('windows','linux','directx','dotnet')][string]$Platform,
        [Parameter(Mandatory)][ValidateSet('x86','x86_64','x32','wow64','arch_independent')][string]$Architecture,
        [Parameter(Mandatory)][string]$Module,
        [Parameter(Mandatory)][string]$Symbol,
        [Parameter(Mandatory)][ValidateSet(
            'win32_api','crt_api','win32k_api','nt_syscall','wow64_thunk',
            'com_api','winrt_api','driver_contract','directx_contract',
            'dotnet_contract','linux_syscall','linux_ioctl','linux_kpi',
            'glibc_api','userspace_contract'
        )][string]$SymbolType,
        [Parameter(Mandatory)][ValidateSet('P0','P1','P2','P3')][string]$Priority,
        [Parameter(Mandatory)][ValidateSet(
            'IMPLEMENTED_VERIFIED','IMPLEMENTED_PARTIAL','PROTOTYPE_ONLY',
            'STUBBED','BLOCKED_EXTERNAL','UNIMPLEMENTED'
        )][string]$Status,
        [Parameter(Mandatory)][string[]]$ImplementationFiles,
        [Parameter(Mandatory)][string[]]$ImplementationSymbols,
        [bool]$AbiVerified = $false,
        [bool]$SemanticBehaviorVerified = $false,
        [bool]$SecurityVerified = $false,
        [bool]$ConcurrencyVerified = $false,
        [bool]$IntegrationVerified = $false,
        [bool]$RealWorldVerified = $false
    )
    $cleanId = ($Id.ToUpperInvariant() -replace '[^A-Z0-9_-]', '_')
    if ($cleanId.Length -lt 3) { $cleanId = "REC_$cleanId" }
    return [ordered]@{
        id                         = $cleanId
        platform                   = $Platform
        architecture               = $Architecture
        module                     = $Module
        symbol                     = $Symbol
        symbol_type                = $SymbolType
        priority                   = $Priority
        status                     = $Status
        implementation_files       = @($ImplementationFiles)
        implementation_symbols     = @($ImplementationSymbols)
        abi_verified               = $AbiVerified
        semantic_behavior_verified = $SemanticBehaviorVerified
        security_verified          = $SecurityVerified
        concurrency_verified       = $ConcurrencyVerified
        integration_verified       = $IntegrationVerified
        real_world_verified        = $RealWorldVerified
    }
}

function Write-InventoryFile {
    param(
        [string]$FileName,
        $Records
    )
    $outPath = Join-Path $InventoryDir $FileName
    $seen = @{}
    $deduped = New-Object System.Collections.Generic.List[object]
    foreach ($rec in $Records) {
        $id = $rec.id
        if ($seen.ContainsKey($id)) {
            $suffix = $seen[$id] + 1
            $seen[$id] = $suffix
            $rec.id = "${id}_$suffix"
        } else {
            $seen[$id] = 1
        }
        $deduped.Add($rec)
    }
    if ($deduped.Count -eq 0) {
        $json = '[]'
    } elseif ($deduped.Count -eq 1) {
        $json = "[$($deduped[0] | ConvertTo-Json -Depth 6)]"
    } else {
        $json = $deduped.ToArray() | ConvertTo-Json -Depth 6
    }
    [System.IO.File]::WriteAllText($outPath, $json + [Environment]::NewLine, [System.Text.UTF8Encoding]::new($false))
    return $deduped.Count
}

# --- 1. Parse kernel/src/windows_exports.rs and kernel/src/windows.rs ---
$winExportsText = Read-SourceText 'kernel/src/windows_exports.rs'
$winExportMatches = [regex]::Matches($winExportsText, '\(\s*"([^"]+)"\s*,\s*"([^"]+)"\s*\)')

$winText = Read-SourceText 'kernel/src/windows.rs'
$winArmSymbols = @{}
foreach ($line in ($winText -split "`r?`n")) {
    if ($line -match '^\s*//') { continue }
    if ($line -match '^\s*(?:\|\s*)?((?:"[A-Za-z0-9_]+"\s*\|\s*)*"[A-Za-z0-9_]+")\s*(?:=>|\|\s*$)') {
        foreach ($sm in [regex]::Matches($Matches[1], '"([A-Za-z0-9_]+)"')) {
            $winArmSymbols[$sm.Groups[1].Value] = $true
        }
    }
}

$win64Api = New-Object System.Collections.Generic.List[object]
$win64Win32k = New-Object System.Collections.Generic.List[object]
$winComApi = New-Object System.Collections.Generic.List[object]
$win64Nt = New-Object System.Collections.Generic.List[object]
$winWinrt = New-Object System.Collections.Generic.List[object]

$winExportsBySym = @{}
$win32kModuleBySym = @{}
$seenWin64Api = @{}
$seenCom = @{}
$seenWin64Nt = @{}
$seenWinrt = @{}

$comNames = @(
    'CoCreateGuid','CoCreateInstance','CoInitialize','CoInitializeEx',
    'CoTaskMemAlloc','CoTaskMemFree','CoTaskMemRealloc','CoUninitialize',
    'CoRegisterClassObject','CoRevokeClassObject','CoGetClassObject','CLSIDFromString',
    'CreateStreamOnHGlobal','GetHGlobalFromStream'
)

foreach ($m in $winExportMatches) {
    $dll = $m.Groups[1].Value
    $sym = $m.Groups[2].Value
    $winExportsBySym[$sym] = $dll
    if ($dll -eq 'user32' -or $dll -eq 'gdi32') {
        $win32kModuleBySym[$sym] = $dll
    }

    if ($dll -eq 'ole32' -or ($comNames -contains $sym)) {
        $seenCom[$sym] = $true
        $winComApi.Add((New-ApiRecord `
            -Id "WIN_COM_$sym" -Platform 'windows' -Architecture 'x86_64' -Module $dll -Symbol $sym `
            -SymbolType 'com_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows_exports.rs', 'kernel/src/windows.rs') `
            -ImplementationSymbols @("IMPLEMENTED::$dll!$sym")))
    } elseif ($dll -eq 'combase' -or $sym -cmatch '^Ro[A-Z]' -or $sym -cmatch '^Windows.*String') {
        $seenWinrt[$sym] = $true
        $winWinrt.Add((New-ApiRecord `
            -Id "WINRT_$sym" -Platform 'windows' -Architecture 'x86_64' -Module $dll -Symbol $sym `
            -SymbolType 'winrt_api' -Priority 'P2' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows_exports.rs', 'kernel/src/windows.rs') `
            -ImplementationSymbols @("IMPLEMENTED::$dll!$sym")))
    } elseif ($dll -eq 'ntdll' -or $sym -cmatch '^Nt[A-Z]' -or $sym -eq 'RtlUnwindEx') {
        $seenWin64Nt[$sym] = $true
        $win64Nt.Add((New-ApiRecord `
            -Id "WIN64_NT_$sym" -Platform 'windows' -Architecture 'x86_64' -Module $dll -Symbol $sym `
            -SymbolType 'nt_syscall' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows_exports.rs', 'kernel/src/windows.rs') `
            -ImplementationSymbols @("IMPLEMENTED::$dll!$sym")))
    } elseif ($dll -eq 'user32' -or $dll -eq 'gdi32') {
        $win64Win32k.Add((New-ApiRecord `
            -Id "WIN64_W32K_${dll}_$sym" -Platform 'windows' -Architecture 'x86_64' -Module $dll -Symbol $sym `
            -SymbolType 'win32k_api' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows_exports.rs', 'kernel/src/win_user.rs', 'kernel/src/pure/win32_gui.rs') `
            -ImplementationSymbols @("win_user::$dll($sym)")))
    } elseif ($dll -eq 'msvcrt') {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_CRT_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'msvcrt' -Symbol $sym `
            -SymbolType 'crt_api' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows_exports.rs', 'kernel/src/win_crt.rs', 'kernel/src/pure/win_fmt.rs') `
            -ImplementationSymbols @("win_crt::msvcrt($sym)")))
    } else {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_${dll}_$sym" -Platform 'windows' -Architecture 'x86_64' -Module $dll -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows_exports.rs', 'kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    }
}

$winmmSyms = @('timeGetTime', 'waveOutOpen', 'waveOutPrepareHeader', 'waveOutWrite', 'waveOutUnprepareHeader', 'waveOutClose')
$xinputSyms = @('XInputGetState', 'XInputSetState', 'XInputGetCapabilities')
$opengl32Syms = @('wglCreateContext', 'wglMakeCurrent', 'wglDeleteContext', 'wglGetProcAddress', 'glViewport', 'glClearColor', 'glClear', 'glFlush', 'glGetString', 'glGetError')
$shell32Syms = @('SHGetFolderPathA', 'SHGetFolderPathW', 'ShellExecuteA', 'ShellExecuteW', 'SHGetKnownFolderPath')
$shlwapiSyms = @('PathFileExistsA', 'PathFileExistsW', 'PathCombineA', 'PathCombineW')
$comdlg32Syms = @('GetOpenFileNameA', 'GetOpenFileNameW', 'GetSaveFileNameA', 'GetSaveFileNameW')
$bcryptSyms = @('BCryptGenRandom', 'BCryptOpenAlgorithmProvider', 'BCryptCloseAlgorithmProvider', 'BCryptGetProperty', 'BCryptCreateHash', 'BCryptHashData', 'BCryptFinishHash', 'BCryptDestroyHash')
$versionSyms = @('GetFileVersionInfoSizeA', 'GetFileVersionInfoSizeW', 'GetFileVersionInfoA', 'GetFileVersionInfoW', 'VerQueryValueA', 'VerQueryValueW')
$dxgiSyms = @('CreateDXGIFactory', 'CreateDXGIFactory1', 'CreateDXGIFactory2')
$d3d11Syms = @('D3D11CreateDevice', 'D3D11CreateDeviceAndSwapChain')
$kernel32ApcIoSyms = @('QueueUserAPC', 'SleepEx', 'WaitForSingleObjectEx', 'WaitForMultipleObjectsEx', 'GetOverlappedResult', 'GetOverlappedResultEx', 'CancelIo', 'CancelIoEx')
$kernel32Wave11Syms = @(
    'CreateIoCompletionPort', 'GetQueuedCompletionStatus', 'GetQueuedCompletionStatusEx', 'PostQueuedCompletionStatus',
    'CreateNamedPipeA', 'CreateNamedPipeW', 'ConnectNamedPipe', 'DisconnectNamedPipe',
    'WaitNamedPipeA', 'WaitNamedPipeW', 'PeekNamedPipe', 'CallNamedPipeA', 'CallNamedPipeW',
    'SetNamedPipeHandleState', 'GetNamedPipeInfo', 'GetNamedPipeHandleStateA', 'GetNamedPipeHandleStateW',
    'InitializeSRWLock', 'AcquireSRWLockExclusive', 'AcquireSRWLockShared',
    'TryAcquireSRWLockExclusive', 'TryAcquireSRWLockShared', 'ReleaseSRWLockExclusive', 'ReleaseSRWLockShared',
    'InitializeConditionVariable', 'WakeConditionVariable', 'WakeAllConditionVariable',
    'SleepConditionVariableCS', 'SleepConditionVariableSRW'
)
$kernel32Wave12Syms = @(
    'CreateJobObjectA', 'CreateJobObjectW', 'OpenJobObjectA', 'OpenJobObjectW',
    'AssignProcessToJobObject', 'QueryInformationJobObject', 'SetInformationJobObject',
    'TerminateJobObject', 'IsProcessInJob',
    'CreateWaitableTimerA', 'CreateWaitableTimerW', 'CreateWaitableTimerExW',
    'SetWaitableTimer', 'CancelWaitableTimer'
)
$advapi32Wave12Syms = @(
    'OpenProcessToken', 'OpenThreadToken', 'GetTokenInformation', 'CheckTokenMembership',
    'AllocateAndInitializeSid', 'FreeSid', 'EqualSid', 'GetLengthSid', 'CopySid'
)
$iphlpapiSyms = @('GetAdaptersAddresses', 'GetAdaptersInfo', 'GetBestInterface', 'GetNetworkParams')
$userenvSyms = @('GetUserProfileDirectoryA', 'GetUserProfileDirectoryW', 'CreateEnvironmentBlock', 'DestroyEnvironmentBlock')
$psapiSyms = @('GetProcessMemoryInfo', 'EnumProcesses', 'EnumProcessModules', 'GetModuleFileNameExA', 'GetModuleFileNameExW', 'GetModuleBaseNameA', 'GetModuleBaseNameW')
$crypt32Syms = @('CryptProtectData', 'CryptUnprotectData', 'CertOpenSystemStoreA', 'CertOpenSystemStoreW', 'CertCloseStore')
$dbghelpSyms = @('SymInitialize', 'SymCleanup', 'SymSetOptions', 'SymGetOptions', 'SymFromAddr', 'MiniDumpWriteDump')
$secur32Syms = @('GetUserNameExA', 'GetUserNameExW')
$dnsapiSyms = @('DnsQuery_A', 'DnsQuery_W', 'DnsRecordListFree')
$dwmapiSyms = @('DwmIsCompositionEnabled', 'DwmGetWindowAttribute', 'DwmSetWindowAttribute', 'DwmFlush')
$uxthemeSyms = @('IsThemeActive', 'IsAppThemed', 'OpenThemeData', 'CloseThemeData', 'SetWindowTheme')
$kernel32Wave15VehSyms = @(
    'AddVectoredExceptionHandler', 'RemoveVectoredExceptionHandler',
    'AddVectoredContinueHandler', 'RemoveVectoredContinueHandler',
    'RtlCaptureContext', 'RtlRestoreContext', 'RtlLookupFunctionEntry', 'RtlVirtualUnwind',
    'RtlAddFunctionTable', 'RtlDeleteFunctionTable', 'RtlInstallFunctionTableCallback',
    'SetUnhandledExceptionFilter', 'UnhandledExceptionFilter'
)
# Wave 16.2 Win64 / Win32 DLL families
$winhttpSyms = @('WinHttpOpen', 'WinHttpConnect', 'WinHttpOpenRequest', 'WinHttpSendRequest', 'WinHttpReceiveResponse', 'WinHttpReadData', 'WinHttpCloseHandle')
$wininetSyms = @('InternetOpenA', 'InternetOpenW', 'InternetOpenUrlA', 'InternetOpenUrlW', 'InternetReadFile', 'InternetCloseHandle')
$powrprofSyms = @('CallNtPowerInformation', 'PowerDeterminePlatformRole')
$hidSyms = @('HidD_GetHidGuid')
$winspoolSyms = @('EnumPrintersA', 'EnumPrintersW', 'GetDefaultPrinterA', 'GetDefaultPrinterW')
$setupapiSyms = @('SetupDiGetClassDevsA', 'SetupDiGetClassDevsW', 'SetupDiDestroyDeviceInfoList')
$wtsapi32Syms = @('WTSQuerySessionInformationA', 'WTSQuerySessionInformationW', 'WTSFreeMemory')
$msimg32Syms = @('AlphaBlend', 'TransparentBlt', 'GradientFill')
$avrtSyms = @('AvSetMmThreadCharacteristicsW', 'AvRevertMmThreadCharacteristics')
$mscoreeSyms = @('CorExitProcess', 'CLRCreateInstance')
$wave162ModuleBySym = @{}
foreach ($s in $winhttpSyms)  { $wave162ModuleBySym[$s] = 'winhttp' }
foreach ($s in $wininetSyms)  { $wave162ModuleBySym[$s] = 'wininet' }
foreach ($s in $powrprofSyms) { $wave162ModuleBySym[$s] = 'powrprof' }
foreach ($s in $hidSyms)      { $wave162ModuleBySym[$s] = 'hid' }
foreach ($s in $winspoolSyms) { $wave162ModuleBySym[$s] = 'winspool' }
foreach ($s in $setupapiSyms) { $wave162ModuleBySym[$s] = 'setupapi' }
foreach ($s in $wtsapi32Syms) { $wave162ModuleBySym[$s] = 'wtsapi32' }
foreach ($s in $msimg32Syms)  { $wave162ModuleBySym[$s] = 'msimg32' }
foreach ($s in $avrtSyms)     { $wave162ModuleBySym[$s] = 'avrt' }
foreach ($s in $mscoreeSyms)  { $wave162ModuleBySym[$s] = 'mscoree' }

# Also scan kernel/src/windows.rs match arms for implemented COM / WinRT / NT symbols not yet in windows_exports.rs
foreach ($sym in ($winArmSymbols.Keys | Sort-Object)) {
    if (($comNames -contains $sym) -and -not $seenCom.ContainsKey($sym)) {
        $seenCom[$sym] = $true
        $winComApi.Add((New-ApiRecord `
            -Id "WIN_COM_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'ole32' -Symbol $sym `
            -SymbolType 'com_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($sym -cmatch '^Ro[A-Z]' -or $sym -cmatch '^Windows.*String') -and -not $seenWinrt.ContainsKey($sym)) {
        $seenWinrt[$sym] = $true
        $winWinrt.Add((New-ApiRecord `
            -Id "WINRT_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'combase' -Symbol $sym `
            -SymbolType 'winrt_api' -Priority 'P2' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($sym -cmatch '^Nt[A-Z]' -or $sym -eq 'RtlUnwindEx') -and -not $seenWin64Nt.ContainsKey($sym)) {
        $seenWin64Nt[$sym] = $true
        $win64Nt.Add((New-ApiRecord `
            -Id "WIN64_NT_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'ntdll' -Symbol $sym `
            -SymbolType 'nt_syscall' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($winmmSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_winmm_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'winmm' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($xinputSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_xinput1_4_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'xinput1_4' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($opengl32Syms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_opengl32_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'opengl32' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($shell32Syms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_shell32_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'shell32' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($comdlg32Syms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_comdlg32_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'comdlg32' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($bcryptSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_bcrypt_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'bcrypt' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($versionSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_version_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'version' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($dxgiSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_dxgi_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'dxgi' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($d3d11Syms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_d3d11_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'd3d11' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif ((($kernel32ApcIoSyms -contains $sym) -or ($kernel32Wave11Syms -contains $sym) -or ($kernel32Wave12Syms -contains $sym)) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_kernel32_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'kernel32' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($advapi32Wave12Syms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_advapi32_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'advapi32' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($shlwapiSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_shlwapi_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'shlwapi' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($iphlpapiSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_iphlpapi_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'iphlpapi' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($userenvSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_userenv_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'userenv' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($psapiSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_psapi_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'psapi' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($crypt32Syms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_crypt32_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'crypt32' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($dbghelpSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_dbghelp_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'dbghelp' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($secur32Syms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_secur32_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'secur32' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($dnsapiSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_dnsapi_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'dnsapi' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($dwmapiSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_dwmapi_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'dwmapi' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($uxthemeSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_uxtheme_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'uxtheme' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif (($kernel32Wave15VehSyms -contains $sym) -and -not $seenWin64Api.ContainsKey($sym) -and -not $seenWin64Nt.ContainsKey($sym)) {
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_kernel32_$sym" -Platform 'windows' -Architecture 'x86_64' -Module 'kernel32' -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    } elseif ($wave162ModuleBySym.ContainsKey($sym) -and -not $seenWin64Api.ContainsKey($sym)) {
        $w162Mod = $wave162ModuleBySym[$sym]
        $seenWin64Api[$sym] = $true
        $win64Api.Add((New-ApiRecord `
            -Id "WIN64_${w162Mod}_$sym" -Platform 'windows' -Architecture 'x86_64' -Module $w162Mod -Symbol $sym `
            -SymbolType 'win32_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows.rs') `
            -ImplementationSymbols @("windows::$sym")))
    }
}

# Scan core COM interface contracts honestly from windows.rs / windows_exports.rs
$winNonCommentText = (($winText -split "`r?`n") | Where-Object { $_ -notmatch '^\s*//' }) -join "`n"
foreach ($comContract in @('IUnknown', 'IClassFactory', 'IDispatch', 'IStream', 'IPersistFile', 'CoRegisterClassObject')) {
    if ($seenCom.ContainsKey($comContract)) { continue }
    $escapedCom = [regex]::Escape($comContract)
    $iidConst = "IID_$($comContract.ToUpperInvariant())"
    $isComImpl = ($winNonCommentText -match "\b$escapedCom\b") -or
                 ($winNonCommentText -match "\b${escapedCom}_[A-Za-z0-9_]+\b") -or
                 ($winNonCommentText -match "\b$([regex]::Escape($iidConst))\b")
    $comStatus = if ($isComImpl) { 'IMPLEMENTED_PARTIAL' } else { 'UNIMPLEMENTED' }
    $comImplSym = if ($isComImpl) { "windows::com::$comContract" } else { 'windows::com_unimplemented' }
    $winComApi.Add((New-ApiRecord `
        -Id "WIN_COM_CONTRACT_$comContract" -Platform 'windows' -Architecture 'x86_64' -Module 'ole32' -Symbol $comContract `
        -SymbolType 'com_api' -Priority 'P2' -Status $comStatus `
        -ImplementationFiles @('kernel/src/windows.rs') `
        -ImplementationSymbols @($comImplSym)))
}

# --- 2. Parse kernel/src/windows32.rs ---
$win32Text = Read-SourceText 'kernel/src/windows32.rs'
$apisMatch = [regex]::Match($win32Text, 'const\s+APIS\s*:\s*\[[^\]]+\]\s*=\s*\[([^\]]+)\]')
if (-not $apisMatch.Success) {
    throw 'Could not locate APIS table in kernel/src/windows32.rs'
}
$win32ApiMatches = [regex]::Matches($apisMatch.Groups[1].Value, '\(\s*"([^"]+)"\s*,\s*(\d+)\s*\)')

$win32Api = New-Object System.Collections.Generic.List[object]
$win32Nt = New-Object System.Collections.Generic.List[object]
$win32Win32k = New-Object System.Collections.Generic.List[object]
$winWow64 = New-Object System.Collections.Generic.List[object]
$win32ApisSet = @{}
$win32User32Fallback = @('MessageBoxA','MessageBoxW','RegisterClassExA','RegisterClassExW','CreateWindowExA','CreateWindowExW','ShowWindow','UpdateWindow','DestroyWindow','MoveWindow','SetWindowPos','DefWindowProcA','DefWindowProcW','GetMessageA','GetMessageW','PeekMessageA','PeekMessageW','TranslateMessage','DispatchMessageA','DispatchMessageW','PostQuitMessage','PostMessageA','PostMessageW','SendMessageA','SendMessageW','BeginPaint','EndPaint','GetDC','ReleaseDC','GetSystemMetrics','GetWindowRect','GetClientRect','InvalidateRect','DrawTextA','DrawTextW','GetDlgItem','SetDlgItemTextA','EndDialog')
$win32Gdi32Fallback = @('FillRect','TextOutA','TextOutW','CreateCompatibleDC','CreateCompatibleBitmap','SelectObject','BitBlt','DeleteDC','DeleteObject','CreateSolidBrush','SetTextColor','SetBkMode')

foreach ($m in $win32ApiMatches) {
    $sym = $m.Groups[1].Value
    $stackBytes = $m.Groups[2].Value
    $win32ApisSet[$sym] = $stackBytes
    if ($sym -like 'Rtl*' -or $sym -cmatch '^Nt[A-Z]') {
        $win32Nt.Add((New-ApiRecord `
            -Id "WIN32_NT_$sym" -Platform 'windows' -Architecture 'x86' -Module 'ntdll' -Symbol $sym `
            -SymbolType 'nt_syscall' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows32.rs') `
            -ImplementationSymbols @("windows32::APIS($sym/$stackBytes)")))
    } elseif ($win32kModuleBySym.ContainsKey($sym) -or ($win32User32Fallback -contains $sym) -or ($win32Gdi32Fallback -contains $sym)) {
        $w32kMod = if ($win32kModuleBySym.ContainsKey($sym)) { $win32kModuleBySym[$sym] } elseif ($win32Gdi32Fallback -contains $sym) { 'gdi32' } else { 'user32' }
        $win32Win32k.Add((New-ApiRecord `
            -Id "WIN32_W32K_$sym" -Platform 'windows' -Architecture 'x86' -Module $w32kMod -Symbol $sym `
            -SymbolType 'win32k_api' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows32.rs', 'kernel/src/win_user.rs') `
            -ImplementationSymbols @("windows32::APIS($sym/$stackBytes)")))
    } else {
        $mod32 = if ($comNames -contains $sym) {
            'ole32'
        } elseif ($bcryptSyms -contains $sym) {
            'bcrypt'
        } elseif ($versionSyms -contains $sym) {
            'version'
        } elseif ($dxgiSyms -contains $sym) {
            'dxgi'
        } elseif ($d3d11Syms -contains $sym) {
            'd3d11'
        } elseif ($winmmSyms -contains $sym) {
            'winmm'
        } elseif ($xinputSyms -contains $sym) {
            'xinput1_4'
        } elseif ($opengl32Syms -contains $sym) {
            'opengl32'
        } elseif ($shell32Syms -contains $sym) {
            'shell32'
        } elseif ($shlwapiSyms -contains $sym) {
            'shlwapi'
        } elseif ($advapi32Wave12Syms -contains $sym) {
            'advapi32'
        } elseif ($psapiSyms -contains $sym) {
            'psapi'
        } elseif ($iphlpapiSyms -contains $sym) {
            'iphlpapi'
        } elseif ($userenvSyms -contains $sym) {
            'userenv'
        } elseif ($crypt32Syms -contains $sym) {
            'crypt32'
        } elseif ($dbghelpSyms -contains $sym) {
            'dbghelp'
        } elseif ($secur32Syms -contains $sym) {
            'secur32'
        } elseif ($dnsapiSyms -contains $sym) {
            'dnsapi'
        } elseif ($dwmapiSyms -contains $sym) {
            'dwmapi'
        } elseif ($uxthemeSyms -contains $sym) {
            'uxtheme'
        } elseif ($comdlg32Syms -contains $sym) {
            'comdlg32'
        } elseif ($wave162ModuleBySym.ContainsKey($sym)) {
            $wave162ModuleBySym[$sym]
        } elseif ($winExportsBySym.ContainsKey($sym)) {
            $winExportsBySym[$sym]
        } else {
            'kernel32'
        }
        $symType32 = if ($mod32 -in @('msvcrt', 'ucrtbase')) { 'crt_api' } elseif ($mod32 -eq 'ole32') { 'com_api' } else { 'win32_api' }
        $id32 = if ($mod32 -eq 'kernel32') { "WIN32_K32_$sym" } else { "WIN32_${mod32}_$sym" }
        $win32Api.Add((New-ApiRecord `
            -Id $id32 -Platform 'windows' -Architecture 'x86' -Module $mod32 -Symbol $sym `
            -SymbolType $symType32 -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/windows32.rs') `
            -ImplementationSymbols @("windows32::APIS($sym/$stackBytes)")))
    }
}

# WOW64 / PE32 thunks from windows32.rs
$win32NonCommentText = (($win32Text -split "`r?`n") | Where-Object { $_ -notmatch '^\s*//' }) -join "`n"
$hasWow64Transition = $win32NonCommentText -match '\bWow64Transition(?:_32To64)?\b'
$wow64TransitionStatus = if ($hasWow64Transition) { 'IMPLEMENTED_PARTIAL' } else { 'UNIMPLEMENTED' }
$wow64TransitionFn = if ($hasWow64Transition) { 'windows32::Wow64Transition_32To64' } else { 'windows32::wow64_unimplemented' }
$hasCollidedSeh32 = ($win32NonCommentText -match '\bEH_COLLIDED_UNWIND\b') -or ($win32NonCommentText -match '\bEH_UNWINDING\b')
$collidedSehStatus = if ($hasCollidedSeh32) { 'IMPLEMENTED_PARTIAL' } else { 'UNIMPLEMENTED' }
$collidedSehFn = if ($hasCollidedSeh32) { 'windows32::SehCollidedUnwind' } else { 'windows32::seh_unimplemented' }
$wow64ThunkSpecs = @(
    @{ sym = 'IsWow64Process'; status = 'IMPLEMENTED_PARTIAL'; fn = 'windows32::APIS(IsWow64Process)' },
    @{ sym = 'USER_CS32_CompatDispatch'; status = 'IMPLEMENTED_PARTIAL'; fn = 'windows32::dispatch' },
    @{ sym = 'TEB32_ClientId_LastError'; status = 'IMPLEMENTED_PARTIAL'; fn = 'windows32::process_data' },
    @{ sym = 'PEB32_Ldr_ProcessParameters'; status = 'IMPLEMENTED_PARTIAL'; fn = 'windows32::process_data' },
    @{ sym = 'SEH32_RegistrationChain'; status = 'IMPLEMENTED_PARTIAL'; fn = 'windows32::SehPending' },
    @{ sym = 'SEH32_CollidedUnwind'; status = $collidedSehStatus; fn = $collidedSehFn },
    @{ sym = 'Wow64Transition_32To64'; status = $wow64TransitionStatus; fn = $wow64TransitionFn }
)
foreach ($wowApi in @('Wow64DisableWow64FsRedirection', 'Wow64RevertWow64FsRedirection', 'GetSystemWow64DirectoryA', 'GetSystemWow64DirectoryW', 'RtlUnwind', 'RaiseException', 'SetUnhandledExceptionFilter', 'AddVectoredExceptionHandler', 'RemoveVectoredExceptionHandler')) {
    if ($win32ApisSet.ContainsKey($wowApi)) {
        $wow64ThunkSpecs += @{ sym = $wowApi; status = 'IMPLEMENTED_PARTIAL'; fn = "windows32::APIS($wowApi/$($win32ApisSet[$wowApi]))" }
    }
}
foreach ($wowSym in $wow64ThunkSpecs) {
    $winWow64.Add((New-ApiRecord `
        -Id "WOW64_$($wowSym.sym)" -Platform 'windows' -Architecture 'wow64' -Module 'wow64' -Symbol $wowSym.sym `
        -SymbolType 'wow64_thunk' -Priority 'P1' -Status $wowSym.status `
        -ImplementationFiles @('kernel/src/windows32.rs', 'kernel/src/pure/pe.rs') `
        -ImplementationSymbols @($wowSym.fn)))
}

# --- 3. Remaining Windows64 NT Syscalls & WinRT contracts not yet in windows_exports.rs / windows.rs ---
$ntContracts = @(
    @{ sym = 'NtClose'; status = 'STUBBED'; fn = 'windows::CloseHandle' },
    @{ sym = 'NtAllocateVirtualMemory'; status = 'STUBBED'; fn = 'windows::VirtualAlloc' },
    @{ sym = 'NtFreeVirtualMemory'; status = 'STUBBED'; fn = 'windows::VirtualFree' },
    @{ sym = 'NtProtectVirtualMemory'; status = 'STUBBED'; fn = 'windows::VirtualProtect' },
    @{ sym = 'NtCreateFile'; status = 'STUBBED'; fn = 'windows::CreateFileW' },
    @{ sym = 'NtReadFile'; status = 'STUBBED'; fn = 'windows::ReadFile' },
    @{ sym = 'NtWriteFile'; status = 'STUBBED'; fn = 'windows::WriteFile' },
    @{ sym = 'NtCreateThreadEx'; status = 'STUBBED'; fn = 'windows::CreateThread' },
    @{ sym = 'NtTerminateProcess'; status = 'STUBBED'; fn = 'windows::ExitProcess' },
    @{ sym = 'NtWaitForSingleObject'; status = 'STUBBED'; fn = 'windows::WaitForSingleObject' },
    @{ sym = 'NtQuerySystemInformation'; status = 'UNIMPLEMENTED'; fn = 'windows::nt_unimplemented' },
    @{ sym = 'NtQueryInformationProcess'; status = 'UNIMPLEMENTED'; fn = 'windows::nt_unimplemented' },
    @{ sym = 'RtlAddVectoredExceptionHandler'; status = 'IMPLEMENTED_PARTIAL'; fn = 'windows::AddVectoredExceptionHandler' },
    @{ sym = 'RtlCaptureContext'; status = 'IMPLEMENTED_PARTIAL'; fn = 'windows::RtlCaptureContext' },
    @{ sym = 'RtlUnwindEx'; status = 'UNIMPLEMENTED'; fn = 'windows::nt_unimplemented' }
)
foreach ($nt in $ntContracts) {
    if ($seenWin64Nt.ContainsKey($nt.sym)) { continue }
    $win64Nt.Add((New-ApiRecord `
        -Id "WIN64_NT_$($nt.sym)" -Platform 'windows' -Architecture 'x86_64' -Module 'ntdll' -Symbol $nt.sym `
        -SymbolType 'nt_syscall' -Priority 'P1' -Status $nt.status `
        -ImplementationFiles @('kernel/src/windows.rs') `
        -ImplementationSymbols @($nt.fn)))
}

foreach ($rtSym in @('RoInitialize', 'RoUninitialize', 'RoGetActivationFactory', 'RoActivateInstance', 'WindowsCreateString', 'WindowsDeleteString', 'WindowsGetStringRawBuffer', 'WindowsGetStringLen')) {
    if ($seenWinrt.ContainsKey($rtSym)) { continue }
    $winWinrt.Add((New-ApiRecord `
        -Id "WINRT_$rtSym" -Platform 'windows' -Architecture 'x86_64' -Module 'combase' -Symbol $rtSym `
        -SymbolType 'winrt_api' -Priority 'P3' -Status 'UNIMPLEMENTED' `
        -ImplementationFiles @('kernel/src/windows.rs') `
        -ImplementationSymbols @('windows::winrt_unimplemented')))
}

# --- 4. Windows Driver API & IOMMU/Driver-Host (drv_wdm.rs, iommu.rs) ---
$wdmText = Read-SourceText 'kernel/src/pure/drv_wdm.rs'
$winDrvApi = New-Object System.Collections.Generic.List[object]
$wdmFns = [regex]::Matches($wdmText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')
foreach ($m in $wdmFns) {
    $fn = $m.Groups[1].Value
    $winDrvApi.Add((New-ApiRecord `
        -Id "WIN_DRV_WDM_$fn" -Platform 'windows' -Architecture 'x86_64' -Module 'ntoskrnl_wdm' -Symbol $fn `
        -SymbolType 'driver_contract' -Priority 'P2' -Status 'PROTOTYPE_ONLY' `
        -ImplementationFiles @('kernel/src/pure/drv_wdm.rs') `
        -ImplementationSymbols @("drv_wdm::$fn")))
}
$iommuText = Read-SourceText 'kernel/src/pure/iommu.rs'
$iommuFns = [regex]::Matches($iommuText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')
foreach ($m in $iommuFns) {
    $fn = $m.Groups[1].Value
    $winDrvApi.Add((New-ApiRecord `
        -Id "WIN_DRV_IOMMU_$fn" -Platform 'windows' -Architecture 'x86_64' -Module 'iommu' -Symbol $fn `
        -SymbolType 'driver_contract' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/pure/iommu.rs') `
        -ImplementationSymbols @("iommu::$fn")))
}

# --- 5. DirectX / Graphics / Vulkan ICD API (dx_compat.rs, gpu_compute.rs, vulkan_icd.rs) ---
$dxText = Read-SourceText 'kernel/src/pure/dx_compat.rs'
$dxApi = New-Object System.Collections.Generic.List[object]
$dxContracts = [regex]::Matches($dxText, 'api:\s*GraphicsApi::([A-Za-z0-9_]+),\s*target_backend:\s*GraphicsBackend::([A-Za-z0-9_]+),\s*state:\s*ApiSupportState::([A-Za-z0-9_]+)')
foreach ($m in $dxContracts) {
    $apiName = $m.Groups[1].Value
    $state = $m.Groups[3].Value
    $status = switch ($state) {
        'Supported'       { 'IMPLEMENTED_PARTIAL' }
        'PrototypeOnly'   { 'PROTOTYPE_ONLY' }
        'BlockedOnDriver' { 'BLOCKED_EXTERNAL' }
        default           { 'UNIMPLEMENTED' }
    }
    $dxApi.Add((New-ApiRecord `
        -Id "DX_$apiName" -Platform 'directx' -Architecture 'x86_64' -Module 'dx_compat' -Symbol $apiName `
        -SymbolType 'directx_contract' -Priority 'P1' -Status $status `
        -ImplementationFiles @('kernel/src/pure/dx_compat.rs') `
        -ImplementationSymbols @("dx_compat::GraphicsApi::$apiName")))
}
$gpuText = Read-SourceText 'kernel/src/pure/gpu_compute.rs'
$gpuFns = [regex]::Matches($gpuText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')
foreach ($m in $gpuFns) {
    $fn = $m.Groups[1].Value
    $dxApi.Add((New-ApiRecord `
        -Id "DX_GPU_$fn" -Platform 'directx' -Architecture 'x86_64' -Module 'gpu_compute' -Symbol $fn `
        -SymbolType 'directx_contract' -Priority 'P2' -Status 'PROTOTYPE_ONLY' `
        -ImplementationFiles @('kernel/src/pure/gpu_compute.rs') `
        -ImplementationSymbols @("gpu_compute::$fn")))
}
$vkText = Read-SourceText 'kernel/src/pure/vulkan_icd.rs'
$vkFns = [regex]::Matches($vkText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')
foreach ($m in $vkFns) {
    $fn = $m.Groups[1].Value
    $dxApi.Add((New-ApiRecord `
        -Id "DX_VK_$fn" -Platform 'directx' -Architecture 'x86_64' -Module 'vulkan_icd' -Symbol $fn `
        -SymbolType 'directx_contract' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/pure/vulkan_icd.rs') `
        -ImplementationSymbols @("vulkan_icd::$fn")))
}

# --- 6. .NET / CLR API (dotnet_compat.rs, clr_runtime.rs) ---
$dotnetText = Read-SourceText 'kernel/src/pure/dotnet_compat.rs'
$dotnetApi = New-Object System.Collections.Generic.List[object]
$dotnetFns = [regex]::Matches($dotnetText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')
foreach ($m in $dotnetFns) {
    $fn = $m.Groups[1].Value
    $dotnetApi.Add((New-ApiRecord `
        -Id "DOTNET_CONTRACT_$fn" -Platform 'dotnet' -Architecture 'arch_independent' -Module 'dotnet_compat' -Symbol $fn `
        -SymbolType 'dotnet_contract' -Priority 'P1' -Status 'PROTOTYPE_ONLY' `
        -ImplementationFiles @('kernel/src/pure/dotnet_compat.rs') `
        -ImplementationSymbols @("dotnet_compat::$fn")))
}
$clrText = Read-SourceText 'kernel/src/pure/clr_runtime.rs'
$clrFns = [regex]::Matches($clrText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')
foreach ($m in $clrFns) {
    $fn = $m.Groups[1].Value
    $dotnetApi.Add((New-ApiRecord `
        -Id "DOTNET_CLR_$fn" -Platform 'dotnet' -Architecture 'x86_64' -Module 'clr_runtime' -Symbol $fn `
        -SymbolType 'dotnet_contract' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/pure/clr_runtime.rs') `
        -ImplementationSymbols @("clr_runtime::$fn")))
}
foreach ($palSym in @('CoreCLR_PAL_Init', 'PAL_VirtualAlloc', 'PAL_CreateThread')) {
    $dotnetApi.Add((New-ApiRecord `
        -Id "DOTNET_PAL_$palSym" -Platform 'dotnet' -Architecture 'x86_64' -Module 'coreclr_pal' -Symbol $palSym `
        -SymbolType 'dotnet_contract' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/pure/clr_runtime.rs') `
        -ImplementationSymbols @("clr_runtime::$palSym")))
}
foreach ($palSym in @('PAL_InitializeCoreCLR', 'PInvoke_MarshalDispatch')) {
    $dotnetApi.Add((New-ApiRecord `
        -Id "DOTNET_PAL_$palSym" -Platform 'dotnet' -Architecture 'x86_64' -Module 'coreclr_pal' -Symbol $palSym `
        -SymbolType 'dotnet_contract' -Priority 'P1' -Status 'BLOCKED_EXTERNAL' `
        -ImplementationFiles @('kernel/src/pure/dotnet_compat.rs') `
        -ImplementationSymbols @('dotnet_compat::pal_contracts')))
}

# --- 7. Linux Syscalls (kernel/src/linux.rs, kernel/src/linux_net.rs) ---
$linuxLines = Read-SourceLines 'kernel/src/linux.rs'
$linuxNetLines = Read-SourceLines 'kernel/src/linux_net.rs'

# Locate dispatch32 and dispatch64 ranges
$d32Start = -1; $d32End = -1; $d64Start = -1; $d64End = -1
for ($i = 0; $i -lt $linuxLines.Count; $i++) {
    $ln = $linuxLines[$i]
    if ($d32Start -lt 0 -and $ln -match '^\s*fn\s+dispatch32\s*\(') { $d32Start = $i }
    elseif ($d32Start -ge 0 -and $d32End -lt 0 -and $ln -match '^\s*const\s+DEFAULT_ENV|^\s*fn\s+build\s*\(') { $d32End = $i }
    if ($d64Start -lt 0 -and $ln -match '^\s*fn\s+dispatch64\s*\(') { $d64Start = $i }
    elseif ($d64Start -ge 0 -and $d64End -lt 0 -and $ln -match '^\s*fn\s+epoll_of\s*\(') { $d64End = $i }
}
if ($d32Start -lt 0 -or $d32End -lt 0 -or $d64Start -lt 0 -or $d64End -lt 0) {
    throw "Failed to locate dispatch32/dispatch64 bounds in kernel/src/linux.rs"
}

$linux32NamedSyscalls = @{
    '77'  = 'getrusage'
    '125' = 'mprotect'
    '143' = 'flock'
    '172' = 'prctl'
    '180' = 'pread64'
    '181' = 'pwrite64'
    '224' = 'gettid'
    '226' = 'setxattr'
    '227' = 'lsetxattr'
    '228' = 'fsetxattr'
    '229' = 'getxattr'
    '230' = 'lgetxattr'
    '231' = 'fgetxattr'
    '232' = 'listxattr'
    '233' = 'llistxattr'
    '234' = 'flistxattr'
    '235' = 'removexattr'
    '236' = 'lremovexattr'
    '237' = 'fremovexattr'
    '238' = 'tkill'
    '241' = 'sched_setaffinity'
    '242' = 'sched_getaffinity'
    '250' = 'fadvise64'
    '258' = 'set_tid_address'
    '270' = 'tgkill'
    '311' = 'set_robust_list'
    '312' = 'get_robust_list'
    '313' = 'splice'
    '324' = 'fallocate'
    '337' = 'recvmmsg'
    '340' = 'prlimit64'
    '345' = 'sendmmsg'
    '354' = 'seccomp'
    '356' = 'memfd_create'
    '377' = 'copy_file_range'
    '383' = 'statx'
    '386' = 'rseq'
    '403' = 'clock_gettime64'
    '407' = 'clock_nanosleep_time64'
    '413' = 'pselect6_time64'
    '414' = 'ppoll_time64'
    '422' = 'futex_time64'
    '424' = 'pidfd_send_signal'
    '434' = 'pidfd_open'
    '435' = 'clone3'
    '436' = 'close_range'
    '437' = 'openat2'
    '439' = 'faccessat2'
}
$linux64NamedSyscalls = @{
    '10'  = 'mprotect'
    '17'  = 'pread64'
    '18'  = 'pwrite64'
    '73'  = 'flock'
    '98'  = 'getrusage'
    '157' = 'prctl'
    '158' = 'arch_prctl'
    '186' = 'gettid'
    '188' = 'setxattr'
    '189' = 'lsetxattr'
    '190' = 'fsetxattr'
    '191' = 'getxattr'
    '192' = 'lgetxattr'
    '193' = 'fgetxattr'
    '194' = 'listxattr'
    '195' = 'llistxattr'
    '196' = 'flistxattr'
    '197' = 'removexattr'
    '198' = 'lremovexattr'
    '199' = 'fremovexattr'
    '200' = 'tkill'
    '203' = 'sched_setaffinity'
    '204' = 'sched_getaffinity'
    '218' = 'set_tid_address'
    '221' = 'fadvise64'
    '234' = 'tgkill'
    '273' = 'set_robust_list'
    '274' = 'get_robust_list'
    '275' = 'splice'
    '285' = 'fallocate'
    '299' = 'recvmmsg'
    '302' = 'prlimit64'
    '307' = 'sendmmsg'
    '317' = 'seccomp'
    '319' = 'memfd_create'
    '326' = 'copy_file_range'
    '332' = 'statx'
    '334' = 'rseq'
    '424' = 'pidfd_send_signal'
    '434' = 'pidfd_open'
    '435' = 'clone3'
    '436' = 'close_range'
    '437' = 'openat2'
    '439' = 'faccessat2'
}

foreach ($k in $i386ManifestByNum.Keys) {
    $linux32NamedSyscalls[$k] = $i386ManifestByNum[$k]
}
foreach ($k in $x64ManifestByNum.Keys) {
    $linux64NamedSyscalls[$k] = $x64ManifestByNum[$k]
}

$linuxText = Read-SourceText 'kernel/src/linux.rs'
$linux32 = New-Object System.Collections.Generic.List[object]
$seen32 = @{}

$i386TransMatch = [regex]::Match($linuxText, 'fn\s+translate_i386_syscall\s*\([^)]*\)\s*->\s*Option<u64>\s*\{(?<body>[\s\S]*?)^\}', [System.Text.RegularExpressions.RegexOptions]::Multiline)
if ($i386TransMatch.Success) {
    $i386Body = $i386TransMatch.Groups['body'].Value
    foreach ($ln in ($i386Body -split "`r?`n")) {
        $cleanLn = ($ln -replace '//.*$', '')
        foreach ($rm in [regex]::Matches($cleanLn, '(\d+)\.\.=(\d+)\s*=>\s*\(\s*nr\s*-\s*(\d+)\s*\)')) {
            $s = [int]$rm.Groups[1].Value; $e = [int]$rm.Groups[2].Value; $off = [int]$rm.Groups[3].Value
            for ($k = $s; $k -le $e; $k++) {
                $nr32 = [string]$k; $nr64 = [string]($k - $off)
                if (-not $seen32.ContainsKey($nr32)) {
                    $seen32[$nr32] = $true
                    $sym32 = if ($linux32NamedSyscalls.ContainsKey($nr32)) { $linux32NamedSyscalls[$nr32] } else { "sys32_$nr32" }
                    $id32 = if ($linux32NamedSyscalls.ContainsKey($nr32)) { "LINUX32_SYS_${nr32}_$sym32" } else { "LINUX32_SYS_$nr32" }
                    $linux32.Add((New-ApiRecord `
                        -Id $id32 -Platform 'linux' -Architecture 'x86' -Module 'linux_i386' -Symbol $sym32 `
                        -SymbolType 'linux_syscall' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
                        -ImplementationFiles @('kernel/src/linux.rs') `
                        -ImplementationSymbols @("linux::translate_i386_syscall($nr32->x64:$nr64)")))
                }
            }
        }
        $cleanNoRange = [regex]::Replace($cleanLn, '\d+\.\.=\d+\s*=>\s*[^,]+,?', '')
        foreach ($p in [regex]::Matches($cleanNoRange, '(\d+)\s*=>\s*(\d+)')) {
            $nr32 = $p.Groups[1].Value; $nr64 = $p.Groups[2].Value
            if (-not $seen32.ContainsKey($nr32)) {
                $seen32[$nr32] = $true
                $sym32 = if ($linux32NamedSyscalls.ContainsKey($nr32)) { $linux32NamedSyscalls[$nr32] } else { "sys32_$nr32" }
                $id32 = if ($linux32NamedSyscalls.ContainsKey($nr32)) { "LINUX32_SYS_${nr32}_$sym32" } else { "LINUX32_SYS_$nr32" }
                $linux32.Add((New-ApiRecord `
                    -Id $id32 -Platform 'linux' -Architecture 'x86' -Module 'linux_i386' -Symbol $sym32 `
                    -SymbolType 'linux_syscall' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
                    -ImplementationFiles @('kernel/src/linux.rs') `
                    -ImplementationSymbols @("linux::translate_i386_syscall($nr32->x64:$nr64)")))
            }
        }
    }
}

for ($i = $d32Start; $i -lt $d32End; $i++) {
    $ln = $linuxLines[$i]
    if ($ln -match '^\s*(\d+(?:\s*\|\s*\d+)*)\s*=>\s*\{(?:\s*//\s*(.+))?$') {
        $nums32 = $Matches[1] -split '\|' | ForEach-Object { $_.Trim() }
        $commentDesc = if ($Matches[2]) { ($Matches[2].Trim() -split '[\s(]')[0] } else { $null }
        foreach ($nr32 in $nums32) {
            if (-not $seen32.ContainsKey($nr32)) {
                $seen32[$nr32] = $true
                $sym32 = if ($linux32NamedSyscalls.ContainsKey($nr32)) { $linux32NamedSyscalls[$nr32] } elseif ($commentDesc) { $commentDesc } else { "sys32_$nr32" }
                $id32 = "LINUX32_SYS_${nr32}_$sym32"
                $linux32.Add((New-ApiRecord `
                    -Id $id32 -Platform 'linux' -Architecture 'x86' -Module 'linux_i386' -Symbol $sym32 `
                    -SymbolType 'linux_syscall' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
                    -ImplementationFiles @('kernel/src/linux.rs') `
                    -ImplementationSymbols @("linux::dispatch32($nr32)")))
            }
        }
    }
}

$linux64 = New-Object System.Collections.Generic.List[object]
$seen64 = @{}
$depth64 = 0
for ($i = $d64Start; $i -lt $d64End; $i++) {
    $ln = ($linuxLines[$i] -replace '//.*$', '')
    if ($depth64 -eq 2) {
        foreach ($m in [regex]::Matches($ln, '(?:^|[,{])\s*(\d+(?:\.\.=\d+)?(?:\s*\|\s*\d+(?:\.\.=\d+)?)*)\s*=>')) {
            $parts = $m.Groups[1].Value -split '\|' | ForEach-Object { $_.Trim() }
            $nums = @()
            foreach ($part in $parts) {
                if ($part -match '^(\d+)\.\.=(\d+)$') {
                    $startNr = [int]$Matches[1]; $endNr = [int]$Matches[2]
                    for ($k = $startNr; $k -le $endNr; $k++) { $nums += [string]$k }
                } else { $nums += $part }
            }
            foreach ($nr in $nums) {
                if (-not $seen64.ContainsKey($nr)) {
                    $seen64[$nr] = $true
                    $id64 = if ($linux64NamedSyscalls.ContainsKey($nr)) { "LINUX64_SYS_${nr}_$($linux64NamedSyscalls[$nr])" } else { "LINUX64_SYS_$nr" }
                    $sym64 = if ($linux64NamedSyscalls.ContainsKey($nr)) { $linux64NamedSyscalls[$nr] } else { "syscall_$nr" }
                    $impl64 = if ($linux64NamedSyscalls.ContainsKey($nr)) { "linux::dispatch64(${nr}:$($linux64NamedSyscalls[$nr]))" } else { "linux::dispatch64($nr)" }
                    $linux64.Add((New-ApiRecord `
                        -Id $id64 -Platform 'linux' -Architecture 'x86_64' -Module 'linux_x86_64' -Symbol $sym64 `
                        -SymbolType 'linux_syscall' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
                        -ImplementationFiles @('kernel/src/linux.rs') `
                        -ImplementationSymbols @($impl64)))
                }
            }
        }
    }
    foreach ($ch in $ln.ToCharArray()) {
        if ($ch -eq '{') { $depth64++ }
        elseif ($ch -eq '}') { $depth64-- }
    }
}
foreach ($ln in $linuxNetLines) {
    if ($ln -match '^\s*(\d+(?:\.\.=\d+)?(?:\s*\|\s*\d+(?:\.\.=\d+)?)*)\s*=>') {
        $parts = $Matches[1] -split '\|' | ForEach-Object { $_.Trim() }
        $nums = @()
        foreach ($part in $parts) {
            if ($part -match '^(\d+)\.\.=(\d+)$') {
                $startNr = [int]$Matches[1]
                $endNr = [int]$Matches[2]
                for ($k = $startNr; $k -le $endNr; $k++) { $nums += [string]$k }
            } else {
                $nums += $part
            }
        }
        foreach ($nr in $nums) {
            if (-not $seen64.ContainsKey($nr)) {
                $seen64[$nr] = $true
                $id64 = if ($linux64NamedSyscalls.ContainsKey($nr)) { "LINUX64_NET_SYS_${nr}_$($linux64NamedSyscalls[$nr])" } else { "LINUX64_NET_SYS_$nr" }
                $sym64 = if ($linux64NamedSyscalls.ContainsKey($nr)) { $linux64NamedSyscalls[$nr] } else { "syscall_$nr" }
                $impl64 = if ($linux64NamedSyscalls.ContainsKey($nr)) { "linux_net::dispatch(${nr}:$($linux64NamedSyscalls[$nr]))" } else { "linux_net::dispatch($nr)" }
                $linux64.Add((New-ApiRecord `
                    -Id $id64 -Platform 'linux' -Architecture 'x86_64' -Module 'linux_net' -Symbol $sym64 `
                    -SymbolType 'linux_syscall' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
                    -ImplementationFiles @('kernel/src/linux_net.rs') `
                    -ImplementationSymbols @($impl64)))
            }
        }
    }
}

# Linux x32 syscalls (scanned from translate_x32_syscall + linux-x32-syscalls.json manifest)
$linuxX32 = New-Object System.Collections.Generic.List[object]
$seenX32Sym = @{}
$x32Match = [regex]::Match($linuxText, 'fn\s+translate_x32_syscall\s*\([^)]*\)\s*->\s*Option<u64>\s*\{(?<body>[\s\S]*?)^\}', [System.Text.RegularExpressions.RegexOptions]::Multiline)
if (-not $x32Match.Success) {
    throw 'Could not locate translate_x32_syscall in kernel/src/linux.rs'
}
$x32Body = $x32Match.Groups['body'].Value
$hasX32Passthrough = ($x32Body -match 'if\s+raw\s*<\s*512\s*\{\s*return\s+Some\(raw\)')
if ($hasX32Passthrough) {
    $linuxX32.Add((New-ApiRecord `
        -Id 'LINUXX32_PASSTHROUGH_LT512' -Platform 'linux' -Architecture 'x32' -Module 'linux_x32' -Symbol 'x32_passthrough_lt512' `
        -SymbolType 'linux_syscall' -Priority 'P2' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/linux.rs') `
        -ImplementationSymbols @('linux::translate_x32_syscall(raw<512->x64:raw)')))
}
$x32ArmMatches = [regex]::Matches($x32Body, '(\d+)\s*=>\s*(\d+)\s*,?\s*//\s*([A-Za-z0-9_]+)')
foreach ($m in $x32ArmMatches) {
    $nr32 = $m.Groups[1].Value
    $nr64 = $m.Groups[2].Value
    $symName = $m.Groups[3].Value
    $seenX32Sym[$symName] = $true
    $linuxX32.Add((New-ApiRecord `
        -Id "LINUXX32_SYS_${nr32}_$symName" -Platform 'linux' -Architecture 'x32' -Module 'linux_x32' -Symbol "x32_$symName" `
        -SymbolType 'linux_syscall' -Priority 'P2' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/linux.rs') `
        -ImplementationSymbols @("linux::translate_x32_syscall($nr32->x64:$nr64)")))
}
if ($hasX32Passthrough) {
    foreach ($x32Name in ($x32ManifestByName.Keys | Sort-Object)) {
        if ($seenX32Sym.ContainsKey($x32Name)) { continue }
        if ($x64ManifestByName.ContainsKey($x32Name)) {
            $x64Num = $x64ManifestByName[$x32Name]
            if ([int]$x64Num -lt 512 -and $seen64.ContainsKey($x64Num)) {
                $seenX32Sym[$x32Name] = $true
                $linuxX32.Add((New-ApiRecord `
                    -Id "LINUXX32_PASS_${x64Num}_$x32Name" -Platform 'linux' -Architecture 'x32' -Module 'linux_x32' -Symbol "x32_$x32Name" `
                    -SymbolType 'linux_syscall' -Priority 'P2' -Status 'IMPLEMENTED_PARTIAL' `
                    -ImplementationFiles @('kernel/src/linux.rs') `
                    -ImplementationSymbols @("linux::translate_x32_syscall(raw=$x64Num->x64:$x64Num)")))
            }
        }
    }
}
if ($x32Body -match '_\s*=>\s*return\s+None') {
    $linuxX32.Add((New-ApiRecord `
        -Id 'LINUXX32_UNMAPPED_FALLBACK' -Platform 'linux' -Architecture 'x32' -Module 'linux_x32' -Symbol 'x32_unmapped_enosys' `
        -SymbolType 'linux_syscall' -Priority 'P3' -Status 'UNIMPLEMENTED' `
        -ImplementationFiles @('kernel/src/linux.rs') `
        -ImplementationSymbols @('linux::translate_x32_syscall(_=>None)')))
}

# --- 8. Linux IOCTL API (linux_tty.rs, linux.rs) ---
$ttyText = Read-SourceText 'kernel/src/linux_tty.rs'
$linuxIoctl = New-Object System.Collections.Generic.List[object]
$ttyIoctlMatches = [regex]::Matches($ttyText, '(0x[0-9a-fA-F]+(?:\s*\|\s*0x[0-9a-fA-F]+)?)\s*(?:if\s+[^=]+)?=>[^\n]*//\s*([^\r\n]+)')
foreach ($m in $ttyIoctlMatches) {
    $code = $m.Groups[1].Value.Trim()
    $name = $m.Groups[2].Value.Trim()
    $idPart = ($name -replace '[^A-Za-z0-9]+', '_').Trim('_')
    $linuxIoctl.Add((New-ApiRecord `
        -Id "LINUX_IOCTL_$idPart" -Platform 'linux' -Architecture 'x86_64' -Module 'linux_tty' -Symbol $name `
        -SymbolType 'linux_ioctl' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/linux_tty.rs') `
        -ImplementationSymbols @("linux_tty::tty_ioctl($code)")))
}
$drmMatches = [regex]::Matches($linuxText, 'const\s+(DRM_IOCTL_[A-Z0-9_]+)\s*:\s*u64\s*=\s*(0x[0-9a-fA-F_]+)')
foreach ($drmMatch in $drmMatches) {
    $drmName = $drmMatch.Groups[1].Value
    $drmCode = $drmMatch.Groups[2].Value
    $isHandled = $linuxText -match ("$drmName\s*=>")
    $drmStatus = if ($isHandled) { 'IMPLEMENTED_PARTIAL' } else { 'STUBBED' }
    $linuxIoctl.Add((New-ApiRecord `
        -Id "LINUX_IOCTL_$drmName" -Platform 'linux' -Architecture 'x86_64' -Module 'drm' -Symbol $drmName `
        -SymbolType 'linux_ioctl' -Priority 'P1' -Status $drmStatus `
        -ImplementationFiles @('kernel/src/linux.rs') `
        -ImplementationSymbols @("linux::DrmCard::ioctl($drmName=$drmCode)")))
}
$seenDspIoctl = @{}
$dspConstMatches = [regex]::Matches($linuxText, 'const\s+(SNDCTL_DSP_[A-Z0-9_]+)\s*:\s*(?:u64|u32|usize)\s*=\s*(0x[0-9a-fA-F_]+)')
foreach ($dspMatch in $dspConstMatches) {
    $dspName = $dspMatch.Groups[1].Value
    $dspCode = $dspMatch.Groups[2].Value
    $seenDspIoctl[$dspName] = $true
    $isHandled = $linuxText -match ("$dspName\s*=>")
    $dspStatus = if ($isHandled) { 'IMPLEMENTED_PARTIAL' } else { 'STUBBED' }
    $linuxIoctl.Add((New-ApiRecord `
        -Id "LINUX_IOCTL_$dspName" -Platform 'linux' -Architecture 'x86_64' -Module 'oss_dsp' -Symbol $dspName `
        -SymbolType 'linux_ioctl' -Priority 'P1' -Status $dspStatus `
        -ImplementationFiles @('kernel/src/linux.rs') `
        -ImplementationSymbols @("linux::AudioDev::ioctl($dspName=$dspCode)")))
}
$dspArmMatches = [regex]::Matches($linuxText, '(0x[0-9a-fA-F_]+)\s*(?:if\s+[^=]+)?=>[^\n]*//[^\r\n]*(SNDCTL_DSP_[A-Z0-9_]+)')
foreach ($dspArm in $dspArmMatches) {
    $dspCode = $dspArm.Groups[1].Value.Trim()
    $dspName = $dspArm.Groups[2].Value.Trim()
    if ($seenDspIoctl.ContainsKey($dspName)) { continue }
    $seenDspIoctl[$dspName] = $true
    $linuxIoctl.Add((New-ApiRecord `
        -Id "LINUX_IOCTL_$dspName" -Platform 'linux' -Architecture 'x86_64' -Module 'oss_dsp' -Symbol $dspName `
        -SymbolType 'linux_ioctl' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/linux.rs') `
        -ImplementationSymbols @("linux::AudioDev::ioctl($dspName=$dspCode)")))
}

# --- 9. Linux Driver KPI & Built-in Hardware Drivers (drv_linux_kpi.rs, hw_drivers.rs) ---
$kpiText = Read-SourceText 'kernel/src/pure/drv_linux_kpi.rs'
$linuxDrv = New-Object System.Collections.Generic.List[object]
$kpiFns = [regex]::Matches($kpiText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')
foreach ($m in $kpiFns) {
    $fn = $m.Groups[1].Value
    $linuxDrv.Add((New-ApiRecord `
        -Id "LINUX_KPI_$fn" -Platform 'linux' -Architecture 'x86_64' -Module 'drv_linux_kpi' -Symbol $fn `
        -SymbolType 'linux_kpi' -Priority 'P2' -Status 'PROTOTYPE_ONLY' `
        -ImplementationFiles @('kernel/src/pure/drv_linux_kpi.rs') `
        -ImplementationSymbols @("drv_linux_kpi::$fn")))
}
$hwDrvText = Read-SourceText 'kernel/src/pure/hw_drivers.rs'
$hwDrvFns = [regex]::Matches($hwDrvText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')
foreach ($m in $hwDrvFns) {
    $fn = $m.Groups[1].Value
    $linuxDrv.Add((New-ApiRecord `
        -Id "LINUX_HWDRV_$fn" -Platform 'linux' -Architecture 'x86_64' -Module 'hw_drivers' -Symbol $fn `
        -SymbolType 'linux_kpi' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/pure/hw_drivers.rs') `
        -ImplementationSymbols @("hw_drivers::$fn")))
}

# --- 10. Linux glibc / ELF ABI (linux_abi.rs, elf32.rs) ---
$abiText = Read-SourceText 'kernel/src/pure/linux_abi.rs'
$elf32Text = Read-SourceText 'kernel/src/pure/elf32.rs'
$linuxGlibc = New-Object System.Collections.Generic.List[object]
foreach ($m in [regex]::Matches($abiText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')) {
    $fn = $m.Groups[1].Value
    $linuxGlibc.Add((New-ApiRecord `
        -Id "LINUX_ABI64_$fn" -Platform 'linux' -Architecture 'x86_64' -Module 'linux_abi' -Symbol $fn `
        -SymbolType 'glibc_api' -Priority 'P0' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/pure/linux_abi.rs') `
        -ImplementationSymbols @("linux_abi::$fn")))
}
foreach ($m in [regex]::Matches($elf32Text, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')) {
    $fn = $m.Groups[1].Value
    $linuxGlibc.Add((New-ApiRecord `
        -Id "LINUX_ABI32_$fn" -Platform 'linux' -Architecture 'x86' -Module 'elf32' -Symbol $fn `
        -SymbolType 'glibc_api' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/pure/elf32.rs') `
        -ImplementationSymbols @("elf32::$fn")))
}

# --- 11. Linux Userspace Contracts (linux_proc.rs, wayland.rs, debpkg.rs) ---
$procText = Read-SourceText 'kernel/src/linux_proc.rs'
$linuxUser = New-Object System.Collections.Generic.List[object]
foreach ($procEntry in @('/proc/self', '/proc/thread-self', '/proc/cpuinfo', '/proc/meminfo', '/proc/uptime', '/proc/loadavg', '/proc/version', '/proc/stat', '/proc/mounts')) {
    if ($procText -match [regex]::Escape($procEntry.Replace('/proc/', '')) -or $procText -match [regex]::Escape($procEntry)) {
        $idPart = ($procEntry -replace '[^A-Za-z0-9]+', '_').Trim('_')
        $linuxUser.Add((New-ApiRecord `
            -Id "LINUX_PROC_$idPart" -Platform 'linux' -Architecture 'x86_64' -Module 'linux_proc' -Symbol $procEntry `
            -SymbolType 'userspace_contract' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/linux_proc.rs') `
            -ImplementationSymbols @("linux_proc::$procEntry")))
    }
}
foreach ($devNode in @('/dev/dsp', '/dev/snd/pcmC0D0p')) {
    if ($linuxText -match [regex]::Escape($devNode)) {
        $idPart = ($devNode -replace '[^A-Za-z0-9]+', '_').Trim('_')
        $linuxUser.Add((New-ApiRecord `
            -Id "LINUX_DEV_$idPart" -Platform 'linux' -Architecture 'x86_64' -Module 'linux_audio' -Symbol $devNode `
            -SymbolType 'userspace_contract' -Priority 'P1' -Status 'IMPLEMENTED_PARTIAL' `
            -ImplementationFiles @('kernel/src/linux.rs') `
            -ImplementationSymbols @("linux::AudioDev($devNode)")))
    }
}
$waylandText = Read-SourceText 'kernel/src/pure/wayland.rs'
foreach ($m in [regex]::Matches($waylandText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')) {
    $fn = $m.Groups[1].Value
    $linuxUser.Add((New-ApiRecord `
        -Id "LINUX_WAYLAND_$fn" -Platform 'linux' -Architecture 'x86_64' -Module 'wayland' -Symbol $fn `
        -SymbolType 'userspace_contract' -Priority 'P2' -Status 'PROTOTYPE_ONLY' `
        -ImplementationFiles @('kernel/src/pure/wayland.rs') `
        -ImplementationSymbols @("wayland::$fn")))
}
$debText = Read-SourceText 'kernel/src/pure/debpkg.rs'
foreach ($m in [regex]::Matches($debText, 'pub\s+fn\s+([a-zA-Z0-9_]+)\s*\(')) {
    $fn = $m.Groups[1].Value
    $linuxUser.Add((New-ApiRecord `
        -Id "LINUX_DEBPKG_$fn" -Platform 'linux' -Architecture 'arch_independent' -Module 'debpkg' -Symbol $fn `
        -SymbolType 'userspace_contract' -Priority 'P2' -Status 'IMPLEMENTED_PARTIAL' `
        -ImplementationFiles @('kernel/src/pure/debpkg.rs') `
        -ImplementationSymbols @("debpkg::$fn")))
}

# --- Write all 19 inventory JSON files ---
$outputs = [ordered]@{
    'windows32-api.json'         = $win32Api
    'windows64-api.json'         = $win64Api
    'windows32-nt-syscalls.json' = $win32Nt
    'windows64-nt-syscalls.json' = $win64Nt
    'windows32-win32k.json'      = $win32Win32k
    'windows64-win32k.json'      = $win64Win32k
    'windows-driver-api.json'    = $winDrvApi
    'windows-com-api.json'       = $winComApi
    'windows-winrt-api.json'     = $winWinrt
    'windows-wow64-api.json'     = $winWow64
    'directx-api.json'           = $dxApi
    'dotnet-api.json'            = $dotnetApi
    'linux32-syscalls.json'      = $linux32
    'linux64-syscalls.json'      = $linux64
    'linux-x32-syscalls.json'    = $linuxX32
    'linux-ioctl-api.json'       = $linuxIoctl
    'linux-driver-api.json'      = $linuxDrv
    'linux-glibc-api.json'       = $linuxGlibc
    'linux-userspace-api.json'   = $linuxUser
}

$total = 0
foreach ($kv in $outputs.GetEnumerator()) {
    $cnt = Write-InventoryFile -FileName $kv.Key -Records $kv.Value
    $total += $cnt
    Write-Output ("{0,-28} : {1,4} records" -f $kv.Key, $cnt)
}
Write-Output ("TOTAL INVENTORY RECORDS      : {0,4}" -f $total)
exit 0
