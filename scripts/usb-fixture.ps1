function Write-HkosProbeFat16($stream, [int]$size) {
    # Two 64-sector FATs, 512 root entries, two sectors per cluster.
    $bytes=[byte[]]::new(162*512)
    $bytes[0]=235; $bytes[1]=60; $bytes[2]=144
    [Text.Encoding]::ASCII.GetBytes('HKOSTEST').CopyTo($bytes,3)
    $bytes[12]=2; $bytes[13]=2; $bytes[14]=1; $bytes[16]=2; $bytes[18]=2
    [BitConverter]::GetBytes([uint16]($size*2048)).CopyTo($bytes,19)
    $bytes[21]=248; $bytes[22]=64; $bytes[24]=63; $bytes[26]=16
    $bytes[36]=128; $bytes[38]=41; $bytes[39]=$size
    [Text.Encoding]::ASCII.GetBytes('HKOS TEST  FAT16   ').CopyTo($bytes,43)
    $bytes[510]=85; $bytes[511]=170
    foreach ($sector in 1,65) { ([byte[]](248,255,255,255,255,255)).CopyTo($bytes,($sector*512)) }
    $entry=129*512
    [Text.Encoding]::ASCII.GetBytes('HKPROBE TXT').CopyTo($bytes,$entry)
    $bytes[$entry+11]=32; $bytes[$entry+26]=2
    $content=if ($size -eq 8) { 'HKOS-FIRST' } else { 'HKOS-SECOND' }
    $bytes[$entry+28]=$content.Length
    [Text.Encoding]::ASCII.GetBytes($content).CopyTo($bytes,(161*512))
    $stream.Write($bytes,0,$bytes.Length)
}
