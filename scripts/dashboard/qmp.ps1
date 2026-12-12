# Local QEMU management connection. Never expose the monitor beyond loopback.
function Invoke-PreviewQmp([int]$Port, [string]$Command, $Arguments = @{}) {
    $client = [Net.Sockets.TcpClient]::new()
    try {
        $connect = $client.ConnectAsync('127.0.0.1', $Port)
        if (!$connect.Wait(700)) { throw 'QEMU monitor not ready' }
        $stream = $client.GetStream(); $stream.ReadTimeout = 1500; $stream.WriteTimeout = 1500
        $reader = [IO.StreamReader]::new($stream)
        $writer = [IO.StreamWriter]::new($stream, [Text.UTF8Encoding]::new($false)); $writer.AutoFlush = $true
        $hello = $reader.ReadLine() | ConvertFrom-Json
        if (!$hello.QMP) { throw 'Invalid QMP greeting' }
        foreach ($request in @(@{execute='qmp_capabilities';id=1}, @{execute=$Command;arguments=$Arguments;id=2})) {
            $writer.WriteLine(($request | ConvertTo-Json -Compress -Depth 12))
            $reply = $null
            for ($i=0; $i -lt 32; $i++) {
                $line = $reader.ReadLine(); if ($null -eq $line) { throw 'QMP disconnected' }
                $r = $line | ConvertFrom-Json
                if ($r.id -eq $request.id) { $reply = $r; break }
            }
            if (!$reply) { throw 'QMP reply missing' }
            if ($reply.error) { throw $reply.error.desc }
        }
        return $reply.return
    } finally { $client.Dispose() }
}
