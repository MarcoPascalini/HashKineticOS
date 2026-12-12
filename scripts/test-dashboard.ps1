# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# HKOS Test Dashboard (M1-T1..T4). Opens a local page that runs the test plan step by step,
# streams live output, saves per-step logs, and launches/closes an interactive QEMU preview.
# Usage: pwsh -File scripts/test-dashboard.ps1 [-Port 8765] [-Plan scripts/dashboard/plan.json] [-AutoStart]
param(
    [int]$Port = 8765,
    [string]$Plan = '',
    [switch]$NoBrowser,
    [switch]$AutoStart,
    [string]$PreviewCommand = '',
    [string]$RunsDir = ''
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
$root = $script:Root
if (!$Plan) { $Plan = Join-Path $PSScriptRoot 'dashboard/plan.json' }
if (!$RunsDir) { $RunsDir = Join-Path $root 'build/test-runs' }
$defaultPreview = !$PreviewCommand
$pwshExe = (Get-Process -Id $PID).Path
$stepScript = Join-Path $PSScriptRoot 'dashboard/step.ps1'
$html = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'dashboard/index.html')

$release = [regex]::Match((Get-Content -Raw -LiteralPath (Join-Path $root 'kernel/Cargo.toml')), '(?m)^version\s*=\s*"([^"\r\n]+)"').Groups[1].Value
$steps = @()
foreach ($p in (Get-Content -Raw -LiteralPath $Plan | ConvertFrom-Json)) {
    $steps += [pscustomobject]@{ name = $p.name; group = $p.group; cmd = $p.cmd; needs = @($p.needs | Where-Object { $_ });
        timeout = $(if ($p.timeout) { [int]$p.timeout } else { 1800 }); disk = $(if ($p.disk) { $p.disk } else { '' });
        status = 'queued'; reason = ''; exit = $null; started = $null; ended = $null; log = '' }
}
if (!$steps.Count) { throw 'Dashboard plan contains no steps.' }
foreach ($s in $steps) { if ($s.timeout -le 0 -or !$s.cmd -or !$s.name) { throw 'Invalid dashboard step: name, command and positive timeout required.' } }
$state = [ordered]@{ endedAt = $null; running = $false; runDir = ''; current = -1; startedAt = $null; message = 'Ready. Press Start to run the test plan.' }
$proc = $null
$preview = [ordered]@{ status = 'closed'; detail = ''; startedAt = $null; log = ''; exit = $null; bootObserved = $false; package = ''; endedAt = $null; embedded = $false }
$previewProc = $null
$previewPort = 0
. (Join-Path $PSScriptRoot "dashboard/qmp.ps1")

function Get-NeedProblem([string]$need) {
    switch ($need) {
        'cargo' { if (!(Get-Command $script:Cargo -ErrorAction SilentlyContinue)) { return "Rust cargo not found ($script:Cargo). Install Rust from rustup.rs." } }
        'qemu' { if (!(Test-Path -LiteralPath $script:Qemu) -and !(Get-Command $script:Qemu -ErrorAction SilentlyContinue)) { return "QEMU not found at $script:Qemu. Install QEMU or set HKOS_QEMU." } }
        'firmware' { if (!(Test-Path -LiteralPath $script:Firmware)) { return "UEFI firmware not found at $script:Firmware. Set HKOS_FIRMWARE." } }
        'python' { if (!(Get-Command $script:Python -ErrorAction SilentlyContinue)) { return 'Python not found.' } }
        'always-missing' { return 'Self-test dependency that is never present.' }
        default { return "Unknown requirement '$need'." }
    }
    return $null
}

function Stop-Tree($p) {
    if ($null -eq $p -or $p.HasExited) { return }
    try { $p.Kill($true) } catch { try { & taskkill /T /F /PID $p.Id 2>$null | Out-Null } catch { try { $p.Kill() } catch {} } }
}

