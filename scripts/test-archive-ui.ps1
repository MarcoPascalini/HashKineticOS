param([switch]$OpenArchive,[switch]$ExtractSelected)
if ($ExtractSelected) {$OpenArchive=$true}
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$name=if ($ExtractSelected) {'fmcopy'} elseif ($OpenArchive) {'zipopen'} else {'archive-ui'}
$dir="build/$name-esp"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive=[IO.Compression.ZipFile]::OpenRead((Resolve-Path dvd/GAMES.ZIP).Path)
try {
    foreach ($file in @('7zFM.exe','7z.dll','7-zip.dll','License.txt')) {
        [IO.Compression.ZipFileExtensions]::ExtractToFile($archive.GetEntry($file),(Join-Path (Resolve-Path $dir).Path $file),$true)
    }
} finally { $archive.Dispose() }
$launch='7zFM'
if ($OpenArchive) {
    python -c "import zipfile; z=zipfile.ZipFile('$dir/sample.zip','w',zipfile.ZIP_DEFLATED); z.writestr('HKOS-archive-check.txt','Hello HKOS'); z.writestr('Documents/report.txt','Test'); z.close()"
    if ($LASTEXITCODE) {throw 'Failed to create ZIP fixture'}
    $launch='7zFM /mnt/disk0p1/sample.zip'
}
$commands=@('hk portable /mnt/disk0p1/7zFM.exe',$launch)
$actions=@('sendkey alt-f4')
$markers=@('HKOS_WIN_EXEC .*7zFM.exe','HKOS_PROCESS_EXIT .*name=7zFM.exe code=0')
if ($ExtractSelected) {
    Copy-Item build/real-app-fixtures/busybox "$dir/busybox"
    [IO.File]::WriteAllBytes("$dir/expected.txt",[Text.Encoding]::ASCII.GetBytes('Hello HKOS'))
    $commands=@($commands[0],'/mnt/disk0p1/busybox cp /mnt/disk0p1/sample.zip /tmp/sample.zip','7zFM /tmp/sample.zip',
        '/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox cmp /mnt/disk0p1/expected.txt /tmp/HKOS-archive-check.txt && /mnt/disk0p1/busybox test ! -e /tmp/Documents/report.txt && echo SELECTED_BYTES_MATCH"','echo COPY_DONE')
    $markers+='(?m)^COPY_DONE\s*$'
    # Debug desktop starts at 640,400. Select the second row, click Extract,
    # then confirm the application's Copy dialog with Enter.
    $actions=@('mouse_move -580 -252','info status','mouse_button 1','mouse_button 0')+(@('info status')*5)+
        @('mouse_move 0 -95','mouse_button 1','mouse_button 0')+(@('info status')*10)+
        @('screendump build/fm-dialog.ppm','sendkey ret')+(@('info status')*18)+@('sendkey esc','sendkey alt-f4')
}
$steps=@(foreach ($action in $actions) {@{After='HKOS_WIN_PRESENT';WaitForCapture=$true;Command=$action}})
try {
    Test-HkosBoot -Name $name -Profile debug -CpuModel max -Cpus 2 -MemoryMB 2048 -TimeoutSeconds 260 -CaptureOnMarker "HKOS_WIN_PRESENT" -MonitorSteps $steps -Commands $commands -Markers $markers
    if ($ExtractSelected -and (Get-Content -Raw "build/$name.log") -notmatch '(?m)^SELECTED_BYTES_MATCH\s*$') {
        throw 'Selected output differs or an unselected file was extracted'
    }
} finally {
    $log = Get-Content -Raw "build/$name.log"
    if ($log -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_CALLBACK_FAIL|HKOS_WIN_UNIMPLEMENTED|HKOS_PROCESS_EXIT .*name=7zFM.exe code=(?!0\b)') {
        throw '7-Zip failed. See "build/$name.log"'
    }
}

# The debug guest opens the root list at the top left. A successful process
# exit alone missed a regression where all four callback cells were blank.
@'
import sys
from PIL import Image
archive=sys.argv[1] in ('zipopen','fmcopy')
with Image.open('build/'+sys.argv[1]+'-active.ppm') as im:
    # The DVD's 7zFM toolbar uses seven distinct palette colors. Text-only
    # fallback and stale image handles must not pass the extraction test.
    if sys.argv[1]=='fmcopy':
        for label,x,color in [('Add',23,(0,255,0)),('Extract',78,(0,0,255)),
                ('Test',138,(0,255,255)),('Copy',186,(0,128,128)),
                ('Move',234,(0,0,128)),('Delete',290,(255,0,0)),('Info',346,(255,255,0))]:
            pixels=im.crop((x-8,38,x+8,54)).getcolors(256)
            if sum(n for n,rgb in pixels if rgb==color)<12:
                raise SystemExit('Missing toolbar resource: '+label)
    if archive:
        # The second row contains the test file. Its name extends past
        # the width of the root list labels and its size is nonempty.
        for x1,x2 in [(100,158),(161,260)]:
            if sum(n for n,rgb in im.crop((x1,140,x2,156)).getcolors(1600) if min(rgb)>150)<6:
                raise SystemExit('Missing archive name or size')
    for row, y in enumerate((120,140) if archive else (120,140,160,180)):
        area=im.crop((4,y,100,y+16))
        ink=sum(n for n,rgb in area.getcolors(1536) if min(rgb)>150)
        if ink < 10:
            raise SystemExit(f'Empty 7-Zip list row {row}')
'@ | python - $name
if ($LASTEXITCODE) {throw '7-Zip list rendering failed'}
