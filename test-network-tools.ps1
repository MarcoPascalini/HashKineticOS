# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-B3: terminal network tools (Windows / Linux / PowerShell names), AAAA DNS, TCP + HTTP over IPv6.
# QEMU user networking: the host is 10.0.2.2 / fec0::2 and DNS is 10.0.2.3 / fec0::3.
# A local HTTP server on the host's ::1 port 8086 is reached as http://[fec0::2]:8086/ (pass -NoV6Server to skip).
param([int]$TimeoutSeconds = 240, [switch]$NoBuild, [switch]$Internet, [switch]$NoV6Server)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
$cmds = @('ipconfig /all', 'ip -6 addr', 'ip route', 'ip -6 route', 'arp -a', 'getmac', 'Get-NetIPConfiguration', 'Get-DnsClientServerAddress',
          'ping -n 2 10.0.2.2', 'ping -c 2 -6 fe80::2', 'tracert -6 fec0::2', 'traceroute 10.0.2.2', 'netstat', 'route print', 'Test-NetConnection 10.0.2.2')
$markers = @('Link-local IPv6 Address', 'IPv6 Address. . . . . . . . . . . : fec0::', 'inet6 fec0::\S+/64 scope global', 'default via 10\.0\.2\.2 dev eth0',
             'default via fe80::2 dev eth0|default via fec0::2', 'Physical Address', 'IPv4DefaultGateway   : 10\.0\.2\.2', 'IPv4\s+\{10\.0\.2\.3\}',
             'Received = 2', '2 packets transmitted, 2 received', 'Trace complete', 'Active Connections', 'IPv4 Route Table', 'PingSucceeded          : True')
if (!$NoV6Server) {
    $srv = Start-Process -FilePath $script:Python -ArgumentList @('-m', 'http.server', '8086', '--bind', '::1', '--directory', (Join-Path $script:Root 'docs')) -PassThru
    $cmds += @('curl -6 http://[fec0::2]:8086/', 'Test-NetConnection fec0::2 -Port 8086', 'nc -zv fec0::2 8086')
    $markers += @('HTTP 200 in \d+ ms, plain HTTP \(not encrypted\) via fec0::2', 'TcpTestSucceeded       : True', 'connected to fec0::2 port 8086 - open')
}
if ($Internet) {
    $cmds += @('nslookup -type=AAAA example.com', 'dig A example.com +short', 'Resolve-DnsName example.com', 'curl -4 -I https://example.com/')
    $markers += @('Address: [0-9a-f]*:[0-9a-f:]+', '\n\d+\.\d+\.\d+\.\d+\r?\n', 'example\.com\s+AAAA\s+[0-9a-f:]+', 'certificate verified')
}
try { Test-HkosBoot -Name 'network-tools' -Net -CpuModel 'max' -TimeoutSeconds $TimeoutSeconds -Commands $cmds -Markers $markers }
finally { if ($srv -and !$srv.HasExited) { Stop-Process -Id $srv.Id -Force } }
