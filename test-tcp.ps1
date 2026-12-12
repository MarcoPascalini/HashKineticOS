# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-06 TCP: the guest fetches 200 000 bytes over HTTP from a listener on the
# host (QEMU user networking maps 10.0.2.2 to the host's 127.0.0.1).
param([int]$TimeoutSeconds = 120, [switch]$NoBuild, [int]$Port = 18080)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
$job = Start-Job -ArgumentList $Port -ScriptBlock {
    param($Port)
    $l = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, $Port); $l.Start()
    try {
        Write-Output "HKOS_TCP_LISTENER_READY"
        $c = $l.AcceptTcpClient(); $s = $c.GetStream(); $buf = New-Object byte[] 4096; [void]$s.Read($buf, 0, $buf.Length)
        $body = New-Object byte[] 200000; for ($i = 0; $i -lt $body.Length; $i++) { $body[$i] = [byte]($i % 251) }
        $h = [System.Text.Encoding]::ASCII.GetBytes("HTTP/1.0 200 OK`r`nContent-Length: 200000`r`n`r`n")
        $s.Write($h, 0, $h.Length); $s.Write($body, 0, $body.Length); $s.Flush(); Start-Sleep -Milliseconds 500; $c.Close()
    } finally { $l.Stop() }
}
try {
    $deadline = (Get-Date).AddSeconds(15)
    $ready = $false
    while ((Get-Date) -lt $deadline) {
        if (@(Receive-Job $job -Keep) -contains 'HKOS_TCP_LISTENER_READY') { $ready = $true; break }
        if ($job.State -in @('Failed','Completed','Stopped')) { break }
        Start-Sleep -Milliseconds 100
    }
    if (!$ready) { throw "TCP fixture listener did not become ready on port $Port" }
    Test-HkosBoot -Name 'tcp' -Net -TimeoutSeconds $TimeoutSeconds -Commands @("http 10.0.2.2:$Port /") -Markers @('HTTP/1\.0 200 OK', '\[200043 bytes received\]', '\[HTTP FNV64 5874e76db238c672\]')
} finally { Stop-Job $job -ErrorAction SilentlyContinue; Remove-Job $job -Force -ErrorAction SilentlyContinue }
