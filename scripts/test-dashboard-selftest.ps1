# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-T5 acceptance for the test dashboard: pass, fail, skip, timeout, cancel, rerun-failed,
# QEMU-preview start failure, preview open/close, saved logs, and the page staying open after a run.
param([int]$Port = 18765, [switch]$RemoveEvidence)
$ErrorActionPreference = 'Stop'
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("hkos-dash-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
Write-Output "Acceptance evidence: $tmp"
$flag = Join-Path $tmp 'fixed'
$gate = Join-Path $tmp 'continue'
$unicode = [string][char]0x20AC
@(
  @{ name = 'pass'; group = 't'; cmd = "Write-Output 'hello pass $unicode'; while (!(Test-Path '$gate')) { Start-Sleep -Milliseconds 100 }; Write-Output 'needle line'" },
  @{ name = 'fail-then-fixed'; group = 't'; cmd = "if (Test-Path '$flag') { 'fixed now' } else { Write-Output 'broken'; exit 7 }" },
  @{ name = 'missing-dep'; group = 't'; needs = @('always-missing'); cmd = "'never'" },
  @{ name = 'timeout'; group = 't'; timeout = 2; cmd = "Start-Sleep 30" },
  @{ name = 'pass-after'; group = 't'; cmd = "'after'" }
) | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $tmp 'plan.json')
$pwsh = (Get-Process -Id $PID).Path
$dash = Join-Path $PSScriptRoot 'test-dashboard.ps1'
function Launch([string]$plan, [string]$preview, [switch]$AutoStart) {
  $tag = [guid]::NewGuid().ToString('N')
  $argsList = @(
'-NoProfile', '-File', ('"' + $dash + '"'), '-Port', $Port, '-NoBrowser', '-Plan', ('"' + $plan + '"'), '-RunsDir', ('"' + (Join-Path $tmp 'runs') + '"'), '-PreviewCommand', ('"' + $preview + '"'))
  if ($AutoStart) { $argsList += '-AutoStart' }
  Start-Process -FilePath $pwsh -PassThru -ArgumentList $argsList -RedirectStandardOutput (Join-Path $tmp "server-$tag.out") -RedirectStandardError (Join-Path $tmp "server-$tag.err")
}
$base = "http://localhost:$Port"
$script:tok = ''
function Get-State { Invoke-RestMethod "$base/api/state" }
function Post($p) { Invoke-RestMethod -Method Post -Uri "$base$p" -Headers @{ 'X-HKOS-Token' = $script:tok } | Out-Null }
function Wait-Until([scriptblock]$cond, [int]$sec, [string]$what) {
  $end = (Get-Date).AddSeconds($sec)
  while ((Get-Date) -lt $end) { try { if (& $cond) { return } } catch {}; Start-Sleep -Milliseconds 300 }
  try { Write-Output ((Get-State).preview | ConvertTo-Json) } catch {}; throw "Timed out waiting for: $what"
}
function Check($ok, $msg) { if (!$ok) { throw "FAIL: $msg" }; Write-Output "ok - $msg" }
function Connect { Wait-Until { (Invoke-WebRequest "$base/" -UseBasicParsing).StatusCode -eq 200 } 30 'dashboard to listen'
  $script:tok = [regex]::Match((Invoke-WebRequest "$base/" -UseBasicParsing).Content, "const T='([0-9a-f]+)'").Groups[1].Value }

