# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-B3: HTTPS with certificate verification, step-by-step diagnostics, and rejection of bad certificates.
# Needs host internet access (QEMU user networking).
param([int]$TimeoutSeconds = 240, [switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
$cmds = @('netdiag', 'https example.com/ -o /home/user/example.html', 'cat /home/user/example.html', 'https expired.badssl.com/', 'https wrong.host.badssl.com/', 'https self-signed.badssl.com/', 'https http://example.com/')
$markers = @('PASS  https +HTTP 200 over TLSv1_3', 'PASS  random', 'All network checks passed', 'certificate verified', 'saved to /home/user/example.html', '<title>Example Domain</title>',
    'https: TLS error: .*(Expired|expired)', 'https: TLS error: .*(NotValidForName|name)', 'https: TLS error: .*(UnknownIssuer|issuer)', 'only https:// URLs are accepted')
Test-HkosBoot -Name 'https' -Net -CpuModel 'max' -TimeoutSeconds $TimeoutSeconds -Commands $cmds -Markers $markers