function Start-Child([string]$cmd, [string]$log) {
    New-Item -ItemType File -Force -Path $log | Out-Null
    $b64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($cmd))
    $si = New-Object System.Diagnostics.ProcessStartInfo
    $si.FileName = $pwshExe
    $si.Arguments = "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$stepScript`" -CommandB64 $b64 -Log `"$log`" -WorkDir `"$root`""
    $si.UseShellExecute = $false; $si.CreateNoWindow = $true; $si.WorkingDirectory = $root
    return [System.Diagnostics.Process]::Start($si)
}

function Save-Summary {
    if (!$state.runDir) { return }
    $o = [ordered]@{ startedAt = $state.startedAt; endedAt = $state.endedAt; release = $release; plan = $Plan; running = $state.running; steps = $steps | Select-Object name, group, status, reason, exit, started, ended, disk, log }
    $o | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $state.runDir 'summary.json')
}

function Start-Run([int[]]$which) {
    if ($state.running) { return }
    $state.runDir = Join-Path $RunsDir ((Get-Date -Format 'yyyyMMdd-HHmmss-fff') + '-' + [guid]::NewGuid().ToString('N').Substring(0,8))
    New-Item -ItemType Directory -Force -Path $state.runDir | Out-Null
    for ($i = 0; $i -lt $steps.Count; $i++) {
        $s = $steps[$i]
        if ($which -contains $i) { $s.status = 'queued'; $s.reason = ''; $s.exit = $null; $s.started = $null; $s.ended = $null
            $s.log = Join-Path $state.runDir ('{0:D2}-{1}.log' -f ($i + 1), ($s.name -replace '[^A-Za-z0-9]+', '-')) }
        elseif ($s.status -in 'queued') { $s.status = 'skipped'; $s.reason = 'Not part of this run.' }
    }
    $state.endedAt = $null; $state.running = $true; $state.startedAt = (Get-Date).ToString('o'); $state.message = "Running. Logs: $($state.runDir)"
    Save-Summary
}

function Stop-Run {
    if (!$state.running) { return }
    Stop-Tree $script:proc
    if ($script:proc -and !$script:proc.WaitForExit(3000)) { throw 'Cancellation could not confirm process exit. Do not start another run; inspect the process and security-tool logs.' }
    if ($script:proc) { $script:proc.Dispose() }; $script:proc = $null
    foreach ($s in $steps) { if ($s.status -in 'running', 'queued') { $s.status = 'cancelled'; $s.reason = 'Stopped by user.'; if (!$s.ended) { $s.ended = (Get-Date).ToString('o') } } }
    $state.endedAt = (Get-Date).ToString('o'); $state.running = $false; $state.current = -1; $state.message = 'Stopped. Remaining steps were cancelled.'
    Save-Summary
}

function Update-Run {
    if (!$state.running) { return }
    if ($state.current -ge 0) {
        $s = $steps[$state.current]
        $elapsed = ((Get-Date) - [datetime]$s.started).TotalSeconds
        if (!$script:proc.HasExited -and $elapsed -gt $s.timeout) {
            Stop-Tree $script:proc
            if (!$script:proc.WaitForExit(3000)) { $state.message = 'Timeout: process exit not confirmed; inspect host process and security-tool logs.'; return }
            $script:proc.Dispose()
            $s.status = 'timeout'; $s.reason = "No result after $($s.timeout)s; the step was stopped."; $s.ended = (Get-Date).ToString('o')
            $state.current = -1; $script:proc = $null; Save-Summary; return
        }
        if (!$script:proc.HasExited) { return }
        $code = $script:proc.ExitCode
        $script:proc.Dispose()
        $s.exit = $code; $s.ended = (Get-Date).ToString('o')
        if ($code -eq 0) { $s.status = 'passed' } else { $s.status = 'failed'; $s.reason = "Exit code $code. Open the log for details." }
        $state.current = -1; $script:proc = $null; Save-Summary
    }
    for ($i = 0; $i -lt $steps.Count; $i++) {
        $s = $steps[$i]
        if ($s.status -ne 'queued') { continue }
        $problems = @($s.needs | ForEach-Object { Get-NeedProblem $_ } | Where-Object { $_ })
        if ($problems.Count) { $s.status = 'skipped'; $s.reason = 'Missing requirement: ' + ($problems -join ' '); Set-Content -LiteralPath $s.log -Encoding utf8 -Value $s.reason; Save-Summary; continue }
        $s.started = (Get-Date).ToString('o'); $s.status = 'running'; $state.current = $i
        try { $script:proc = Start-Child $s.cmd $s.log }
        catch { $s.status = 'failed'; $s.reason = 'Could not start: ' + $_.Exception.Message + '. Check executable permissions and Windows Security protection history; do not disable protection.'; Set-Content -LiteralPath $s.log -Encoding utf8 -Value $s.reason; $s.ended = $s.started; $state.current = -1; $script:proc = $null; Save-Summary; continue }
        Save-Summary; return
    }
    $state.endedAt = (Get-Date).ToString('o'); $state.running = $false
    $f = @($steps | Where-Object { $_.status -in 'failed', 'timeout' }).Count
    $state.message = $(if ($f) { "Finished with $f failing step(s). Use Rerun failed after fixing." } elseif (@($steps | Where-Object { $_.status -eq 'skipped' }).Count) { 'Finished with skipped steps. Qualification incomplete; resolve missing requirements and retry.' } else { 'Finished. No failing steps.' })
    Save-Summary
}

function Start-Preview {
    Update-Preview
    if ($script:previewProc) { return }
    $dir = Join-Path $RunsDir 'preview'; New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $preview.log = Join-Path $dir ((Get-Date -Format 'yyyyMMdd-HHmmss-fff') + '-' + [guid]::NewGuid().ToString('N') + '.log')
    $preview.startedAt = (Get-Date).ToString('o'); $preview.detail = ''; $preview.exit = $null; $preview.bootObserved = $false; $preview.endedAt = $null
    $command = $PreviewCommand
    $script:previewPort = 0; $preview.embedded = $false
    try {
        if ($defaultPreview) {
            $package = Join-Path $root "dist/preview-$release"
            $preview.package = $package
            # Copy the verified package so regression packaging cannot replace live VM media.
            . (Join-Path $PSScriptRoot 'preview-integrity.ps1')
            Test-HkosPreviewIntegrity $package
            $snapshot = Join-Path $dir ([guid]::NewGuid().ToString('N'))
            Copy-Item -LiteralPath $package -Destination $snapshot -Recurse -ErrorAction Stop
            Test-HkosPreviewIntegrity $snapshot
            $preview.package = $snapshot
            $script:previewPort = Get-FreePort
            $preview.embedded = $true
            # Use the verified snapshot media, not an old packaged launcher.
            $launcher = Join-Path $PSScriptRoot 'dashboard/preview.ps1'
            $command = "& '" + $launcher.Replace("'", "''") + "' -Package '" + $snapshot.Replace("'", "''") + "' -Port $script:previewPort"
        }
        $script:previewProc = Start-Child $command $preview.log; $preview.status = 'starting'
    } catch { $preview.status = 'failed'; $preview.detail = 'Could not start: ' + $_.Exception.Message; $preview.endedAt = (Get-Date).ToString('o'); Set-Content -LiteralPath $preview.log -Encoding utf8 -Value $preview.detail }
}

function Update-Preview {
    if (!$script:previewProc) { return }
    if (!$preview.bootObserved -and (Test-Path -LiteralPath $preview.log)) {
        try { $preview.bootObserved = [bool](Select-String -LiteralPath $preview.log -Pattern '^HKOS_BOOT_COMPLETE uptime_ms=\d+' -Quiet) } catch {}
    }
    if ($script:previewProc.HasExited) {
        $code = $script:previewProc.ExitCode; $script:previewProc.Dispose(); $script:previewProc = $null
        $preview.exit = $code; $preview.endedAt = (Get-Date).ToString('o')
        if ($preview.status -eq 'closing') { $preview.status = 'closed'; $preview.detail = 'Closed by user.' }
        elseif ($code -ne 0) { $preview.status = 'failed'; $preview.detail = "QEMU did not start or exited with an error (exit $code). See the preview log." }
        else { $preview.status = 'closed'; $preview.detail = "Preview process exited (exit $code)." }
    } elseif ($preview.status -ne 'closing') {
        if ($preview.bootObserved) { $preview.status = 'running'; $preview.detail = 'Guest boot completion marker observed. Desktop interaction is not yet verified.' }
        else { $preview.status = 'starting'; $preview.detail = 'Preview process active; waiting for guest boot completion marker.' }
    }
}

function Read-Tail([string]$path, [long]$from) {
    if (!$path -or !(Test-Path -LiteralPath $path)) { return @{ text = ''; next = $from } }
    $fs = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite')
    try { if ($from -gt $fs.Length) { $from = 0; $reset = $true } else { $reset = $false }; [void]$fs.Seek($from, 'Begin'); $buf = New-Object byte[] ([Math]::Min(1MB, $fs.Length - $from)); $n = $fs.Read($buf, 0, $buf.Length)
        # Do not consume a partial UTF-8 character at a polling boundary.
        if ($n -gt 0) {
            $j = $n - 1
            while ($j -ge 0 -and ($buf[$j] -band 0xC0) -eq 0x80) { $j-- }
            if ($j -ge 0) {
                $b = $buf[$j]; $width = 1
                if ($b -ge 0xC2 -and $b -le 0xDF) { $width = 2 }
                elseif ($b -ge 0xE0 -and $b -le 0xEF) { $width = 3 }
                elseif ($b -ge 0xF0 -and $b -le 0xF4) { $width = 4 }
                if (($n - $j) -lt $width) { $n = $j }
            }
        }
        return @{ text = [Text.Encoding]::UTF8.GetString($buf, 0, $n); next = $from + $n; reset = $reset } } finally { $fs.Dispose() }
}

function Get-Milestones {
    $ts = Join-Path $root 'docs/TICKET_STATUS.json'
    if (Test-Path -LiteralPath $ts) {
        try {
            $j = Get-Content -Raw -LiteralPath $ts | ConvertFrom-Json
            $partial = @($j.tickets | Where-Object { $_.status -eq 'partial' }).Count
            $reconciled = @($j.tickets | Where-Object { $_.status -eq 'reconciled' }).Count
            $closed = @($j.tickets | Where-Object { $_.verified -eq $true }).Count
            return "Backlog: $closed/$($j.tickets.Count) verified · $reconciled reconciled · $partial partial"
        } catch {}
    }
    $f = Join-Path $root 'roadmap.md'
    if (!(Test-Path -LiteralPath $f)) { return '' }
    $m = Select-String -LiteralPath $f -Pattern 'M1 progress:[^\r\n]*' | Select-Object -First 1
    if ($m) { return $m.Matches[0].Value } else { return '' }
}

function Send($ctx, [int]$code, [string]$type, [string]$body) {
    $b = [Text.Encoding]::UTF8.GetBytes($body)
    $ctx.Response.StatusCode = $code; $ctx.Response.ContentType = $type
    $ctx.Response.Headers['Cache-Control'] = 'no-store'
    $ctx.Response.OutputStream.Write($b, 0, $b.Length); $ctx.Response.Close()
}

$listener = New-Object System.Net.HttpListener
$url = "http://localhost:$Port/"
$listener.Prefixes.Add($url); $listener.Start()
Write-Output "HKOS Test Dashboard: $url  (close it with the Close dashboard button or Ctrl+C)"
if ($AutoStart) { Start-Run (0..($steps.Count - 1)) }
if (!$NoBrowser) { try { Start-Process $url } catch { Write-Output "Open $url in your browser." } }
$token = [guid]::NewGuid().ToString('N')
$open = $true
try {
    while ($open) {
        $task = $listener.GetContextAsync()
        while (!$task.Wait(250)) { Update-Run; Update-Preview }
        Update-Run; Update-Preview
        $ctx = $task.Result; $req = $ctx.Request; $path = $req.Url.AbsolutePath
        try {
            if ($path -in @('/api/start','/api/stop','/api/rerun-failed','/api/preview/start','/api/preview/stop','/api/preview/restart','/api/preview/frame','/api/preview/input','/api/close') -and $req.HttpMethod -ne 'POST') { Send $ctx 405 'text/plain' 'POST required.'; continue }
            if ($req.HttpMethod -eq 'POST' -and $req.Headers['X-HKOS-Token'] -ne $token) { Send $ctx 403 'text/plain' 'Missing dashboard token.'; continue }
            switch ($path) {
                '/' { Send $ctx 200 'text/html; charset=utf-8' ($html.Replace('__TOKEN__', $token)) }
                '/api/state' {
                    $o = [ordered]@{ release = $release; state = $state; preview = $preview; milestone = (Get-Milestones); plan = $Plan; steps = $steps }
                    Send $ctx 200 'application/json' ($o | ConvertTo-Json -Depth 5) }
                '/api/log' {
                    $i = [int]$req.QueryString['i']; $from = [long]$req.QueryString['from']
                    if ($i -lt -1 -or $i -ge $steps.Count -or $from -lt 0) { Send $ctx 400 'text/plain' 'Invalid log range.'; continue }
                    $p = $(if ($i -lt 0) { $preview.log } else { $steps[$i].log })
                    Send $ctx 200 'application/json' ((Read-Tail $p $from) | ConvertTo-Json) }
                '/api/start' { Start-Run (0..($steps.Count - 1)); Send $ctx 200 'text/plain' 'ok' }
                '/api/stop' { Stop-Run; Send $ctx 200 'text/plain' 'ok' }
                '/api/rerun-failed' {
                    $f = @(for ($i = 0; $i -lt $steps.Count; $i++) { if ($steps[$i].status -in 'failed', 'timeout', 'cancelled', 'skipped') { $i } })
                    if ($f.Count) { Start-Run $f }; Send $ctx 200 'text/plain' 'ok' }
                '/api/preview/frame' {
                    if (!$preview.embedded -or !$script:previewProc -or !$script:previewPort) { Send $ctx 409 'text/plain' 'Preview not active'; continue }
                    $frame = Join-Path $preview.package 'dashboard-frame.ppm'
                    try {
                        Remove-Item -LiteralPath $frame -Force -ErrorAction SilentlyContinue
                        Invoke-PreviewQmp $script:previewPort 'screendump' @{filename=$frame} | Out-Null
                        $info = Get-Item -LiteralPath $frame
                        if ($info.Length -gt 25000000) { throw 'Framebuffer exceeds preview limit' }
                        Send $ctx 200 'text/plain' ([Convert]::ToBase64String([IO.File]::ReadAllBytes($frame)))
                    } catch { Send $ctx 503 'text/plain' $_.Exception.Message }
                }
                '/api/preview/input' {
                    if (!$preview.embedded -or !$script:previewProc -or !$script:previewPort) { Send $ctx 409 'text/plain' 'Preview not active'; continue }
                    if ($req.ContentLength64 -lt 1 -or $req.ContentLength64 -gt 4096) { Send $ctx 400 'text/plain' 'Invalid input size'; continue }
                    $reader = [IO.StreamReader]::new($req.InputStream)
                    try { $inputData = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
                    $events = @()
                    switch ($inputData.kind) {
                        'key' {
                            if ($inputData.key -notmatch '^[a-z0-9_]{1,24}$' -or $inputData.down -isnot [bool]) { throw 'Invalid key' }
                            $events += @{type='key';data=@{down=$inputData.down;key=@{type='qcode';data=[string]$inputData.key}}}
                        }
                        'pointer' {
                            $x=[int]$inputData.x; $y=[int]$inputData.y
                            if ($x -lt 0 -or $x -gt 32767 -or $y -lt 0 -or $y -gt 32767) { throw 'Invalid pointer' }
                            $events += @{type='abs';data=@{axis='x';value=$x}}, @{type='abs';data=@{axis='y';value=$y}}
                            if ($inputData.button) {
                                if ($inputData.button -notin @('left','right','middle','wheel-up','wheel-down') -or $inputData.down -isnot [bool]) { throw 'Invalid button' }
                                $events += @{type='btn';data=@{button=[string]$inputData.button;down=$inputData.down}}
                            }
                        }
                        default { throw 'Unknown input type' }
                    }
                    Invoke-PreviewQmp $script:previewPort 'input-send-event' @{events=$events} | Out-Null
                    Send $ctx 200 'text/plain' 'ok'
                }
                '/api/preview/start' { Start-Preview; Send $ctx 200 'text/plain' 'ok' }
                '/api/preview/stop' { if ($script:previewProc) { $preview.status = 'closing'; Stop-Tree $script:previewProc }; Send $ctx 200 'text/plain' 'ok' }
                '/api/preview/restart' {
                    if ($script:previewProc) { $preview.status = 'closing'; Stop-Tree $script:previewProc; [void]$script:previewProc.WaitForExit(3000); Update-Preview }
                    if ($script:previewProc) { Send $ctx 409 'text/plain' 'Previous preview has not exited.' } else { Start-Preview; Send $ctx 200 'text/plain' 'ok' } }
                '/api/close' { Stop-Run; Stop-Tree $script:previewProc; $ctx.Response.KeepAlive = $false; Send $ctx 200 'text/plain' 'ok'; Start-Sleep -Milliseconds 150; $open = $false }
                default {
                    if ($path -match '^/log/(-?\d+)$') {
                        $i = [int]$Matches[1]; if ($i -lt -1 -or $i -ge $steps.Count) { Send $ctx 400 'text/plain' 'Invalid log index.'; continue }; $p = $(if ($i -lt 0) { $preview.log } else { $steps[$i].log })
                        if ($p -and (Test-Path -LiteralPath $p)) { $fs = [IO.File]::Open($p, 'Open', 'Read', 'ReadWrite'); $r = New-Object IO.StreamReader($fs); $t = $r.ReadToEnd(); $r.Dispose(); Send $ctx 200 'text/plain; charset=utf-8' $t }
                        else { Send $ctx 404 'text/plain' 'No log yet for this step.' }
                    } else { Send $ctx 404 'text/plain' 'Not found' }
                }
            }
        } catch { try { Send $ctx 500 'text/plain' $_.Exception.Message } catch {} }
    }
} finally { Stop-Tree $proc; Stop-Tree $previewProc; $listener.Stop(); Save-Summary }