$server = Launch (Join-Path $tmp 'plan.json') "Write-Output 'HKOS_BOOT_COMPLETE uptime_ms=123'; Start-Sleep 60"
try {
  Connect
  try { Invoke-RestMethod -Method Post "$base/api/start" | Out-Null; Check $false 'POST without token rejected' } catch { Check ($_.Exception.Response.StatusCode.value__ -eq 403) 'POST without token rejected' }
  try { Invoke-RestMethod "$base/api/start" | Out-Null; Check $false 'GET mutation rejected' } catch { Check ($_.Exception.Response.StatusCode.value__ -eq 405) 'GET mutation rejected' }
  Post '/api/preview/start'
  Wait-Until { (Get-State).preview.status -eq 'running' } 20 'preview running before tests'
  Post '/api/start'
  Wait-Until { (Invoke-RestMethod "$base/api/log?i=0&from=0").text -match 'hello pass' } 20 'live output before completion'
  $chunk = Invoke-RestMethod "$base/api/log?i=0&from=0"
  Check ($chunk.text.Contains($unicode) -and (Get-State).state.running) 'live UTF-8 output while test is running'
  $firstRun = (Get-State).state.runDir
  Post '/api/start'
  Check ((Get-State).state.runDir -eq $firstRun) 'overlapping start does not replace active run'
  New-Item -ItemType File $gate | Out-Null
  Wait-Until { -not (Get-State).state.running } 60 'run to finish'
  Check ((Get-State).preview.status -eq 'running') 'preview did not suppress automated tests'
  $tail = Invoke-RestMethod "$base/api/log?i=0&from=$($chunk.next)"
  Check ($tail.text -match 'needle line' -and $tail.text -notmatch 'hello pass') 'incremental log offset preserves output'
  $s = Get-State; Check ($s.release -and $s.state.endedAt) 'release and final elapsed boundary recorded'; $st = @($s.steps | ForEach-Object { $_.status })
  Check (($st -join ',') -eq 'passed,failed,skipped,timeout,passed') "statuses are distinct and correct ($($st -join ','))"
  Check ($s.steps[1].exit -eq 7) 'explicit child exit code preserved'
  Check ($s.steps[2].reason -match 'Missing requirement') 'skip explains the missing requirement'
  Check ((Get-Content -Raw $s.steps[0].log) -match 'needle line') 'pass output saved to its log'
  Check ((Invoke-WebRequest "$base/log/1" -UseBasicParsing).Content -match 'broken') 'failed log opens from the dashboard'
  $live = Invoke-RestMethod "$base/api/log?i=0&from=0"; Check ($live.text -match 'hello pass' -and $live.next -gt 0) 'log endpoint returns output with offset'
  Check (Test-Path (Join-Path $s.state.runDir 'summary.json')) 'summary.json saved'
  $saved = Get-Content -Raw (Join-Path $s.state.runDir 'summary.json') | ConvertFrom-Json
  Check (!$saved.running -and $saved.steps[1].exit -eq 7) 'saved summary agrees with actual failure'
  Start-Sleep 2; Check ((Invoke-WebRequest "$base/" -UseBasicParsing).StatusCode -eq 200) 'dashboard stays open after the run'

  New-Item -ItemType File $flag | Out-Null
  Post '/api/rerun-failed'
  Wait-Until { -not (Get-State).state.running } 60 'rerun to finish'
  $st = @((Get-State).steps | ForEach-Object { $_.status })
  Check ($st[1] -eq 'passed' -and $st[2] -eq 'skipped' -and $st[3] -eq 'timeout') "retry incomplete preserves skip and timeout outcomes ($($st -join ','))"

  Post '/api/start'; Wait-Until { (Get-State).state.current -eq 3 } 30 'timeout step to run'
  Post '/api/stop'; $st = @((Get-State).steps | ForEach-Object { $_.status })
  Check ($st[3] -eq 'cancelled' -and $st[4] -eq 'cancelled') "stop cancels running and queued steps ($($st -join ','))"

  Post '/api/preview/start'; Wait-Until { (Get-State).preview.status -eq 'running' } 20 'preview running'
  Check ((Get-State).preview.bootObserved) 'synthetic boot marker observed'
  $oldLog = (Get-State).preview.log
  Post '/api/preview/restart'; Wait-Until { (Get-State).preview.status -eq 'running' -and (Get-State).preview.log -ne $oldLog } 20 'preview restarted with new log'
  Post '/api/preview/stop'; Wait-Until { (Get-State).preview.status -eq 'closed' } 20 'preview closed'
  Check ((Get-State).preview.detail -match 'Closed by user') 'preview closes from the dashboard'
  Post '/api/close'; Wait-Until { $server.HasExited } 20 'dashboard to exit'; Check $true 'Close dashboard stops the server'

  $server = Launch (Join-Path $tmp 'plan.json') "Write-Output 'qemu: could not load firmware'; exit 3"
  Connect; Post '/api/preview/start'
  Wait-Until { (Get-State).preview.status -eq 'failed' } 20 'preview start failure detected'
  $p = (Get-State).preview; Check ($p.detail -match 'did not start' -and (Get-Content -Raw $p.log) -match 'could not load firmware') 'QEMU start failure is reported with its log'
  Post '/api/close'; Wait-Until { $server.HasExited } 20 'dashboard to exit'
  @(@{ name = 'unattended'; group = 't'; cmd = "Write-Output 'automatic run'" }) | ConvertTo-Json -AsArray | Set-Content (Join-Path $tmp 'auto.json')
  $server = Launch (Join-Path $tmp 'auto.json') "exit 0" -AutoStart
  Connect
  Wait-Until { !(Get-State).state.running -and (Get-State).steps[0].status -eq 'passed' } 30 'unattended run'
  Post '/api/close'; Wait-Until { $server.HasExited } 20 'unattended server exit'
  Write-Output 'Dashboard self-test passed.'
} finally { if ($server -and !$server.HasExited) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }; if ($RemoveEvidence) { Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue } }
